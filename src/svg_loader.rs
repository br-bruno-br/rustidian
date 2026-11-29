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

/// Draws one SVG. Runs on a worker.
fn render(bytes: &[u8], hint: SizeHint) -> Result<egui::ColorImage, String> {
    egui_extras::image::load_svg_bytes_with_size(bytes, hint, &svg_options())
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

/// A named SVG file or web address. The app's own embedded icons (`bytes://`) stay with egui's
/// loader: they are small, hold no text and must be ready in the first frame.
fn svg_named(uri: &str) -> bool {
    (uri.starts_with("file://") || uri.starts_with("http://") || uri.starts_with("https://"))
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
                self.cache
                    .lock()
                    .unwrap()
                    .insert(key.clone(), State::Drawing);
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
