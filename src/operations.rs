//! Guarded note/folder moves and operating-system Trash integration.
use crate::{
    paths::{self, moved_path},
    vault::{Document, Result, Vault, is_markdown, may_hold_markdown_links, wiki_spans},
};
use pulldown_cmark::{Event, Parser, Tag};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

struct Rewrite {
    document: Document,
    changes: Vec<LinkChange>,
}
struct LinkChange {
    range: std::ops::Range<usize>,
    replacement: String,
    target: String,
    destination: PathBuf,
}
pub struct LinkUpdates {
    root: PathBuf,
    path: PathBuf,
    rewrites: Vec<Rewrite>,
}

pub struct MovedEntries {
    pub paths: Vec<(PathBuf, PathBuf)>,
    pub updates: LinkUpdates,
}

/// Um movimento em lote que não terminou.
#[derive(Debug)]
pub struct MoveFailure {
    pub message: String,
    /// Os itens (de, para) que ficaram no lugar novo porque o desfazer também falhou.
    pub moved: Vec<(PathBuf, PathBuf)>,
}

impl From<String> for MoveFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            moved: Vec::new(),
        }
    }
}

impl From<&str> for MoveFailure {
    fn from(message: &str) -> Self {
        Self::from(message.to_owned())
    }
}

#[cfg(test)]
thread_local! {
    /// Destinos para os quais o mover em lote finge que o renomear falhou.
    static MOVE_FAILS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl LinkUpdates {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// As notas que serão reescritas.
    pub fn notes(&self) -> Vec<PathBuf> {
        self.rewrites
            .iter()
            .map(|rewrite| rewrite.document.path.clone())
            .collect()
    }

    pub fn counts(&self) -> (usize, usize) {
        (
            self.rewrites
                .iter()
                .map(|rewrite| rewrite.changes.len())
                .sum(),
            self.rewrites.len(),
        )
    }
}
pub struct RenamePlan {
    from: PathBuf,
    to: PathBuf,
    source: Vec<Document>,
    kind: MoveKind,
    metadata: std::fs::Metadata,
    entries: Vec<(PathBuf, bool)>,
    rewrites: Vec<Rewrite>,
}

impl RenamePlan {
    /// As notas cujos links o plano vai reescrever, pelos caminhos de antes do renomear.
    pub fn affected(&self) -> Vec<PathBuf> {
        self.rewrites
            .iter()
            .map(|rewrite| rewrite.document.path.clone())
            .collect()
    }
}

/// O que as conferências de um renomear já viram da origem.
struct CheckedMove {
    kind: MoveKind,
    original: PathBuf,
    metadata: std::fs::Metadata,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MoveKind {
    Note,
    Image,
    Folder,
}
pub struct RenameOutcome {
    pub path: PathBuf,
    pub updated_notes: usize,
    pub warnings: Vec<String>,
}

/// The index as it is going to be once a move is done, to ask where a link would lead then.
/// Nothing has moved yet, so it never asks the disk about a new place.
#[derive(Default)]
struct Projection {
    notes: HashSet<PathBuf>,
    /// The notes by file name, for links that give only the name.
    names: HashMap<String, Vec<PathBuf>>,
    attachments: HashSet<PathBuf>,
    /// The places the moved files leave.
    left: HashSet<PathBuf>,
    /// The file names that leave or arrive somewhere: only links to one of these can change
    /// meaning without their note or their target moving.
    affected: HashSet<OsString>,
}

impl Projection {
    fn new(vault: &Vault, relocate: impl Fn(&Path) -> PathBuf) -> Self {
        let mut after = Self::default();
        let notes = vault.notes.iter().map(|note| (&note.path, true));
        let attachments = vault.attachments.iter().map(|path| (path, false));
        for (path, is_note) in notes.chain(attachments) {
            let next = relocate(path);
            if next.as_path() != path.as_path() {
                after.left.insert(path.clone());
                for name in [path.file_name(), next.file_name()].into_iter().flatten() {
                    after.affected.insert(name.to_owned());
                }
            }
            if is_note {
                if let Some(name) = next.file_name().and_then(|name| name.to_str()) {
                    after
                        .names
                        .entry(name.to_owned())
                        .or_default()
                        .push(next.clone());
                }
                after.notes.insert(next);
            } else {
                after.attachments.insert(next);
            }
        }
        after
    }

    fn affects(&self, path: &Path) -> bool {
        // O desenho puro se acha sem contar maiúsculas; o resto, pelo nome exato.
        let drawing = crate::excalidraw::nome_de_desenho_puro(path);
        path.file_name().is_some_and(|name| {
            self.affected.contains(name)
                || (drawing
                    && self.affected.iter().any(|other| {
                        other.to_string_lossy().to_lowercase()
                            == name.to_string_lossy().to_lowercase()
                    }))
        })
    }

    /// What `Vault::resolve_destination` is going to answer.
    fn resolve(&self, vault: &Vault, from: &Path, target: &str) -> Option<PathBuf> {
        let notes = self.image(from, target).or_else(|| {
            crate::vault::resolve_note(
                from,
                target,
                |path| {
                    self.notes.contains(path)
                        || (!is_markdown(path)
                            && crate::vault::is_text_document(path)
                            && (self.attachments.contains(path)
                                || (!self.left.contains(path)
                                    && vault
                                        .safe_path(path, false)
                                        .is_ok_and(|path| path.is_file()))))
                },
                |name| match self.names.get(name)?.as_slice() {
                    [only] => Some(only.clone()),
                    _ => None,
                },
            )
        });
        notes.or_else(|| crate::vault::resolve_drawing(from, target, self.attachments.iter()))
    }

    /// The image part of the answer, by the rules of `Vault::resolve_attachment`.
    fn image(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = target.split('|').next()?.split('#').next()?.trim();
        let decoded = paths::decode(target)?;
        let target = Path::new(&decoded);
        if target.is_absolute() || !crate::assets::is_image(target) {
            return None;
        }
        let sibling = paths::normalise(&from.parent().unwrap_or(Path::new("")).join(target));
        for candidate in [sibling, paths::normalise(target)].into_iter().flatten() {
            if self.attachments.contains(&candidate) {
                return Some(candidate);
            }
        }
        if target.components().count() != 1 {
            return None;
        }
        let mut matching = self
            .attachments
            .iter()
            .filter(|path| path.file_name() == target.file_name());
        let first = matching.next()?;
        matching.next().is_none().then(|| first.clone())
    }
}

impl Vault {
    #[cfg(target_os = "linux")]
    pub fn duplicate_folder(&mut self, from: &Path) -> Result<PathBuf> {
        self.check_hold(from, true)?;
        if from.as_os_str().is_empty() || !self.folders.iter().any(|path| path == from) {
            return Err("Escolha uma pasta existente dentro deste cofre.".into());
        }
        let original = self.folder_path(from)?;
        let metadata = std::fs::symlink_metadata(&original).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Escolha uma pasta existente dentro deste cofre.".into());
        }
        let entries = folder_entries(&original)?;
        if !entries
            .first()
            .is_some_and(|(relative, directory)| relative.as_os_str().is_empty() && *directory)
        {
            return Err("A origem não é mais uma pasta. Atualize o cofre e tente de novo.".into());
        }
        let snapshot = entries
            .iter()
            .map(|(relative, directory)| {
                let metadata = std::fs::symlink_metadata(original.join(relative))
                    .map_err(|error| format!("Não foi possível examinar a pasta: {error}"))?;
                Ok((relative.clone(), *directory, metadata))
            })
            .collect::<Result<Vec<_>>>()?;
        let parent = from.parent().unwrap_or_else(|| Path::new(""));
        let parent_absolute = if parent.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.folder_path(parent)?
        };
        let filename = from.file_name().ok_or("Escolha uma pasta.")?;
        let staging = tempfile::Builder::new()
            .prefix(".rustidian-copy-")
            .suffix(".tmp")
            .tempdir_in(&parent_absolute)
            .map_err(|error| format!("Não foi possível copiar a pasta: {error}"))?;
        let copied = (|| -> Result<(PathBuf, Vault)> {
            for (relative, directory, expected) in &snapshot {
                if relative.as_os_str().is_empty() {
                    continue;
                }
                let source = original.join(relative);
                let target = staging.path().join(relative);
                if *directory {
                    std::fs::create_dir(&target)
                        .map_err(|error| format!("Não foi possível copiar a pasta: {error}"))?;
                } else {
                    let current =
                        std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
                    if !same_move_source(expected, &current) {
                        return Err(
                            "A pasta de origem mudou durante a cópia. Tente de novo.".into()
                        );
                    }
                    std::fs::copy(&source, &target)
                        .map_err(|error| format!("Não foi possível copiar a pasta: {error}"))?;
                }
            }
            if folder_entries(&original)? != entries {
                return Err("A pasta de origem mudou durante a cópia. Tente de novo.".into());
            }
            for (relative, directory, expected) in &snapshot {
                let current = std::fs::symlink_metadata(original.join(relative))
                    .map_err(|error| error.to_string())?;
                if current.permissions() != expected.permissions()
                    || (*directory && (!current.is_dir() || current.file_type().is_symlink()))
                    || (!*directory && !same_move_source(expected, &current))
                {
                    return Err("A pasta de origem mudou durante a cópia. Tente de novo.".into());
                }
            }
            // Index only the new tree, while it is still private and unpublished.
            let index = Vault::open(staging.path())?;
            for (relative, directory, metadata) in snapshot.iter().rev() {
                if *directory {
                    std::fs::set_permissions(staging.path().join(relative), metadata.permissions())
                        .map_err(|error| {
                            format!("Não foi possível copiar as permissões da pasta: {error}")
                        })?;
                }
            }
            for counter in 1..u64::MAX {
                // A directory's dots are part of its name, not a file extension.
                let mut name = filename.to_os_string();
                name.push(format!(" {counter}"));
                let destination = parent.join(name);
                let absolute = self.folder_path(&destination)?;
                match std::fs::symlink_metadata(&absolute) {
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "Não foi possível conferir o destino da cópia: {error}"
                        ));
                    }
                }
                match rename_noreplace(staging.path(), &absolute) {
                    Ok(()) => return Ok((destination, index)),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(format!("Não foi possível copiar a pasta: {error}")),
                }
            }
            Err("Nenhum nome de pasta livre foi encontrado.".into())
        })();
        let (destination, index) = match copied {
            Ok(result) => result,
            Err(error) => {
                // Restore owner access in our staging tree so its guard can clean
                // up even after copying read-only directory permissions.
                use std::os::unix::fs::PermissionsExt;
                for (relative, directory, _) in &snapshot {
                    if *directory {
                        let _ = std::fs::set_permissions(
                            staging.path().join(relative),
                            std::fs::Permissions::from_mode(0o700),
                        );
                    }
                }
                return Err(error);
            }
        };
        let _ = staging.keep();
        self.notes
            .retain(|note| !note.path.starts_with(&destination));
        self.attachments
            .retain(|path| !path.starts_with(&destination));
        self.folders.retain(|path| !path.starts_with(&destination));
        self.notes.extend(index.notes.into_iter().map(|mut note| {
            note.set_path(destination.join(&note.path));
            note
        }));
        self.attachments.extend(
            index
                .attachments
                .into_iter()
                .map(|path| destination.join(path)),
        );
        self.folders.push(destination.clone());
        self.folders
            .extend(index.folders.into_iter().map(|path| destination.join(path)));
        self.warnings.extend(
            index
                .warnings
                .into_iter()
                .map(|warning| format!("{}: {warning}", destination.display())),
        );
        self.notes.sort_by(|a, b| a.path.cmp(&b.path));
        self.attachments.sort();
        self.attachments.dedup();
        self.folders.sort();
        self.folders.dedup();
        self.rebuild_lookup();
        Ok(destination)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn duplicate_folder(&mut self, _from: &Path) -> Result<PathBuf> {
        Err("A cópia protegida de pastas só está disponível no Linux por enquanto.".into())
    }

    /// Validate the complete selection before a batch changes anything. A selected
    /// folder owns its descendants, so they are never moved or trashed twice.
    pub fn selected_entries(&self, sources: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let mut paths = sources.to_vec();
        paths.sort();
        paths.dedup();
        paths.retain(|path| {
            !sources
                .iter()
                .any(|parent| parent != path && path.starts_with(parent))
        });
        for path in &paths {
            if path.as_os_str().is_empty() || crate::vault::is_ignored_path(path) {
                return Err("Escolha arquivos ou pastas visíveis dentro deste cofre.".into());
            }
            let absolute = if self.folders.contains(path) {
                self.folder_path(path)?
            } else {
                self.safe_file_path(path, false)?
            };
            let metadata =
                std::fs::symlink_metadata(absolute).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink()
                || (self.folders.contains(path) && !metadata.is_dir())
                || (!self.folders.contains(path) && !metadata.is_file())
            {
                return Err(format!(
                    "{} is no longer a file or folder in this vault.",
                    path.display()
                ));
            }
        }
        Ok(paths)
    }

    pub fn begin_move_entries(
        &mut self,
        sources: &[PathBuf],
        folder: &Path,
        create: bool,
    ) -> std::result::Result<Option<MovedEntries>, MoveFailure> {
        let sources = self.selected_entries(sources)?;
        if sources.iter().any(|source| folder.starts_with(source)) {
            return Err(
                "Uma seleção não pode ser movida para dentro dela mesma ou de uma de suas pastas."
                    .into(),
            );
        }
        if crate::vault::is_ignored_path(folder)
            || folder
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("Escolha uma pasta visível dentro deste cofre.".into());
        }
        // The existing safe-path routine checks every ancestor and rejects links.
        let destination = self.safe_file_path(&folder.join("Sem título.md"), create)?;
        let parent = destination.parent().ok_or("Escolha uma pasta.")?;
        let metadata = std::fs::symlink_metadata(parent)
            .map_err(|_| "Esta pasta não existe. Use Shift+Enter para criá-la.")?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Escolha uma pasta de verdade dentro deste cofre.".into());
        }
        let mut plans = Vec::new();
        let mut moves = Vec::new();
        let mut reserved = std::collections::BTreeSet::new();
        for source in sources {
            if source.parent() == Some(folder) {
                continue;
            }
            let filename = source
                .file_name()
                .ok_or("Escolha um arquivo ou uma pasta.")?;
            let is_folder = self.folders.contains(&source);
            let mut target = folder.join(filename);
            let mut counter = 0u64;
            while reserved.contains(&target)
                || self
                    .root
                    .join(&target)
                    .try_exists()
                    .map_err(|error| error.to_string())?
            {
                counter += 1;
                let name = if is_folder {
                    format!("{} {counter}", filename.to_string_lossy())
                } else if let Some(extension) = source.extension() {
                    format!(
                        "{} {counter}.{}",
                        source.file_stem().unwrap().to_string_lossy(),
                        extension.to_string_lossy()
                    )
                } else {
                    return Err("Já existe um arquivo com este nome no destino.".into());
                };
                target = folder.join(name);
            }
            let plan = self.plan_entry_move(&source, &target, false)?;
            moves.push((source, target.clone(), is_folder));
            reserved.insert(target);
            plans.push(plan);
        }
        if plans.is_empty() {
            return Ok(None);
        }
        let mut rewrites = self.plan_link_moves(&moves, true)?;
        let mut completed = Vec::<(PathBuf, PathBuf)>::new();
        for plan in plans {
            let from = plan.from.clone();
            let to = plan.to.clone();
            let step = match () {
                #[cfg(test)]
                () if MOVE_FAILS.with(|fails| fails.borrow().contains(&to)) => {
                    Err("falha de teste".to_owned())
                }
                () => self.begin_rename(plan),
            };
            if let Err(error) = step {
                let mut rollback_errors = Vec::new();
                let mut stuck = Vec::new();
                for (original, moved) in completed.iter().rev() {
                    #[cfg(test)]
                    if MOVE_FAILS.with(|fails| fails.borrow().contains(original)) {
                        stuck.push((original.clone(), moved.clone()));
                        rollback_errors.push("falha de teste no desfazer".to_owned());
                        continue;
                    }
                    let rollback = self
                        .plan_entry_move(moved, original, false)
                        .and_then(|plan| self.begin_rename(plan));
                    if let Err(failure) = rollback {
                        stuck.push((original.clone(), moved.clone()));
                        rollback_errors.push(format!(
                            "{} remains at {}: {failure}",
                            original.display(),
                            moved.display()
                        ));
                    }
                }
                return Err(MoveFailure {
                    message: if rollback_errors.is_empty() {
                        format!("Nenhum item foi movido: {error}")
                    } else {
                        format!(
                            "Movimento interrompido: {error}. {}",
                            rollback_errors.join("; ")
                        )
                    },
                    moved: stuck,
                });
            }
            completed.push((from, to));
        }
        for rewrite in &mut rewrites {
            for (from, to, is_folder) in &moves {
                let next = moved_path(&rewrite.document.path, from, to, *is_folder);
                if next != rewrite.document.path {
                    rewrite.document.path = next;
                    break;
                }
            }
        }
        self.folders.extend(
            folder
                .ancestors()
                .filter(|path| !path.as_os_str().is_empty())
                .map(Path::to_owned),
        );
        self.folders.sort();
        self.folders.dedup();
        Ok(Some(MovedEntries {
            paths: completed,
            updates: LinkUpdates {
                root: self.root.clone(),
                path: folder.to_owned(),
                rewrites,
            },
        }))
    }

    pub fn create_folder(&mut self, relative: &Path) -> Result<()> {
        self.check_hold(relative, true)?;
        let absolute = self.folder_path(relative)?;
        std::fs::create_dir(&absolute)
            .map_err(|error| format!("Não foi possível criar a pasta: {error}"))?;
        self.folders.push(relative.to_owned());
        self.folders.sort();
        Ok(())
    }

    pub(crate) fn folder_path(&self, relative: &Path) -> Result<PathBuf> {
        if relative.as_os_str().is_empty()
            || relative.components().any(|part| match part {
                std::path::Component::Normal(name) => {
                    name.to_string_lossy().starts_with('.')
                        || matches!(
                            name.to_str(),
                            Some("node_modules" | "target" | "vendor" | "dist" | "build")
                        )
                }
                _ => true,
            })
        {
            return Err("Escolha o caminho de uma pasta visível dentro deste cofre.".into());
        }
        let mut parent = self.root.clone();
        if let Some(parents) = relative.parent() {
            for part in parents.components() {
                parent.push(part);
                let metadata = std::fs::symlink_metadata(&parent)
                    .map_err(|_| "Escolha uma pasta pai existente.".to_owned())?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err("Escolha uma pasta existente dentro deste cofre.".into());
                }
            }
        }
        Ok(self.root.join(relative))
    }

    pub fn begin_move_file(
        &mut self,
        from: &Path,
        folder: &Path,
        create_folder: bool,
    ) -> Result<Option<LinkUpdates>> {
        if crate::vault::is_ignored_path(from)
            || !(crate::vault::is_text_document(from)
                || crate::assets::is_image(from)
                || crate::excalidraw::nome_de_desenho_puro(from))
            || crate::vault::is_ignored_path(folder)
            || folder
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(
                "Escolha um arquivo visível e uma pasta relativa dentro deste cofre.".into(),
            );
        }
        let source = self.safe_file_path(from, false)?;
        let expected = std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
        if !expected.is_file() || expected.file_type().is_symlink() {
            return Err("Escolha um arquivo existente dentro deste cofre.".into());
        }
        let filename = from.file_name().ok_or("Escolha um arquivo primeiro.")?;
        let first = folder.join(filename);
        if !folder.as_os_str().is_empty() {
            self.safe_file_path(folder, false)?;
        }
        match std::fs::symlink_metadata(self.root.join(folder)) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("Escolha uma pasta de verdade dentro deste cofre.".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create_folder => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err("Esta pasta não existe. Use Shift+Enter para criá-la.".into());
            }
            Err(error) => return Err(error.to_string()),
        }
        if first == from {
            return Ok(None);
        }
        let stem = from
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("Nome de arquivo inválido.")?;
        let extension = from.extension().and_then(|name| name.to_str());
        for counter in 0_u64.. {
            let destination = if counter == 0 {
                first.clone()
            } else {
                // "Makefile 1" would no longer count as a text document, so an
                // extension-less file keeps its name or stays where it is.
                let Some(extension) = extension else {
                    return Err("Já existe um arquivo com este nome nessa pasta.".into());
                };
                folder.join(format!("{stem} {counter}.{extension}"))
            };
            let absolute = self.root.join(&destination);
            match std::fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let current = std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
            if !same_move_source(&expected, &current) {
                return Err("A origem mudou fora do aplicativo. Nada foi movido.".into());
            }
            let attempt = self.plan_rename(from, &destination).and_then(|plan| {
                let current =
                    std::fs::symlink_metadata(&source).map_err(|error| error.to_string())?;
                if !same_move_source(&expected, &current) {
                    return Err("A origem mudou fora do aplicativo. Nada foi movido.".into());
                }
                self.begin_rename(plan)
            });
            match attempt {
                Ok(mut updates) => {
                    self.retain_broken_links(&mut updates);
                    return Ok(Some(updates));
                }
                Err(_)
                    if std::fs::symlink_metadata(&absolute).is_ok()
                        && std::fs::symlink_metadata(&source)
                            .is_ok_and(|current| same_move_source(&expected, &current)) => {}
                Err(error) => return Err(error),
            }
        }
        Err("Não foi possível achar um nome de destino livre.".into())
    }

    /// Drop the rewrites a link does not need: left as written, it still finds its target from
    /// where its note is now.
    pub fn retain_broken_links(&self, updates: &mut LinkUpdates) {
        for rewrite in &mut updates.rewrites {
            rewrite.changes.retain(|change| {
                self.resolve_destination(&rewrite.document.path, &change.target)
                    .as_deref()
                    != Some(change.destination.as_path())
            });
        }
        updates
            .rewrites
            .retain(|rewrite| !rewrite.changes.is_empty());
    }

    pub fn plan_rename(&self, from: &Path, to: &Path) -> Result<RenamePlan> {
        self.plan_entry_move(from, to, true)
    }

    /// Só as conferências baratas de um renomear (nomes, origem e destino), sem ler as notas: o
    /// diálogo mostra o erro na hora, e o plano dos links fica para a thread.
    pub fn check_rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.check_entry_move(from, to).map(|_| ())
    }

    fn check_entry_move(&self, from: &Path, to: &Path) -> Result<CheckedMove> {
        if from == to {
            return Err("Escolha outro nome.".into());
        }
        if crate::vault::is_ignored_path(to) {
            return Err("Escolha um destino visível dentro deste cofre.".into());
        }
        let folder = self.folders.iter().any(|path| path == from);
        let attachment = self.attachments.iter().any(|path| path == from);
        let image = attachment && crate::assets::is_image(from);
        // O `.excalidraw` puro é um anexo, como a imagem: muda de lugar como arquivo.
        let drawing = attachment && crate::excalidraw::nome_de_desenho_puro(from);
        let kind = if folder {
            MoveKind::Folder
        } else if attachment {
            MoveKind::Image
        } else {
            MoveKind::Note
        };
        if image
            && !from
                .extension()
                .and_then(|value| value.to_str())
                .zip(to.extension().and_then(|value| value.to_str()))
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Err("Mantenha a extensão do nome da imagem ao renomeá-la ou movê-la.".into());
        }
        if drawing && !crate::excalidraw::nome_de_desenho_puro(to) {
            return Err("Mantenha a extensão .excalidraw ao renomear ou mover o desenho.".into());
        }
        if attachment && !image && !drawing && !crate::vault::is_text_document(to) {
            return Err(
                "Mantenha uma extensão de texto no nome ao renomear um arquivo de texto.".into(),
            );
        }
        if folder && to.starts_with(from) {
            return Err("Uma pasta não pode ser movida para dentro dela mesma.".into());
        }
        let original = if folder {
            self.folder_path(from)?
        } else if attachment {
            self.safe_file_path(from, false)?
        } else {
            self.safe_path(from, false)?
        };
        let metadata = std::fs::symlink_metadata(&original)
            .map_err(|error| format!("Não foi possível ler a origem: {error}"))?;
        if metadata.file_type().is_symlink()
            || (folder && !metadata.is_dir())
            || (attachment && !metadata.is_file())
        {
            return Err("Escolha um arquivo ou uma pasta existente dentro deste cofre.".into());
        }
        let destination = if folder {
            self.folder_path(to)?
        } else if attachment {
            self.safe_file_path(to, false)?
        } else {
            self.safe_path(to, false)?
        };
        if destination
            .try_exists()
            .map_err(|error| format!("Não foi possível conferir o destino: {error}"))?
            && !differs_only_in_case(&original, &destination)
        {
            return Err("Já existe um arquivo ou uma pasta neste destino.".into());
        }
        Ok(CheckedMove {
            kind,
            original,
            metadata,
        })
    }

    fn plan_entry_move(&self, from: &Path, to: &Path, links: bool) -> Result<RenamePlan> {
        let CheckedMove {
            kind,
            original,
            metadata,
        } = self.check_entry_move(from, to)?;
        let folder = kind == MoveKind::Folder;
        let attachment = self.attachments.iter().any(|path| path == from);
        let entries = if folder {
            folder_entries(&original)?
        } else {
            Vec::new()
        };
        let source = if folder {
            self.notes
                .iter()
                .filter(|note| note.path.starts_with(from))
                .map(|note| self.read(&note.path))
                .collect::<Result<Vec<_>>>()?
        } else if attachment {
            Vec::new()
        } else {
            vec![self.read(from)?]
        };
        let rewrites = if links {
            self.plan_link_moves(&[(from.to_owned(), to.to_owned(), folder)], false)?
        } else {
            Vec::new()
        };
        Ok(RenamePlan {
            from: from.to_owned(),
            to: to.to_owned(),
            source,
            kind,
            metadata,
            entries,
            rewrites,
        })
    }

    fn plan_link_moves(
        &self,
        moves: &[(PathBuf, PathBuf, bool)],
        batch: bool,
    ) -> Result<Vec<Rewrite>> {
        let relocate = |path: &Path| {
            moves
                .iter()
                .find_map(|(from, to, folder)| {
                    let next = moved_path(path, from, to, *folder);
                    (next != path).then_some(next)
                })
                .unwrap_or_else(|| path.to_owned())
        };
        let after = Projection::new(self, relocate);
        let mut rewrites = Vec::new();
        for note in &self.notes {
            let note_destination = relocate(&note.path);
            let moved_note = note_destination != note.path;
            let mut changes = Vec::new();
            for (range, target) in wiki_spans(&note.text) {
                if let Some(resolved) = self.resolve_destination(&note.path, &target) {
                    let destination = relocate(&resolved);
                    let moved_target = destination != resolved;
                    // Besides what moved, rewrite what would stop leading to its target: a new
                    // namesake takes a short link over or makes it ambiguous.
                    let needed = moved_target
                        || (batch && moved_note)
                        || ((moved_note || after.affects(&resolved))
                            && after.resolve(self, &note_destination, &target).as_deref()
                                != Some(destination.as_path()));
                    if !needed {
                        continue;
                    }
                    let name = target.split('|').next().unwrap();
                    let fragment = name.split_once('#').map(|(_, value)| value);
                    if !paths::wiki_path_supported(&destination) {
                        return Err("Este destino quebraria links wiki. Escolha outro nome, sem separadores como # ou |.".into());
                    }
                    let relative = PathBuf::from(
                        paths::decode(&paths::markdown_destination(
                            &note_destination,
                            &destination,
                        ))
                        .ok_or("Destino de link inválido.")?,
                    );
                    // The ways of naming the target, in order of preference. Between a note and
                    // a target that both stayed, the bare name comes first.
                    let mut candidates: Vec<PathBuf> = Vec::new();
                    if !moved_target && !moved_note {
                        candidates.extend(destination.file_name().map(PathBuf::from));
                    }
                    if batch && (moved_target || moved_note) {
                        candidates.push(relative.clone());
                    }
                    candidates.push(destination.clone());
                    candidates.push(relative);
                    let wiki_path = candidates
                        .iter()
                        .find(|candidate| {
                            let written = paths::wiki_destination(candidate);
                            after.resolve(self, &note_destination, &written).as_deref()
                                == Some(destination.as_path())
                        })
                        .unwrap_or(&destination);
                    let mut link = paths::wiki_destination(wiki_path);
                    if let Some(fragment) = fragment {
                        link.push('#');
                        link.push_str(fragment);
                    }
                    let raw_target = &note.text[range.start + 2..range.end - 2];
                    if let Some((raw_name, alias)) = raw_target.split_once('|') {
                        if raw_name.ends_with('\\') {
                            link.push('\\');
                        }
                        link.push('|');
                        link.push_str(alias);
                    }
                    let replacement = format!("[[{link}]]");
                    if note.text[range.clone()] == replacement {
                        continue;
                    }
                    changes.push(LinkChange {
                        range,
                        replacement,
                        target,
                        destination,
                    });
                }
            }
            // Sem o que escreve um link Markdown, não há o que o parser achar.
            let markdown_links = if may_hold_markdown_links(&note.text) {
                markdown_links(&note.text)
            } else {
                Vec::new()
            };
            for (url, range) in markdown_links {
                if let Some(resolved) = self.resolve_destination(&note.path, &url) {
                    let relocated = relocate(&resolved);
                    let needed = relocated != resolved
                        || moved_note
                        || (after.affects(&resolved)
                            && after.resolve(self, &note_destination, &url).as_deref()
                                != Some(relocated.as_path()));
                    if !needed {
                        continue;
                    }
                    let mut destination =
                        paths::markdown_destination(&note_destination, &relocated);
                    let written = url.split('#').next().unwrap_or("");
                    let decoded = paths::decode(written).unwrap_or_else(|| written.to_owned());
                    // The link keeps the way it was written: no `.md` when it had none, unless
                    // the new name only reads as a note with it (`Node.js`)...
                    if !is_markdown(Path::new(&decoded))
                        && is_markdown(&relocated)
                        && !paths::name_needs_md(&relocated)
                        && destination.len() > 3
                    {
                        destination.truncate(destination.len() - 3);
                    }
                    // ...and raw, not `%20`, between `<>` when the author used them for spaces
                    // (a space and no `%` in what was written).
                    let angled = range.start > 0 && note.text.as_bytes()[range.start - 1] == b'<';
                    if angled
                        && note.text[range.clone()].contains(' ')
                        && !note.text[range.clone()].contains('%')
                        && let Some(raw) = paths::decode(&destination)
                        && !raw.contains(['%', '<', '>', '\\'])
                        && !raw.chars().any(char::is_control)
                    {
                        destination = raw;
                    }
                    if let Some((_, fragment)) = url.split_once('#') {
                        destination.push('#');
                        destination.push_str(fragment);
                    }
                    if note.text[range.clone()] == destination {
                        continue;
                    }
                    changes.push(LinkChange {
                        range,
                        replacement: destination,
                        target: url,
                        destination: relocated,
                    });
                }
            }
            if changes.is_empty() {
                continue;
            }
            let document = self.read(&note.path)?;
            if document.text != note.text {
                return Err(format!(
                    "{} mudou fora do aplicativo. Atualize o cofre antes de renomear.",
                    note.path.display()
                ));
            }
            changes.sort_by_key(|change| change.range.start);
            if changes
                .windows(2)
                .any(|pair| pair[0].range.end > pair[1].range.start)
            {
                return Err(format!(
                    "Links sobrepostos em {} precisam de revisão antes de renomear.",
                    note.path.display()
                ));
            }
            rewrites.push(Rewrite { document, changes });
        }
        Ok(rewrites)
    }

    pub fn rename_note(&mut self, plan: RenamePlan) -> Result<RenameOutcome> {
        let updates = self.begin_rename(plan)?;
        Ok(self.finish_link_updates(updates))
    }

    /// Move the files of `plan` and hand back its link rewrites, for a caller that asks before
    /// `finish_link_updates` applies them.
    pub fn begin_rename(&mut self, plan: RenamePlan) -> Result<LinkUpdates> {
        let folder = plan.kind == MoveKind::Folder;
        let image = plan.kind == MoveKind::Image;
        let original = if folder {
            self.folder_path(&plan.from)?
        } else if image {
            self.safe_file_path(&plan.from, false)?
        } else {
            self.safe_path(&plan.from, false)?
        };
        for source in &plan.source {
            if self.read(&source.path)?.text != source.text {
                return Err("A origem mudou fora do aplicativo. Nada foi renomeado.".into());
            }
        }
        if folder && folder_entries(&original)? != plan.entries {
            return Err("O conteúdo da pasta mudou fora do aplicativo. Nada foi renomeado.".into());
        }
        for rewrite in &plan.rewrites {
            if self.read(&rewrite.document.path)?.text != rewrite.document.text {
                return Err(format!(
                    "{} mudou fora do aplicativo. Nada foi renomeado.",
                    rewrite.document.path.display()
                ));
            }
        }
        {
            let metadata = std::fs::symlink_metadata(&original)
                .map_err(|error| format!("Não foi possível ler a origem: {error}"))?;
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::fs::MetadataExt;
                if metadata.dev() != plan.metadata.dev() || metadata.ino() != plan.metadata.ino() {
                    return Err(
                        "A origem foi substituída fora do aplicativo. Nada foi renomeado.".into(),
                    );
                }
            }
            // Without inode numbers in std, a source swapped for a look-alike (a folder renamed
            // away and recreated with the same contents) shows as a new creation time.
            #[cfg(not(target_os = "linux"))]
            if metadata.file_type().is_symlink()
                || metadata.created().ok() != plan.metadata.created().ok()
            {
                return Err(
                    "A origem foi substituída fora do aplicativo. Nada foi renomeado.".into(),
                );
            }
            if image
                && (metadata.len() != plan.metadata.len()
                    || metadata.modified().ok() != plan.metadata.modified().ok())
            {
                return Err("O arquivo mudou fora do aplicativo. Nada foi renomeado.".into());
            }
            let destination = if folder {
                self.folder_path(&plan.to)?
            } else if image {
                self.safe_file_path(&plan.to, true)?
            } else {
                self.safe_path(&plan.to, true)?
            };
            let renamed = if differs_only_in_case(&original, &destination) {
                rename_through_temporary(&original, &destination)
            } else {
                rename_noreplace(&original, &destination)
            };
            renamed.map_err(|error| {
                format!("Não foi possível renomear o arquivo ou a pasta: {error}")
            })?;
        }
        self.move_in_index(&plan.from, &plan.to, folder);
        self.rebuild_lookup();
        let rewrites = plan
            .rewrites
            .into_iter()
            .map(|mut rewrite| {
                rewrite.document.path =
                    moved_path(&rewrite.document.path, &plan.from, &plan.to, folder);
                rewrite
            })
            .collect();
        Ok(LinkUpdates {
            root: self.root.clone(),
            path: plan.to,
            rewrites,
        })
    }

    /// Os caminhos do índice depois de `from` virar `to`; quem chama refaz a busca por caminho.
    fn move_in_index(&mut self, from: &Path, to: &Path, folder: bool) {
        for note in &mut self.notes {
            note.set_path(moved_path(&note.path, from, to, folder));
        }
        if folder {
            for path in &mut self.folders {
                *path = moved_path(path, from, to, true);
            }
            self.folders.sort();
        } else {
            self.folders.extend(
                to.ancestors()
                    .skip(1)
                    .filter(|path| !path.as_os_str().is_empty())
                    .map(Path::to_owned),
            );
            self.folders.sort();
            self.folders.dedup();
        }
        for path in &mut self.attachments {
            *path = moved_path(path, from, to, folder);
        }
    }

    /// Traz para este índice o que outra cópia do cofre (`done`) fez no disco, no renomear em
    /// segundo plano: `from` virou `to`, e as notas `rewritten` têm texto novo. O resto do índice,
    /// que pode ter mudado nesse meio-tempo, fica como está.
    pub fn adopt_rename(&mut self, from: &Path, to: &Path, done: &Vault, rewritten: &[PathBuf]) {
        if from != to {
            let folder = done.folders.iter().any(|path| path == to);
            self.move_in_index(from, to, folder);
        }
        let texts: HashMap<&Path, _> = rewritten
            .iter()
            .filter_map(|path| done.note(path))
            .map(|note| (note.path.as_path(), note))
            .collect();
        for note in &mut self.notes {
            if let Some(new) = texts.get(note.path.as_path()) {
                *note = (*new).clone();
            }
        }
        self.notes
            .sort_by_key(|note| note.path.to_string_lossy().to_lowercase());
        self.rebuild_lookup();
    }

    pub fn finish_link_updates(&mut self, updates: LinkUpdates) -> RenameOutcome {
        self.finish_link_updates_with(updates, |_, _| {})
    }

    /// Como `finish_link_updates`, avisando `progress(feitas, total)` antes de cada nota.
    pub fn finish_link_updates_with(
        &mut self,
        updates: LinkUpdates,
        mut progress: impl FnMut(usize, usize),
    ) -> RenameOutcome {
        let mut outcome = RenameOutcome {
            path: updates.path,
            updated_notes: 0,
            warnings: Vec::new(),
        };
        if updates.root != self.root {
            outcome
                .warnings
                .push("Nenhum link foi atualizado: este movimento pertence a outro cofre.".into());
            return outcome;
        }
        let total = updates.rewrites.len();
        for (done, mut rewrite) in updates.rewrites.into_iter().enumerate() {
            progress(done, total);
            for change in rewrite.changes.into_iter().rev() {
                rewrite
                    .document
                    .text
                    .replace_range(change.range, &change.replacement);
            }
            match self.save(&mut rewrite.document) {
                Ok(()) => outcome.updated_notes += 1,
                Err(error) => outcome
                    .warnings
                    .push(format!("{}: {error}", rewrite.document.path.display())),
            }
        }
        self.notes
            .sort_by_key(|note| note.path.to_string_lossy().to_lowercase());
        self.rebuild_lookup();
        outcome
    }

    /// The file or folder `path` names, checked the same way for both kinds of trash.
    fn trash_target(&self, path: &Path) -> Result<(PathBuf, bool)> {
        let folder = self.folders.iter().any(|folder| folder == path);
        let absolute = if folder || self.attachments.iter().any(|attachment| attachment == path) {
            self.safe_file_path(path, false)?
        } else {
            self.safe_path(path, false)?
        };
        let metadata = std::fs::symlink_metadata(&absolute)
            .map_err(|_| "Escolha um arquivo ou uma pasta existente.".to_owned())?;
        if metadata.file_type().is_symlink() || metadata.is_dir() != folder {
            return Err("Escolha um arquivo ou uma pasta existente.".into());
        }
        Ok((absolute, folder))
    }

    /// Drops a trashed entry from the vault's lists.
    fn forget_trashed(&mut self, path: &Path) {
        self.notes.retain(|note| !note.path.starts_with(path));
        self.attachments
            .retain(|attachment| !attachment.starts_with(path));
        self.folders.retain(|entry| !entry.starts_with(path));
        self.rebuild_lookup();
    }

    /// Moves a note, attachment or folder (with everything inside) to the system Trash.
    pub fn trash_entry(&mut self, path: &Path) -> Result<()> {
        let (absolute, _) = self.trash_target(path)?;
        trash::delete(&absolute)
            .map_err(|error| format!("Não foi possível mover para a Lixeira: {error}"))?;
        self.forget_trashed(path);
        Ok(())
    }

    /// Like `trash_entry`, but into the vault's own `.trash/` folder, in the format `nota-sync`
    /// uses (`.trash/<folder>/<name> YYYY-MM-DD HHMMSS.<ext>`). With sync on this is how a
    /// deletion made here leaves a copy in the vault, and travels to the other devices as a
    /// deletion mark instead of vanishing into a trash the other devices cannot see.
    pub fn trash_entry_in_vault(&mut self, path: &Path) -> Result<()> {
        let (absolute, folder) = self.trash_target(path)?;
        let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
        // A save or a sync cycle never runs in the middle of the moves.
        let _gate = crate::sync::gate::global().hold();
        let mut folders = Vec::new();
        if folder {
            for entry in walkdir::WalkDir::new(&absolute).follow_links(false) {
                let entry =
                    entry.map_err(|error| format!("Não foi possível examinar a pasta: {error}"))?;
                if entry.file_type().is_dir() {
                    folders.push(entry.into_path());
                } else {
                    self.move_into_vault_trash(entry.path(), &stamp)?;
                }
            }
            // Deepest first; a folder that is not empty (a file appeared meanwhile) stays.
            folders.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
            for dir in &folders {
                let _ = std::fs::remove_dir(dir);
            }
            if absolute.exists() {
                return Err(
                    "Alguns arquivos não puderam ser movidos para a lixeira do cofre; a pasta foi mantida.".into(),
                );
            }
        } else {
            self.move_into_vault_trash(&absolute, &stamp)?;
        }
        self.forget_trashed(path);
        Ok(())
    }

    fn move_into_vault_trash(&self, absolute: &Path, stamp: &str) -> Result<()> {
        let relative = absolute
            .strip_prefix(&self.root)
            .ok()
            .filter(|relative| relative.to_str().is_some())
            .ok_or("Este arquivo não pode ser movido para a lixeira do cofre.")?;
        nota_sync::cofre::mover_para_lixeira(&self.root, &crate::paths::slashed(relative), stamp)
            .map(|_| ())
            .map_err(|error| format!("Não foi possível mover para a lixeira do cofre: {error}"))
    }
}

