use alloc::sync::Arc;

use emath::Vec2;
use epaint::Color32;

use super::{
    BytesLoader as _, ColorImage, Context, HashMap, ImagePoll, Mutex, SizeHint, SizedTexture,
    TextureHandle, TextureLoadResult, TextureLoader, TextureOptions, TexturePoll,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PrimaryKey {
    uri: String,
    texture_options: TextureOptions,
}

/// SVG:s might have several different sizes loaded
type Bucket = HashMap<Option<SizeHint>, Entry>;

struct Entry {
    last_used: u64,

    /// Size of the original SVG, if any, or the texel size of the image if not an SVG.
    source_size: Vec2,

    handle: TextureHandle,
}

#[derive(Default)]
struct State {
    pass_index: u64,
    cache: HashMap<PrimaryKey, Bucket>,
}

#[derive(Default)]
pub struct DefaultTextureLoader {
    state: Mutex<State>,
}

impl TextureLoader for DefaultTextureLoader {
    fn id(&self) -> &'static str {
        crate::generate_loader_id!(DefaultTextureLoader)
    }

    fn load(
        &self,
        ctx: &Context,
        uri: &str,
        texture_options: TextureOptions,
        size_hint: SizeHint,
    ) -> TextureLoadResult {
        let svg_size_hint = if is_svg(uri) {
            // For SVGs it's important that we render at the desired size,
            // or we might get a blurry image when we scale it up.
            // So we make the size hint a part of the cache key.
            // This might lead to a lot of extra entries for the same SVG file,
            // which is potentially wasteful of RAM, but better that than blurry images.
            Some(size_hint)
        } else {
            // For other images we just use one cache value, no matter what the size we render at.
            None
        };

        let mut state = self.state.lock();
        let State { pass_index, cache } = &mut *state;

        let bucket = cache
            .entry(PrimaryKey {
                uri: uri.to_owned(),
                texture_options,
            })
            .or_default();

        if let Some(texture) = bucket.get_mut(&svg_size_hint) {
            texture.last_used = *pass_index;
            let texture = SizedTexture::new(texture.handle.id(), texture.source_size);
            Ok(TexturePoll::Ready { texture })
        } else {
            match ctx.try_load_image(uri, size_hint)? {
                ImagePoll::Pending { size } => Ok(TexturePoll::Pending { size }),
                ImagePoll::Ready { image } => {
                    // The layout keeps the original size, even if the texture is smaller.
                    let source_size = image.source_size;
                    // Rustidian: the backend panics on a texture larger than it supports.
                    let max_side = ctx.input(|i| i.max_texture_side);
                    let image = fit_to_max_side(image, max_side);
                    let handle = ctx.load_texture(uri, image, texture_options);
                    let texture = SizedTexture::new(handle.id(), source_size);
                    bucket.insert(
                        svg_size_hint,
                        Entry {
                            last_used: *pass_index,
                            source_size,
                            handle,
                        },
                    );
                    let reduce_texture_memory = ctx.options(|o| o.reduce_texture_memory);
                    if reduce_texture_memory {
                        let loaders = ctx.loaders();
                        loaders.include.forget(uri);
                        for loader in loaders.bytes.lock().iter().rev() {
                            loader.forget(uri);
                        }
                        for loader in loaders.image.lock().iter().rev() {
                            loader.forget(uri);
                        }
                    }
                    Ok(TexturePoll::Ready { texture })
                }
            }
        }
    }

    fn forget(&self, uri: &str) {
        log::trace!("forget {uri:?}");

        self.state.lock().cache.retain(|key, _value| key.uri != uri);
    }

    fn forget_all(&self) {
        log::trace!("forget all");

        self.state.lock().cache.clear();
    }

    fn end_pass(&self, pass_index: u64) {
        let mut state = self.state.lock();
        state.pass_index = pass_index;

        let State { pass_index, cache } = &mut *state;

        cache.retain(|_key, bucket| {
            if 2 <= bucket.len() {
                // There are multiple textures of the same URI (e.g. SVGs of different scales).
                // This could be because someone has an SVG in a resizable container,
                // and so we get a lot of different sizes of it.
                // This could wast VRAM, so we remove the ones that are not used in this frame.
                bucket.retain(|_, texture| *pass_index <= texture.last_used + 1);
            }
            !bucket.is_empty()
        });
    }

    fn byte_size(&self) -> usize {
        self.state
            .lock()
            .cache
            .values()
            .map(|bucket| {
                bucket
                    .values()
                    .map(|texture| texture.handle.byte_size())
                    .sum::<usize>()
            })
            .sum()
    }
}

fn is_svg(uri: &str) -> bool {
    super::has_extension(uri, "svg")
}

/// Shrink `image`, keeping its aspect ratio, so that neither side exceeds `max_side`.
///
/// Each new texel is the average of the block of old texels it covers (box filter).
/// An image that already fits is returned as is, without a copy.
fn fit_to_max_side(image: Arc<ColorImage>, max_side: usize) -> Arc<ColorImage> {
    let [width, height] = image.size;
    let longest = width.max(height);
    if longest <= max_side || max_side == 0 {
        return image;
    }

    let scaled = |side: usize| {
        let scaled = side as u64 * max_side as u64 / longest as u64;
        (scaled as usize).max(1).min(side)
    };
    let (new_width, new_height) = (scaled(width), scaled(height));

    let mut pixels = Vec::with_capacity(new_width * new_height);
    for y in 0..new_height {
        let top = y * height / new_height;
        let bottom = (y + 1) * height / new_height;
        for x in 0..new_width {
            let left = x * width / new_width;
            let right = (x + 1) * width / new_width;

            // `Color32` is premultiplied, so a plain average treats transparency correctly.
            let mut sum = [0_u64; 4];
            for row in top..bottom {
                for pixel in &image.pixels[row * width + left..row * width + right] {
                    for (total, channel) in sum.iter_mut().zip(pixel.to_array()) {
                        *total += u64::from(channel);
                    }
                }
            }
            let count = ((bottom - top) * (right - left)) as u64;
            let [r, g, b, a] = sum.map(|total| ((total + count / 2) / count) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }

    Arc::new(ColorImage::new([new_width, new_height], pixels).with_source_size(image.source_size))
}
