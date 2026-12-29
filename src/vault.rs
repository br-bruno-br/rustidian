use crate::index_photo::{self, IndexPhoto, PhotoReport, Stamp};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use tempfile::NamedTempFile;
use walkdir::WalkDir;

mod reconcile;
pub use reconcile::Reconciled;

pub type Result<T> = std::result::Result<T, String>;

/// The app's own index photo is kept for vaults of at least this many notes.
const PHOTO_MIN_NOTES: usize = 1000;
/// ... and rewritten when more than this many notes, plus one in this many of the vault, were
/// read or dropped on opening.
const PHOTO_STALE_BASE: usize = 50;
const PHOTO_STALE_SHARE: usize = 50;

/// A Markdown note bigger than this stays out of the index: it is neither read nor listed, and
/// the vault opens with a single warning naming it. Reading one whole would stall opening and
/// every search, and no hand-written note comes near it.
pub const MAX_NOTE_BYTES: u64 = 8 * 1024 * 1024;

/// What reading a note under the size ceiling found.
enum NoteRead {
    Text(String),
    TooLarge(u64),
}

/// Read `path` as text without ever holding more than the ceiling in memory.
fn read_note_limited(path: &Path) -> std::io::Result<NoteRead> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let size = file.metadata().map_or(0, |metadata| metadata.len());
    if size > MAX_NOTE_BYTES {
        return Ok(NoteRead::TooLarge(size));
    }
    // With room for the whole file, one read takes it and one finds its end; a buffer that
    // starts empty needs four.
    let mut text = String::with_capacity(size as usize + 33);
    file.take(MAX_NOTE_BYTES + 1).read_to_string(&mut text)?;
    // The file grew while it was being read.
    Ok(if text.len() as u64 > MAX_NOTE_BYTES {
        NoteRead::TooLarge(text.len() as u64)
    } else {
        NoteRead::Text(text)
    })
}

/// Below this many notes to read, opening a vault does not start threads.
const PARALLEL_READS: usize = 128;

/// A note the walk found and the index photo did not hold, read and analysed.
enum Loaded {
    Note(Note),
    TooLarge(PathBuf, u64),
    Failed(String),
}

fn load_note(root: &Path, path: &Path) -> Loaded {
    let relative: PathBuf = path.strip_prefix(root).unwrap().into();
    match read_note_limited(path) {
        Ok(NoteRead::Text(text)) => Loaded::Note(Note::new(relative, text)),
        Ok(NoteRead::TooLarge(bytes)) => Loaded::TooLarge(relative, bytes),
        Err(error) => Loaded::Failed(format!("{}: {error}", path.display())),
    }
}

