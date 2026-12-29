//! Resolve indexed image attachments without granting access outside a vault.
use crate::{paths, vault::Vault};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Whether images named by `http://` and `https://` addresses may be downloaded. Off by default:
/// opening a note must not make a request to a server the note names (security review of
/// 15 Nov 2026). The setting is "Load images from the internet".
static REMOTE_IMAGES: AtomicBool = AtomicBool::new(false);

/// Web images the reader chose to load one by one, until the app closes.
fn allowed_remote() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static ALLOWED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    ALLOWED.get_or_init(Default::default)
}

/// URI scheme under which a blocked web image is drawn as a clickable marker.
pub const BLOCKED_IMAGE_SCHEME: &str = "rust-blocked-image:";

/// Goes up whenever what [`remote_image_allowed`] answers can have changed.
static REMOTE_GENERATION: AtomicU64 = AtomicU64::new(0);

/// A number that changes with the choice about web images, for caches of resolved addresses.
pub fn remote_images_generation() -> u64 {
    REMOTE_GENERATION.load(Ordering::Relaxed)
}

pub fn set_remote_images(allowed: bool) {
    if REMOTE_IMAGES.swap(allowed, Ordering::Relaxed) != allowed {
        REMOTE_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn is_remote(target: &str) -> bool {
    target.starts_with("https://") || target.starts_with("http://")
}

/// Let one web image load although the setting is off.
pub fn allow_remote_image(url: &str) {
    if allowed_remote()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(url.to_owned())
    {
        REMOTE_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whether the web image at `url` may be requested now.
pub fn remote_image_allowed(url: &str) -> bool {
    REMOTE_IMAGES.load(Ordering::Relaxed)
        || allowed_remote()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(url)
}

#[derive(Clone, Debug)]
pub struct EmbeddedImage {
    pub range: std::ops::Range<usize>,
    pub target: String,
    pub alt: String,
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// An HTML `<img>` tag rather than Markdown.
    pub html: bool,
}

fn dimensions(label: &str) -> (Option<f32>, Option<f32>) {
    let hint = label.rsplit('|').next().unwrap_or(label);
    let (width, height) = hint
        .split_once('x')
        .map_or((hint, None), |(width, height)| (width, Some(height)));
    let parse = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    (parse(width), height.and_then(parse))
}

pub fn embedded_images(source: &str) -> Vec<EmbeddedImage> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    // Every image is written with `![` or `<img`: without either there is nothing to parse.
    if !source.contains("![") && !crate::html_layout::has_image_tag(source) {
        return Vec::new();
    }
    let body = crate::metadata::frontmatter(source)
        .ok()
        .flatten()
        .map_or(0, |properties| properties.range.end);
    let mut images = Vec::new();
    let maths = crate::math::spans(source);
    for (range, target) in crate::vault::wiki_spans(source) {
        if range.start <= body || source.as_bytes()[range.start - 1] != b'!' {
            continue;
        }
        let start = range.start - 1;
        if source[..start]
            .bytes()
            .rev()
            .take_while(|byte| *byte == b'\\')
            .count()
            % 2
            == 1
        {
            continue;
        }
        let (target, alt) = target
            .split_once('|')
            .map_or((target.as_str(), target.as_str()), |(target, alt)| {
                (target, alt)
            });
        let (width, height) = dimensions(alt);
        images.push(EmbeddedImage {
            range: start..range.end,
            target: target.into(),
            alt: alt.into(),
            width,
            height,
            html: false,
        });
    }
    let mut image = None;
    for (event, range) in Parser::new(&source[body..]).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                image = Some((
                    body + range.start..body + range.end,
                    dest_url.into_string(),
                    String::new(),
                ))
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, _, alt)) = &mut image {
                    alt.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, alt)) = &mut image {
                    alt.push(' ');
                }
            }
            Event::End(TagEnd::Image) => {
                if let Some((range, target, alt)) = image.take() {
                    let (width, height) = dimensions(&alt);
                    images.push(EmbeddedImage {
                        range,
                        target,
                        alt,
                        width,
                        height,
                        html: false,
                    });
                }
            }
            _ => {}
        }
    }
    for tag in crate::html_layout::scan(source).images {
        let Some(target) = tag.attribute("src").filter(|src| !src.trim().is_empty()) else {
            continue;
        };
        images.push(EmbeddedImage {
            target: target.trim().into(),
            alt: tag.attribute("alt").unwrap_or_default().into(),
            width: tag.pixels("width"),
            height: tag.pixels("height"),
            range: tag.range,
            html: true,
        });
    }
    images.retain(|image| {
        !maths
            .iter()
            .any(|math| math.range.start < image.range.end && math.range.end > image.range.start)
    });
    images.sort_by_key(|image| (image.range.start, std::cmp::Reverse(image.range.end)));
    let mut previous_end = 0;
    images.retain(|image| {
        if image.range.start < previous_end {
            return false;
        }
        previous_end = image.range.end;
        true
    });
    images
}