// Find the label boundary before looking for a destination. Titles can contain
// the same delimiters, and inline code can contain brackets inside the label.
#[cfg(target_os = "linux")]
fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
}

/// Windows: `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` fails if the destination exists,
/// atomically, for files and folders alike (`std::fs::rename` would replace a file).
#[cfg(windows)]
fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Elsewhere: look, then rename. A file created in the gap would be replaced.
#[cfg(not(any(target_os = "linux", windows)))]
fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// Se `to` é o próprio `from` (na mesma pasta) escrito com outras maiúsculas: num sistema que não
/// distingue a caixa o destino "existe" sem haver colisão. O caminho canônico traz o nome como
/// está no disco; onde a caixa distingue, são dois arquivos e os canônicos diferem.
fn differs_only_in_case(from: &Path, to: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    from.parent() == to.parent()
        && name(from) == name(to)
        && from
            .canonicalize()
            .ok()
            .zip(to.canonicalize().ok())
            .is_some_and(|(from, to)| from == to)
}

/// Troca só a caixa do nome passando por um nome temporário na mesma pasta. Nenhum passo substitui
/// um arquivo (`rename_noreplace`); se o segundo falha, o primeiro é desfeito.
fn rename_through_temporary(from: &Path, to: &Path) -> std::io::Result<()> {
    // O ciclo de sincronização não pode ver o arquivo sumido no meio da troca.
    let _gate = crate::sync::gate::global().hold();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    for attempt in 0..100_u32 {
        // `.tmp`: o observador do cofre ignora.
        let temporary = from.with_file_name(format!(
            ".rustidian-{}-{stamp}-{attempt}.tmp",
            std::process::id()
        ));
        match rename_noreplace(from, &temporary) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        return rename_noreplace(&temporary, to).map_err(|error| {
            match rename_noreplace(&temporary, from) {
                Ok(()) => error,
                Err(_) => std::io::Error::new(
                    error.kind(),
                    format!("{error}; o arquivo ficou em {}", temporary.display()),
                ),
            }
        });
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

fn same_move_source(expected: &std::fs::Metadata, current: &std::fs::Metadata) -> bool {
    let same = current.is_file()
        && !current.file_type().is_symlink()
        && expected.len() == current.len()
        && expected.modified().ok() == current.modified().ok();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        same && expected.dev() == current.dev() && expected.ino() == current.ino()
    }
    #[cfg(not(unix))]
    {
        same
    }
}

fn folder_entries(root: &Path) -> Result<Vec<(PathBuf, bool)>> {
    let mut entries = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|error| format!("Não foi possível examinar a pasta: {error}"))?;
        let kind = entry.file_type();
        if !kind.is_dir() && !kind.is_file() {
            return Err("Escolha uma pasta sem arquivos vinculados ou especiais.".into());
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|error| error.to_string())?;
        entries.push((relative.to_owned(), kind.is_dir()));
    }
    entries.sort();
    Ok(entries)
}

