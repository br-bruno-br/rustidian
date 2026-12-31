//! Web images that are SVG but whose address does not end in `.svg`, such as README badges
//! (`https://img.shields.io/badge/...`). egui's own SVG loader goes by the extension only, so
//! these failed with a warning sign; this loader goes by the server's type or the bytes.
use eframe::egui::{
    self,
    load::{BytesPoll, ImageLoadResult, ImageLoader, ImagePoll, LoadError, SizeHint},
};
use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, Mutex, OnceLock},
};

/// The biggest SVG drawn, in bytes. Real diagrams and badges are tens of KiB; a Mermaid or
/// Inkscape export with a few embedded images stays under a few MiB. 10 MiB is far above any of
/// them and still parses in well under a second, so a hostile or runaway file from a sync, a
/// third-party vault or the web is cut off before it eats the memory of a reading session.
const MAX_SVG_BYTES: usize = 10 * 1024 * 1024;
/// The longest side drawn, in pixels (also what every GPU takes as a texture).
const MAX_SIDE: f32 = 4096.0;
/// The most pixels drawn: 16 M pixels are 64 MiB of RGBA, and the draw holds two copies of it.
const MAX_PIXELS: f32 = 16_000_000.0;
/// Threads that draw SVGs. Two keep one slow diagram from blocking the badges behind it, and the
/// page never opens more, whatever the number of images in the note.
const WORKERS: usize = 2;

/// SVG options with Rustidian's own fonts, the sans-serif fallback for any family.
pub fn svg_options() -> usvg::Options<'static> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        for bytes in [
            include_bytes!("../assets/fonts/Inter-Regular.otf").as_slice(),
            include_bytes!("../assets/fonts/Inter-Bold.otf").as_slice(),
            include_bytes!("../assets/fonts/NotoSansArabic-Regular.ttf").as_slice(),
        ] {
            fonts.load_font_data(bytes.to_vec());
        }
        fonts.set_sans_serif_family("Inter");
        Arc::new(fonts)
    });
    usvg::Options {
        font_family: "Inter".into(),
        fontdb: Arc::clone(fonts),
        ..Default::default()
    }
}

/// The last gate before the network: asked before every other loader, it refuses any web
/// image the reader has not allowed ("Load images from the internet" is off by default), so
/// no loader below it, not even egui's HTTP one, sees the address.
pub struct RemoteImageGuard;

impl egui::load::BytesLoader for RemoteImageGuard {
    fn id(&self) -> &str {
        egui::generate_loader_id!(RemoteImageGuard)
    }

    fn load(&self, _: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        if rustidian::assets::is_remote(uri) && !rustidian::assets::remote_image_allowed(uri) {
            Err(LoadError::Loading(
                "web image blocked: loading images from the internet is off".into(),
            ))
        } else {
            Err(LoadError::NotSupported)
        }
    }

    fn forget(&self, _: &str) {}

    fn forget_all(&self) {}

    fn byte_size(&self) -> usize {
        0
    }
}

type Entry = Result<Arc<egui::ColorImage>, String>;

enum State {
    /// Queued or being drawn by a worker; the page shows a placeholder until then.
    Drawing,
    Done(Entry),
}

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct PoolState {
    jobs: VecDeque<Job>,
    /// Workers started so far; never more than `WORKERS`.
    spawned: usize,
    /// Workers waiting for a job.
    idle: usize,
    closed: bool,
}

#[derive(Default)]
struct PoolShared {
    state: Mutex<PoolState>,
    wake: Condvar,
}

/// A queue with up to `WORKERS` threads, started when a job finds no idle worker and kept for the
/// next jobs. Dropping the pool lets the workers finish the queue and leave.
#[derive(Default)]
struct Pool {
    shared: Arc<PoolShared>,
}

impl Pool {
    fn submit(&self, job: Job) {
        let mut state = self.shared.state.lock().unwrap();
        state.jobs.push_back(job);
        if state.jobs.len() > state.idle && state.spawned < WORKERS {
            state.spawned += 1;
            drop(state);
            let shared = Arc::clone(&self.shared);
            let started = std::thread::Builder::new()
                .name("svg".into())
                .spawn(move || work(&shared));
            if started.is_err() {
                // No thread to be had: with none running, the job is drawn right here rather
                // than left in the queue forever.
                let mut state = self.shared.state.lock().unwrap();
                state.spawned -= 1;
                let orphan = if state.spawned == 0 {
                    state.jobs.pop_front()
                } else {
                    None
                };
                drop(state);
                if let Some(job) = orphan {
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
            }
        } else {
            drop(state);
            self.shared.wake.notify_one();
        }
    }

    #[cfg(test)]
    fn spawned(&self) -> usize {
        self.shared.state.lock().unwrap().spawned
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().closed = true;
        self.shared.wake.notify_all();
    }
}

fn work(shared: &PoolShared) {
    loop {
        let job = {
            let mut state = shared.state.lock().unwrap();
            loop {
                if let Some(job) = state.jobs.pop_front() {
                    break Some(job);
                }
                if state.closed {
                    break None;
                }
                state.idle += 1;
                state = shared.wake.wait(state).unwrap();
                state.idle -= 1;
            }
        };
        match job {
            // A panicking job must not take the worker with it.
            Some(job) => {
                let _ = catch_unwind(AssertUnwindSafe(job));
            }
            None => return,
        }
    }
}

/// Why this document is not drawn, or `None` when it may go to the parser. Checked before
/// anything is parsed, because usvg turns the DTD on and has no limit on the size it reads.
fn refusal(bytes: &[u8]) -> Option<String> {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes.len() > MAX_SVG_BYTES {
        return Some(format!(
            "SVG recusado: o arquivo tem {:.1} MiB e o limite é {} MiB.",
            bytes.len() as f64 / MIB,
            MAX_SVG_BYTES / (1024 * 1024)
        ));
    }
    // The parser unzips svgz with no cap, so a few KiB can become gigabytes. Without a
    // decompressor of our own to count the output, the safe answer is not to open it.
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Some(
            "SVG recusado: arquivo compactado (svgz) não é aceito; salve o SVG sem compactar."
                .into(),
        );
    }
    if dtd_is_risky(bytes) {
        return Some(
            "SVG recusado: o arquivo usa entidades ou um DTD que podem expandir sem limite (só entidades simples e curtas são aceitas)."
                .into(),
        );
    }
    None
}