/// Reads the notes at `paths`, returned in the same order; `None` when cancelled. Opening a vault
/// without a photo of it is mostly this, so many notes are read by several threads. `cancelled`
/// is only asked on the calling thread.
fn load_notes(
    root: &Path,
    paths: &[PathBuf],
    cancelled: &impl Fn() -> bool,
) -> Option<Vec<Loaded>> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    let threads = if paths.len() < PARALLEL_READS {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |count| count.get().min(8))
    };
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let work = |ask: &dyn Fn()| {
        let mut done = Vec::new();
        loop {
            ask();
            if stop.load(Relaxed) {
                break;
            }
            let index = next.fetch_add(1, Relaxed);
            let Some(path) = paths.get(index) else {
                break;
            };
            done.push((index, load_note(root, path)));
        }
        done
    };
    let mut done = std::thread::scope(|scope| {
        let helpers: Vec<_> = (1..threads).map(|_| scope.spawn(|| work(&|| {}))).collect();
        let mut done = work(&|| {
            if cancelled() {
                stop.store(true, Relaxed);
            }
        });
        for helper in helpers {
            match helper.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    if stop.load(Relaxed) {
        return None;
    }
    done.sort_unstable_by_key(|(index, _)| *index);
    Some(done.into_iter().map(|(_, loaded)| loaded).collect())
}

/// The single warning for notes left out for their size, or `None` when there are none.
fn oversized_warning(oversized: &[(PathBuf, u64)]) -> Option<String> {
    const NAMED: usize = 5;
    let megabytes = |bytes: u64| bytes.div_ceil(1024 * 1024);
    let named = oversized
        .iter()
        .take(NAMED)
        .map(|(path, bytes)| format!("{} ({} MB)", path.display(), megabytes(*bytes)))
        .collect::<Vec<_>>()
        .join(", ");
    let more = oversized.len().saturating_sub(NAMED);
    let limit = MAX_NOTE_BYTES / (1024 * 1024);
    Some(match (oversized.len(), more) {
        (0, _) => return None,
        (1, _) => format!("Nota maior que {limit} MB ficou fora do índice: {named}"),
        (count, 0) => {
            format!("{count} notas maiores que {limit} MB ficaram fora do índice: {named}")
        }
        (count, more) => format!(
            "{count} notas maiores que {limit} MB ficaram fora do índice: {named} e mais {more}"
        ),
    })
}

/// Navigation and watcher refreshes share the same development-clutter policy.
pub fn is_ignored_path(relative: &Path) -> bool {
    relative.components().any(|part| {
        let Component::Normal(name) = part else {
            return false;
        };
        name.as_encoded_bytes().first() == Some(&b'.')
            || matches!(
                name.to_str(),
                Some("node_modules" | "__pycache__" | "target" | "vendor" | "dist" | "build")
            )
    })
}

/// A file an editor or a sync tool leaves for a moment while saving: `note.md~`, `note.md.tmp`,
/// `.note.md.swp`, `~$note.docx`, vim's `4913` probe, macOS's `note.md.sb-1f3a-x`. It never
/// holds a note of its own, and the real file's own event follows it.
pub fn is_editor_temporary(relative: &Path) -> bool {
    let Some(name) = relative.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let extension = relative
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    name.ends_with('~')
        || name.starts_with("~$")
        || name.starts_with(".#")
        || (name.len() > 2 && name.starts_with('#') && name.ends_with('#'))
        || name.contains(".sb-")
        || (relative.extension().is_none()
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_digit()))
        || extension.is_some_and(|extension| {
            matches!(
                extension.as_str(),
                "tmp" | "temp" | "swp" | "swx" | "swo" | "part" | "crdownload" | "partial"
            )
        })
}

/// What the file watcher never needs to hear about: files the index skips and the editors'
/// temporary files.
pub fn is_watch_noise(relative: &Path) -> bool {
    is_ignored_path(relative) || is_editor_temporary(relative)
}

#[derive(Clone, Debug)]
pub struct Note {
    pub path: PathBuf,
    pub text: String,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    /// Built at the first search and kept. Depends on the path and on the text: see `set_path`.
    search: std::sync::OnceLock<SearchKey>,
}

/// What a search compares a note with. Kept as small as the lower-case text alone was: every
/// note of the vault carries the room for it, searched or not.
#[derive(Clone, Debug)]
struct SearchKey {
    /// The text and then the path (`/` between folders), both in lower case, in one block: a
    /// search goes through every note, and each separate block is one more wait for memory.
    folded: Box<str>,
    text_len: u32,
    /// False only for a drawing whose compressed block stays out of the search.
    whole_text: bool,
}

impl SearchKey {
    fn new(path: &Path, text: &str) -> Self {
        // Exactly the room of an ASCII path; another one may make the block grow once.
        let mut folded = crate::fold::lowercase_with_room(text, path.as_os_str().len());
        let text_len = u32::try_from(folded.len()).expect("a note is far below 4 GiB");
        crate::fold::push_path(&mut folded, path);
        let whole_text = matches!(
            crate::excalidraw::texto_sem_desenho(path, text),
            std::borrow::Cow::Borrowed(_)
        );
        Self {
            folded: folded.into_boxed_str(),
            text_len,
            whole_text,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LinkedMention {
    pub path: PathBuf,
    pub range: std::ops::Range<usize>,
    pub line: usize,
    pub before: String,
    pub link: String,
    pub after: String,
}

/// Most unlinked mentions listed for one note.
pub const UNLINKED_LIMIT: usize = 200;

impl LinkedMention {
    /// The mention of `text[range]` in the note at `from`, with up to 50 chars before and 70
    /// after it on the same line.
    fn at(from: &Path, text: &str, range: std::ops::Range<usize>) -> Self {
        let line_start = text[..range.start].rfind('\n').map_or(0, |start| start + 1);
        let line_end = text[range.end..]
            .find('\n')
            .map_or(text.len(), |end| range.end + end);
        let prefix = &text[line_start..range.start];
        let suffix = text[range.end..line_end].trim_end_matches('\r');
        let mut before: String = prefix
            .chars()
            .rev()
            .take(50)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if prefix.chars().count() > 50 {
            before.insert(0, '…');
        }
        let mut after: String = suffix.chars().take(70).collect();
        if suffix.chars().count() > 70 {
            after.push('…');
        }
        LinkedMention {
            path: from.to_owned(),
            line: text[..range.start]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1,
            link: text[range.clone()].into(),
            range,
            before,
            after,
        }
    }

    /// Visible link text, while `link` and `range` retain the exact source for navigation.
    pub fn label(&self) -> String {
        let raw = self.link.strip_prefix('!').unwrap_or(&self.link);
        if let Some(wiki) = raw
            .strip_prefix("[[")
            .and_then(|link| link.strip_suffix("]]"))
        {
            return wiki.split_once('|').map_or(wiki, |(_, label)| label).into();
        }
        use pulldown_cmark::{Event, Options, Parser};
        // Reference-style links need their label even when their definition is elsewhere.
        let mut reference = |_link: pulldown_cmark::BrokenLink<'_>| Some(("".into(), "".into()));
        let mut label = String::new();
        for event in Parser::new_with_broken_link_callback(
            &self.link,
            Options::empty(),
            Some(&mut reference),
        ) {
            match event {
                Event::Text(text) | Event::Code(text) => label.push_str(&text),
                Event::SoftBreak | Event::HardBreak => label.push(' '),
                _ => {}
            }
        }
        if label.is_empty() {
            self.link.clone()
        } else {
            label
        }
    }
}

impl Note {
    pub(crate) fn new(path: PathBuf, text: String) -> Self {
        let metadata = crate::metadata::analyze(&text);
        Self {
            path,
            text,
            aliases: metadata.aliases,
            tags: metadata.tags,
            search: std::sync::OnceLock::new(),
        }
    }
    /// A note whose text, aliases and tags the index photo already holds.
    pub(crate) fn from_photo(
        path: PathBuf,
        text: String,
        aliases: Vec<String>,
        tags: Vec<String>,
    ) -> Self {
        Self {
            path,
            text,
            aliases,
            tags,
            search: std::sync::OnceLock::new(),
        }
    }
    fn search_key(&self) -> &SearchKey {
        self.search
            .get_or_init(|| SearchKey::new(&self.path, &self.text))
    }
    pub fn folded_text(&self) -> &str {
        let key = self.search_key();
        &key.folded[..key.text_len as usize]
    }
    /// `paths::slashed(path).to_lowercase()`, as a search compares it.
    pub(crate) fn folded_path(&self) -> &str {
        let key = self.search_key();
        &key.folded[key.text_len as usize..]
    }
    /// Whether a search reads all of `text`: false only for a drawing whose compressed block
    /// stays out. Decided once; asking again at every search, of every note, was half the time
    /// of a search.
    pub(crate) fn searches_whole_text(&self) -> bool {
        self.search_key().whole_text
    }
    /// Moves the note in the index: what a search compares it with is built again.
    pub(crate) fn set_path(&mut self, path: PathBuf) {
        self.path = path;
        self.search = std::sync::OnceLock::new();
    }
    pub fn title(&self) -> String {
        file_title(&self.path)
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub path: PathBuf,
    pub text: String,
    original: Option<String>,
    saved_revision: u64,
    kind: DocumentKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DocumentKind {
    Note,
    Image,
}

impl Document {
    fn next_revision() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Changes only when saved bytes are loaded or successfully committed.
    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    pub fn saved_text(&self) -> Option<&str> {
        self.original.as_deref()
    }

    pub fn blank() -> Self {
        Self {
            path: PathBuf::new(),
            text: String::new(),
            original: Some(String::new()),
            saved_revision: Self::next_revision(),
            kind: DocumentKind::Note,
        }
    }

    pub fn is_blank(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            text: String::new(),
            original: None,
            saved_revision: Self::next_revision(),
            kind: DocumentKind::Note,
        }
    }

    pub fn dirty(&self) -> bool {
        !self.is_image() && self.original.as_deref() != Some(&self.text)
    }
    pub fn is_image(&self) -> bool {
        self.kind == DocumentKind::Image
    }

    pub fn is_plain_text(&self) -> bool {
        !self.is_blank() && !self.is_image() && !is_markdown(&self.path)
    }

    pub fn title(&self) -> String {
        if self.is_blank() {
            "New tab".into()
        } else if crate::canvas::is_canvas(&self.path) {
            // O quadro aparece pelo nome, sem `.canvas`: o modo já está no seletor do cabeçalho.
            self.path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            file_title(&self.path)
        }
    }
}

/// The next revision of any `Vault`. It is global to the process, so two vaults, or one vault
/// opened again, never share a revision: a cache keyed by revision cannot mix up two states.
static NEXT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn new_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// O índice dos backlinks: para cada alvo, os números das notas que têm link para ele, em ordem
/// crescente e sem repetição.
#[derive(Clone)]
struct Incoming {
    /// `notes[i]`: quem aponta para a nota `i`.
    notes: Vec<Vec<u32>>,
    /// Os alvos que não são nota: imagem, `.canvas`, desenho, arquivo de texto.
    others: HashMap<PathBuf, Vec<u32>>,
}

/// Os alvos de uma nota, em buffers que passam de nota em nota.
#[derive(Default)]
struct Targets {
    notes: Vec<u32>,
    others: Vec<PathBuf>,
    /// Onde o atalho monta os caminhos.
    path: String,
}

#[derive(Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub notes: Vec<Note>,
    pub warnings: Vec<String>,
    pub index_time: Duration,
    /// What the index photo did when this vault was opened.
    pub photo: PhotoReport,
    pub attachments: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    /// A folder around the default vault (Masih's ~/Desktop around ~/Desktop/o)
    /// holds every project below it: 12,249 notes and 1 GB on 3 Nov. Such a
    /// folder loads only its own files, not its subfolders.
    loose: bool,
    /// Files of other vaults this window holds as tabs, by absolute path: an
    /// agent's file opened beside the note being read. They are read and saved
    /// where they are and never enter the index, the tree or the graph.
    guests: std::collections::BTreeSet<PathBuf>,
    /// Notes left out of the index for passing `MAX_NOTE_BYTES`.
    oversized: std::collections::BTreeSet<PathBuf>,
    paths: HashMap<PathBuf, usize>,
    names: HashMap<String, Vec<usize>>,
    incoming: std::sync::OnceLock<Incoming>,
    /// Goes up with every change to `notes`, `folders` or `attachments`. See `revision()`.
    revision: u64,
    /// U27B G1: `Some` enquanto outra linha renomeia e reescreve os links. Nada novo é criado e
    /// as notas da lista (`None` dentro = todas, o plano ainda não chegou) não são gravadas.
    hold: Option<Option<Vec<PathBuf>>>,
}

impl Vault {
    pub fn open(root: &Path) -> Result<Self> {
        Self::open_cancellable(root, || false)
    }

    pub fn open_cancellable(root: &Path, cancelled: impl Fn() -> bool) -> Result<Self> {
        let default = crate::vaults::default_vault().and_then(|vault| vault.canonicalize().ok());
        Self::open_beside(root, default.as_deref(), cancelled)
    }

    /// Open `root` with the index photo at `photo` instead of the app's own.
    pub fn open_with_photo(root: &Path, photo: IndexPhoto) -> Result<Self> {
        let default = crate::vaults::default_vault().and_then(|vault| vault.canonicalize().ok());
        Self::open_beside_with(root, default.as_deref(), || false, photo)
    }

    /// Open `root` where `default` is the default vault.
    pub fn open_beside(
        root: &Path,
        default: Option<&Path>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        Self::open_beside_with(root, default, cancelled, IndexPhoto::Auto)
    }

    fn open_beside_with(
        root: &Path,
        default: Option<&Path>,
        cancelled: impl Fn() -> bool,
        photo: IndexPhoto,
    ) -> Result<Self> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("Não foi possível abrir o cofre: {e}"))?;
        if !root.is_dir() {
            return Err("Escolha uma pasta para o seu cofre.".into());
        }
        let mut vault = Self {
            loose: crate::vaults::encloses(&root, default),
            root,
            notes: Vec::new(),
            warnings: Vec::new(),
            index_time: Duration::ZERO,
            photo: PhotoReport::default(),
            attachments: Vec::new(),
            folders: Vec::new(),
            revision: new_revision(),
            hold: None,
            guests: std::collections::BTreeSet::new(),
            oversized: std::collections::BTreeSet::new(),
            paths: HashMap::new(),
            names: HashMap::new(),
            incoming: std::sync::OnceLock::new(),
        };
        let timer = crate::perf::start();
        vault.refresh_cancellable(cancelled, &photo)?;
        timer.finish("abrir_cofre", || Some(vault.perf_size()));
        Ok(vault)
    }

    /// The size that goes with a slowness measurement (`perf`): indexed notes and their text.
    pub fn perf_size(&self) -> crate::perf::Size {
        (
            self.notes.len(),
            self.notes.iter().map(|note| note.text.len() as u64).sum(),
        )
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn refresh_cancellable(
        &mut self,
        cancelled: impl Fn() -> bool,
        photo: &IndexPhoto,
    ) -> Result<()> {
        if !self.root.is_dir() {
            return Err("A pasta do cofre não está mais disponível.".into());
        }
        let start = Instant::now();
        let taken = SystemTime::now();
        let location = match photo {
            IndexPhoto::Auto => crate::paths::state_file(&self.root, "index", "photo"),
            IndexPhoto::Off => None,
            IndexPhoto::At(location) => Some(location.clone()),
        };
        let mut previous = location
            .as_deref()
            .and_then(|location| index_photo::read(location, &self.root));
        let mut report = PhotoReport {
            found: previous.is_some(),
            ..PhotoReport::default()
        };
        // In walk order: each entry is settled at once or, for a note to read, after the walk.
        enum Walked {
            Reused(Note, Option<Stamp>),
            Unread(Option<Stamp>),
            Warning(String),
        }
        let mut walked = Vec::new();
        let mut unread: Vec<PathBuf> = Vec::new();
        let mut notes: Vec<(Note, Option<Stamp>)> = Vec::new();
        let mut attachments = Vec::new();
        let mut folders = Vec::new();
        let mut warnings = Vec::new();
        let mut oversized: Vec<(PathBuf, u64)> = Vec::new();
        let entries = WalkDir::new(&self.root)
            .max_depth(if self.loose { 1 } else { usize::MAX })
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                entry.depth() == 0 || !is_ignored_path(Path::new(entry.file_name()))
            });
        for entry in entries {
            if cancelled() {
                return Err("Abertura cancelada.".into());
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    walked.push(Walked::Warning(error.to_string()));
                    continue;
                }
            };
            if entry.file_type().is_dir() && entry.depth() > 0 && !self.loose {
                folders.push(entry.path().strip_prefix(&self.root).unwrap().into());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            if !is_markdown(entry.path()) {
                if is_text_document(entry.path())
                    || crate::assets::is_image(entry.path())
                    // O `.excalidraw` puro entra por regra própria, sem virar documento de texto:
                    // `[[X.excalidraw]]` continua apontando para `X.excalidraw.md`.
                    || crate::excalidraw::nome_de_desenho_puro(entry.path())
                {
                    attachments.push(entry.path().strip_prefix(&self.root).unwrap().into());
                }
                continue;
            }
            let relative: PathBuf = entry.path().strip_prefix(&self.root).unwrap().into();
            let metadata = entry.metadata().ok();
            if let Some(metadata) = &metadata
                && metadata.len() > MAX_NOTE_BYTES
            {
                oversized.push((relative, metadata.len()));
                continue;
            }
            let stamp = location
                .is_some()
                .then(|| metadata.as_ref().and_then(Stamp::of))
                .flatten();
            // A note with the size and time the photo recorded is not read.
            if let Some(stamp) = stamp
                && let Some(old) = previous.as_mut().and_then(|photo| photo.remove(&relative))
                && old.stamp == stamp
            {
                report.reused += 1;
                walked.push(Walked::Reused(
                    Note::from_photo(relative, old.text, old.aliases, old.tags),
                    Some(stamp),
                ));
                continue;
            }
            unread.push(entry.into_path());
            walked.push(Walked::Unread(stamp));
        }
        let Some(loaded) = load_notes(&self.root, &unread, &cancelled) else {
            return Err("Abertura cancelada.".into());
        };
        let mut loaded = loaded.into_iter();
        for entry in walked {
            match entry {
                Walked::Reused(note, stamp) => notes.push((note, stamp)),
                Walked::Warning(warning) => warnings.push(warning),
                // One result per unread entry, in the same order.
                Walked::Unread(stamp) => match loaded.next() {
                    Some(Loaded::Note(note)) => {
                        report.read += 1;
                        notes.push((note, stamp));
                    }
                    Some(Loaded::TooLarge(relative, bytes)) => oversized.push((relative, bytes)),
                    Some(Loaded::Failed(warning)) => warnings.push(warning),
                    None => {}
                },
            }
        }
        report.gone = previous.map_or(0, |photo| photo.len());
        // One key per note: `sort_by_key` would lower-case both paths at every comparison.
        notes.sort_by_cached_key(|(note, _)| note.path.to_string_lossy().to_lowercase());
        let (notes, stamps): (Vec<Note>, Vec<Option<Stamp>>) = notes.into_iter().unzip();
        self.notes = notes;
        self.attachments = attachments;
        folders.sort();
        self.folders = folders;
        self.rebuild_lookup();
        oversized.sort();
        warnings.extend(oversized_warning(&oversized));
        self.oversized = oversized.into_iter().map(|(path, _)| path).collect();
        self.warnings = warnings;
        // The photo is rewritten when there is none, or when enough notes differ from it that
        // the next open would read a noticeable number of them again. Small vaults open fast
        // without one, so the app's own folder only gets a photo of a vault big enough.
        if let Some(location) = &location {
            let stale = report.read + report.gone;
            let explicit = matches!(photo, IndexPhoto::At(_));
            let worth = explicit || self.notes.len() >= PHOTO_MIN_NOTES;
            let outdated = if explicit {
                stale > 0
            } else {
                stale > PHOTO_STALE_BASE + self.notes.len() / PHOTO_STALE_SHARE
            };
            if worth && (!report.found || outdated) {
                match index_photo::write(location, &self.root, taken, &self.notes, &stamps) {
                    Ok(()) => report.written = true,
                    Err(error) => eprintln!("Cannot save the index photo: {error}"),
                }
            }
        }
        self.photo = report;
        self.index_time = start.elapsed();
        Ok(())
    }

    pub(crate) fn safe_path(&self, relative: &Path, create_parents: bool) -> Result<PathBuf> {
        if !(is_text_document(relative) || crate::excalidraw::nome_de_desenho_puro(relative)) {
            return Err(
                "Escolha um arquivo Markdown, de texto ou de código-fonte compatível.".into(),
            );
        }
        self.safe_file_path(relative, create_parents)
    }

    pub(crate) fn safe_file_path(&self, relative: &Path, create_parents: bool) -> Result<PathBuf> {
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(
                "As notas devem ficar dentro do cofre. Use um caminho Markdown relativo.".into(),
            );
        }
        let mut parent = self.root.clone();
        if let Some(parents) = relative.parent() {
            for part in parents.components() {
                parent.push(part);
                match fs::symlink_metadata(&parent) {
                    Ok(metadata) if metadata.file_type().is_symlink() => {
                        return Err("Pastas vinculadas não podem ser editadas.".into());
                    }
                    Ok(metadata) if !metadata.is_dir() => {
                        return Err("Um caminho pai não é uma pasta.".into());
                    }
                    Ok(_) => {}
                    Err(error)
                        if error.kind() == std::io::ErrorKind::NotFound && !create_parents =>
                    {
                        parent.pop();
                        break;
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::NotFound && create_parents =>
                    {
                        fs::create_dir(&parent)
                            .map_err(|e| format!("Não foi possível criar a pasta: {e}"))?;
                    }
                    Err(error) => return Err(format!("Não foi possível acessar a pasta: {error}")),
                }
            }
        }
        if !parent
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(&self.root)
        {
            return Err("O caminho está fora deste cofre.".into());
        }
        let absolute = self.root.join(relative);
        if let Ok(metadata) = fs::symlink_metadata(&absolute)
            && metadata.file_type().is_symlink()
        {
            return Err("Arquivos vinculados não podem ser editados.".into());
        }
        Ok(absolute)
    }

    pub fn read(&self, path: &Path) -> Result<Document> {
        let absolute = self.document_path(path, false)?;
        let text = fs::read_to_string(absolute)
            .map_err(|e| format!("Não foi possível ler a nota: {e}"))?;
        if text.contains('\0') {
            return Err(
                "Este arquivo contém dados binários e não pode ser editado como texto.".into(),
            );
        }
        Ok(Document {
            path: path.into(),
            original: Some(text.clone()),
            saved_revision: Document::next_revision(),
            text,
            kind: DocumentKind::Note,
        })
    }

    pub fn open_document(&self, path: &Path) -> Result<Document> {
        if is_text_document(path) || crate::excalidraw::nome_de_desenho_puro(path) {
            return self.read(path);
        }
        if !self.attachments.iter().any(|attachment| attachment == path) {
            return Err("Escolha uma nota ou imagem indexada dentro deste cofre.".into());
        }
        let absolute = self.safe_file_path(path, false)?;
        if !absolute.is_file() {
            return Err("Esta imagem não existe mais.".into());
        }
        Ok(Document {
            path: path.to_owned(),
            text: String::new(),
            original: Some(String::new()),
            saved_revision: Document::next_revision(),
            kind: DocumentKind::Image,
        })
    }

    /// Import the current HTML buffer beside its source without replacing either
    /// the source file or an existing Markdown note. Relative links keep their base.
    pub fn import_html(&mut self, source: &Document) -> Result<Document> {
        if !crate::html_import::is_html(&source.path) || source.is_image() {
            return Err("Escolha um arquivo HTML para converter em Markdown.".into());
        }
        self.safe_file_path(&source.path, false)?;
        let text = crate::html_import::convert(&source.text)?;
        let stem = source
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("Nome de arquivo HTML inválido.")?;
        let parent = source.path.parent().unwrap_or(Path::new(""));
        for number in 0..u64::MAX {
            let name = if number == 0 {
                format!("{stem}.md")
            } else {
                format!("{stem} {number}.md")
            };
            let path = parent.join(name);
            let absolute = self.root.join(&path);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let mut document = Document::new(path);
            document.text.clone_from(&text);
            match self.save(&mut document) {
                Ok(()) => return Ok(document),
                Err(_) if fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => return Err(error),
            }
        }
        Err("Não foi possível achar um nome de nota Markdown livre.".into())
    }

    /// Create an empty note without asking for a name or replacing an existing file.
    pub fn create_untitled(&mut self) -> Result<Document> {
        self.create_untitled_in(Path::new(""))
    }

    /// U27B G1: o cofre da tela não grava por cima do renomear que corre numa cópia dele.
    /// Chamar depois de clonar para a thread; `locked` são as notas que o plano vai reescrever.
    pub fn hold_writes(&mut self, locked: Option<Vec<PathBuf>>) {
        self.hold = Some(locked);
    }

    pub fn release_writes(&mut self) {
        self.hold = None;
    }

    pub(crate) fn check_hold(&self, path: &Path, creating: bool) -> Result<()> {
        let held = self.hold.as_ref().is_some_and(|locked| {
            creating
                || locked
                    .as_ref()
                    .is_none_or(|locked| locked.iter().any(|note| note == path))
        });
        if held {
            return Err(crate::i18n::t("Wait: links are still being updated.").into());
        }
        Ok(())
    }

    pub fn create_untitled_in(&mut self, folder: &Path) -> Result<Document> {
        let absolute = if folder.as_os_str().is_empty() {
            self.root.clone()
        } else {
            self.folder_path(folder)?
        };
        let metadata = fs::symlink_metadata(&absolute)
            .map_err(|error| format!("Não foi possível criar uma nota nesta pasta: {error}"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Escolha uma pasta existente dentro deste cofre.".into());
        }
        for number in 0..u64::MAX {
            let name = if number == 0 {
                "Sem título.md".to_owned()
            } else {
                format!("Sem título {number}.md")
            };
            let path = folder.join(name);
            let absolute = self.root.join(&path);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let mut document = Document::new(path);
            match self.save(&mut document) {
                Ok(()) => return Ok(document),
                // Another window may have created this name. save uses noclobber.
                Err(_) if fs::symlink_metadata(&absolute).is_ok() => continue,
                Err(error) => return Err(error),
            }
        }
        Err("Não foi possível achar um nome de nota livre.".into())
    }

    pub fn save(&mut self, document: &mut Document) -> Result<()> {
        let timer = crate::perf::start();
        let result = self.save_unmeasured(document);
        timer.finish("salvar", || Some(self.perf_size()));
        result
    }

    fn save_unmeasured(&mut self, document: &mut Document) -> Result<()> {
        if document.is_image() {
            return Err("Imagens não podem ser editadas como Markdown.".into());
        }
        self.check_hold(&document.path, document.original.is_none())?;
        if document.original.is_some() {
            let pending = self.prepare_save(document)?;
            pending.write()?;
            self.commit_save(document, pending.text);
            return Ok(());
        }
        let absolute = self.safe_path(&document.path, true)?;
        // A new note is also a write into the vault: it waits for a sync cycle's disk work.
        let _gate = crate::sync::gate::global().hold();
        if absolute.exists() {
            return Err("Já existe uma nota neste caminho. Escolha outro nome.".into());
        }
        prepare_file(&absolute, document.text.as_bytes(), None)?
            .persist_noclobber(&absolute)
            .map_err(|e| format!("Não foi possível criar a nota: {}", e.error))?;
        self.commit_save(document, document.text.clone());
        Ok(())
    }

    /// The checks and bytes for saving a note that is already on disk. Its
    /// `write` borrows nothing from the vault, so autosave runs it off the UI thread.
    pub fn prepare_save(&self, document: &Document) -> Result<PendingSave> {
        if document.is_image() {
            return Err("Imagens não podem ser editadas como Markdown.".into());
        }
        let original = document
            .original
            .clone()
            .ok_or("Esta nota ainda não está no disco.")?;
        Ok(PendingSave {
            absolute: self.document_path(&document.path, false)?,
            path: document.path.clone(),
            text: document.text.clone(),
            original,
        })
    }

    /// Record that `text`, written by `save` or `PendingSave::write`, is now the
    /// document's saved state.
    pub fn commit_save(&mut self, document: &mut Document, text: String) {
        let timer = crate::perf::start();
        document.original = Some(text.clone());
        document.saved_revision = Document::next_revision();
        if !self.guests.contains(&document.path) {
            self.index_note(document.path.clone(), text);
        }
        timer.finish("indexar_nota", || Some(self.perf_size()));
    }

    /// Where a document is on disk: inside the vault by its relative path, or
    /// a guest file by its absolute one. Renames, moves and the trash use
    /// `safe_path` and so never touch a guest.
    fn document_path(&self, path: &Path, create_parents: bool) -> Result<PathBuf> {
        if !path.is_absolute() {
            return self.safe_path(path, create_parents);
        }
        if !self.guests.contains(path) {
            return Err(
                "As notas devem ficar dentro do cofre. Use um caminho Markdown relativo.".into(),
            );
        }
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                Err("Arquivos vinculados não podem ser editados.".into())
            }
            Ok(metadata) if metadata.is_file() => Ok(path.to_owned()),
            _ => Err("Este arquivo não existe mais.".into()),
        }
    }

    /// Open a file outside this vault as a guest: the document keeps its
    /// absolute path, which is how the window tells it from the vault's notes.
    pub fn open_guest(&mut self, file: &Path) -> Result<Document> {
        let absolute = file
            .canonicalize()
            .map_err(|error| format!("Não foi possível abrir {}: {error}", file.display()))?;
        if absolute.starts_with(&self.root) {
            return Err("Este arquivo pertence ao cofre aberto.".into());
        }
        if !is_text_document(&absolute) {
            return Err(
                "Escolha um arquivo Markdown, de texto ou de código-fonte compatível.".into(),
            );
        }
        self.guests.insert(absolute.clone());
        let document = self.read(&absolute);
        if document.is_err() {
            self.guests.remove(&absolute);
        }
        document
    }

    /// Whether `path` is a guest file held by this window.
    pub fn is_guest(&self, path: &Path) -> bool {
        self.guests.contains(path)
    }

    /// Keep the guests of `previous` that `open` still holds as tabs. A re-scan
    /// builds a new `Vault`, which starts without guests; a tab left open on a
    /// guest would otherwise stop saving (and lose what was typed there).
    pub fn keep_guests(&mut self, previous: &Vault, open: impl Fn(&Path) -> bool) {
        for guest in &previous.guests {
            if open(guest) && !guest.starts_with(&self.root) {
                self.guests.insert(guest.clone());
            }
        }
    }

    fn index_note(&mut self, path: PathBuf, text: String) {
        self.revision = new_revision();
        let legacy_text = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
        if !is_markdown(&path) && !legacy_text {
            if !self.attachments.contains(&path) {
                self.attachments.push(path);
                self.attachments.sort();
            }
            return;
        }
        self.attachments.retain(|attachment| attachment != &path);
        // A note already in the index keeps its place, its path and its name: only what depends
        // on its text changes, so only that is updated. A new note shifts every index after it
        // and takes the full rebuild (creating, deleting and renaming stay on that path).
        let existing = self
            .paths
            .get(&path)
            .copied()
            .filter(|&index| self.notes.get(index).is_some_and(|note| note.path == path));
        if let Some(index) = existing {
            // The path as the index spells it, which may differ from `path` in its separators.
            let note = Note::new(self.notes[index].path.clone(), text);
            let old = std::mem::replace(&mut self.notes[index], note);
            self.update_incoming(index, &old.text);
            return;
        }
        let note = Note::new(path.clone(), text);
        if let Some(existing) = self.notes.iter_mut().find(|note| note.path == path) {
            *existing = note;
        } else {
            self.notes.push(note);
            self.notes
                .sort_by_key(|note| note.path.to_string_lossy().to_lowercase());
        }
        self.rebuild_lookup();
    }

    /// Atalho dos backlinks: o número da nota que `target`, escrito em `from`, nomeia, sem criar
    /// caminho nem texto (o caminho é montado em `buf`, reaproveitado). `target` vem como
    /// `resolve_destination` o recebe. Só responde quando é um nome simples de uma nota, na ordem
    /// de `resolve_note`: ao lado de `from`, a partir da raiz, ou a única com esse nome. `None` não
    /// diz que o link está quebrado: diz para perguntar a `resolve_destination`.
    fn resolve_index(&self, from: &Path, target: &str, buf: &mut String) -> Option<u32> {
        let name = target.split('|').next()?.split('#').next()?.trim();
        if !is_simple_name(name) {
            return None;
        }
        // Caminho fora de UTF-8, ou pasta com `.` ou `..`, fica com quem sabe tratar.
        from.to_str()?;
        let folder = from.parent().unwrap_or(Path::new(""));
        if !folder
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let folder = folder.to_str()?;
        buf.clear();
        if !folder.is_empty() {
            buf.push_str(folder);
            buf.push('/');
        }
        let start = buf.len();
        buf.push_str(name);
        buf.push_str(".md");
        let file = &buf[start..];
        let found = self
            .paths
            .get(Path::new(buf.as_str()))
            // Na raiz, o vizinho e o caminho da raiz são o mesmo.
            .or_else(|| {
                (start > 0)
                    .then(|| self.paths.get(Path::new(file)))
                    .flatten()
            })
            .or_else(|| match self.names.get(file)?.as_slice() {
                [only] => Some(only),
                _ => None,
            })?;
        Some(note_number(*found))
    }

    /// O que `text`, como texto da nota `from`, linka, sem repetição e nunca a própria `from`.
    fn link_targets(&self, from: &Path, text: &str, targets: &mut Targets) {
        let Targets {
            notes,
            others,
            path,
        } = targets;
        notes.clear();
        others.clear();
        let own = self.paths.get(from).map(|&index| note_number(index));
        each_link_target(text, |link| {
            if let Some(number) = self.resolve_index(from, link, path) {
                if Some(number) != own {
                    notes.push(number);
                }
            } else if let Some(target) = self.resolve_destination(from, link)
                && target != from
            {
                match self.paths.get(&target) {
                    Some(&index) => notes.push(note_number(index)),
                    None => others.push(target),
                }
            }
        });
        notes.sort_unstable();
        notes.dedup();
        others.sort_unstable();
        others.dedup();
    }

    /// A conta de referência dos testes: os alvos de `text` um a um, como caminhos.
    #[cfg(test)]
    fn link_targets_oracle(&self, from: &Path, text: &str) -> std::collections::HashSet<PathBuf> {
        let mut targets = std::collections::HashSet::new();
        for (_, link) in reference_spans(text) {
            if let Some(target) = self.resolve_destination(from, &link)
                && target != from
            {
                targets.insert(target);
            }
        }
        targets
    }

    /// The note at `index` changed text in place (`old` is the previous one). When the backlinks
    /// are already computed, move this note between the targets it stopped and started linking
    /// to; when they are not, the first request computes them from the current notes. The lists
    /// stay in note order, as the full computation leaves them.
    fn update_incoming(&mut self, index: usize, old: &str) {
        if self.incoming.get().is_none() {
            return;
        }
        let note = &self.notes[index];
        let (mut before, mut after) = (Targets::default(), Targets::default());
        self.link_targets(&note.path, old, &mut before);
        self.link_targets(&note.path, &note.text, &mut after);
        let Some(incoming) = self.incoming.get_mut() else {
            return;
        };
        let source = note_number(index);
        for target in &before.notes {
            if after.notes.binary_search(target).is_err()
                && let Some(sources) = incoming.notes.get_mut(*target as usize)
            {
                remove_source(sources, source);
            }
        }
        for target in &before.others {
            if after.others.binary_search(target).is_err()
                && let Some(sources) = incoming.others.get_mut(target)
            {
                remove_source(sources, source);
                if sources.is_empty() {
                    incoming.others.remove(target);
                }
            }
        }
        for target in &after.notes {
            if before.notes.binary_search(target).is_err()
                && let Some(sources) = incoming.notes.get_mut(*target as usize)
            {
                add_source(sources, source);
            }
        }
        for target in after.others {
            if before.others.binary_search(&target).is_err() {
                add_source(incoming.others.entry(target).or_default(), source);
            }
        }
    }

    /// Whether the file at `relative` holds what Rustidian already has for it, as after its own
    /// save, so that the change event it caused needs no work. `saved` is the text an open tab
    /// saved there, for a file not in the index. Files the watcher ignores always hold it.
    /// Anything else (a different text, a file that is gone or unreadable) is `false`.
    pub fn holds_known_text(&self, relative: &Path, saved: Option<&str>) -> bool {
        if is_watch_noise(relative) {
            return true;
        }
        let Some(known) = self.note(relative).map(|note| note.text.as_str()).or(saved) else {
            return false;
        };
        let absolute = self.root.join(relative);
        // Same size first: it spares reading a big file that certainly changed.
        if fs::metadata(&absolute).is_ok_and(|metadata| metadata.len() != known.len() as u64) {
            return false;
        }
        fs::read(&absolute).is_ok_and(|bytes| bytes == known.as_bytes())
    }

    /// The indexed note at `path`, found without scanning the notes.
    pub fn note(&self, path: &Path) -> Option<&Note> {
        self.notes.get(*self.paths.get(path)?)
    }

    /// Re-read the notes at `paths` (vault-relative) after an edit made outside Rustidian and
    /// update only their entries. Returns the paths whose text changed, or `None` when any path
    /// is not an indexed note that is still a readable file: a new, removed, renamed, unreadable
    /// or non-note path needs the full index, and nothing is changed then.
    pub fn refresh_changed(&mut self, paths: &[PathBuf]) -> Option<Vec<PathBuf>> {
        let mut changed = Vec::new();
        for path in paths {
            if is_editor_temporary(path) {
                continue;
            }
            let index = *self.paths.get(path)?;
            let absolute = self.root.join(path);
            let metadata = fs::symlink_metadata(&absolute).ok()?;
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return None;
            }
            // A note that grew past the ceiling needs the full index to leave the index.
            let NoteRead::Text(text) = read_note_limited(&absolute).ok()? else {
                return None;
            };
            if self.notes.get(index)?.text != text {
                changed.push((path.clone(), text));
            }
        }
        let paths = changed.iter().map(|(path, _)| path.clone()).collect();
        for (path, text) in changed {
            self.index_note(path, text);
        }
        Some(paths)
    }

    pub fn duplicate_file(&mut self, from: &Path) -> Result<PathBuf> {
        self.check_hold(from, true)?;
        if is_ignored_path(from) || !(is_text_document(from) || crate::assets::is_image(from)) {
            return Err(
                "Escolha uma nota visível ou uma imagem compatível dentro deste cofre.".into(),
            );
        }
        let source = self.safe_file_path(from, false)?;
        let bytes = fs::read(&source)
            .map_err(|error| format!("Não foi possível ler o arquivo a copiar: {error}"))?;
        let text = is_text_document(from)
            .then(|| {
                std::str::from_utf8(&bytes)
                    .map(str::to_owned)
                    .map_err(|error| error.to_string())
            })
            .transpose()?;
        let stem = from
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or("Nome de arquivo inválido.")?;
        let extension = from
            .extension()
            .and_then(|value| value.to_str())
            .ok_or("Adicione uma extensão ao nome do arquivo antes de copiá-lo.")?;
        let parent = from.parent().unwrap_or(Path::new(""));
        for counter in 1_u64.. {
            let path = parent.join(format!("{stem} {counter}.{extension}"));
            match fs::symlink_metadata(self.root.join(&path)) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let absolute = self.safe_file_path(&path, false)?;
            let prepared = prepare_file(&absolute, &bytes, None)?;
            match prepared.persist_noclobber(&absolute) {
                Ok(_) => {
                    if let Some(text) = text {
                        self.index_note(path.clone(), text);
                    } else {
                        self.revision = new_revision();
                        self.attachments.push(path.clone());
                        self.attachments.sort();
                    }
                    return Ok(path);
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(format!("Não foi possível criar a cópia: {}", error.error));
                }
            }
        }
        Err("Não foi possível achar um nome de cópia livre.".into())
    }

    /// A number that changes whenever `notes`, `folders` or `attachments` change, so a cache of
    /// data derived from them can tell whether it is still current.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn rebuild_lookup(&mut self) {
        // Index changes end here or in `index_note`, so every one of them marks the revision.
        self.revision = new_revision();
        self.paths.clear();
        self.names.clear();
        for (index, note) in self.notes.iter().enumerate() {
            self.paths.insert(note.path.clone(), index);
            if let Some(name) = note.path.file_name().and_then(|name| name.to_str()) {
                self.names.entry(name.into()).or_default().push(index);
            }
        }
        self.incoming.take();
    }

    /// Save a new image without replacing an existing vault entry.
    pub fn import_attachment(&mut self, name: &Path, bytes: &[u8]) -> Result<PathBuf> {
        self.check_hold(name, true)?;
        if name.components().count() != 1
            || !matches!(name.components().next(), Some(Component::Normal(_)))
            || is_ignored_path(name)
            || !crate::assets::is_image(name)
        {
            return Err("Escolha um arquivo de imagem compatível.".into());
        }
        let stem = name
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Nome de imagem inválido.")?;
        let extension = name
            .extension()
            .and_then(|s| s.to_str())
            .ok_or("Invalid image extension.")?;
        for number in 0.. {
            let relative = if number == 0 {
                name.to_path_buf()
            } else {
                PathBuf::from(format!("{stem} {number}.{extension}"))
            };
            let absolute = self.root.join(&relative);
            match fs::symlink_metadata(&absolute) {
                Ok(_) => continue,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("Não foi possível acessar o anexo: {error}")),
            }
            let absolute = self.safe_file_path(&relative, false)?;
            let temporary = prepare_file(&absolute, bytes, None)?;
            match temporary.persist_noclobber(&absolute) {
                Ok(_) => {
                    self.index_note(relative.clone(), String::new());
                    return Ok(relative);
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("Não foi possível salvar o anexo: {error}")),
            }
        }
        Err("Não foi possível achar um nome de imagem livre.".into())
    }

    pub fn query(&self, query: &str) -> Result<Vec<&Note>> {
        let timer = crate::perf::start();
        let query = crate::query::Query::parse(query)?;
        let found = self
            .notes
            .iter()
            .filter(|note| query.matches(note))
            .collect();
        timer.finish("buscar", || Some(self.perf_size()));
        Ok(found)
    }

    pub fn resolve(&self, from: &Path, target: &str) -> Option<PathBuf> {
        resolve_note(
            from,
            target,
            |path| {
                self.paths.contains_key(path)
                    || (!is_markdown(path)
                        && is_text_document(path)
                        && self.safe_path(path, false).is_ok_and(|path| path.is_file()))
            },
            |name| {
                let matching = self.names.get(name)?;
                (matching.len() == 1).then(|| self.notes[matching[0]].path.clone())
            },
        )
        // Só depois das notas: um desenho puro com o nome pedido.
        .or_else(|| resolve_drawing(from, target, self.attachments.iter()))
    }

    /// Existing attachments and files outside the vault belong to the desktop file handler.
    /// Resolving them must not create notes, change the vault, or follow a symlink escape.
    pub fn external_file_uri(&self, from: &Path, target: &str) -> Option<String> {
        let file = self.external_file(from, target)?;
        Some(crate::paths::file_uri(&file))
    }

    /// A file a link names that the vault does not own: outside the root, or inside it but
    /// not a note or image.
    pub fn external_file(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = crate::paths::decode(target.split('|').next()?.split('#').next()?.trim())?;
        let candidate = self
            .root
            .join(from.parent().unwrap_or(Path::new("")))
            .join(target);
        let mut lexical = PathBuf::new();
        for part in candidate.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !lexical.pop() {
                        return None;
                    }
                }
                part => lexical.push(part.as_os_str()),
            }
        }
        let file = lexical.canonicalize().ok()?;
        if !file.is_file() {
            return None;
        }
        let root = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        if file.starts_with(&root)
            && (is_text_document(&file)
                || crate::assets::is_image(&file)
                || crate::excalidraw::nome_de_desenho_puro(&file))
        {
            return None;
        }
        Some(file)
    }

    pub fn open_link(&mut self, from: &Path, target: &str) -> Result<Document> {
        if let Some(path) = self.resolve_destination(from, target) {
            return self.open_document(&path);
        }
        let target = target
            .split('|')
            .next()
            .unwrap_or("")
            .split('#')
            .next()
            .unwrap_or("")
            .trim();
        let mut path = PathBuf::from(target);
        if target.is_empty()
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err("Use o nome de uma nota deste cofre.".into());
        }
        if !is_markdown(&path) {
            let decoded = crate::paths::decode(target).unwrap_or_else(|| target.to_owned());
            if crate::assets::is_image(Path::new(&decoded)) {
                return Err("Esta imagem não existe no cofre.".into());
            }
            if self.root.join(&path).is_file() {
                return Err("Este link aponta para um anexo, não para uma nota Markdown.".into());
            }
            let mut name = path.into_os_string();
            name.push(".md");
            path = PathBuf::from(name);
        }
        if self
            .notes
            .iter()
            .filter(|note| note.path.file_name() == path.file_name())
            .count()
            > 1
        {
            return Err(
                "Várias notas têm este nome. Use o caminho completo a partir do cofre.".into(),
            );
        }
        let mut document = Document::new(path);
        document.text = format!("# {}\n\n", document.title());
        self.save(&mut document)?;
        Ok(document)
    }

    /// Each actual linked mention, using open drafts instead of their saved copies.
    pub fn backlink_mentions(&self, path: &Path, open: &[(&Path, &str)]) -> Vec<LinkedMention> {
        let mut sources: HashMap<PathBuf, &str> = self
            .backlinks(path)
            .into_iter()
            .map(|note| (note.path.clone(), note.text.as_str()))
            .collect();
        for &(from, text) in open {
            if from != path && !from.as_os_str().is_empty() {
                sources.insert(from.to_owned(), text);
            }
        }
        let mut mentions = Vec::new();
        for (from, text) in sources {
            if from == path {
                continue;
            }
            for (range, target) in reference_spans(text) {
                if self.resolve_destination(&from, &target).as_deref() != Some(path) {
                    continue;
                }
                mentions.push(LinkedMention::at(&from, text, range));
            }
        }
        mentions.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.range.start.cmp(&b.range.start))
        });
        mentions
    }

    /// Plain-text mentions of `path`'s title or aliases in other notes, outside their links,
    /// using open drafts instead of their saved copies. `link` holds the matched text. At most
    /// `UNLINKED_LIMIT` mentions, so a common name cannot flood the panel.
    pub fn unlinked_mentions(&self, path: &Path, open: &[(&Path, &str)]) -> Vec<LinkedMention> {
        let mut names = vec![file_title(path)];
        if let Some(note) = self
            .paths
            .get(path)
            .and_then(|&index| self.notes.get(index))
        {
            names.extend(note.aliases.iter().cloned());
        }
        let mut sources: std::collections::BTreeMap<PathBuf, &str> = self
            .notes
            .iter()
            .map(|note| (note.path.clone(), note.text.as_str()))
            .collect();
        for &(from, text) in open {
            if !from.as_os_str().is_empty() && sources.contains_key(from) {
                sources.insert(from.to_owned(), text);
            }
        }
        let needles: Vec<String> = names
            .iter()
            .map(|name| crate::unlinked::lower_same_len(name.trim()))
            .filter(|name| !name.is_empty())
            .collect();
        let mut mentions = Vec::new();
        for (from, text) in sources {
            // Sem o nome no texto não há menção, e nada a analisar.
            if from == path || !may_mention(text, &needles) {
                continue;
            }
            #[cfg(test)]
            MENTION_PARSES.with(|count| count.set(count.get() + 1));
            let (references, definitions) = reference_parse(text);
            let links: Vec<_> = references
                .into_iter()
                .map(|link| link.range)
                .chain(definitions)
                .collect();
            for range in crate::unlinked::spans(text, &names, &links) {
                mentions.push(LinkedMention::at(&from, text, range));
                if mentions.len() >= UNLINKED_LIMIT {
                    return mentions;
                }
            }
        }
        mentions
    }

    /// The wikilink target `from` would use for `path`: its name when that resolves to it,
    /// else its vault path, both as `wiki_destination` writes them.
    pub fn link_target(&self, from: &Path, path: &Path) -> String {
        let name = crate::paths::wiki_destination(Path::new(path.file_name().unwrap_or_default()));
        if self.resolve(from, &name).as_deref() == Some(path) {
            return name;
        }
        crate::paths::wiki_destination(path)
    }

    /// The notes `text`, as the text of the note at `from`, links to, as targets a reader can
    /// follow, in order: wikilinks as written, and Markdown links to notes (`[a](b.md#c)`,
    /// `[a](<b c.md>)`, `[a](b%20c.md)`) decoded, with their `#section`, as `target|label`
    /// where the label is the note name (`b#c`), the way a wikilink alias is. Left out: external
    /// URLs, images, links to the note itself (`[a](#c)`), links in code, and targets that are
    /// not a `.md` note nor resolve to one.
    pub fn outgoing_links(&self, from: &Path, text: &str) -> Vec<String> {
        let mut targets = Vec::new();
        for link in reference_parse(text).0 {
            match link.kind {
                LinkKind::Wiki => targets.push(link.target),
                LinkKind::Image => {}
                LinkKind::Markdown => {
                    let target = link.target.trim();
                    let name = target.split('#').next().unwrap_or("");
                    if name.is_empty() || is_external_target(target) {
                        continue;
                    }
                    let decoded = crate::paths::decode(target).unwrap_or_else(|| target.to_owned());
                    let is_note = is_markdown(Path::new(decoded.split('#').next().unwrap_or("")))
                        || self
                            .resolve(from, target)
                            .is_some_and(|path| is_markdown(&path));
                    if is_note {
                        // `target|label`, like a wikilink alias: the panel shows the label.
                        let (path, section) = decoded
                            .split_once('#')
                            .map_or((decoded.as_str(), None), |(path, section)| {
                                (path, Some(section))
                            });
                        let mut label = file_title(Path::new(path));
                        if let Some(section) = section {
                            label.push('#');
                            label.push_str(section);
                        }
                        targets.push(format!("{decoded}|{label}"));
                    }
                }
            }
        }
        targets
    }

    /// Para cada alvo, as notas (por índice, em ordem) que têm link para ele. Uma linha só: repartir
    /// a extração entre várias deixava a primeira consulta mais rápida, mas subia a memória de pico
    /// acima da do original (alocações de várias linhas ao mesmo tempo).
    fn incoming_links(&self) -> Incoming {
        let mut incoming = Incoming {
            notes: vec![Vec::new(); self.notes.len()],
            others: HashMap::new(),
        };
        let mut targets = Targets::default();
        for (index, note) in self.notes.iter().enumerate() {
            self.link_targets(&note.path, &note.text, &mut targets);
            let source = note_number(index);
            for &target in &targets.notes {
                incoming.notes[target as usize].push(source);
            }
            for target in targets.others.drain(..) {
                incoming.others.entry(target).or_default().push(source);
            }
        }
        incoming
    }

    pub fn backlinks(&self, path: &Path) -> Vec<&Note> {
        let incoming = self.incoming.get_or_init(|| self.incoming_links());
        let sources = match self.paths.get(path) {
            Some(&index) => incoming.notes.get(index),
            None => incoming.others.get(path),
        };
        sources
            .into_iter()
            .flatten()
            .map(|&source| &self.notes[source as usize])
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    /// Notes `unlinked_mentions` parsed on this thread (a cost counter).
    static MENTION_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether `unlinked::spans` can find anything in `text`: every hit is one of `needles` (already
/// lowered by `lower_same_len`) inside a line of `text` lowered the same way, char by char.
fn may_mention(text: &str, needles: &[String]) -> bool {
    let lower = if text.is_ascii() {
        text.to_ascii_lowercase()
    } else {
        crate::unlinked::lower_same_len(text)
    };
    needles.iter().any(|needle| lower.contains(needle.as_str()))
}

/// O número de uma nota no índice de backlinks.
fn note_number(index: usize) -> u32 {
    u32::try_from(index).expect("um cofre com mais de u32::MAX notas não cabe na memória")
}

/// Um nome que o atalho dos backlinks resolve sozinho: sem pasta, extensão, `%` nem `:`, e que
/// não é um dos que `is_text_document` aceita sem extensão.
fn is_simple_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', '.', '%', ':'])
        && !["makefile", "dockerfile", "justfile", "license"]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
}

fn add_source(sources: &mut Vec<u32>, source: u32) {
    if let Err(at) = sources.binary_search(&source) {
        sources.insert(at, source);
    }
}

fn remove_source(sources: &mut Vec<u32>, source: u32) {
    if let Ok(at) = sources.binary_search(&source) {
        sources.remove(at);
    }
}

/// The rules a link finds a note by, over any index of notes: `Vault::resolve` asks the one on
/// disk, a rename plan the one the vault is going to have. `exists` says whether a path is there;
/// `unique` gives the only note with a file name, or `None` when there is none or more than one.
pub(crate) fn resolve_note(
    from: &Path,
    target: &str,
    exists: impl Fn(&Path) -> bool,
    unique: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let target = target.split('|').next()?.split('#').next()?.trim();
    if target.is_empty() {
        return Some(from.to_owned());
    }
    let find = |target: &str| -> Option<PathBuf> {
        let target = if is_text_document(Path::new(target)) {
            PathBuf::from(target)
        } else {
            crate::paths::markdown_name(Path::new(target))
        };
        let sibling =
            crate::paths::normalise(&from.parent().unwrap_or(Path::new("")).join(&target));
        if let Some(sibling) = sibling
            && exists(&sibling)
        {
            return Some(sibling);
        }
        if let Some(root) = crate::paths::normalise(&target)
            && exists(&root)
        {
            return Some(root);
        }
        if target.components().count() != 1 {
            return None;
        }
        unique(target.file_name()?.to_str()?)
    };
    find(target).or_else(|| {
        crate::paths::decode(target)
            .filter(|decoded| decoded != target)
            .and_then(|decoded| find(&decoded))
    })
}

/// A save of an existing note: `Vault::prepare_save`, `write`, then `Vault::commit_save`.
pub struct PendingSave {
    pub path: PathBuf,
    pub text: String,
    absolute: PathBuf,
    original: String,
}

impl PendingSave {
    /// The saved text the write expects to replace.
    pub fn original(&self) -> &str {
        &self.original
    }

    /// Atomically replaces the note, keeping its permissions, unless it no longer
    /// holds the text it was loaded or last saved with.
    pub fn write(&self) -> Result<()> {
        let timer = crate::perf::start();
        let result = self.write_unmeasured();
        timer.finish("gravar_nota", || None);
        result
    }

    fn write_unmeasured(&self) -> Result<()> {
        // The sync cycle and the editor take turns on the vault's files (see `sync::gate`).
        let _gate = crate::sync::gate::global().hold();
        let current = fs::read_to_string(&self.absolute).map_err(|e| {
            format!(
                "A nota foi removida ou não pode ser lida. Suas alterações continuam abertas: {e}"
            )
        })?;
        if current != self.original {
            return Err("Esta nota mudou fora do Rustidian. Salve suas edições em uma nova nota ou mantenha-as aqui enquanto confere a versão do disco. Nada foi sobrescrito.".into());
        }
        let permissions = fs::metadata(&self.absolute)
            .map_err(|e| e.to_string())?
            .permissions();
        let temporary = prepare_file(&self.absolute, self.text.as_bytes(), Some(permissions))?;
        // Recheck after writing the temporary file to catch changes during a long write.
        if fs::read_to_string(&self.absolute).ok().as_ref() != Some(&self.original) {
            return Err(
                "Esta nota mudou fora do Rustidian durante o salvamento. Nada foi sobrescrito."
                    .into(),
            );
        }
        temporary.persist(&self.absolute).map_err(|e| {
            // Qual nota e o que houve com o texto vêm antes do motivo cru do sistema.
            let nome = self
                .absolute
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!(
                "Não deu para salvar “{nome}”; suas alterações continuam abertas aqui. \
                     Motivo: {}",
                e.error
            )
        })?;
        Ok(())
    }
}

fn prepare_file(
    absolute: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<NamedTempFile> {
    let parent = absolute.parent().ok_or("Caminho de nota inválido")?;
    // Um nome que a sync reconhece e nunca publica (ver `nota_sync::caminhos`).
    let mut temporary = tempfile::Builder::new()
        .prefix(".nota-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|e| format!("Não foi possível preparar o salvamento: {e}"))?;
    temporary
        .write_all(bytes)
        .map_err(|e| format!("Não foi possível gravar a nota: {e}"))?;
    if let Some(permissions) = permissions {
        temporary
            .as_file()
            .set_permissions(permissions)
            .map_err(|e| e.to_string())?;
    }
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| format!("Não foi possível gravar a nota no disco: {e}"))?;
    Ok(temporary)
}

/// O `.excalidraw` puro que o link nomeia, como as imagens: ao lado de quem o escreve, a partir
/// da raiz ou, só pelo nome, onde estiver no cofre, se for o único. Maiúsculas não contam; quem
/// está escrito igual vem primeiro.
pub(crate) fn resolve_drawing<'a>(
    from: &Path,
    target: &str,
    files: impl Iterator<Item = &'a PathBuf>,
) -> Option<PathBuf> {
    let written = target.split('|').next()?.split('#').next()?.trim();
    let decoded = crate::paths::decode(written).unwrap_or_else(|| written.to_owned());
    let name = Path::new(&decoded);
    if name.is_absolute() || !crate::excalidraw::nome_de_desenho_puro(name) {
        return None;
    }
    let sibling = crate::paths::normalise(&from.parent().unwrap_or(Path::new("")).join(name));
    let places: Vec<PathBuf> = [sibling, crate::paths::normalise(name)]
        .into_iter()
        .flatten()
        .collect();
    let drawings: Vec<&PathBuf> = files
        .filter(|path| crate::excalidraw::nome_de_desenho_puro(path))
        .collect();
    let lower = |path: &Path| path.to_string_lossy().to_lowercase().replace('\\', "/");
    let written_as = |exact: bool, a: &Path, b: &Path| {
        if exact { a == b } else { lower(a) == lower(b) }
    };
    // O único desenho que serve; vários com o mesmo nome não dizem qual é.
    let only = |serves: &dyn Fn(&Path) -> bool| -> Option<Option<PathBuf>> {
        let mut matches = drawings.iter().filter(|path| serves(path));
        let first = matches.next()?;
        Some(matches.next().is_none().then(|| (*first).clone()))
    };
    for exact in [true, false] {
        for place in &places {
            if let Some(found) = only(&|path| written_as(exact, path, place)) {
                return found;
            }
        }
    }
    if name.components().count() != 1 {
        return None;
    }
    [true, false].into_iter().find_map(|exact| {
        only(&|path| {
            path.file_name()
                .is_some_and(|file| written_as(exact, Path::new(file), name))
        })
    })?
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

pub fn is_text_document(path: &Path) -> bool {
    if let Some(name) = path.file_name().and_then(|name| name.to_str())
        && [
            "makefile",
            "dockerfile",
            "cmakelists.txt",
            "justfile",
            "license",
        ]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return true;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "md" | "txt"
                    | "canvas"
                    | "rs"
                    | "py"
                    | "pyw"
                    | "js"
                    | "mjs"
                    | "cjs"
                    | "jsx"
                    | "ts"
                    | "tsx"
                    | "c"
                    | "h"
                    | "cpp"
                    | "cc"
                    | "cxx"
                    | "hpp"
                    | "hxx"
                    | "cs"
                    | "java"
                    | "kt"
                    | "kts"
                    | "go"
                    | "rb"
                    | "php"
                    | "swift"
                    | "m"
                    | "mm"
                    | "scala"
                    | "clj"
                    | "cljs"
                    | "ex"
                    | "exs"
                    | "erl"
                    | "hrl"
                    | "hs"
                    | "lua"
                    | "r"
                    | "jl"
                    | "pl"
                    | "pm"
                    | "ps1"
                    | "psm1"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "fish"
                    | "bat"
                    | "cmd"
                    | "html"
                    | "htm"
                    | "css"
                    | "scss"
                    | "sass"
                    | "less"
                    | "xml"
                    | "xsl"
                    | "xsd"
                    | "json"
                    | "jsonc"
                    | "toml"
                    | "yaml"
                    | "yml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "properties"
                    | "env"
                    | "sql"
                    | "graphql"
                    | "gql"
                    | "proto"
                    | "tex"
                    | "bib"
                    | "rst"
                    | "adoc"
                    | "log"
                    | "csv"
                    | "tsv"
                    | "nix"
                    | "zig"
                    | "v"
                    | "sv"
                    | "vhd"
                    | "vhdl"
                    | "svelte"
                    | "vue"
                    | "elm"
                    | "dart"
                    | "ipynb"
            )
        })
}