/// Resolve display image destinations without altering a note's source.
pub fn prepare_images(markdown: &str, resolve: impl Fn(&str) -> Option<String>) -> String {
    let mut display = markdown.to_owned();
    for image in embedded_images(markdown).into_iter().rev() {
        let destination = resolve(&image.target).unwrap_or_else(|| {
            if is_remote(&image.target) {
                // `resolve` gave no address: the web image is blocked, so nothing is requested.
                format!("{BLOCKED_IMAGE_SCHEME}{}", image.target)
            } else {
                format!("rust-missing-image:{}", image.target)
            }
        });
        if image.html {
            let attribute = |text: &str| text.replace('&', "&amp;").replace('"', "&quot;");
            let mut tag = format!(
                "<img src=\"{}\" alt=\"{}\"",
                attribute(&destination),
                attribute(&image.alt)
            );
            for (name, value) in [("width", image.width), ("height", image.height)] {
                if let Some(value) = value {
                    tag.push_str(&format!(" {name}=\"{value}\""));
                }
            }
            tag.push('>');
            display.replace_range(image.range, &tag);
            continue;
        }
        let alt = image
            .alt
            .replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]");
        display.replace_range(image.range, &format!("![{alt}](<{destination}>)"));
    }
    display
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp"
            )
        })
}

pub fn image_uri(vault: Option<&Vault>, from: &Path, target: &str) -> Option<String> {
    image_uri_with(vault, from, target, remote_image_allowed(target))
}

/// `image_uri` with the web-image decision made by the caller.
pub fn image_uri_with(
    vault: Option<&Vault>,
    from: &Path,
    target: &str,
    remote_allowed: bool,
) -> Option<String> {
    if is_remote(target) {
        return remote_allowed.then(|| target.into());
    }
    if target.starts_with("data:") {
        return data_image_uri(target);
    }
    cached_attachment_uri(vault?, from, target, Instant::now())
}

/// How long a resolved attachment is trusted before the disk is asked again: a change the vault
/// index has not heard of yet (the watcher is still on its way) shows up within this time.
pub const ATTACHMENT_TTL: Duration = Duration::from_secs(1);

/// Addresses already resolved for one state of one vault index, by note and then by target.
#[derive(Default)]
struct Resolved {
    revision: u64,
    entries: usize,
    by_note: HashMap<PathBuf, HashMap<String, (Instant, Option<String>)>>,
}