#[cfg(test)]
thread_local! {
    /// Quantas notas passaram pelo parser de Markdown nesta linha (contador de custo).
    static LEITURAS_MARKDOWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Os links e imagens Markdown escritos com o destino (inline e definições `[rótulo]: destino`):
/// o destino como o parser o lê e onde ele está no texto.
fn markdown_links(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    #[cfg(test)]
    LEITURAS_MARKDOWN.with(|n| n.set(n.get() + 1));
    // O cabeçalho não é Markdown (uma cerca aberta nele engoliria o corpo): lê-se só o
    // corpo, e `body` leva as posições de volta às da nota inteira.
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let parser = Parser::new(&text[body..]);
    let mut links = Vec::new();
    for (_, definition) in parser.reference_definitions().iter() {
        let span = body + definition.span.start..body + definition.span.end;
        let raw = &text[span.clone()];
        if let Some(start) = label_end(raw).filter(|end| raw.as_bytes().get(end + 1) == Some(&b':'))
            && let Some(range) = destination_range(text, span, start + 2)
        {
            links.push((definition.dest.to_string(), range));
        }
    }
    for (event, range) in parser.into_offset_iter() {
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event {
            let range = body + range.start..body + range.end;
            let raw = &text[range.clone()];
            if let Some(start) =
                label_end(raw).filter(|end| raw.as_bytes().get(end + 1) == Some(&b'('))
                && let Some(range) = destination_range(text, range, start + 2)
            {
                links.push((dest_url.into_string(), range));
            }
        }
    }
    links
}

fn label_end(raw: &str) -> Option<usize> {
    let bytes = raw.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'!'));
    if bytes.get(index) != Some(&b'[') {
        return None;
    }
    index += 1;
    let mut depth = 1;
    let code: Vec<_> = Parser::new(raw)
        .into_offset_iter()
        .filter_map(|(event, range)| matches!(event, Event::Code(_)).then_some(range))
        .collect();
    while index < bytes.len() {
        if let Some(range) = code.iter().find(|range| range.contains(&index)) {
            index = range.end;
            continue;
        }
        if bytes[index] == 92 {
            index += 2;
            continue;
        }
        match bytes[index] {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn destination_range(
    source: &str,
    range: std::ops::Range<usize>,
    offset: usize,
) -> Option<std::ops::Range<usize>> {
    let mut start = range.start + offset;
    while source
        .as_bytes()
        .get(start)
        .is_some_and(u8::is_ascii_whitespace)
    {
        start += 1;
    }
    let angled = source.as_bytes().get(start) == Some(&b'<');
    if angled {
        start += 1;
    }
    let mut escaped = false;
    let mut depth = 0usize;
    for (offset, character) in source[start..range.end].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if (angled && character == '>')
            || (!angled && (character.is_whitespace() || (character == ')' && depth == 0)))
        {
            return Some(start..start + offset);
        }
        if !angled {
            if character == '(' {
                depth += 1;
            }
            if character == ')' {
                depth = depth.saturating_sub(1);
            }
        }
    }
    (start < range.end).then_some(start..range.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn vault_with(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        let root = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let vault = Vault::open(root.path()).unwrap();
        (root, vault)
    }

    fn rename(vault: &mut Vault, from: &str, to: &str) -> (usize, usize) {
        let plan = vault.plan_rename(Path::new(from), Path::new(to)).unwrap();
        let updates = vault.begin_rename(plan).unwrap();
        let counts = updates.counts();
        let outcome = vault.finish_link_updates(updates);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        counts
    }

    fn read(root: &tempfile::TempDir, name: &str) -> String {
        fs::read_to_string(root.path().join(name)).unwrap()
    }

    #[test]
    fn a_new_namesake_rewrites_the_short_links_it_would_take_over_or_make_ambiguous() {
        let (root, mut vault) = vault_with(&[
            ("A/Plano.md", "plano\n"),
            ("B/Rascunho.md", "rascunho\n"),
            ("B/m.md", "[[Plano]]\n"),
            (
                "C/n.md",
                "[[Plano]] [[Plano#Meta|meta]] [x](Plano.md) [y](Plano) [[Rascunho]]\n",
            ),
            ("A/o.md", "[[Plano]] [x](Plano.md)\n"),
        ]);
        let counts = rename(&mut vault, "B/Rascunho.md", "B/Plano.md");
        // The dialog counts them all: five in `C/n` and one in `B/m`.
        assert_eq!(counts, (6, 2));
        assert_eq!(
            read(&root, "C/n.md"),
            "[[A/Plano]] [[A/Plano#Meta|meta]] [x](../A/Plano.md) [y](../A/Plano) [[B/Plano]]\n"
        );
        // Next to the newcomer, the bare name would now mean the newcomer.
        assert_eq!(read(&root, "B/m.md"), "[[A/Plano]]\n");
        // Next to the old note, the bare name still means the old note.
        assert_eq!(read(&root, "A/o.md"), "[[Plano]] [x](Plano.md)\n");
    }

    #[test]
    fn moving_a_namesake_disambiguates_links_to_the_note_that_stayed() {
        let (root, mut vault) = vault_with(&[
            ("Plano.md", "raiz\n"),
            ("C/n.md", "[[Plano]]\n"),
            ("D/Plano.md", "outra\n"),
        ]);
        let updates = vault
            .begin_move_file(Path::new("D/Plano.md"), Path::new("C"), false)
            .unwrap()
            .unwrap();
        assert_eq!(updates.counts(), (1, 1));
        vault.finish_link_updates(updates);
        // `Plano` alone now means the one next to the note, so the root one is named from here.
        assert_eq!(read(&root, "C/n.md"), "[[../Plano]]\n");
    }

    #[test]
    fn renaming_leaves_links_in_code_alone() {
        let code = "> [!note]\n> ~~~\n> [[Velha]] [a](Velha.md)\n> ~~~\n\n    [[Velha]]\n\n`[[Velha]]`\n\n";
        let (root, mut vault) = vault_with(&[
            ("Velha.md", "x\n"),
            ("Ref.md", &format!("{code}[[Velha]]\n")),
        ]);
        assert_eq!(rename(&mut vault, "Velha.md", "Nova.md"), (1, 1));
        assert_eq!(read(&root, "Ref.md"), format!("{code}[[Nova]]\n"));
    }

    #[test]
    fn renaming_to_a_name_with_a_bracket_or_an_extension_keeps_the_links_working() {
        for (name, wiki, markdown) in [
            (
                "Reunião [2026].md",
                "[[Reunião [2026].md]]",
                "[a](Reuni%C3%A3o%20%5B2026%5D)",
            ),
            ("Node.js.md", "[[Node.js.md]]", "[a](Node.js.md)"),
        ] {
            let (root, mut vault) =
                vault_with(&[("Velha.md", "x\n"), ("Ref.md", "[[Velha]] [a](Velha)\n")]);
            rename(&mut vault, "Velha.md", name);
            assert_eq!(read(&root, "Ref.md"), format!("{wiki} {markdown}\n"));
            assert_eq!(vault.backlinks(Path::new(name)).len(), 1, "{name}");
            for target in crate::vault::wiki_links(&read(&root, "Ref.md")) {
                assert_eq!(
                    vault.resolve(Path::new("Ref.md"), &target).as_deref(),
                    Some(Path::new(name))
                );
            }
        }
    }
}

/// Verificação independente do PLANO-U27 (D3, D4 e D5).
#[cfg(test)]
mod u27_verif {
    use super::*;
    use std::fs;

    fn cofre(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        let root = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let vault = Vault::open(root.path()).unwrap();
        (root, vault)
    }

    fn renomear(vault: &mut Vault, from: &str, to: &str) -> (usize, usize) {
        let plan = vault.plan_rename(Path::new(from), Path::new(to)).unwrap();
        let updates = vault.begin_rename(plan).unwrap();
        let counts = updates.counts();
        let outcome = vault.finish_link_updates(updates);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        counts
    }

    fn mover(vault: &mut Vault, sources: &[&str], folder: &str) {
        let sources: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
        let moved = vault
            .begin_move_entries(&sources, Path::new(folder), true)
            .unwrap()
            .unwrap();
        let outcome = vault.finish_link_updates(moved.updates);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    }

    fn ler(root: &tempfile::TempDir, name: &str) -> String {
        fs::read_to_string(root.path().join(name)).unwrap()
    }

    #[test]
    fn d3_crases_duplas_cerca_de_quatro_e_cerca_em_lista_numerada() {
        let code = "``a ` [[Velha]] `` e ``[a](Velha.md)``\n\n````\n```\n[[Velha]]\n```\n````\n\n1. item\n\n   ```md\n   [[Velha]] [a](Velha.md)\n   ```\n\n2. > ~~~\n   > [[Velha]]\n   > ~~~\n\n";
        let (root, mut vault) = cofre(&[
            ("Velha.md", "x\n"),
            ("Ref.md", &format!("{code}[[Velha]] [b](Velha.md)\n")),
        ]);
        assert_eq!(renomear(&mut vault, "Velha.md", "Nova.md"), (2, 1));
        assert_eq!(
            ler(&root, "Ref.md"),
            format!("{code}[[Nova]] [b](Nova.md)\n")
        );
    }

    #[test]
    fn d3_codigo_recuado_em_crlf_na_citacao_e_na_lista() {
        let code =
            "texto\r\n\r\n>     [[Velha]]\r\n\r\n- item\r\n\r\n\t\t[[Velha]]\r\n\r\nfim\r\n\r\n";
        let (root, mut vault) = cofre(&[
            ("Velha.md", "x\n"),
            ("Ref.md", &format!("{code}[[Velha]]\r\n")),
        ]);
        assert_eq!(renomear(&mut vault, "Velha.md", "Nova.md"), (1, 1));
        assert_eq!(ler(&root, "Ref.md"), format!("{code}[[Nova]]\r\n"));
    }

    #[test]
    fn d3_crase_solta_em_comentario_html_nao_esconde_o_link_seguinte() {
        let (root, mut vault) = cofre(&[
            ("Velha.md", "x\n"),
            (
                "Ref.md",
                "<!-- ` -->\n[[Velha]] `x`\n\na <!-- ` --> [[Velha]] `y`\n",
            ),
        ]);
        assert_eq!(renomear(&mut vault, "Velha.md", "Nova.md"), (2, 1));
        assert_eq!(
            ler(&root, "Ref.md"),
            "<!-- ` -->\n[[Nova]] `x`\n\na <!-- ` --> [[Nova]] `y`\n"
        );
    }

    #[test]
    fn d3_cerca_dentro_do_cabecalho_nao_vale_para_o_corpo() {
        let header = "---\nmodelo: |\n  ```\n---\n";
        let (root, mut vault) = cofre(&[
            ("Velha.md", "x\n"),
            ("Ref.md", &format!("{header}[a](Velha.md) [[Velha]]\n")),
        ]);
        renomear(&mut vault, "Velha.md", "Nova.md");
        assert_eq!(
            ler(&root, "Ref.md"),
            format!("{header}[a](Nova.md) [[Nova]]\n")
        );
    }

    #[test]
    fn d4_tabela_incorporacao_referencia_e_destino_entre_angulos() {
        let (root, mut vault) = cofre(&[
            ("A/Plano.md", "# Meta\n"),
            ("B/Rascunho.md", "r\n"),
            (
                "C/n.md",
                "| a |\n|---|\n| [[Plano\\|apelido]] |\n\n![[Plano#Meta]] [x](<Plano.md#Meta>) [r]\n\n[r]: Plano.md \"título\"\n",
            ),
        ]);
        assert_eq!(renomear(&mut vault, "B/Rascunho.md", "B/Plano.md"), (4, 1));
        assert_eq!(
            ler(&root, "C/n.md"),
            "| a |\n|---|\n| [[A/Plano\\|apelido]] |\n\n![[A/Plano#Meta]] [x](<../A/Plano.md#Meta>) [r]\n\n[r]: ../A/Plano.md \"título\"\n"
        );
    }

    #[test]
    fn d4_imagem_homonima_nao_leva_as_incorporacoes_de_terceiros() {
        let (root, mut vault) = cofre(&[
            ("A/foto.png", "a"),
            ("B/x.png", "b"),
            ("C/n.md", "![[foto.png]] ![[foto.png|200]] ![a](foto.png)\n"),
        ]);
        assert_eq!(renomear(&mut vault, "B/x.png", "B/foto.png"), (3, 1));
        assert_eq!(
            ler(&root, "C/n.md"),
            "![[A/foto.png]] ![[A/foto.png|200]] ![a](../A/foto.png)\n"
        );
    }

    #[test]
    fn d4_pasta_movida_que_passa_na_frente_de_um_caminho_nao_rouba_o_link() {
        let (root, mut vault) = cofre(&[
            ("Pasta/Plano.md", "o certo\n"),
            ("X/Pasta/Plano.md", "o intruso\n"),
            ("C/n.md", "[[Pasta/Plano]] [x](Pasta/Plano.md)\n"),
        ]);
        mover(&mut vault, &["X/Pasta"], "C");
        let text = ler(&root, "C/n.md");
        for target in crate::vault::wiki_links(&text) {
            assert_eq!(
                vault.resolve(Path::new("C/n.md"), &target).as_deref(),
                Some(Path::new("Pasta/Plano.md")),
                "{text}"
            );
        }
        assert!(text.ends_with(" [x](../Pasta/Plano.md)\n"), "{text}");
    }

    #[test]
    fn d5_mover_nomes_com_colchete_ou_extensao_mantem_titulo_e_apelido() {
        let (root, mut vault) = cofre(&[
            ("Node.js.md", "# Uso\n"),
            ("Reunião [2026].md", "# Pauta\n"),
            (
                "Ref.md",
                "[[Node.js.md#Uso|node]] [x](Node.js.md) [[Reunião [2026].md#Pauta|ata]]\n",
            ),
        ]);
        mover(&mut vault, &["Node.js.md", "Reunião [2026].md"], "Pasta");
        assert_eq!(
            ler(&root, "Ref.md"),
            "[[Pasta/Node.js.md#Uso|node]] [x](Pasta/Node.js.md) [[Pasta/Reunião [2026].md#Pauta|ata]]\n"
        );
    }

    #[test]
    fn d5_homonimos_com_extensao_ou_colchete_sao_desambiguados() {
        for name in ["Node.js.md", "Ata [1].md"] {
            let (root, mut vault) = cofre(&[
                (&format!("A/{name}"), "a\n"),
                ("B/x.md", "x\n"),
                ("C/n.md", &format!("[[{name}]]\n")),
            ]);
            assert_eq!(
                renomear(&mut vault, "B/x.md", &format!("B/{name}")),
                (1, 1),
                "{name}"
            );
            assert_eq!(ler(&root, "C/n.md"), format!("[[A/{name}]]\n"));
        }
    }

    #[test]
    fn d5_ida_e_volta_de_nomes_que_parecem_outra_coisa() {
        for (name, wiki) in [
            ("app.py.md", "app.py.md"),
            ("Makefile.md", "Makefile.md"),
            ("[WIP] Plano.md", "[WIP] Plano"),
            ("Foto.PNG.md", "Foto.PNG.md"),
        ] {
            let (root, mut vault) =
                cofre(&[("Velha.md", "x\n"), ("Ref.md", "[[Velha]] [a](Velha.md)\n")]);
            renomear(&mut vault, "Velha.md", name);
            let text = ler(&root, "Ref.md");
            assert!(text.starts_with(&format!("[[{wiki}]] [a](")), "{text}");
            assert_eq!(vault.backlinks(Path::new(name)).len(), 1, "{name}");
            renomear(&mut vault, name, "Final.md");
            assert_eq!(ler(&root, "Ref.md"), "[[Final]] [a](Final.md)\n", "{name}");
        }
    }

    #[test]
    fn renomear_so_trocando_maiusculas_funciona_e_atualiza_os_links() {
        let (root, mut vault) =
            cofre(&[("plano.md", "x\n"), ("Ref.md", "[[plano]] [a](plano.md)\n")]);
        let plan = vault.plan_rename(Path::new("plano.md"), Path::new("Plano.md"));
        assert!(plan.is_ok(), "{:?}", plan.as_ref().err());
        let updates = vault.begin_rename(plan.unwrap()).unwrap();
        vault.finish_link_updates(updates);
        assert_eq!(ler(&root, "Ref.md"), "[[Plano]] [a](Plano.md)\n");
    }

    #[test]
    fn renomear_e_mover_um_desenho_puro_atualiza_os_links() {
        let desenho = "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[]}";
        let (root, mut vault) = cofre(&[
            ("Plano.excalidraw", desenho),
            (
                "Ref.md",
                "[[Plano.excalidraw]] ![[Plano.excalidraw|300]] [p](Plano.excalidraw)\n",
            ),
        ]);
        let de = Path::new("Plano.excalidraw");
        // Sem a extensão não é mais um desenho.
        assert!(vault.plan_rename(de, Path::new("Plano.md")).is_err());
        let plan = vault
            .plan_rename(de, Path::new("Mapa.excalidraw"))
            .expect("plano");
        let updates = vault.begin_rename(plan).expect("renomear");
        vault.finish_link_updates(updates);
        assert_eq!(
            ler(&root, "Ref.md"),
            "[[Mapa.excalidraw]] ![[Mapa.excalidraw|300]] [p](Mapa.excalidraw)\n"
        );

        let updates = vault
            .begin_move_file(Path::new("Mapa.excalidraw"), Path::new("arte"), true)
            .expect("mover")
            .expect("mudou de lugar");
        vault.finish_link_updates(updates);
        assert_eq!(ler(&root, "arte/Mapa.excalidraw"), desenho);
        // O link curto continua achando o desenho e fica como está, como o de uma imagem.
        assert_eq!(
            ler(&root, "Ref.md"),
            "[[Mapa.excalidraw]] ![[Mapa.excalidraw|300]] [p](Mapa.excalidraw)\n"
        );
        assert_eq!(
            vault.resolve_destination(Path::new("Ref.md"), "mapa.excalidraw"),
            Some("arte/Mapa.excalidraw".into())
        );
    }
}

#[cfg(test)]
mod rev_c16 {
    use super::*;
    use std::fs;

    #[test]
    fn desfazer_que_falha_devolve_o_que_ficou_no_lugar_novo() {
        let root = tempfile::tempdir().unwrap();
        for name in ["A.md", "B.md"] {
            fs::write(root.path().join(name), "x\n").unwrap();
        }
        let mut vault = Vault::open(root.path()).unwrap();
        // B não chega a "d/B.md"; o desfazer de A (para "A.md") também falha.
        MOVE_FAILS.with(|fails| {
            *fails.borrow_mut() = vec![PathBuf::from("d").join("B.md"), PathBuf::from("A.md")];
        });
        let failure = vault
            .begin_move_entries(
                &[PathBuf::from("A.md"), PathBuf::from("B.md")],
                Path::new("d"),
                true,
            )
            .err()
            .expect("o movimento falhou");
        MOVE_FAILS.with(|fails| fails.borrow_mut().clear());
        assert_eq!(
            failure.moved,
            [(PathBuf::from("A.md"), PathBuf::from("d").join("A.md"))]
        );
        assert!(failure.message.starts_with("Movimento interrompido"));
        assert!(root.path().join("d/A.md").exists());
        assert!(root.path().join("B.md").exists());
    }
}

/// A17: o atalho não muda o plano de renomear.
#[cfg(test)]
mod a17 {
    use super::*;

    /// Equivalência: todo texto que o atalho pula não tem link para o plano achar.
    #[test]
    fn o_que_o_atalho_pula_nao_tem_link_markdown() {
        const PIECES: [&str; 26] = [
            "[", "]", "(", ")", ":", "!", "<", ">", "a", "b.md", " ", "    ", "\t", "\n", "\n\n",
            "- ", "> ", "`", "\\", "^", "---\n", "[^1]", "|", "#", "\"", "[[",
        ];
        let mut rng = fastrand::Rng::with_seed(17);
        let mut pulados = 0;
        for _ in 0..200_000 {
            let text: String = (0..rng.usize(..14))
                .map(|_| PIECES[rng.usize(..PIECES.len())])
                .collect();
            if !may_hold_markdown_links(&text) {
                pulados += 1;
                assert!(markdown_links(&text).is_empty(), "{text:?}");
            }
        }
        assert!(pulados > 20_000, "{pulados}");
    }

    /// Custo: num cofre de wikilinks, renomear não passa nota nenhuma pelo parser.
    #[test]
    fn renomear_so_le_como_markdown_quem_pode_ter_link() {
        let root = tempfile::tempdir().unwrap();
        for i in 0..20 {
            std::fs::write(root.path().join(format!("n{i}.md")), "[[Velha]] `x`\n").unwrap();
        }
        std::fs::write(root.path().join("m.md"), "[a](Velha.md)\n").unwrap();
        std::fs::write(root.path().join("d.md"), "[a][r]\n\n[r]: Velha.md\n").unwrap();
        std::fs::write(root.path().join("Velha.md"), "x\n").unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        LEITURAS_MARKDOWN.with(|n| n.set(0));
        let plan = vault
            .plan_rename(Path::new("Velha.md"), Path::new("Nova.md"))
            .unwrap();
        assert_eq!(LEITURAS_MARKDOWN.with(std::cell::Cell::get), 2);
        let updates = vault.begin_rename(plan).unwrap();
        assert_eq!(updates.counts(), (22, 22));
    }
}
