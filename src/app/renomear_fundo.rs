//! U27B G1: o renomear fora da thread da tela. O plano dos links e a gravação dos arquivos leem o
//! cofre inteiro; numa thread, sobre uma cópia do índice, a tela continua respondendo e mostra o
//! andamento. Enquanto isso não começa outro renomear nem mover, e as abas das notas envolvidas
//! ficam só para leitura. Ao terminar, o resultado entra no índice e nas abas na thread da tela.
use super::*;
use rustidian::operations::{LinkUpdates, RenameOutcome};
use std::sync::mpsc::{RecvTimeoutError, Sender};

/// O que a thread tem para fazer.
enum Task {
    Rename {
        source: PathBuf,
        target: PathBuf,
        /// "Atualizar links automaticamente": desligado, a reescrita espera a resposta.
        automatic: bool,
    },
    /// A resposta a "atualizar os links?" de um renomear já feito no disco.
    Links(LinkUpdates),
}

struct Finished {
    /// A cópia do índice como a thread a deixou.
    vault: Vault,
    outcome: RenameOutcome,
    rewritten: Vec<PathBuf>,
    ask: Option<LinkUpdates>,
}

enum Message {
    /// As notas que o plano vai reescrever: só elas continuam travadas.
    Planned(Vec<PathBuf>),
    Progress(usize, usize),
    Done(Box<Result<Finished, String>>),
}

pub(super) struct Job {
    receiver: Receiver<Message>,
    root: PathBuf,
    /// O que está sendo renomeado; `None` quando só os links estão sendo gravados.
    source: Option<PathBuf>,
    /// As vigias soltas antes do renomear (Windows), a repor no fim.
    released: bool,
    /// `None` enquanto o plano não chega: todas as abas ficam travadas.
    locked: Option<Vec<PathBuf>>,
    progress: Option<(usize, usize)>,
    /// A mensagem do fim, quando não é a de um mover só (vários itens).
    status: Option<String>,
}

impl Job {
    /// A nota `path` está neste renomear.
    pub(super) fn locks(&self, path: &Path) -> bool {
        self.source
            .as_ref()
            .is_some_and(|source| path.starts_with(source))
            || self
                .locked
                .as_ref()
                .is_none_or(|locked| locked.iter().any(|note| note == path))
    }
}

fn work(mut vault: Vault, task: Task, report: &dyn Fn(Message)) -> Result<Finished, String> {
    let updates = match task {
        Task::Rename {
            source,
            target,
            automatic,
        } => {
            let plan = vault.plan_rename(&source, &target)?;
            report(Message::Planned(plan.affected()));
            let mut updates = vault.begin_rename(plan)?;
            if !automatic {
                vault.retain_broken_links(&mut updates);
                if updates.counts().0 > 0 {
                    return Ok(Finished {
                        vault,
                        outcome: RenameOutcome {
                            path: updates.path().to_owned(),
                            updated_notes: 0,
                            warnings: Vec::new(),
                        },
                        rewritten: Vec::new(),
                        ask: Some(updates),
                    });
                }
            }
            updates
        }
        Task::Links(updates) => updates,
    };
    let rewritten = updates.notes();
    let outcome = vault.finish_link_updates_with(updates, |done, total| {
        report(Message::Progress(done, total));
    });
    Ok(Finished {
        vault,
        outcome,
        rewritten,
        ask: None,
    })
}

fn spawn(ctx: egui::Context, vault: Vault, task: Task) -> Receiver<Message> {
    let (sender, receiver): (Sender<Message>, Receiver<Message>) = mpsc::channel();
    std::thread::spawn(move || {
        let report = |message: Message| {
            // Sem quem receba (o app está fechando), o trabalho no disco segue até o fim.
            let _ = sender.send(message);
            ctx.request_repaint();
        };
        let result = work(vault, task, &report);
        report(Message::Done(Box::new(result)));
    });
    receiver
}

impl NotesApp {
    /// Há um renomear gravando em segundo plano.
    pub(super) fn renaming(&self) -> bool {
        self.rename_job.is_some()
    }