fn find_ignoring_case(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|offset| from + offset)
}

/// Declared entities as (name, length of the value).
type Entities<'a> = Vec<(&'a [u8], usize)>;

/// Longest value of one entity, and the most entities a doctype may declare.
const MAX_ENTITY_BYTES: usize = 1024;
const MAX_ENTITIES: usize = 64;

/// A `<!DOCTYPE` this loader will not hand to the parser. The ones editors write are let through:
/// no internal subset, or a subset (Illustrator's `<!ENTITY ns_svg "...">`) made only of simple
/// entities, each a quoted literal of at most `MAX_ENTITY_BYTES` with no `&` or `%` inside, at
/// most `MAX_ENTITIES` of them. Refused: an entity that mentions another (the billion laughs
/// ladder), an external one (`SYSTEM`/`PUBLIC`), a parameter one (`%`), any other declaration in
/// the subset, and a document whose references to simple entities add up past `MAX_SVG_BYTES`
/// (a short entity used millions of times).
fn dtd_is_risky(bytes: &[u8]) -> bool {
    let mut from = 0;
    while let Some(start) = find_ignoring_case(bytes, b"<!doctype", from) {
        let (risky, next) = doctype_is_risky(bytes, start + b"<!doctype".len());
        if risky {
            return true;
        }
        from = next;
    }
    false
}

/// Reads one doctype from just after its keyword; says whether it is refused and where the
/// document goes on.
fn doctype_is_risky(bytes: &[u8], mut i: usize) -> (bool, usize) {
    let mut quote = None;
    let mut entities: Entities = Vec::new();
    while i < bytes.len() {
        let byte = bytes[i];
        match (quote, byte) {
            (Some(open), byte) if byte == open => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'[') => {
                let Some((after, found)) = entity_subset(bytes, i + 1) else {
                    return (true, bytes.len());
                };
                entities.extend(found);
                if entities.len() > MAX_ENTITIES {
                    return (true, bytes.len());
                }
                i = after;
                continue;
            }
            (None, b'>') => return (expands_too_much(&bytes[i + 1..], &entities), i + 1),
            _ => {}
        }
        i += 1;
    }
    (false, bytes.len())
}

/// The declarations of an internal subset, from just after its `[` to just after its `]`, as
/// (name, value length). `None` when anything in it is not a simple entity.
fn entity_subset(bytes: &[u8], mut i: usize) -> Option<(usize, Entities<'_>)> {
    let skip_space = |mut i: usize| {
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        i
    };
    let mut entities = Vec::new();
    loop {
        i = skip_space(i);
        match bytes.get(i)? {
            b']' => return Some((i + 1, entities)),
            _ if bytes
                .get(i..i + 8)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"<!ENTITY")) => {}
            _ => return None,
        }
        i = skip_space(i + 8);
        let name_start = i;
        while bytes.get(i).is_some_and(|&byte| {
            !byte.is_ascii_whitespace() && !matches!(byte, b'"' | b'\'' | b'>' | b'%')
        }) {
            i += 1;
        }
        let name = &bytes[name_start..i];
        if name.is_empty() {
            return None; // `<!ENTITY % name ...` (a parameter entity) or no name at all
        }
        i = skip_space(i);
        // A literal in quotes; anything else after the name is SYSTEM, PUBLIC or NDATA.
        let quote = *bytes.get(i).filter(|byte| matches!(byte, b'"' | b'\''))?;
        let value_start = i + 1;
        let value_len = bytes[value_start..]
            .iter()
            .position(|&byte| byte == quote)?;
        let value = &bytes[value_start..value_start + value_len];
        if value_len > MAX_ENTITY_BYTES || value.iter().any(|&byte| matches!(byte, b'&' | b'%')) {
            return None;
        }
        i = skip_space(value_start + value_len + 1);
        if bytes.get(i) != Some(&b'>') {
            return None;
        }
        i += 1;
        entities.push((name, value_len));
        if entities.len() > MAX_ENTITIES {
            return None;
        }
    }
}