pub fn file_title(path: &Path) -> String {
    (if is_markdown(path) {
        path.file_stem()
    } else {
        path.file_name()
    })
    .unwrap_or_default()
    .to_string_lossy()
    .into_owned()
}

pub(crate) fn prose_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut fence: Option<(char, usize)> = None;
    text.lines().filter(move |line| {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().unwrap_or(' ');
        let count = trimmed.chars().take_while(|c| *c == marker).count();
        if matches!(marker, '`' | '~') && count >= 3 {
            match fence {
                None => fence = Some((marker, count)),
                Some((open, width)) if marker == open && count >= width => fence = None,
                _ => {}
            }
            return false;
        }
        fence.is_none()
    })
}

/// The byte ranges of `text` that are code (inline, fenced or indented, inside quotes, callouts
/// and lists too), in order and never overlapping. Nothing in them is a link. The front matter is
/// not Markdown and is never code.
pub(crate) fn code_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    // Without any of these there is no code, and no parse to pay for.
    if !(text.contains('`') || text.contains("~~~") || text.contains("    ") || text.contains('\t'))
    {
        return Vec::new();
    }
    let body = crate::metadata::frontmatter(text)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    Parser::new_ext(
        &text[body..],
        Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_MATH,
    )
    .into_offset_iter()
    .filter_map(|(event, range)| {
        matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_)))
            .then(|| body + range.start..body + range.end)
    })
    .collect()
}