    /// A nota `path` está no renomear em andamento: sua aba fica só para leitura.
    pub(super) fn rename_locked(&self, path: &Path) -> bool {
        self.rename_job.as_ref().is_some_and(|job| job.locks(path))
    }

    /// Recusa, com aviso, um renomear, mover ou apagar pedido durante outro renomear.
    pub(super) fn refuse_while_renaming(&mut self) -> bool {
        if !self.renaming() {
            return false;
        }
        self.error = Some(rustidian::i18n::t("Wait: links are still being updated.").into());
        true
    }

    /// Recusa, com aviso, mexer sem digitação no texto da aba ativa enquanto ela é reescrita.
    pub(super) fn refuse_locked_tab(&mut self) -> bool {
        let locked = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| self.rename_locked(&tab.document.path));
        locked && self.refuse_while_renaming()
    }

    /// O texto da barra de status enquanto o renomear roda.
    pub(super) fn rename_status(&self) -> Option<String> {
        let job = self.rename_job.as_ref()?;
        Some(match job.progress {
            Some((done, total)) => rustidian::i18n::t("Updating links… {} of {}")
                .replacen("{}", &done.to_string(), 1)
                .replacen("{}", &total.to_string(), 1),
            None => rustidian::i18n::t("Updating links…").to_owned(),
        })
    }

    /// Renomeia `source` para `target` (já conferidos). `false` quando terminou na hora com erro.
    pub(super) fn start_rename(&mut self, source: PathBuf, target: PathBuf) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        let vault = vault.clone();
        let root = vault.root.clone();
        let released = self.release_watches(std::slice::from_ref(&source));
        let task = Task::Rename {
            source: source.clone(),
            target,
            automatic: self.always_update_links,
        };
        self.begin_rename_job(Job {
            receiver: spawn(self.ctx.clone(), vault, task),
            root,
            source: Some(source),
            released,
            locked: None,
            progress: None,
            status: None,
        })
    }

    /// Grava em segundo plano os links que um renomear ou um mover deixou por atualizar.
    pub(super) fn start_link_updates(&mut self, updates: LinkUpdates) {
        self.start_link_updates_then(updates, None);
    }

    /// Como `start_link_updates`; `status` substitui a mensagem do fim.
    pub(super) fn start_link_updates_then(&mut self, updates: LinkUpdates, status: Option<String>) {
        let Some(vault) = &self.vault else {
            return;
        };
        let vault = vault.clone();
        let root = vault.root.clone();
        let locked = Some(updates.notes());
        self.begin_rename_job(Job {
            receiver: spawn(self.ctx.clone(), vault, Task::Links(updates)),
            root,
            source: None,
            released: false,
            locked,
            progress: None,
            status,
        });
    }

    /// Guarda o trabalho e espera um instante: num cofre pequeno ele acaba no mesmo quadro.
    fn begin_rename_job(&mut self, job: Job) -> bool {
        self.discard_running_index();
        // A cópia da thread já foi tirada: a trava vale só para o cofre da tela.
        if let Some(vault) = &mut self.vault {
            vault.hold_writes(job.locked.clone());
        }
        self.rename_job = Some(job);
        self.ctx.request_repaint();
        if self.rename_wait.is_zero() {
            return true;
        }
        self.advance_rename(self.rename_wait).unwrap_or(true)
    }

    /// Uma releitura do cofre começada antes ou durante o renomear pode tê-lo visto pela metade:
    /// o resultado dela não vale, e outra é pedida. A abertura de um cofre não é tocada.
    fn discard_running_index(&mut self) {
        if self.loading.is_some() && self.loading_root.is_none() {
            self.loading = None;
            self.refresh_required = true;
            self.refresh_due = Some(Instant::now());
        }
    }

    /// Recebe o que a thread já mandou, sem esperar.
    pub(super) fn poll_rename(&mut self) {
        let _ = self.advance_rename(Duration::ZERO);
    }

    /// Espera o renomear em andamento: antes de trocar de cofre ou de fechar.
    pub(super) fn settle_rename(&mut self) {
        while self.renaming() {
            let _ = self.advance_rename(Duration::from_secs(1));
        }
    }

    /// Trata as mensagens por até `wait`. `Some(deu certo)` quando o trabalho terminou.
    fn advance_rename(&mut self, wait: Duration) -> Option<bool> {
        let deadline = Instant::now() + wait;
        loop {
            let job = self.rename_job.as_mut()?;
            let left = deadline.saturating_duration_since(Instant::now());
            let message = match job.receiver.recv_timeout(left) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => Message::Done(Box::new(Err(
                    rustidian::i18n::t("The rename was interrupted.").to_owned(),
                ))),
            };
            match message {
                Message::Planned(affected) => {
                    if let Some(vault) = self.vault.as_mut().filter(|vault| vault.root == job.root)
                    {
                        vault.hold_writes(Some(affected.clone()));
                    }
                    job.locked = Some(affected);
                }
                Message::Progress(done, total) => job.progress = Some((done, total)),
                Message::Done(result) => {
                    let job = self.rename_job.take()?;
                    return Some(self.finish_rename(job, *result));
                }
            }
        }
    }

    fn finish_rename(&mut self, job: Job, result: Result<Finished, String>) -> bool {
        // Antes de tudo: repontar os quadros e abas abaixo já grava no cofre.
        if let Some(vault) = &mut self.vault {
            vault.release_writes();
        }
        self.watch_again(job.released);
        self.discard_running_index();
        self.ctx.request_repaint();
        let done = match result {
            Ok(done) => done,
            Err(error) => {
                self.error = Some(error);
                return false;
            }
        };
        let Finished {
            vault: copy,
            outcome,
            rewritten,
            ask,
        } = done;
        let Some(vault) = self.vault.as_mut().filter(|vault| vault.root == job.root) else {
            return true;
        };
        let source = job.source.as_deref().unwrap_or(&outcome.path);
        vault.adopt_rename(source, &outcome.path, &copy, &rewritten);
        match &job.source {
            Some(source) => self.show_renamed(source, outcome, ask, &rewritten),
            None => self.show_updated_links(outcome),
        }
        if let Some(status) = job.status {
            self.status = status;
        }
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
        true
    }

    fn show_renamed(
        &mut self,
        source: &Path,
        outcome: RenameOutcome,
        ask: Option<LinkUpdates>,
        rewritten: &[PathBuf],
    ) {
        self.relocate_tabs_with(source, &outcome.path, rewritten);
        // "· 0 notas atualizadas" não dizia nada: a contagem só aparece com links de fato
        // atualizados, e com o plural certo.
        let nome = rustidian::paths::display_path(&outcome.path);
        self.status = if outcome.updated_notes == 0 {
            format!("Renomeado para {nome}")
        } else {
            format!(
                "Renomeado para {nome} · {} com links atualizados",
                rustidian::i18n::contagem(outcome.updated_notes, "nota", "notas")
            )
        };
        self.reveal_folder = self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.folders.contains(&outcome.path))
            .then(|| outcome.path.clone());
        self.error = if outcome.warnings.is_empty() {
            None
        } else {
            Some(format!(
                "Arquivo renomeado. Alguns links precisam de revisão: {}",
                outcome.warnings.join("; ")
            ))
        };
        // The same "update links?" confirmation a move asks.
        if let Some(updates) = ask {
            self.links_from_rename = true;
            self.file_move.moved(Some(updates));
        }
        self.refresh_file_views();
    }

    /// Os links gravados depois da pergunta: as abas sem edição releem, como num mover.
    fn show_updated_links(&mut self, outcome: RenameOutcome) {
        if let Some(vault) = &self.vault {
            for tab in &mut self.tabs {
                if !tab.document.is_blank()
                    && !tab.document.dirty()
                    && let Ok(document) = vault.open_document(&tab.document.path)
                {
                    tab.replace(document);
                }
            }
        }
        self.error = (!outcome.warnings.is_empty()).then(|| {
            format!(
                "Arquivo movido. Alguns links precisam de revisão: {}",
                outcome.warnings.join("; ")
            )
        });
        self.status = format!(
            "Movido para {} · {} arquivos atualizados",
            outcome.path.display(),
            outcome.updated_notes
        );
        self.refresh_file_views();
    }
}
