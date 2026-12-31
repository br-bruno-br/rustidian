//! The sync thread: runs `Sincronizador::ciclo` every 60 s, shortly after a save, and on demand,
//! and keeps a `SyncStatus` for the window to read.
//!
//! The thread owns the `Sincronizador` (and with it the redb state). The window talks to it by
//! messages and reads the status; it never waits for it, so a dead server cannot freeze the UI.
//! While a cycle runs, the editor's writes wait on the `SaveGate` only during the cycle's disk
//! work (see `gate`).

use std::collections::{BTreeSet, HashMap};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use nota_cripto::ChaveCofre;
use nota_sync::remoto::{ErroRemoto, Remoto};
use nota_sync::{Config, ErroSync, Opcoes, Relatorio, RemotoHttp, Sincronizador};

use super::config::{SyncConfig, SyncFiles};
use super::connect::load_secrets;
use super::gate::{Gated, SaveGate};
use super::secrets::SecretStore;
use super::status::{Phase, SyncStatus, Transfer};

/// When the thread runs a cycle.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Between cycles when nothing else asks for one.
    pub interval: Duration,
    /// After a save, this long without another save before the cycle runs (debounce).
    pub after_save: Duration,
    /// A steady stream of saves cannot push the cycle later than this after the first save.
    pub longest_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(60),
            after_save: Duration::from_secs(5),
            longest_wait: Duration::from_secs(30),
        }
    }
}

enum Command {
    SyncNow,
    Saved,
    AllowMassDeletionOnce,
    Stop,
}

/// Above this many paths not yet taken by the window, it re-reads the whole vault instead.
const MOST_PATHS: usize = 256;

/// The paths cycles changed that the window has not taken yet; `None`: too many to list.
type Changes = Option<BTreeSet<String>>;

struct Shared {
    status: Mutex<SyncStatus>,
    changed: Condvar,
    paths: Mutex<Changes>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, SyncStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, wake: &dyn Fn(), change: impl FnOnce(&mut SyncStatus)) {
        change(&mut self.lock());
        self.changed.notify_all();
        wake();
    }

    fn paths(&self) -> MutexGuard<'_, Changes> {
        self.paths.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add_paths(&self, more: BTreeSet<String>) {
        let mut paths = self.paths();
        if let Some(set) = paths.as_mut() {
            set.extend(more);
            if set.len() > MOST_PATHS {
                *paths = None;
            }
        }
    }
}

/// Called whenever the status changes.
type Wake = dyn Fn() + Send + Sync;

pub struct SyncRunner {
    commands: mpsc::Sender<Command>,
    shared: Arc<Shared>,
    finished: mpsc::Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl SyncRunner {
    /// Starts the thread. `remote` is wrapped so the editor's saves are held back only while the
    /// cycle does disk work. `wake` is called whenever the status changes (the window repaints).
    pub fn start<R: Remoto + Send + 'static>(
        options: Opcoes,
        key: ChaveCofre,
        remote: R,
        gate: Arc<SaveGate>,
        timing: Timing,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (commands, receiver) = mpsc::channel();
        let (finish, finished) = mpsc::channel();
        let shared = Arc::new(Shared {
            status: Mutex::new(SyncStatus::default()),
            changed: Condvar::new(),
            paths: Mutex::new(Some(BTreeSet::new())),
        });
        let worker_shared = Arc::clone(&shared);
        let wake: Arc<Wake> = Arc::new(wake);
        let thread = std::thread::Builder::new()
            .name("rustidian-sync".into())
            .spawn(move || {
                run(
                    options,
                    key,
                    Gated::new(remote, gate),
                    timing,
                    &receiver,
                    &worker_shared,
                    &wake,
                );
                let _ = finish.send(());
            });
        let thread = match thread {
            Ok(handle) => Some(handle),
            Err(error) => {
                shared.lock().phase = Phase::Failed;
                shared.lock().error =
                    Some(format!("Não foi possível iniciar a sincronização: {error}"));
                None
            }
        };
        Self {
            commands,
            shared,
            finished,
            thread,
        }
    }

    pub fn status(&self) -> SyncStatus {
        self.shared.lock().clone()
    }

    /// The vault paths (relative, `/`) that changed during cycles since the last call, to be
    /// re-read; `None` when there were too many and the whole vault has to be.
    pub fn take_changes(&self) -> Option<Vec<String>> {
        let taken = self.shared.paths().replace(BTreeSet::new());
        taken.map(|set| set.into_iter().collect())
    }

    /// Runs a cycle now (the "Sync now" button).
    pub fn sync_now(&self) {
        let _ = self.commands.send(Command::SyncNow);
    }

    /// A note was saved: a cycle runs `Timing::after_save` later.
    pub fn notify_saved(&self) {
        let _ = self.commands.send(Command::Saved);
    }