/// What a link in a note is written as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkKind {
    /// `[[note]]` and `![[note]]`.
    Wiki,
    /// `[text](note.md)`, `[text][ref]`, `<https://...>`.
    Markdown,
    /// `![alt](file)`.
    Image,
}

struct Reference {
    range: std::ops::Range<usize>,
    target: String,
    kind: LinkKind,
}

fn reference_spans(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    reference_parse(text)
        .0
        .into_iter()
        .map(|link| (link.range, link.target))
        .collect()
}

/// A Markdown link or image is written inline (`](`), by a label that some `[label]:` defines, or
/// between `<` and `>`.
pub(crate) fn may_hold_markdown_links(text: &str) -> bool {
    text.contains("](") || text.contains("]:") || text.contains('<')
}

/// O alvo de cada link de `text`, como `resolve_destination` o recebe.
fn each_link_target(text: &str, mut found: impl FnMut(&str)) {
    if may_hold_markdown_links(text) {
        for (_, target) in reference_spans(text) {
            found(&target);
        }
    } else if text.contains("[[") {
        // Só wiki-links: sem o parse de Markdown e, fora o `\|`, sem criar texto.
        each_wiki_in(text, &code_ranges(text), &math_spans(text), |_, target| {
            // Numa tabela o separador do apelido vem escapado: [[Nota\|Nome]].
            if target.contains("\\|") {
                found(&target.replace("\\|", "|"));
            } else {
                found(target);
            }
        });
    }
}