/// Whether the references to the declared entities in the rest of the document, counting the
/// length of each value, expand past `MAX_SVG_BYTES`. One pass, however many entities there are.
fn expands_too_much(rest: &[u8], entities: &[(&[u8], usize)]) -> bool {
    if entities.is_empty() {
        return false;
    }
    let mut expanded = 0usize;
    let mut at = 0;
    while let Some(offset) = rest[at..].iter().position(|&byte| byte == b'&') {
        let name_start = at + offset + 1;
        let name_end = rest[name_start..]
            .iter()
            .take(MAX_ENTITY_BYTES)
            .position(|&byte| byte == b';');
        if let Some(length) = name_end
            && let Some((_, value_len)) = entities
                .iter()
                .find(|(name, _)| *name == &rest[name_start..name_start + length])
        {
            expanded += value_len;
            if expanded > MAX_SVG_BYTES {
                return true;
            }
        }
        at = name_start;
    }
    false
}

/// The pixels to draw at: what egui's SVG loader would pick for this hint (it reads the natural
/// size, the hint, and rounds), then cut down, keeping the proportion, to `MAX_SIDE` on the
/// longer side and `MAX_PIXELS` in all.
fn drawn_size(natural: egui::Vec2, hint: SizeHint) -> [u32; 2] {
    let wanted = match hint {
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio,
        } => {
            if maintain_aspect_ratio {
                let mut size = natural * (width as f32 / natural.x);
                if size.y > height as f32 {
                    size *= height as f32 / size.y;
                }
                size
            } else {
                egui::Vec2::new(width as f32, height as f32)
            }
        }
        SizeHint::Height(height) => natural * (height as f32 / natural.y),
        SizeHint::Width(width) => natural * (width as f32 / natural.x),
        SizeHint::Scale(scale) => scale.into_inner() * natural,
    }
    .round();
    let finite = |value: f32| {
        if value.is_finite() {
            value.max(1.0)
        } else {
            1.0
        }
    };
    let (x, y) = (finite(wanted.x), finite(wanted.y));
    let shrink = (MAX_SIDE / x)
        .min(MAX_SIDE / y)
        .min((MAX_PIXELS / (x * y)).sqrt());
    if shrink < 1.0 {
        // Rounded down, so the product stays under the cap.
        [
            (x * shrink).floor().max(1.0) as u32,
            (y * shrink).floor().max(1.0) as u32,
        ]
    } else {
        [x as u32, y as u32]
    }
}

/// Draws one SVG, or says in Portuguese why not. Runs on a worker.
fn render(bytes: &[u8], hint: SizeHint) -> Result<egui::ColorImage, String> {
    if let Some(message) = refusal(bytes) {
        return Err(message);
    }
    // Only the natural size is wanted here, which the text does not change: no fonts, no layout.
    let natural = usvg::Tree::from_data(bytes, &usvg::Options::default())
        .map_err(|error| format!("SVG inválido: {error}"))?
        .size();
    let [width, height] = drawn_size(egui::Vec2::new(natural.width(), natural.height()), hint);
    egui_extras::image::load_svg_bytes_with_size(
        bytes,
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio: false,
        },
        &svg_options(),
    )
    .map_err(|error| format!("SVG inválido: {error}"))
}

/// Every SVG the page shows: web badges without an extension, and `.svg` files or addresses.
/// egui's own SVG loader draws no text (it loads no fonts) and draws on the UI thread; this one
/// uses Rustidian's fonts (5 Nov: Elpis's diagrams lost every title, legend and axis label) and
/// draws on a thread, crisp at the size the page asks for.
#[derive(Default)]
pub struct WebSvgLoader {
    cache: Arc<Mutex<HashMap<(String, SizeHint), State>>>,
    pool: Pool,
}

#[cfg(test)]
impl WebSvgLoader {
    fn threads_spawned(&self) -> usize {
        self.pool.spawned()
    }
}

fn path_of(uri: &str) -> String {
    uri.split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase()
}

/// A web address this loader reads by the server's type: not named as another image type.
fn badge(uri: &str) -> bool {
    let path = path_of(uri);
    (uri.starts_with("https://") || uri.starts_with("http://"))
        && ![
            ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".ico",
        ]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// A diagram drawn by the app (`diagrams.rs`): big, and redrawn as the reader zooms.
fn diagram(uri: &str) -> bool {
    uri.starts_with("bytes://mermaid/")
}

/// A named SVG file or web address. The app's own embedded icons (`bytes://`) stay with egui's
/// loader: they are small, hold no text and must be ready in the first frame.
fn svg_named(uri: &str) -> bool {
    diagram(uri)
        || (uri.starts_with("file://") || uri.starts_with("http://") || uri.starts_with("https://"))
            && path_of(uri).ends_with(".svg")
}

/// Sizes round up to 256 px steps, so a window being resized does not redraw the diagram at
/// every width.
fn coarse(hint: SizeHint) -> SizeHint {
    let up = |pixels: u32| pixels.div_ceil(256).max(1) * 256;
    match hint {
        SizeHint::Width(width) => SizeHint::Width(up(width)),
        SizeHint::Height(height) => SizeHint::Height(up(height)),
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio,
        } => SizeHint::Size {
            width: up(width),
            height: up(height),
            maintain_aspect_ratio,
        },
        scale => scale,
    }
}