    /// The "Allow this deletion once" button: the next cycle may delete many files.
    pub fn allow_mass_deletion_once(&self) {
        let _ = self.commands.send(Command::AllowMassDeletionOnce);
    }

    /// Waits until a cycle beyond number `after` has finished (or `timeout`). For tests.
    pub fn wait_for_cycle(&self, after: u64, timeout: Duration) -> Option<SyncStatus> {
        let deadline = Instant::now() + timeout;
        let mut status = self.shared.lock();
        loop {
            if status.cycles > after && status.phase != Phase::Syncing {
                return Some(status.clone());
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            status = self
                .shared
                .changed
                .wait_timeout(status, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Asks the thread to stop and waits up to `grace` for it. A cycle stuck on a dead server
    /// is not waited for (the thread ends on its own when the call times out).
    pub fn stop(mut self, grace: Duration) {
        let _ = self.commands.send(Command::Stop);
        if self.finished.recv_timeout(grace).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

impl Drop for SyncRunner {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// The thread's body.
fn run<R: Remoto>(
    options: Opcoes,
    key: ChaveCofre,
    remote: Gated<R>,
    timing: Timing,
    commands: &mpsc::Receiver<Command>,
    shared: &Arc<Shared>,
    wake: &Arc<Wake>,
) {
    let vault = options.cofre.clone();
    let mut sync = match Sincronizador::novo(options, key, remote) {
        Ok(sync) => sync,
        Err(error) => {
            shared.update(&**wake, |s| {
                s.phase = Phase::Failed;
                s.error = Some(format!("Não foi possível iniciar a sincronização: {error}"));
            });
            return;
        }
    };
    let report = (Arc::clone(shared), Arc::clone(wake));
    sync.definir_ao_progredir(Some(Box::new(move |progress| {
        report
            .0
            .update(&*report.1, |s| s.progress = progress.clone());
    })));
    let wake: &dyn Fn() = &**wake;
    shared.update(wake, |s| s.conflicts = scan_vault(&vault).conflicts);

    let mut next_periodic = Instant::now();
    // (when the debounced cycle is due, the latest it may be pushed to)
    let mut debounce: Option<(Instant, Instant)> = None;
    loop {
        let due = debounce.map_or(next_periodic, |(at, _)| at.min(next_periodic));
        let mut allow_mass = false;
        let mut sync_now = false;
        let run_now = match commands.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Command::SyncNow) => {
                sync_now = true;
                true
            }
            Ok(Command::AllowMassDeletionOnce) => {
                allow_mass = true;
                true
            }
            Ok(Command::Saved) => {
                let now = Instant::now();
                debounce = Some(match debounce {
                    None => (now + timing.after_save, now + timing.longest_wait),
                    Some((_, latest)) => ((now + timing.after_save).min(latest), latest),
                });
                false
            }
            Err(RecvTimeoutError::Timeout) => true,
        };
        if !run_now {
            continue;
        }
        // "Sync now" also re-reads every file.
        if sync_now {
            sync.conferir_tudo();
        }
        let crashed = cycle(&mut sync, &vault, shared, wake, allow_mass);
        next_periodic = Instant::now() + timing.interval;
        debounce = None;
        if crashed {
            return;
        }
    }
}

/// One cycle. Returns `true` if the engine panicked (the thread then stops).
fn cycle<R: Remoto>(
    sync: &mut Sincronizador<Gated<R>>,
    vault: &Path,
    shared: &Shared,
    wake: &dyn Fn(),
    allow_mass_deletion: bool,
) -> bool {
    shared.update(wake, |s| {
        s.phase = Phase::Syncing;
        s.progress = Default::default();
    });
    let before = scan_vault(vault);
    sync.permitir_exclusao_em_massa(allow_mass_deletion);
    sync.remoto().enter();
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| sync.ciclo()));
    sync.remoto().leave();
    sync.permitir_exclusao_em_massa(false);
    let after = scan_vault(vault);
    // What differs on disk (also after a cycle that failed half way) plus what the engine
    // says it wrote (a change that keeps size and time).
    let mut changed = changed_paths(&before.files, &after.files);
    if let Ok(Ok(report)) = &result {
        changed.extend(
            report
                .alterados
                .iter()
                .filter(|path| !is_hidden(path))
                .cloned(),
        );
    }
    let vault_changed = !changed.is_empty();
    // Before the status says so: who sees the new number finds the paths.
    shared.add_paths(changed);
    let now = chrono::Local::now().naive_local();
    let crashed = result.is_err();
    // A cycle the network cut short also moved notes.
    let moved = match &result {
        Ok(Ok(report)) => Some((report.clone(), false)),
        Ok(Err(_)) => Some((sync.relatorio_parcial().clone(), true)),
        Err(_) => None,
    };
    shared.update(wake, |s| {
        if let Some((report, partial)) = moved {
            s.last_transfer = transfer(s, &report, now, partial);
        }
        s.cycles += 1;
        s.conflicts = after.conflicts;
        if vault_changed {
            s.vault_changed += 1;
        }
        s.offline_reason = None;
        match result {
            Ok(Ok(report)) => {
                s.phase = Phase::Synced;
                s.last_sync = Some(now);
                s.error = None;
                s.mass_deletion = None;
                s.refused = report.recusados;
            }
            Ok(Err(ErroSync::Remoto(ErroRemoto::Rede(reason)))) => {
                s.phase = Phase::Offline;
                s.offline_reason = Some(reason);
            }
            Ok(Err(ErroSync::Remoto(ErroRemoto::NaoAutorizado))) => {
                s.phase = Phase::Failed;
                s.mass_deletion = None;
                s.error = Some(
                    "O servidor recusou o token deste dispositivo (401). Desconecte e conecte de novo com um token válido."
                        .into(),
                );
            }
            Ok(Err(ErroSync::ExclusaoEmMassa { lapides, total })) => {
                s.phase = Phase::Failed;
                s.mass_deletion = Some((lapides, total));
                s.error = Some(
                    ErroSync::ExclusaoEmMassa { lapides, total }.to_string(),
                );
            }
            Ok(Err(error)) => {
                s.phase = Phase::Failed;
                s.mass_deletion = None;
                s.error = Some(error.to_string());
            }
            Err(_) => {
                s.phase = Phase::Failed;
                s.error = Some("O mecanismo de sincronização parou de forma inesperada; reinicie o Rustidian.".into());
            }
        }
    });
    crashed
}

/// The transfer to show after a cycle: this one's, added to the one it resumed, if any.
fn transfer(
    status: &SyncStatus,
    report: &Relatorio,
    now: chrono::NaiveDateTime,
    partial: bool,
) -> Option<Transfer> {
    let removed = report.apagados_local + report.lapides;
    let before = status.last_transfer.as_ref();
    if report.enviados + report.baixados + report.conflitos + removed == 0 {
        // Nothing more to do: the interrupted one is complete.
        return before.cloned().map(|last| Transfer {
            partial: last.partial && partial,
            ..last
        });
    }
    let resumed = before.filter(|last| last.partial);
    let sum = |now: usize, field: fn(&Transfer) -> usize| now + resumed.map_or(0, field);
    Some(Transfer {
        at: now,
        sent: sum(report.enviados, |t| t.sent),
        received: sum(report.baixados, |t| t.received),
        removed: sum(removed, |t| t.removed),
        conflicts: sum(report.conflitos, |t| t.conflicts),
        bytes_sent: status.progress.bytes_enviados + resumed.map_or(0, |t| t.bytes_sent),
        bytes_received: status.progress.bytes_recebidos + resumed.map_or(0, |t| t.bytes_received),
        partial,
    })
}

/// Size and modification time of each file (nothing is read).
type Files = HashMap<String, (u64, Option<SystemTime>)>;

/// What a cheap walk of the vault finds: the conflict copies and the files, to tell which of
/// them a cycle changed.
struct Scan {
    conflicts: Vec<String>,
    files: Files,
}

/// The paths that are not the same file in both walks: new, gone or changed.
fn changed_paths(before: &Files, after: &Files) -> BTreeSet<String> {
    let differs = |a: &Files, b: &Files| {
        a.iter()
            .filter(|(path, stamp)| b.get(*path) != Some(*stamp))
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>()
    };
    let mut changed: BTreeSet<String> = differs(before, after).into_iter().collect();
    changed.extend(differs(after, before));
    changed
}

/// Inside a dot folder, or a dot file: the walk does not see it.
fn is_hidden(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.'))
}

fn scan_vault(root: &Path) -> Scan {
    let mut scan = Scan {
        conflicts: Vec::new(),
        files: Files::new(),
    };
    walk(root, "", &mut scan);
    scan.conflicts.sort();
    scan
}

fn walk(root: &Path, relative: &str, scan: &mut Scan) {
    let dir = if relative.is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative)
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // Dot folders (`.trash`, `.obsidian`, `.git`) and the engine's temporaries.
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        if kind.is_dir() {
            walk(root, &path, scan);
        } else if kind.is_file() {
            if is_conflict_copy(&name) {
                scan.conflicts.push(path.clone());
            }
            let stamp = entry
                .metadata()
                .map_or((0, None), |m| (m.len(), m.modified().ok()));
            scan.files.insert(path, stamp);
        }
    }
}

/// `note (conflito <device> <date>).md`, as `nota-sync` names the copies it keeps.
pub fn is_conflict_copy(file_name: &str) -> bool {
    // `nota-sync` may add " 2", " 3" after the parenthesis when the name was taken.
    file_name
        .find(" (conflito ")
        .is_some_and(|at| file_name[at..].contains(')'))
}

/// Starts sync for a connected vault the way the app does: settings from `files`, the key and
/// the token from `store`, an HTTP client for the server.
pub fn start_for_vault(
    files: &SyncFiles,
    store: &dyn SecretStore,
    vault: &Path,
    gate: Arc<SaveGate>,
    timing: Timing,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<SyncRunner, String> {
    let config = SyncConfig::load(&files.config)?;
    if !config.connected {
        return Err("Este cofre não está conectado a um servidor de sincronização.".into());
    }
    let (key, token) = load_secrets(store, vault)?;
    // The version goes in the `User-Agent` (informational, for diagnosing mixed versions).
    let remote = RemotoHttp::novo_com_programa(
        &Config {
            servidor: config.server.clone(),
            token,
            aparelho: config.device.clone(),
        },
        concat!("rustidian/", env!("CARGO_PKG_VERSION")),
    )?;
    if let Some(parent) = files.database.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!("Não foi possível criar a pasta de estado da sincronização: {e}")
        })?;
    }
    Ok(SyncRunner::start(
        Opcoes {
            cofre: vault.to_path_buf(),
            estado: files.database.clone(),
            aparelho: config.device,
        },
        key,
        remote,
        gate,
        timing,
        wake,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_copies_are_recognised_by_their_name() {
        assert!(is_conflict_copy("Note (conflito pc 2026-11-15 0905).md"));
        assert!(is_conflict_copy("Note (conflito pc 2026-11-15 0905) 2.md"));
        assert!(is_conflict_copy("a (conflito telefone 2026-01-01 1010)"));
        assert!(!is_conflict_copy("Plain note.md"));
        assert!(!is_conflict_copy("Talk about (conflito).md"));
        assert!(!is_conflict_copy("Note (conflict).md"));
    }

    #[test]
    fn the_scan_lists_conflicts_and_skips_dot_folders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::create_dir_all(dir.path().join(".trash")).unwrap();
        std::fs::write(
            dir.path().join("a/b/x (conflito pc 2026-11-15 0905).md"),
            "1",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".trash/y (conflito pc 2026-11-15 0905).md"),
            "1",
        )
        .unwrap();
        std::fs::write(dir.path().join("plain.md"), "1").unwrap();
        let first = scan_vault(dir.path());
        assert_eq!(first.conflicts, ["a/b/x (conflito pc 2026-11-15 0905).md"]);
        assert!(changed_paths(&first.files, &scan_vault(dir.path()).files).is_empty());
        std::fs::write(dir.path().join("plain.md"), "12").unwrap();
        std::fs::write(dir.path().join("a/new.md"), "1").unwrap();
        std::fs::remove_file(dir.path().join("a/b/x (conflito pc 2026-11-15 0905).md")).unwrap();
        let changed = changed_paths(&first.files, &scan_vault(dir.path()).files);
        assert_eq!(
            changed.into_iter().collect::<Vec<_>>(),
            [
                "a/b/x (conflito pc 2026-11-15 0905).md",
                "a/new.md",
                "plain.md"
            ]
        );
        assert!(is_hidden(".obsidian/app.json") && is_hidden("a/.b.md") && !is_hidden("a/b.md"));
    }

    #[test]
    fn an_interrupted_transfer_adds_up_with_the_cycle_that_finishes_it() {
        let now = chrono::NaiveDateTime::default();
        let report = |enviados| Relatorio {
            enviados,
            ..Relatorio::default()
        };
        let mut status = SyncStatus::default();
        for (sent, partial, total) in [(100, true, 100), (0, true, 100), (76, false, 176)] {
            status.last_transfer = transfer(&status, &report(sent), now, partial);
            assert_eq!(status.last_transfer.as_ref().unwrap().sent, total);
        }
        status.last_transfer = transfer(&status, &report(3), now, false);
        assert_eq!(status.last_transfer.as_ref().unwrap().sent, 3);
    }

    #[test]
    fn too_many_paths_become_a_full_reread() {
        let shared = Shared {
            status: Mutex::new(SyncStatus::default()),
            changed: Condvar::new(),
            paths: Mutex::new(Some(BTreeSet::new())),
        };
        shared.add_paths((0..MOST_PATHS).map(|i| format!("{i}.md")).collect());
        assert!(shared.paths().is_some());
        shared.add_paths(["one more.md".to_owned()].into());
        assert!(shared.paths().is_none());
        shared.add_paths(["later.md".to_owned()].into());
        assert!(shared.paths().is_none());
    }
}