/// Every link of `text`, wiki and Markdown, in order, outside code, math and front matter; and
/// the ranges of the `[label]: destination` definitions that Markdown links by label use.
fn reference_parse(text: &str) -> (Vec<Reference>, Vec<std::ops::Range<usize>>) {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let maths = math_spans(text);
    let mut links: Vec<Reference> = wiki_spans_outside(text, &maths)
        .into_iter()
        .map(|(range, target)| Reference {
            range,
            target,
            kind: LinkKind::Wiki,
        })
        .collect();
    let wiki_count = links.len();
    let mut definitions = Vec::new();
    // Without what writes a Markdown link there is no second parse to pay for: in a vault of
    // wikilinks, building the backlinks was mostly this.
    if may_hold_markdown_links(text) {
        let body = crate::metadata::frontmatter(text)
            .ok()
            .flatten()
            .map_or(0, |properties| properties.range.end);
        let parser = Parser::new_ext(
            &text[body..],
            Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES,
        );
        definitions = parser
            .reference_definitions()
            .iter()
            .map(|(_, definition)| body + definition.span.start..body + definition.span.end)
            .collect();
        for (event, range) in parser.into_offset_iter() {
            let (dest_url, kind) = match event {
                Event::Start(Tag::Link { dest_url, .. }) => (dest_url, LinkKind::Markdown),
                Event::Start(Tag::Image { dest_url, .. }) => (dest_url, LinkKind::Image),
                _ => continue,
            };
            let range = body + range.start..body + range.end;
            if maths
                .iter()
                .any(|math| math.range.start < range.end && math.range.end > range.start)
                || links[..wiki_count]
                    .iter()
                    .any(|wiki| wiki.range.start < range.end && wiki.range.end > range.start)
            {
                continue;
            }
            links.push(Reference {
                range,
                target: dest_url.into_string(),
                kind,
            });
        }
    }
    links.sort_by_key(|link| (link.range.start, link.range.end));
    (links, definitions)
}