/// SVG by the server's type, or by the document's start when the type is missing.
pub fn is_svg(mime: Option<&str>, bytes: &[u8]) -> bool {
    if let Some(mime) = mime {
        return mime.to_ascii_lowercase().contains("image/svg");
    }
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    start.starts_with("<svg") || start.starts_with("<?xml") && start.contains("<svg")
}

impl ImageLoader for WebSvgLoader {
    fn id(&self) -> &str {
        egui::generate_loader_id!(WebSvgLoader)
    }

    fn load(&self, ctx: &egui::Context, uri: &str, size_hint: SizeHint) -> ImageLoadResult {
        let named = svg_named(uri);
        if !named && !badge(uri) {
            return Err(LoadError::NotSupported);
        }
        // A badge keeps its own size: the editor's width hint would stretch it to the page width.
        let hint = if named {
            coarse(size_hint)
        } else {
            SizeHint::default()
        };
        let key = (uri.to_owned(), hint);
        match self.cache.lock().unwrap().get(&key) {
            Some(State::Done(entry)) => {
                return entry
                    .clone()
                    .map(|image| ImagePoll::Ready { image })
                    .map_err(LoadError::Loading);
            }
            Some(State::Drawing) => return Ok(ImagePoll::Pending { size: None }),
            None => {}
        }
        match ctx.try_load_bytes(uri)? {
            BytesPoll::Pending { size } => Ok(ImagePoll::Pending { size }),
            BytesPoll::Ready { bytes, mime, .. } => {
                if !named && !is_svg(mime.as_deref(), &bytes) {
                    return Err(LoadError::NotSupported);
                }
                let mut entries = self.cache.lock().unwrap();
                if diagram(uri) {
                    // Each zoom step is a new size of up to 64 MiB; the texture on screen is
                    // already uploaded, so the older drawings can go.
                    entries.retain(|(other, _), state| {
                        other != uri || matches!(state, State::Drawing)
                    });
                }
                entries.insert(key.clone(), State::Drawing);
                drop(entries);
                let cache = Arc::clone(&self.cache);
                let ctx = ctx.clone();
                self.pool.submit(Box::new(move || {
                    // A panic inside the parser on a hostile file becomes a refusal, not an
                    // image that stays "drawing" forever.
                    let entry = catch_unwind(AssertUnwindSafe(|| render(&bytes, hint)))
                        .unwrap_or_else(|_| {
                            Err("SVG recusado: o arquivo travou o desenho.".to_owned())
                        })
                        .map(Arc::new);
                    // `forget` may have dropped the entry while this was queued: that answer is
                    // stale (the file may have changed), so it is not stored.
                    let mut cache = cache.lock().unwrap();
                    if let Some(slot) = cache.get_mut(&key)
                        && matches!(slot, State::Drawing)
                    {
                        *slot = State::Done(entry);
                    }
                    drop(cache);
                    ctx.request_repaint();
                }));
                Ok(ImagePoll::Pending { size: None })
            }
        }
    }

    fn forget(&self, uri: &str) {
        self.cache.lock().unwrap().retain(|(key, _), _| key != uri);
    }

    fn forget_all(&self) {
        self.cache.lock().unwrap().clear();
    }