thread_local! {
    static RESOLVED: RefCell<Resolved> = RefCell::default();
    #[cfg(test)]
    static RESOLUTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn attachment_uri(vault: &Vault, from: &Path, target: &str) -> Option<String> {
    #[cfg(test)]
    RESOLUTIONS.set(RESOLUTIONS.get() + 1);
    vault
        .resolve_attachment(from, target)
        .map(|path| format!("file://{}", path.display()))
}

/// `attachment_uri` without asking the disk again on every frame. Any change to the vault's
/// index changes [`Vault::revision`], which forgets everything.
fn cached_attachment_uri(vault: &Vault, from: &Path, target: &str, now: Instant) -> Option<String> {
    RESOLVED.with_borrow_mut(|resolved| {
        if resolved.revision != vault.revision() || resolved.entries >= 4096 {
            *resolved = Resolved {
                revision: vault.revision(),
                ..Default::default()
            };
        }
        if let Some((at, uri)) = resolved
            .by_note
            .get(from)
            .and_then(|targets| targets.get(target))
            && now.saturating_duration_since(*at) < ATTACHMENT_TTL
        {
            return uri.clone();
        }
        let uri = attachment_uri(vault, from, target);
        let targets = resolved.by_note.entry(from.to_owned()).or_default();
        if targets
            .insert(target.to_owned(), (now, uri.clone()))
            .is_none()
        {
            resolved.entries += 1;
        }
        uri
    })
}

/// URI scheme under which decoded inline `data:` images are served.
pub const DATA_IMAGE_SCHEME: &str = "data-image://";

type DataImages = std::collections::HashMap<String, (std::sync::Arc<[u8]>, &'static str)>;

fn data_images() -> &'static std::sync::Mutex<DataImages> {
    static IMAGES: std::sync::OnceLock<std::sync::Mutex<DataImages>> = std::sync::OnceLock::new();
    IMAGES.get_or_init(Default::default)
}

/// Decode a `data:image/...` URI (base64 or percent-encoded) once and return a
/// `data-image://<hash>.<ext>` URI; image loaders pick a decoder by extension.
pub fn data_image_uri(target: &str) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let (header, payload) = target.strip_prefix("data:")?.split_once(',')?;
    let mut fields = header.split(';');
    let mime = fields.next()?.trim().to_ascii_lowercase();
    let (extension, mime) = match mime.as_str() {
        "image/svg+xml" => ("svg", "image/svg+xml"),
        "image/png" => ("png", "image/png"),
        "image/jpeg" | "image/jpg" => ("jpg", "image/jpeg"),
        "image/gif" => ("gif", "image/gif"),
        "image/webp" => ("webp", "image/webp"),
        "image/bmp" => ("bmp", "image/bmp"),
        _ => return None,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    target.hash(&mut hasher);
    let uri = format!("{DATA_IMAGE_SCHEME}{:016x}.{extension}", hasher.finish());
    let mut images = data_images()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if !images.contains_key(&uri) {
        let bytes: Vec<u8> = if fields.any(|field| field.trim().eq_ignore_ascii_case("base64")) {
            use base64::Engine;
            let compact: String = percent_encoding::percent_decode_str(payload)
                .decode_utf8()
                .ok()?
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect();
            base64::engine::general_purpose::STANDARD_NO_PAD
                .decode(compact.trim_end_matches('='))
                .ok()?
        } else {
            percent_encoding::percent_decode_str(payload).collect()
        };
        if bytes.is_empty() {
            return None;
        }
        images.insert(uri.clone(), (bytes.into(), mime));
    }
    Some(uri)
}

/// The decoded bytes and mime type behind a `data-image://` URI.
pub fn data_image(uri: &str) -> Option<(std::sync::Arc<[u8]>, &'static str)> {
    data_images()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(uri)
        .cloned()
}

impl Vault {
    pub fn resolve_destination(&self, from: &Path, target: &str) -> Option<PathBuf> {
        self.resolve_attachment(from, target)
            .and_then(|path| path.strip_prefix(&self.root).ok().map(Path::to_owned))
            .or_else(|| self.resolve(from, target))
    }

    pub fn resolve_attachment(&self, from: &Path, target: &str) -> Option<PathBuf> {
        let target = target.split('|').next()?.split('#').next()?.trim();
        let decoded = paths::decode(target)?;
        let target = Path::new(&decoded);
        if target.is_absolute() || !is_image(target) {
            return None;
        }
        let sibling = paths::normalise(&from.parent().unwrap_or(Path::new("")).join(target));
        let root = paths::normalise(target);
        let indexed = sibling
            .as_ref()
            .filter(|path| self.attachments.contains(path))
            .or_else(|| root.as_ref().filter(|path| self.attachments.contains(path)));
        let relative = if let Some(path) = indexed {
            path
        } else {
            if target.components().count() != 1 {
                return None;
            }
            let mut matches = self
                .attachments
                .iter()
                .filter(|path| path.file_name() == target.file_name());
            let first = matches.next()?;
            if matches.next().is_some() {
                return None;
            }
            first
        };
        let absolute = self.root.join(relative).canonicalize().ok()?;
        (absolute.starts_with(&self.root) && absolute.is_file()).then_some(absolute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_data_images_resolve_to_decoded_bytes() {
        let svg = "data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%201%201%22%3E%3Crect%20width%3D%221%22%20height%3D%221%22%20fill%3D%22rgb(243%2C243%2C243)%22%2F%3E%3C%2Fsvg%3E";
        let uri = image_uri(None, Path::new("note.md"), svg).unwrap();
        assert!(uri.starts_with(DATA_IMAGE_SCHEME) && uri.ends_with(".svg"));
        let (bytes, mime) = data_image(&uri).unwrap();
        assert_eq!(mime, "image/svg+xml");
        assert!(
            std::str::from_utf8(&bytes)
                .unwrap()
                .starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\"")
        );

        let png = image_uri(
            None,
            Path::new("note.md"),
            "data:image/png;base64,iVBORw0KGgo=",
        )
        .unwrap();
        assert_eq!(&*data_image(&png).unwrap().0, b"\x89PNG\r\n\x1a\n");

        let display = prepare_images(&format!("![]({svg})"), |target| {
            image_uri(None, Path::new("note.md"), target)
        });
        assert!(!display.contains("rust-missing-image:"), "{display}");
        assert!(image_uri(None, Path::new("note.md"), "data:text/html,<b>x</b>").is_none());
    }

    #[test]
    fn resolved_attachments_are_reused_until_the_index_or_the_time_changes() {
        let root = std::env::temp_dir().join(format!(
            "rustidian-attachment-cache-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(root.join("pasta é")).unwrap();
        std::fs::write(root.join("a.png"), b"png").unwrap();
        std::fs::write(root.join("pasta é/foto 🎉.png"), b"png").unwrap();
        std::fs::write(root.join("Note.md"), "![[a.png]]").unwrap();
        let mut vault = Vault::open(&root).unwrap();
        let from = Path::new("Note.md");
        let targets = [
            "",
            "a.png",
            "foto 🎉.png",
            "pasta%20%C3%A9/foto%20%F0%9F%8E%89.png",
            "a.png|200",
            "não.png",
            "../fora.png",
        ];
        let now = Instant::now();
        for target in targets {
            assert_eq!(
                cached_attachment_uri(&vault, from, target, now),
                attachment_uri(&vault, from, target),
                "{target:?}"
            );
        }
        let before = RESOLUTIONS.get();
        let later = now + ATTACHMENT_TTL / 2;
        for target in targets {
            cached_attachment_uri(&vault, from, target, later);
        }
        assert_eq!(RESOLUTIONS.get(), before, "Nothing changed: no new lookup");
        assert!(cached_attachment_uri(&vault, from, "a.png", now).is_some());
        // Gone from the disk before the index hears of it: asked again after a while.
        std::fs::remove_file(root.join("a.png")).unwrap();
        assert!(cached_attachment_uri(&vault, from, "a.png", now + ATTACHMENT_TTL * 2).is_none());
        // A new index forgets everything at once.
        std::fs::write(root.join("b.png"), b"png").unwrap();
        assert!(cached_attachment_uri(&vault, from, "b.png", now).is_none());
        let revision = vault.revision();
        vault = Vault::open(&root).unwrap();
        assert_ne!(vault.revision(), revision);
        assert!(cached_attachment_uri(&vault, from, "b.png", now).is_some());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn web_images_are_not_requested_unless_allowed() {
        use std::cell::Cell;
        let note = "![logo](http://exemplo.invalido/x.png) e <img src=\"https://exemplo.invalido/y.png\" alt=\"y\">";
        let asked = Cell::new(Vec::<String>::new());
        let display = prepare_images(note, |target| {
            let mut seen = asked.take();
            seen.push(target.into());
            asked.set(seen);
            image_uri_with(None, Path::new("note.md"), target, false)
        });
        // Both images are drawn as blocked markers: no web address is left as a destination.
        assert_eq!(
            display.matches(BLOCKED_IMAGE_SCHEME).count(),
            2,
            "{display}"
        );
        assert!(!display.contains("](<http"), "{display}");
        assert!(!display.contains("src=\"http"), "{display}");
        assert_eq!(
            image_uri_with(
                None,
                Path::new("note.md"),
                "http://exemplo.invalido/x.png",
                false
            ),
            None
        );
        // With the setting on, the address passes through as before.
        assert_eq!(
            image_uri_with(
                None,
                Path::new("note.md"),
                "https://exemplo.invalido/y.png",
                true
            )
            .as_deref(),
            Some("https://exemplo.invalido/y.png")
        );
        // One image can be allowed alone, and caches of addresses hear of it.
        let generation = remote_images_generation();
        allow_remote_image("http://so-esta.invalido/z.png");
        assert!(remote_images_generation() > generation);
        assert!(remote_image_allowed("http://so-esta.invalido/z.png"));
        assert!(!remote_image_allowed("http://outra.invalido/z.png"));
    }
}