/// Whether `target` names something outside the vault: `https:`, `mailto:`, `obsidian:`...
fn is_external_target(target: &str) -> bool {
    let target = target.trim();
    target.starts_with("//")
        || target.split_once(':').is_some_and(|(scheme, _)| {
            scheme
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && scheme
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'+' | b'-' | b'.'))
        })
}

pub fn wiki_spans(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    wiki_spans_outside(text, &math_spans(text))
}

/// `math::spans` sem o parse quando não pode haver fórmula: toda fórmula se escreve com `$`.
fn math_spans(text: &str) -> Vec<crate::math::Span> {
    if text.contains('$') {
        crate::math::spans(text)
    } else {
        Vec::new()
    }
}

/// `wiki_spans` for a caller that already parsed `text`'s math.
pub fn wiki_spans_outside(
    text: &str,
    maths: &[crate::math::Span],
) -> Vec<(std::ops::Range<usize>, String)> {
    if !text.contains("[[") {
        return Vec::new();
    }
    wiki_spans_in(text, &code_ranges(text), maths)
}

/// `wiki_spans_outside` for a caller that already knows where `text`'s code is.
pub(crate) fn wiki_spans_in(
    text: &str,
    code: &[std::ops::Range<usize>],
    maths: &[crate::math::Span],
) -> Vec<(std::ops::Range<usize>, String)> {
    let mut links = Vec::new();
    each_wiki_in(text, code, maths, |range, target| {
        // Markdown tables escape the alias separator: [[Note\|Label]].
        links.push((range, target.replace("\\|", "|")));
    });
    links
}

/// Chama `found(faixa, alvo)` para cada wiki-link de `text`, em ordem, sem criar texto. O alvo é o
/// escrito na nota, já aparado: o `\|` de uma tabela ainda não foi trocado por `|`.
pub(crate) fn each_wiki_in(
    text: &str,
    code: &[std::ops::Range<usize>],
    maths: &[crate::math::Span],
    mut found: impl FnMut(std::ops::Range<usize>, &str),
) {
    // Where the code around `at` ends, if `at` is in code.
    let code_end = |at: usize| {
        code.get(code.partition_point(|range| range.end <= at))
            .filter(|range| range.start <= at)
            .map(|range| range.end)
    };
    for line in text.lines() {
        // A link starts and ends on one line: most lines have none.
        if !line.contains("[[") {
            continue;
        }
        let offset = line.as_ptr() as usize - text.as_ptr() as usize;
        let bytes = line.as_bytes();
        let mut cursor = 0;
        while cursor < bytes.len() {
            // Only `[` and `\` start anything: go straight to the next one.
            let Some(skipped) = bytes[cursor..]
                .iter()
                .position(|&byte| byte == b'[' || byte == b'\\')
            else {
                break;
            };
            cursor += skipped;
            if let Some(end) = code_end(offset + cursor) {
                cursor = end - offset;
                continue;
            }
            if bytes[cursor] == b'\\' {
                cursor += 2;
                continue;
            }
            if bytes[cursor] == b'['
                && line[cursor..].starts_with("[[")
                && let Some(end) = line[cursor + 2..].find("]]")
            {
                let end = cursor + 2 + end;
                // A `]]` that is inside code does not close the link.
                let closes_in_code = code
                    [code.partition_point(|range| range.end <= offset + cursor)..]
                    .iter()
                    .take_while(|range| range.start < offset + end + 2)
                    .any(|range| range.end > offset + end);
                if closes_in_code {
                    cursor += 2;
                    continue;
                }
                let target = line[cursor + 2..end].trim();
                if !target.is_empty()
                    && !maths.iter().any(|math| {
                        math.range.start < offset + end + 2 && math.range.end > offset + cursor
                    })
                {
                    found(offset + cursor..offset + end + 2, target);
                }
                cursor = end + 2;
                continue;
            }
            cursor += 1;
        }
    }
}

pub fn wiki_links(text: &str) -> Vec<String> {
    wiki_spans(text)
        .into_iter()
        .map(|(_, target)| target)
        .collect()
}