    fn byte_size(&self) -> usize {
        self.cache
            .lock()
            .unwrap()
            .values()
            .map(|state| match state {
                State::Done(Ok(image)) => image.pixels.len() * 4,
                _ => 0,
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_are_read_by_type_or_content_and_named_images_are_left_to_their_loaders() {
        assert!(badge(
            "https://img.shields.io/badge/skills-19-orange?style=flat-square"
        ));
        assert!(badge("https://skills.sh/b/MasihMoafi/skills"));
        assert!(
            !badge("https://example.com/logo.svg") && svg_named("https://example.com/logo.svg"),
            "a named SVG is drawn with the page's size, not as a badge"
        );
        assert!(svg_named("file:///vault/diagram.SVG?x=1") && !svg_named("file:///vault/a.png"));
        assert!(
            !svg_named("bytes://icons/folder.svg"),
            "app icons stay with egui"
        );
        assert!(
            svg_named("bytes://mermaid/3.svg"),
            "a diagram is drawn on a worker"
        );
        assert!(!badge("https://example.com/photo.PNG?x=1"));
        assert!(!badge("file:///vault/badge"));
        assert!(is_svg(Some("image/svg+xml;charset=utf-8"), b""));
        assert!(!is_svg(Some("image/png"), b"<svg"));
        assert!(is_svg(
            None,
            b"  <svg xmlns=\"http://www.w3.org/2000/svg\"/>"
        ));
        assert!(is_svg(None, b"<?xml version=\"1.0\"?>\n<svg/>"));
        assert!(!is_svg(None, b"\x89PNG\r\n"));
    }

    /// Counts the requests that get past the guard, as egui's HTTP loader would make them.
    struct Spy(Arc<std::sync::atomic::AtomicUsize>);

    impl egui::load::BytesLoader for Spy {
        fn id(&self) -> &str {
            egui::generate_loader_id!(Spy)
        }

        fn load(&self, _: &egui::Context, _: &str) -> egui::load::BytesLoadResult {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(egui::load::BytesPoll::Pending { size: None })
        }

        fn forget(&self, _: &str) {}

        fn forget_all(&self) {}

        fn byte_size(&self) -> usize {
            0
        }
    }

    #[test]
    fn a_web_image_never_reaches_the_network_loaders_until_allowed() {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ctx = egui::Context::default();
        ctx.add_bytes_loader(Arc::new(Spy(requests.clone())));
        ctx.add_bytes_loader(Arc::new(RemoteImageGuard));
        let blocked = ctx.try_load_bytes("http://exemplo.invalido/x.png");
        assert!(matches!(blocked, Err(LoadError::Loading(_))));
        let blocked = ctx.try_load_bytes("https://exemplo.invalido/y.svg");
        assert!(matches!(blocked, Err(LoadError::Loading(_))));
        assert_eq!(requests.load(std::sync::atomic::Ordering::Relaxed), 0);
        // Local files are not the guard's business.
        assert!(ctx.try_load_bytes("file:///vault/a.png").is_ok());
        assert_eq!(requests.load(std::sync::atomic::Ordering::Relaxed), 1);
        // A click on the marker allows that one address.
        rustidian::assets::allow_remote_image("http://liberada.invalido/z.png");
        assert!(ctx.try_load_bytes("http://liberada.invalido/z.png").is_ok());
        assert_eq!(requests.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn sizes_round_up_in_coarse_steps() {
        assert_eq!(coarse(SizeHint::Width(1)), SizeHint::Width(256));
        assert_eq!(coarse(SizeHint::Width(917)), SizeHint::Width(1024));
        assert_eq!(coarse(SizeHint::Width(1024)), SizeHint::Width(1024));
    }

    #[test]
    fn a_diagram_with_titles_and_legends_draws_its_text() {
        let diagram = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60"><rect width="200" height="60" fill="#fff"/><text x="100" y="35" fill="#000" font-family="Inter" font-size="20" text-anchor="middle">Run 1</text></svg>"##;
        let image = egui_extras::image::load_svg_bytes_with_size(
            diagram,
            SizeHint::default(),
            &svg_options(),
        )
        .unwrap();
        let dark = image.pixels.iter().filter(|pixel| pixel.r() < 100).count();
        assert!(dark > 20, "the title is drawn ({dark} dark pixels)");
    }

    /// The loader with a fake bytes loader behind it (the vault files) and a channel that gets
    /// one message per `request_repaint`, so a test waits for the drawing without sleeping.
    struct Harness {
        ctx: egui::Context,
        loader: WebSvgLoader,
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        repaints: std::sync::mpsc::Receiver<()>,
    }

    struct Files(Arc<Mutex<HashMap<String, Vec<u8>>>>);

    impl egui::load::BytesLoader for Files {
        fn id(&self) -> &str {
            egui::generate_loader_id!(Files)
        }

        fn load(&self, _: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
            match self.0.lock().unwrap().get(uri) {
                Some(bytes) => Ok(BytesPoll::Ready {
                    size: None,
                    bytes: egui::load::Bytes::Shared(bytes.clone().into()),
                    mime: None,
                }),
                None => Err(LoadError::NotSupported),
            }
        }

        fn forget(&self, _: &str) {}

        fn forget_all(&self) {}

        fn byte_size(&self) -> usize {
            0
        }
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let files = Arc::new(Mutex::new(HashMap::new()));
            ctx.add_bytes_loader(Arc::new(Files(files.clone())));
            let (sender, repaints) = std::sync::mpsc::channel();
            let sender = Mutex::new(sender);
            // The observer sees every request; the callback only the ones that come sooner.
            ctx.set_repaint_observer(move |_| {
                let _ = sender.lock().unwrap().send(());
            });
            Self {
                ctx,
                loader: WebSvgLoader::default(),
                files,
                repaints,
            }
        }

        fn add(&self, name: &str, svg: impl Into<Vec<u8>>) -> String {
            let uri = format!("file:///vault/{name}.svg");
            self.files.lock().unwrap().insert(uri.clone(), svg.into());
            uri
        }

        /// One poll: `None` while it is still being drawn.
        fn poll(&self, uri: &str, hint: SizeHint) -> Option<Result<Arc<egui::ColorImage>, String>> {
            match self.loader.load(&self.ctx, uri, hint) {
                Ok(ImagePoll::Ready { image }) => Some(Ok(image)),
                Ok(ImagePoll::Pending { .. }) => None,
                Err(LoadError::Loading(message)) => Some(Err(message)),
                Err(other) => panic!("unexpected {other:?}"),
            }
        }

        /// Asks for the SVG and waits for the repaint the drawing ends with.
        fn show(&self, name: &str, svg: impl Into<Vec<u8>>, hint: SizeHint) -> Entry {
            let uri = self.add(name, svg);
            self.settle(&uri, hint)
        }

        fn settle(&self, uri: &str, hint: SizeHint) -> Entry {
            loop {
                if let Some(entry) = self.poll(uri, hint) {
                    return entry;
                }
                // The timeout is only a safety net so a lost repaint fails the test, not hangs it.
                self.repaints
                    .recv_timeout(std::time::Duration::from_secs(60))
                    .expect("the drawing ends with a repaint");
            }
        }
    }

    fn plain(width: u32, height: u32) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="{width}" height="{height}" fill="#336699"/></svg>"##
        )
    }

    #[test]
    fn the_parser_alone_expands_entities_and_only_stops_at_depth_ten() {
        // The proof that the loader cannot lean on usvg/roxmltree: usvg turns the DTD on.
        let ladder = |levels: usize| {
            let mut dtd = String::from("<!ENTITY e0 \"ab\">");
            for level in 1..=levels {
                let before = level - 1;
                dtd.push_str(&format!("<!ENTITY e{level} \"&e{before};&e{before};\">"));
            }
            format!(
                "<!DOCTYPE svg [{dtd}]><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><text>&e{levels};</text></svg>"
            )
        };
        assert!(
            usvg::Tree::from_str(&ladder(6), &svg_options()).is_ok(),
            "usvg accepts a document that declares entities and expands them"
        );
        assert!(
            usvg::Tree::from_str(&ladder(12), &svg_options()).is_err(),
            "its only brake is the reference depth"
        );
    }

    #[test]
    fn a_document_that_declares_entities_is_refused_in_readable_portuguese() {
        let harness = Harness::new();
        let bomb = r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY a "lol"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">]><svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><text x="1" y="10">&c;</text></svg>"#;
        let message = harness
            .show("bomba", bomb, SizeHint::default())
            .expect_err("a document with <!ENTITY> is refused");
        assert!(
            message.contains("entidades"),
            "the message says why, in Portuguese: {message}"
        );
        // The ordinary doctype of editors' exports, with no declarations, is still drawn.
        let ordinary = r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg" width="30" height="10"><rect width="30" height="10"/></svg>"#;
        let image = harness
            .show("comum", ordinary, SizeHint::default())
            .expect("a doctype without declarations is fine");
        assert_eq!(image.size, [30, 10]);
    }

    #[test]
    fn an_svg_over_the_byte_limit_is_refused() {
        let harness = Harness::new();
        let limit = 10 * 1024 * 1024;
        let padding = |bytes: usize| format!("<!--{}-->", "x".repeat(bytes));
        let big = format!("{}{}", plain(20, 20), padding(limit));
        assert!(big.len() > limit);
        let message = harness
            .show("grande", big, SizeHint::default())
            .expect_err("over the limit");
        assert!(
            message.contains("MiB"),
            "the message gives the limit: {message}"
        );
        let fits = format!("{}{}", plain(20, 20), padding(limit - 1000));
        assert!(fits.len() <= limit);
        assert!(harness.show("cabe", fits, SizeHint::default()).is_ok());
    }

    #[test]
    fn a_compressed_svg_is_refused_because_its_expansion_cannot_be_bounded() {
        let harness = Harness::new();
        let gzip = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3];
        let message = harness
            .show("svgz", gzip, SizeHint::default())
            .expect_err("gzip is refused");
        assert!(message.contains("compactado"), "{message}");
    }

    #[test]
    fn a_huge_size_is_drawn_within_the_pixel_limit_keeping_the_proportion() {
        const HUGE: u32 = 100_000;
        let harness = Harness::new();
        for (name, svg, hint) in [
            ("quadrado", plain(HUGE, HUGE), SizeHint::default()),
            ("largo", plain(HUGE, HUGE / 2), SizeHint::default()),
            // A page that asks for a width far beyond the natural size of a small icon.
            ("dica", plain(100, 100), SizeHint::Width(6000)),
        ] {
            let image = harness
                .show(name, svg, hint)
                .unwrap_or_else(|message| panic!("{name}: {message}"));
            let [width, height] = image.size;
            assert!(
                width <= 4096 && height <= 4096 && width * height <= 16_000_000,
                "{name}: {width}x{height} is over the limit"
            );
            let ratio = width as f32 / height as f32;
            let wanted = if name == "largo" { 2.0 } else { 1.0 };
            assert!(
                (ratio - wanted).abs() < 0.01,
                "{name}: the proportion is kept ({width}x{height})"
            );
        }
    }

    #[test]
    fn a_size_inside_the_limit_is_drawn_exactly_as_asked() {
        let harness = Harness::new();
        let image = harness
            .show("pequeno", plain(62, 20), SizeHint::default())
            .unwrap();
        assert_eq!(image.size, [62, 20]);
        let image = harness
            .show("largura", plain(100, 50), SizeHint::Width(512))
            .unwrap();
        assert_eq!(image.size, [512, 256]);
        let image = harness
            .show(
                "caixa",
                plain(100, 50),
                SizeHint::Size {
                    width: 256,
                    height: 256,
                    maintain_aspect_ratio: true,
                },
            )
            .unwrap();
        assert_eq!(image.size, [256, 128]);
    }

    const ILLUSTRATOR: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\" [\n\t<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n\t<!ENTITY ns_xlink \"http://www.w3.org/1999/xlink\">\n]>\n<svg version=\"1.1\" xmlns=\"&ns_svg;\" xmlns:xlink=\"&ns_xlink;\" width=\"48\" height=\"24\" viewBox=\"0 0 48 24\"><rect width=\"48\" height=\"24\" fill=\"#cc0000\"/></svg>";

    #[test]
    fn only_entities_that_cannot_blow_up_pass_the_dtd_rule() {
        let risky = |text: &str| dtd_is_risky(text.as_bytes());
        assert!(!risky("<svg/>"));
        assert!(!risky(
            "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://x/svg11.dtd\"><svg/>"
        ));
        // Simple entities, as Illustrator writes them.
        assert!(!risky(ILLUSTRATOR));
        assert!(!risky("<!DOCTYPE svg [ <!ENTITY a 'b'> ]><svg>&a;</svg>"));
        assert!(!risky("<!doctype svg [ ]><svg/>"));
        // An entity that mentions another one, or a character reference: the ladder.
        assert!(risky(
            "<!DOCTYPE svg [ <!ENTITY a \"x\"><!ENTITY b \"&a;&a;\"> ]><svg/>"
        ));
        assert!(risky("<!DOCTYPE svg [ <!ENTITY a \"&#38;#38;\"> ]><svg/>"));
        assert!(risky("<!DOCTYPE svg [ <!ENTITY a \"100%\"> ]><svg/>"));
        // External and parameter entities, and every other declaration.
        assert!(risky(
            "<!DOCTYPE svg [ <!ENTITY a SYSTEM \"file:///etc/passwd\"> ]><svg/>"
        ));
        assert!(risky(
            "<!DOCTYPE svg [ <!ENTITY a PUBLIC \"p\" \"http://x/y\"> ]><svg/>"
        ));
        assert!(risky("<!DOCTYPE svg [ <!ENTITY % a \"b\"> ]><svg/>"));
        assert!(risky("<!DOCTYPE svg [ <!ELEMENT a ANY> ]><svg/>"));
        // The size of one entity, and how many.
        let long = "x".repeat(MAX_ENTITY_BYTES);
        assert!(!risky(&format!(
            "<!DOCTYPE svg [ <!ENTITY a \"{long}\"> ]><svg/>"
        )));
        assert!(risky(&format!(
            "<!DOCTYPE svg [ <!ENTITY a \"{long}x\"> ]><svg/>"
        )));
        let many = |count: usize| {
            let declarations: String = (0..count)
                .map(|index| format!("<!ENTITY e{index} \"v\">"))
                .collect();
            format!("<!DOCTYPE svg [{declarations}]><svg/>")
        };
        assert!(!risky(&many(MAX_ENTITIES)));
        assert!(risky(&many(MAX_ENTITIES + 1)));
        // A short entity used so often that the references add up to more than the size limit.
        let references = "&a;".repeat(MAX_SVG_BYTES / MAX_ENTITY_BYTES + 1);
        let flood = format!("<!DOCTYPE svg [ <!ENTITY a \"{long}\"> ]><svg>{references}</svg>");
        assert!(flood.len() < MAX_SVG_BYTES && risky(&flood));
        // A bracket inside a quoted identifier is not a subset; a fake doctype in a comment
        // does not hide the real one.
        assert!(!risky("<!DOCTYPE svg SYSTEM \"a[b\"><svg>[x]</svg>"));
        assert!(risky(
            "<!-- <!DOCTYPE x> --><!DOCTYPE svg [ <!ELEMENT a ANY> ]><svg/>"
        ));
    }

    #[test]
    fn an_illustrator_export_with_entities_for_its_namespaces_is_drawn() {
        let harness = Harness::new();
        let image = harness
            .show("illustrator", ILLUSTRATOR, SizeHint::default())
            .expect("simple entities are accepted");
        assert_eq!(image.size, [48, 24]);
        let red = image
            .pixels
            .iter()
            .filter(|pixel| pixel.r() > 150 && pixel.g() < 50)
            .count();
        assert!(
            red > 1000,
            "the namespace came through the entity ({red} red pixels)"
        );
        // The same file with the ladder in place of the namespace entities is refused.
        let ladder = ILLUSTRATOR.replace(
            "<!ENTITY ns_xlink \"http://www.w3.org/1999/xlink\">",
            "<!ENTITY ns_xlink \"&ns_svg;&ns_svg;\">",
        );
        assert!(harness.show("escada", ladder, SizeHint::default()).is_err());
    }

    #[test]
    fn the_drawn_size_follows_the_hint_and_never_passes_the_caps() {
        let natural = egui::Vec2::new(100.0, 50.0);
        assert_eq!(drawn_size(natural, SizeHint::default()), [100, 50]);
        assert_eq!(drawn_size(natural, SizeHint::Width(512)), [512, 256]);
        assert_eq!(drawn_size(natural, SizeHint::Height(100)), [200, 100]);
        assert_eq!(
            drawn_size(
                natural,
                SizeHint::Size {
                    width: 300,
                    height: 60,
                    maintain_aspect_ratio: false
                }
            ),
            [300, 60]
        );
        let huge = egui::Vec2::new(100_000.0, 50_000.0);
        assert_eq!(drawn_size(huge, SizeHint::default()), [4096, 2048]);
        let [width, height] = drawn_size(egui::Vec2::new(8000.0, 8000.0), SizeHint::default());
        assert_eq!([width, height], [4000, 4000]);
        // Not a number at all (a size of zero, or a hint beyond the float range) still draws.
        assert_eq!(
            drawn_size(egui::Vec2::new(0.0, 0.0), SizeHint::Width(10)),
            [1, 1]
        );
        assert!(drawn_size(natural, SizeHint::Width(u32::MAX))[0] <= 4096);
    }

    /// Deterministic, no sleeping: the first two jobs wait at a gate that opens only after all
    /// 50 are queued, so the pool has shown its whole behaviour by the time anything finishes.
    #[test]
    fn the_pool_keeps_two_workers_for_any_number_of_jobs_and_survives_a_panic() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let pool = Pool::default();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let (done, finished) = std::sync::mpsc::channel();
        pool.submit(Box::new(|| panic!("a job that panics")));
        for _ in 0..50 {
            let (gate, active, peak, done) =
                (gate.clone(), active.clone(), peak.clone(), done.clone());
            pool.submit(Box::new(move || {
                peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                let (open, changed) = &*gate;
                let mut open = open.lock().unwrap();
                while !*open {
                    open = changed.wait(open).unwrap();
                }
                drop(open);
                active.fetch_sub(1, Ordering::SeqCst);
                done.send(()).unwrap();
            }));
        }
        assert_eq!(pool.spawned(), WORKERS, "51 jobs, {WORKERS} threads");
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        for _ in 0..50 {
            finished
                .recv_timeout(std::time::Duration::from_secs(60))
                .expect("every job runs");
        }
        assert!(peak.load(Ordering::SeqCst) <= WORKERS);
        // Reused: the next job finds the workers and starts no thread.
        pool.submit(Box::new(move || done.send(()).unwrap()));
        finished
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap();
        assert_eq!(pool.spawned(), WORKERS);
    }