#[cfg(test)]
mod parallel_open_tests {
    use super::{IndexPhoto, PARALLEL_READS, Vault};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_vault_read_by_several_threads_is_the_same_vault() {
        let folder = tempfile::tempdir().unwrap();
        let count = PARALLEL_READS * 3;
        for i in 0..count {
            std::fs::write(
                folder.path().join(format!("Note {i:04}.md")),
                format!("# Note {i:04}\n\n#tag{i}\n"),
            )
            .unwrap();
        }
        std::fs::write(folder.path().join("Broken.md"), [0xff, 0xfe, 0xfd]).unwrap();
        let vault = Vault::open_with_photo(folder.path(), IndexPhoto::Off).unwrap();
        assert_eq!(vault.photo.read, count);
        assert_eq!(vault.notes.len(), count);
        for (i, note) in vault.notes.iter().enumerate() {
            assert_eq!(note.path.to_str().unwrap(), format!("Note {i:04}.md"));
            assert_eq!(note.text, format!("# Note {i:04}\n\n#tag{i}\n"));
            assert_eq!(note.tags, [format!("tag{i}")]);
        }
        assert_eq!(vault.warnings.len(), 1);
        assert!(vault.warnings[0].contains("Broken.md"));

        // A cancellation asked in the middle of the reading still cancels.
        for after in [0, count / 2, count + 10] {
            let asked = AtomicUsize::new(0);
            let opened = Vault::open_cancellable(folder.path(), || {
                asked.fetch_add(1, Ordering::Relaxed) >= after
            });
            // Past the walk and the notes the calling thread reads, nobody may ask again.
            if asked.load(Ordering::Relaxed) > after {
                assert_eq!(opened.err().as_deref(), Some("Abertura cancelada."));
            }
        }
    }
}

#[cfg(test)]
mod guest_tests {
    use super::*;

    /// Um cofre novo (releitura) só guarda os convidados que ainda têm aba aberta.
    #[test]
    fn keep_guests_keeps_only_guests_with_an_open_tab() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("Home.md"), "# Home\n").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let open = elsewhere.path().join("Open.md");
        let closed = elsewhere.path().join("Closed.md");
        fs::write(&open, "open\n").unwrap();
        fs::write(&closed, "closed\n").unwrap();
        let mut old = Vault::open(home.path()).unwrap();
        let open = old.open_guest(&open).unwrap().path;
        let closed = old.open_guest(&closed).unwrap().path;

        let mut fresh = Vault::open(home.path()).unwrap();
        assert!(!fresh.is_guest(&open), "a new index starts without guests");
        fresh.keep_guests(&old, |path| path == open);

        assert!(fresh.is_guest(&open));
        assert!(!fresh.is_guest(&closed), "no tab, no need to stay");
        let mut document = fresh.read(&open).unwrap();
        document.text = "typed after the re-scan\n".into();
        fresh.save(&mut document).unwrap();
        assert_eq!(
            fs::read_to_string(&open).unwrap(),
            "typed after the re-scan\n"
        );
    }
}

#[cfg(test)]
mod markdown_link_tests {
    use super::*;

    #[test]
    fn a_text_the_shortcut_skips_has_no_markdown_link_to_find() {
        use pulldown_cmark::{Event, Options, Parser, Tag};
        const PIECES: [&str; 26] = [
            "[", "]", "(", ")", ":", "!", "<", ">", "a", "b.md", " ", "    ", "\t", "\n", "\n\n",
            "- ", "> ", "`", "\\", "^", "http:", "@", "|", "#", "\"", "[[",
        ];
        let mut rng = fastrand::Rng::with_seed(27);
        let mut skipped = 0;
        for _ in 0..200_000 {
            let text: String = (0..rng.usize(..14))
                .map(|_| PIECES[rng.usize(..PIECES.len())])
                .collect();
            if may_hold_markdown_links(&text) {
                continue;
            }
            skipped += 1;
            let parser = Parser::new_ext(
                &text,
                Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES,
            );
            assert_eq!(parser.reference_definitions().iter().count(), 0, "{text:?}");
            assert!(
                !parser.into_iter().any(|event| matches!(
                    event,
                    Event::Start(Tag::Link { .. } | Tag::Image { .. })
                )),
                "{text:?}"
            );
        }
        assert!(skipped > 10_000, "{skipped}");
    }

    fn kinds(text: &str) -> Vec<(&str, bool)> {
        reference_parse(text)
            .0
            .into_iter()
            .map(|link| (&text[link.range], link.kind == LinkKind::Image))
            .collect()
    }

    #[test]
    fn reference_parse_reads_wiki_markdown_and_image_links_but_not_code() {
        let text = "[a](Nota.md) ![b](x.png) [[Wiki]] `[c](Nota.md)`\n\n```\n[d](Nota.md)\n```\n";
        assert_eq!(
            kinds(text),
            [
                ("[a](Nota.md)", false),
                ("![b](x.png)", true),
                ("[[Wiki]]", false)
            ]
        );
    }

    #[test]
    fn wiki_links_in_any_kind_of_code_are_not_links() {
        let text = "> [!note]\n> ~~~\n> [[Quoted fence]]\n> ~~~\n\n    [[Indented]]\n\n`[[Inline]]` and `two\n[[Lines]]` then [[Real]]\n\n- item\n\n  ```\n  [[In a list]]\n  ```\n\n- outer\n    - [[Nested item]]\n\n[[With `code` inside]] [[Broken `]]` end\n";
        assert_eq!(
            wiki_links(text),
            ["Real", "Nested item", "With `code` inside"]
        );
    }

    #[test]
    fn front_matter_links_stay_links_and_footnote_text_is_not_code() {
        let text = "---\nrelated:\n\n    - \"[[Property]]\"\n---\nText[^1]\n\n[^1]: note\n\n    [[Footnote]]\n";
        assert_eq!(wiki_links(text), ["Property", "Footnote"]);
    }

    #[test]
    fn link_target_writes_names_that_resolve_back() {
        let home = tempfile::tempdir().unwrap();
        for name in ["Reunião [2026].md", "Node.js.md", "Plano.md"] {
            fs::write(home.path().join(name), "").unwrap();
        }
        let vault = Vault::open(home.path()).unwrap();
        let from = Path::new("Home.md");
        for (name, target) in [
            ("Reunião [2026].md", "Reunião [2026].md"),
            ("Node.js.md", "Node.js.md"),
            ("Plano.md", "Plano"),
        ] {
            let written = vault.link_target(from, Path::new(name));
            assert_eq!(written, target);
            let parsed = wiki_links(&format!("[[{written}]]"));
            assert_eq!(parsed, [target]);
            assert_eq!(
                vault.resolve(from, &parsed[0]).as_deref(),
                Some(Path::new(name))
            );
        }
    }

    #[test]
    fn reference_parse_keeps_the_destination_unwrapped_and_the_section() {
        let text = "[a](<Nota com espaço.md#Seção>) [b](Nota%20x.md#S)";
        let targets: Vec<_> = reference_parse(text)
            .0
            .into_iter()
            .map(|link| link.target)
            .collect();
        assert_eq!(targets, ["Nota com espaço.md#Seção", "Nota%20x.md#S"]);
    }

    #[test]
    fn reference_parse_reports_label_definitions_apart_from_the_links() {
        let text = "[a][r]\n\n[r]: <Nota x.md> \"t\"\n";
        let (links, definitions) = reference_parse(text);
        assert_eq!(links.len(), 1);
        assert_eq!(definitions.len(), 1);
        assert!(text[definitions[0].clone()].starts_with("[r]: "));
    }

    #[test]
    fn external_targets_are_the_ones_with_a_scheme_or_a_double_slash() {
        for external in [
            "https://a.b/Nota.md",
            "http://a.b",
            "mailto:a@b.c",
            "obsidian://open",
            "//a.b/c.md",
        ] {
            assert!(is_external_target(external), "{external}");
        }
        for local in [
            "Nota.md",
            "../Nota.md#Seção",
            "Pasta/a:b.md",
            "Nota com espaço.md",
        ] {
            assert!(!is_external_target(local), "{local}");
        }
    }

    #[test]
    fn outgoing_links_decode_markdown_targets_and_skip_what_is_not_a_note() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("Nota x.md"), "").unwrap();
        let vault = Vault::open(home.path()).unwrap();
        let text = "[a](Nota%20x.md#S) [b](<Nota x.md>) [c](x.png) ![d](Nota%20x.md) [e](#S) [f](https://a.b/c.md) [[Wiki|alias]]";
        assert_eq!(
            vault.outgoing_links(Path::new("Home.md"), text),
            ["Nota x.md#S|Nota x#S", "Nota x.md|Nota x", "Wiki|alias"]
        );
    }
}

#[cfg(test)]
mod temporario_tests {
    use super::*;

    /// O temporário de uma gravação nunca pode subir como nota na sync.
    #[test]
    fn o_temporario_de_uma_gravacao_tem_nome_que_a_sync_ignora() {
        let cofre = tempfile::tempdir().unwrap();
        let temporario = prepare_file(&cofre.path().join("Nota.md"), b"x", None).unwrap();
        let nome = temporario.path().file_name().unwrap().to_str().unwrap();
        assert!(
            nome.starts_with(".nota-") && nome.ends_with(".tmp"),
            "{nome}"
        );
        assert!(nota_sync::caminhos::eh_ignorado(nome), "{nome}");
    }
}

#[cfg(test)]
mod backlink_tests {
    use super::*;

    /// Equivalência do atalho: texto sem `$` não tem fórmula.
    #[test]
    fn sem_cifrao_nao_ha_formula() {
        const PIECES: [&str; 20] = [
            "\\(", "\\)", "\\[", "\\]", "&dollar;", "&#36;", "`", "```", "\n", "\n\n", " ", "x",
            "^", "_", "{", "}", "<math>", "\\", "[[", "]]",
        ];
        let mut rng = fastrand::Rng::with_seed(36);
        for _ in 0..50_000 {
            let text: String = (0..rng.usize(..12))
                .map(|_| PIECES[rng.usize(..PIECES.len())])
                .collect();
            assert!(!text.contains('$'));
            assert!(crate::math::spans(&text).is_empty(), "{text:?}");
        }
    }

    /// Alvos de todo tipo: os que o atalho resolve e os que ficam com o caminho de hoje.
    const TARGETS: [&str; 35] = [
        "Dobro",
        "Igual",
        "p/Igual",
        "q/Igual",
        "p/q/Igual",
        "../Igual",
        "./Igual",
        "Igual.md",
        " Igual ",
        "Igual\\",
        "C:Igual",
        "Unica",
        "Com espaço",
        "Com%20espa%C3%A7o",
        "Versão 1.5",
        "license",
        "LICENSE",
        "makefile",
        "Dockerfile",
        "Node.js",
        "app.js",
        "lista.txt",
        "Quadro.canvas",
        "Quadro",
        "Desenho.excalidraw",
        "Desenho",
        "a.png",
        "b.png",
        "dup.png",
        "p/q/dup.png",
        "novo.png",
        "depois.png",
        "Quebrado",
        "Só na raiz",
        "Rep 1",
    ];

    fn snippet(rng: &mut fastrand::Rng, target: &str, wiki_only: bool) -> String {
        let encoded = target.replace(' ', "%20");
        // As formas até 10 não têm `](`, `]:` nem `<`: a nota é lida sem o parse de Markdown.
        match rng.usize(..if wiki_only { 11 } else { 16 }) {
            0 => format!("[[{target}]] "),
            1 => format!("[[{target}|apelido]] "),
            2 => format!("[[{target}#Título]] "),
            3 => format!("[[{target}#^bloco|x]] "),
            4 => format!("\n| a | b |\n|---|---|\n| [[{target}\\|apelido]] | x |\n"),
            5 => format!("![[{target}]] "),
            6 => format!("`[[{target}]]` "),
            7 => format!("\n```\n[[{target}]]\n```\n"),
            8 => format!("$[[{target}]]$ "),
            9 => format!("R$ 5 [[{target}]] "),
            10 => "[[#sec]] [[|x]] [[]] ".into(),
            11 => format!("![i]({encoded}) "),
            12 => format!("[x]({encoded}) e [y]({encoded}.md#sec) "),
            13 => format!("\n[r]: {encoded}.md\n\n[a][r]\n"),
            14 => format!("[x](<{target}>) [[{target}]] "),
            _ => format!("<https://exemplo.com/a.md> [[{target}\\|t]] `[x]({encoded})` "),
        }
    }

    /// Um texto qualquer para a nota `own`, com links para os alvos e para as outras notas.
    fn note_text(rng: &mut fastrand::Rng, own: &str, count: usize) -> String {
        let wiki_only = rng.bool();
        let mut text = String::from("# t\n\n");
        for _ in 0..rng.usize(..10) {
            let target = match rng.usize(..10) {
                0..6 => TARGETS[rng.usize(..TARGETS.len())].to_owned(),
                6 => own.to_owned(),
                7 => format!("Nota {:04}", rng.usize(..count)),
                _ => bulk_name(rng.usize(..count)),
            };
            text.push_str(&snippet(rng, &target, wiki_only));
        }
        text
    }

    fn bulk_name(index: usize) -> String {
        match index % 3 {
            0 => format!("p/Nota {index:04}"),
            1 => format!("p/q/Nota {index:04}"),
            _ => format!("Nota {index:04}"),
        }
    }

    /// A conta um a um: para cada alvo, as notas (por índice, em ordem) que o linkam.
    fn oracle(vault: &Vault) -> HashMap<PathBuf, Vec<usize>> {
        let mut expected: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (index, note) in vault.notes.iter().enumerate() {
            for target in vault.link_targets_oracle(&note.path, &note.text) {
                expected.entry(target).or_default().push(index);
            }
        }
        expected
    }

    /// O índice do cofre diz o mesmo que `expected`, para toda nota e todo outro alvo.
    fn assert_same(vault: &Vault, expected: &HashMap<PathBuf, Vec<usize>>) {
        let paths = |target: &Path| -> Vec<PathBuf> {
            expected
                .get(target)
                .into_iter()
                .flatten()
                .map(|&index| vault.notes[index].path.clone())
                .collect()
        };
        let found = |target: &Path| -> Vec<PathBuf> {
            vault
                .backlinks(target)
                .into_iter()
                .map(|source| source.path.clone())
                .collect()
        };
        for target in vault
            .notes
            .iter()
            .map(|note| &note.path)
            .chain(&vault.attachments)
            .chain(expected.keys())
        {
            assert_eq!(found(target), paths(target), "{}", target.display());
        }
        // Nem alvo a mais entre os que não são nota, nem lista fora de ordem.
        let incoming = vault.incoming.get().unwrap();
        assert_eq!(incoming.notes.len(), vault.notes.len());
        for target in incoming.others.keys() {
            assert!(expected.contains_key(target), "{}", target.display());
        }
        for sources in incoming.notes.iter().chain(incoming.others.values()) {
            assert!(sources.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    /// Equivalência: num cofre grande, os backlinks são os da conta de antes, uma nota por vez,
    /// na ordem das notas; na primeira conta, a cada edição e com anexo novo depois dela.
    #[test]
    fn backlinks_repartidos_sao_os_mesmos_que_um_a_um() {
        let folder = tempfile::tempdir().unwrap();
        let count = PARALLEL_READS * 3;
        fs::create_dir_all(folder.path().join("p/q")).unwrap();
        for file in [
            "a.png",
            "p/b.png",
            "dup.png",
            "p/q/dup.png",
            "Quadro.canvas",
            "p/Desenho.excalidraw",
            "app.js",
            "p/lista.txt",
            "p/license",
            "p/q/makefile",
        ] {
            fs::write(folder.path().join(file), "{}").unwrap();
        }
        let mut names: Vec<String> = [
            "Dobro",
            "p/Dobro",
            "p/Igual",
            "p/q/Igual",
            "p/q/Unica",
            "Com espaço",
            "Versão 1.5",
            "license",
            "Dockerfile",
            "Node.js",
            "novo.png",
            "Só na raiz",
        ]
        .map(String::from)
        .into();
        for i in 0..4 {
            names.push(format!("p/Rep {i}"));
            names.push(format!("p/q/Rep {i}"));
        }
        names.extend((0..count).map(bulk_name));
        let mut rng = fastrand::Rng::with_seed(4);
        for name in &names {
            let own = name.rsplit('/').next().unwrap();
            let text = note_text(&mut rng, own, count);
            fs::write(folder.path().join(format!("{name}.md")), text).unwrap();
        }
        let mut vault = Vault::open_with_photo(folder.path(), IndexPhoto::Off).unwrap();
        assert_eq!(vault.notes.len(), names.len());

        // O atalho, quando responde, responde o mesmo que o caminho de hoje.
        let mut buf = String::new();
        let mut answered = 0;
        for note in &vault.notes {
            for target in TARGETS {
                for suffix in ["", "|x", "#y", "#^z|w"] {
                    let target = format!("{target}{suffix}");
                    if let Some(number) = vault.resolve_index(&note.path, &target, &mut buf) {
                        answered += 1;
                        assert_eq!(
                            vault.resolve_destination(&note.path, &target).as_deref(),
                            Some(vault.notes[number as usize].path.as_path()),
                            "{} -> {target}",
                            note.path.display()
                        );
                    }
                }
            }
        }
        assert!(answered > names.len());
        // Nome que existe na raiz e na pasta: primeiro o vizinho, depois a raiz.
        for (from, expected) in [
            ("p/x.md", "p/Dobro.md"),
            ("p/q/y.md", "Dobro.md"),
            ("z.md", "Dobro.md"),
        ] {
            let number = vault.resolve_index(Path::new(from), "Dobro", &mut buf);
            let found = number.map(|number| vault.notes[number as usize].path.as_path());
            assert_eq!(found, Some(Path::new(expected)), "{from}");
        }

        let mut expected = oracle(&vault);
        assert!(expected.len() > count / 2);
        for other in [
            "a.png",
            "p/b.png",
            "dup.png",
            "p/q/dup.png",
            "Quadro.canvas",
            "p/Desenho.excalidraw",
            "app.js",
            "p/lista.txt",
            "p/license",
            "p/q/makefile",
        ] {
            assert!(expected.contains_key(Path::new(other)), "{other}");
        }
        assert_same(&vault, &expected);

        // Anexo novo com o índice pronto: nada é refeito, e cada nota só passa a ver o anexo
        // quando for editada, como antes.
        vault
            .import_attachment(Path::new("novo.png"), b"png")
            .unwrap();
        vault
            .import_attachment(Path::new("depois.png"), b"png")
            .unwrap();
        assert!(vault.incoming.get().is_some());
        assert_same(&vault, &expected);

        for _ in 0..400 {
            let index = rng.usize(..vault.notes.len());
            let path = vault.notes[index].path.clone();
            let old = vault.notes[index].text.clone();
            let own = path.file_stem().unwrap().to_str().unwrap();
            let mut text = note_text(&mut rng, own, count);
            // Metade das edições só acrescenta ao que já estava.
            if rng.bool() {
                text = format!("{old}\n{text}");
            }
            vault.index_note(path.clone(), text);
            assert!(vault.incoming.get().is_some(), "editar não refaz o índice");
            // A atualização de antes: só o que a nota deixou e o que passou a linkar.
            let before = vault.link_targets_oracle(&path, &old);
            let after = vault.link_targets_oracle(&path, &vault.notes[index].text);
            for target in before.difference(&after) {
                if let Some(sources) = expected.get_mut(target) {
                    sources.retain(|&source| source != index);
                    if sources.is_empty() {
                        expected.remove(target);
                    }
                }
            }
            for target in after.difference(&before) {
                let sources = expected.entry(target.clone()).or_default();
                if let Err(at) = sources.binary_search(&index) {
                    sources.insert(at, index);
                }
            }
            assert_same(&vault, &expected);
        }
        assert!(expected.contains_key(Path::new("novo.png")));

        // Nota nova refaz o índice: volta a valer a conta inteira.
        vault.index_note(
            PathBuf::from("Quebrado.md"),
            "[[novo.png]] [[Igual]]".into(),
        );
        assert!(vault.incoming.get().is_none());
        assert_same(&vault, &oracle(&vault));
    }
}

/// A14: o pré-filtro das menções sem link não muda o resultado.
#[cfg(test)]
mod mention_tests {
    use super::*;

    #[test]
    fn um_texto_que_o_filtro_pula_nao_tem_mencao() {
        const PIECES: [&str; 24] = [
            "João",
            "joão",
            "JOÃO",
            "jo",
            "ão",
            "İ",
            "i",
            "Σ",
            "σ",
            "ς",
            "K",
            "\u{212A}",
            " ",
            "_",
            "\n",
            "\r\n",
            "`",
            "[[",
            "]]",
            "$",
            "---\n",
            "Loja Replay",
            "a",
            "é",
        ];
        let mut rng = fastrand::Rng::with_seed(14);
        let mut skipped = 0;
        for _ in 0..100_000 {
            let mut pick = |most: usize| -> String {
                (0..rng.usize(1..most))
                    .map(|_| PIECES[rng.usize(..PIECES.len())])
                    .collect()
            };
            let (name, text) = (pick(3), pick(12));
            let needles = [crate::unlinked::lower_same_len(name.trim())];
            if needles[0].is_empty() || !may_mention(&text, &needles) {
                skipped += 1;
                let found = crate::unlinked::spans(&text, std::slice::from_ref(&name), &[]);
                assert!(found.is_empty(), "{name:?} {text:?}");
            }
        }
        assert!(skipped > 10_000, "{skipped}");
    }

    #[test]
    fn mencoes_iguais_as_de_analisar_todas_as_notas() {
        let folder = tempfile::tempdir().unwrap();
        let notes = [
            (
                "João Silva.md",
                "---\naliases: [Zé, Σοφία]\n---\nEu, João Silva.\n",
            ),
            ("a.md", "Falei com JOÃO SILVA e com o zé ontem.\n"),
            (
                "b.md",
                "[[João Silva]] e [João Silva](Jo%C3%A3o%20Silva.md)\n",
            ),
            ("c.md", "`João Silva`\n```\nzé\n```\n$Zé$\n"),
            ("d.md", "ΣΟΦΊΑ? σοφία, Σοφία.\r\nzézinho\n"),
            ("e.md", "nada aqui\n"),
            ("f.md", "João\nSilva\n"),
            ("g.md", "[r]: <João Silva.md>\n\n[zé][r] e joão silva\n"),
        ];
        for (name, text) in notes {
            fs::write(folder.path().join(name), text).unwrap();
        }
        let vault = Vault::open(folder.path()).unwrap();
        let path = Path::new("João Silva.md");
        let draft = "um rascunho com Zé\n";
        let open = [(Path::new("e.md"), draft)];
        let tuple = |m: &LinkedMention| {
            (
                m.path.clone(),
                m.range.clone(),
                m.line,
                m.before.clone(),
                m.link.clone(),
                m.after.clone(),
            )
        };
        let mut names = vec![file_title(path)];
        names.extend(vault.note(path).unwrap().aliases.clone());
        let mut expected = Vec::new();
        let mut sources: Vec<(&Path, &str)> = vault
            .notes
            .iter()
            .map(|note| (note.path.as_path(), note.text.as_str()))
            .collect();
        sources.sort();
        for (from, mut text) in sources {
            if from == path {
                continue;
            }
            if from == open[0].0 {
                text = draft;
            }
            let (references, definitions) = reference_parse(text);
            let links: Vec<_> = references
                .into_iter()
                .map(|link| link.range)
                .chain(definitions)
                .collect();
            for range in crate::unlinked::spans(text, &names, &links) {
                expected.push(tuple(&LinkedMention::at(from, text, range)));
            }
        }
        assert!(expected.len() >= 6, "{expected:?}");
        MENTION_PARSES.with(|count| count.set(0));
        let found: Vec<_> = vault
            .unlinked_mentions(path, &open)
            .iter()
            .map(tuple)
            .collect();
        assert_eq!(found, expected);
        // `f.md` tem o nome partido em duas linhas: só ele e os sem nome ficam sem análise.
        assert_eq!(MENTION_PARSES.with(std::cell::Cell::get), 6);
    }
}