    #[test]
    fn fifty_svgs_at_once_use_two_threads_at_most() {
        let harness = Harness::new();
        let uris: Vec<String> = (0..50)
            .map(|index| harness.add(&format!("svg{index}"), plain(10 + index, 10)))
            .collect();
        for uri in &uris {
            assert!(harness.poll(uri, SizeHint::default()).is_none());
        }
        assert!(
            harness.loader.threads_spawned() <= 2,
            "{} threads for 50 SVGs",
            harness.loader.threads_spawned()
        );
        for (index, uri) in uris.iter().enumerate() {
            let image = harness.settle(uri, SizeHint::default()).unwrap();
            assert_eq!(image.size, [10 + index, 10]);
        }
        assert!(harness.loader.threads_spawned() <= 2);
    }

    #[test]
    fn a_refused_svg_stays_in_the_cache_and_forget_makes_it_draw_again() {
        let harness = Harness::new();
        let uri = harness.add(
            "recusado",
            "<!DOCTYPE svg [<!ENTITY a \"b\"><!ENTITY c \"&a;\">]><svg/>",
        );
        let first = harness.settle(&uri, SizeHint::default()).unwrap_err();
        // Not drawn again: the answer is in the cache at once, with no Pending in between.
        assert_eq!(harness.poll(&uri, SizeHint::default()), Some(Err(first)));
        harness.loader.forget(&uri);
        assert!(
            harness.poll(&uri, SizeHint::default()).is_none(),
            "after forget it is queued again"
        );
        harness.settle(&uri, SizeHint::default()).unwrap_err();
        harness.loader.forget_all();
        assert!(harness.poll(&uri, SizeHint::default()).is_none());
    }

    #[test]
    fn a_shields_badge_renders_with_its_text() {
        let badge = br##"<svg xmlns="http://www.w3.org/2000/svg" width="62" height="20"><rect width="62" height="20" fill="#e05d44"/><text x="31" y="14" fill="#fff" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11" text-anchor="middle">skills</text></svg>"##;
        let image = egui_extras::image::load_svg_bytes_with_size(
            badge,
            SizeHint::default(),
            &svg_options(),
        )
        .unwrap();
        assert_eq!(image.size, [62, 20]);
        let white = image
            .pixels
            .iter()
            .filter(|pixel| pixel.r() > 200 && pixel.g() > 200 && pixel.b() > 200)
            .count();
        assert!(
            white > 10,
            "the badge's text is drawn ({white} white pixels)"
        );
    }
}
