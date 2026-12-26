//! A product's artwork, decoded once and held in memory.
//!
//! The renderer drops a decoded image at the end of each frame it is unused
//! in, so a path handle re-decodes the JPEG on every return to Play. The RGBA
//! lives here instead. iced is built without codecs: every picture is decoded
//! here, and what cannot be read becomes [`placeholder`].

use std::path::Path;
use std::sync::OnceLock;

use iced::widget::image::Handle;
use image::imageops::FilterType;
use lightforge_core::assets::Branding;

/// Widest a background is kept: 1440p, behind a scrim.
const BACKGROUND_MAX_WIDTH: u32 = 2560;

/// Widest a product mark is kept: twice [`crate::theme::TILE`].
///
/// Marks come at 256px; reduced that far without mipmaps they alias. Twice
/// the tile is 1:1 on a 2x display and a clean 2:1 on 1x.
#[allow(clippy::cast_possible_truncation, reason = "a whole number of pixels")]
const MARK_MAX_WIDTH: u32 = (crate::theme::TILE * 2.0) as u32;

/// Widest a logo is kept. It is drawn at most a couple of hundred pixels tall.
const LOGO_MAX_WIDTH: u32 = 1024;

/// How many times its width a scaled picture may be tall.
///
/// Bounds height too: a 320x60000 file passes a width cap.
const MAX_TALL: u32 = 2;

/// What a picture that could not be decoded draws as: one transparent pixel.
///
/// One handle for the session, not a texture per failure.
pub fn placeholder() -> Handle {
    static EMPTY: OnceLock<Handle> = OnceLock::new();
    EMPTY.get_or_init(|| Handle::from_rgba(1, 1, vec![0, 0, 0, 0])).clone()
}

/// [`Branding`] with its images ready to draw.
#[derive(Debug, Clone)]
pub struct Art {
    pub branding: Branding,
    pub logo: Handle,
    /// The trimmed wordmark's width over its height.
    ///
    /// For sizing by area ([`crate::theme::logo_size`]); `1.0` if unmeasured.
    pub logo_aspect: f32,
    /// How much of the trimmed wordmark is the mark, and how much is glow.
    ///
    /// The fraction of the box the solid mark covers (Retail's halo is a
    /// third of it), so the mark, not the glow, gets the standard area.
    pub logo_ink: f32,
    pub background: Handle,
}

impl Art {
    /// `known` if it is this branding already, or [`Art::decode`]. Blocking.
    pub fn reuse(known: Option<Self>, branding: Branding) -> Self {
        match known {
            Some(art) if art.shows(&branding) => art,
            _ => Self::decode(branding),
        }
    }

    /// Whether `branding` is these very files. Not `==`: a file fetched in
    /// this run is marked so, and the same one from the cache is not.
    pub fn shows(&self, branding: &Branding) -> bool {
        self.branding.logo.path == branding.logo.path && self.branding.background.path == branding.background.path
    }

    /// Decode both images. Blocking and CPU-bound, call it off the UI thread.
    pub fn decode(branding: Branding) -> Self {
        let (logo, logo_aspect, logo_ink) = logo(&branding.logo.path);
        let background = background(&branding.background.path);
        Self {
            branding,
            logo,
            logo_aspect,
            logo_ink,
            background,
        }
    }
}

/// A product mark, decoded and scaled for the size it is actually drawn at.
///
/// A large reduction, so the sharper filter is worth it.
pub fn mark(path: &Path) -> Handle {
    try_mark(path).unwrap_or_else(placeholder)
}

/// [`mark`], or `None` for a file that does not decode, for a caller that
/// would rather draw nothing at all than an empty box.
pub fn try_mark(path: &Path) -> Option<Handle> {
    try_scale(path, MARK_MAX_WIDTH, FilterType::Lanczos3)
}

/// Decode a bundled image that is already at the size it is drawn.
///
/// Not `Handle::from_bytes`, for the reason at the top of this file.
/// Blocking: large pictures go off the UI thread.
pub fn decode_bundled(bytes: &'static [u8]) -> Handle {
    match image::load_from_memory(bytes) {
        Ok(decoded) => {
            let rgba = decoded.into_rgba8();
            Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
        }
        Err(e) => {
            crate::trace::mark(format_args!("bundled image failed to decode: {e}"));
            placeholder()
        }
    }
}

/// [`decode_bundled`] for a one-colour mark, redrawn in `color`: the alpha
/// is the shape, so only the colour of each pixel changes.
pub fn decode_bundled_in(bytes: &'static [u8], color: iced::Color) -> Handle {
    let Ok(decoded) = image::load_from_memory(bytes) else {
        return decode_bundled(bytes);
    };
    let mut rgba = decoded.into_rgba8();
    let [r, g, b, _] = color.into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0[..3].copy_from_slice(&[r, g, b]);
    }
    Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// A product wordmark, cropped to the pixels that are actually drawn.
///
/// Every logo shares a 704x440 canvas, but the marks inside differ (127px to
/// 440px tall); cropped, they read as one size.
///
/// Returns the image, its aspect, and its [`Art::logo_ink`] fraction.
#[allow(clippy::cast_possible_truncation, reason = "a ratio, and a scaled-down height")]
fn logo(path: &Path) -> (Handle, f32, f32) {
    let decoded = match decode(path, LOGO_MAX_WIDTH) {
        Ok(decoded) => decoded,
        Err(e) => {
            crate::trace::mark(format_args!("decode failed for {}: {e}", path.display()));
            return (placeholder(), 1.0, 1.0);
        }
    };

    let mut rgba = decoded.into_rgba8();
    if let Some((x, y, w, h)) = ink_bounds(&rgba, 0) {
        if (w, h) != (rgba.width(), rgba.height()) {
            rgba = image::imageops::crop(&mut rgba, x, y, w, h).to_image();
        }
    }

    // Measured on the cropped image, so both rectangles are in the same frame
    // and the fraction is simply one area over the other.
    let ink = match ink_bounds(&rgba, SOLID_ALPHA) {
        Some((_, _, w, h)) => {
            let full = f64::from(rgba.width()) * f64::from(rgba.height());
            match full > 0.0 {
                true => (f64::from(w) * f64::from(h) / full) as f32,
                false => 1.0,
            }
        }
        None => 1.0,
    };

    let rgba = match rgba.width() > LOGO_MAX_WIDTH {
        true => {
            let height = (u64::from(rgba.height()) * u64::from(LOGO_MAX_WIDTH)
                / u64::from(rgba.width())) as u32;
            image::imageops::resize(
                &rgba,
                LOGO_MAX_WIDTH,
                height.max(1),
                FilterType::Triangle,
            )
        }
        false => rgba,
    };

    let aspect = match rgba.height() > 0 {
        true => rgba.width() as f32 / rgba.height() as f32,
        false => 1.0,
    };
    (Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()), aspect, ink)
}

/// Where a logo's glow stops being glow and starts being the mark.
///
/// An eighth of full opacity; the exact value barely moves the bounds.
const SOLID_ALPHA: u8 = 32;

/// The smallest rectangle holding every pixel more opaque than `alpha`, as
/// `(x, y, width, height)`.
///
/// `None` without such a pixel. At `0` this is the crop; at [`SOLID_ALPHA`],
/// the mark the page is sized by.
fn ink_bounds(rgba: &image::RgbaImage, alpha: u8) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top) = (u32::MAX, u32::MAX);
    let (mut right, mut bottom) = (0_u32, 0_u32);
    for (x, y, pixel) in rgba.enumerate_pixels() {
        if pixel.0[3] <= alpha {
            continue;
        }
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    match left == u32::MAX {
        true => None,
        false => Some((left, top, right - left + 1, bottom - top + 1)),
    }
}

/// A page's backdrop.
///
/// Blizzard's are upright, for a client with the game's panel on the left:
/// the scene is at the left edge and fades into grey above, below and to the
/// right. Mirrored, so that it does not lie under our wordmark, and each row
/// carried on to the left in the colour it fades to.
fn background(path: &Path) -> Handle {
    let upright = decode(path, BACKGROUND_MAX_WIDTH).ok().filter(|art| art.height() > art.width());
    let Some(art) = upright.map(image::DynamicImage::into_rgba8) else {
        return load(path, BACKGROUND_MAX_WIDTH);
    };
    // The rows with something to see, in every background they have.
    let (top, height) = (art.height() * 13 / 100, art.height() * 72 / 100);
    let width = (height * 16 / 9).max(art.width());
    // By row, not `from_fn`: that is most of a second in a debug build.
    let (row, padding) = (art.width() as usize * 4, (width - art.width()) as usize);
    let mut wide = Vec::with_capacity(width as usize * height as usize * 4);
    for pixels in art.chunks_exact(row).skip(top as usize).take(height as usize) {
        wide.extend_from_slice(&pixels[row - 4..].repeat(padding));
        for pixel in pixels.rchunks_exact(4) {
            wide.extend_from_slice(pixel);
        }
    }
    Handle::from_rgba(width, height, wide)
}

/// The size a vector mark is drawn at before it is scaled like any other.
const SVG_SIDE: u16 = 256;

/// `None` for a file that is not an SVG.
fn svg(path: &Path) -> Option<image::DynamicImage> {
    use resvg::{tiny_skia, usvg};

    let bytes = std::fs::read(path).ok()?;
    if !bytes.trim_ascii_start().starts_with(b"<") {
        return None;
    }
    let tree = usvg::Tree::from_data(&bytes, &usvg::Options::default()).ok()?;
    let (side, size) = (f32::from(SVG_SIDE), tree.size());
    let scale = side / size.width().max(size.height());
    let centred = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate((side - size.width() * scale) / 2.0, (side - size.height() * scale) / 2.0);
    let mut drawn = tiny_skia::Pixmap::new(SVG_SIDE.into(), SVG_SIDE.into())?;
    resvg::render(&tree, centred, &mut drawn.as_mut());
    let rgba = drawn.pixels().iter().flat_map(|pixel| {
        let colour = pixel.demultiply();
        [colour.red(), colour.green(), colour.blue(), colour.alpha()]
    });
    image::RgbaImage::from_raw(SVG_SIDE.into(), SVG_SIDE.into(), rgba.collect()).map(image::DynamicImage::ImageRgba8)
}

/// Decode and downscale one image. An image this can't read is drawn as
/// [`placeholder`].
fn load(path: &Path, max_width: u32) -> Handle {
    // Triangle: under 2x behind a scrim, Lanczos only costs time.
    scale(path, max_width, FilterType::Triangle)
}

/// Decode a file, asking a JPEG to come out no larger than it needs to be.
///
/// Full-size decoding once cost 665 MB for 22 MB of thumbnails. A JPEG
/// (recognised by magic bytes) decodes at 1/2, 1/4 or 1/8 almost free; PNG is
/// decoded whole. Same 512 MiB limit as `Reader`.
fn decode(path: &Path, max_width: u32) -> image::ImageResult<image::DynamicImage> {
    use std::io::Read;

    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut magic = [0u8; 3];
    let is_jpeg = file.read_exact(&mut magic).is_ok() && magic == [0xFF, 0xD8, 0xFF];
    file.seek_relative(-(magic.len() as i64))?;

    if !is_jpeg {
        if let Some(mark) = svg(path) {
            return Ok(mark);
        }
        return image::ImageReader::new(file).with_guessed_format()?.decode();
    }

    // `jpeg-decoder` directly: image 0.25's JPEG decoder cannot scale.
    let jpeg_error = |e: jpeg_decoder::Error| {
        image::ImageError::Decoding(image::error::DecodingError::new(image::ImageFormat::Jpeg.into(), e))
    };
    let mut decoder = jpeg_decoder::Decoder::new(file);
    decoder.read_info().map_err(jpeg_error)?;
    // The decoder keeps the aspect ratio and stops at the first scale that
    // covers *either* side, which is the side the fit below is bound by.
    let width = u16::try_from(max_width).unwrap_or(u16::MAX);
    let height = u16::try_from(max_width.saturating_mul(MAX_TALL)).unwrap_or(u16::MAX);
    let (width, height) = decoder.scale(width, height).map_err(jpeg_error)?;
    let format = decoder.info().map(|info| info.pixel_format);
    // After the scale, so the check is for the buffer actually decoded.
    let bytes = u64::from(width) * u64::from(height) * format.map_or(4, |f| f.pixel_bytes() as u64);
    if bytes > image::Limits::default().max_alloc.unwrap_or(u64::MAX) {
        return Err(image::ImageError::Limits(image::error::LimitError::from_kind(
            image::error::LimitErrorKind::InsufficientMemory,
        )));
    }
    let pixels = decoder.decode().map_err(jpeg_error)?;
    let (width, height) = (u32::from(width), u32::from(height));
    let decoded = match format {
        Some(jpeg_decoder::PixelFormat::RGB24) => image::RgbImage::from_raw(width, height, pixels).map(image::DynamicImage::ImageRgb8),
        Some(jpeg_decoder::PixelFormat::L8) => image::GrayImage::from_raw(width, height, pixels).map(image::DynamicImage::ImageLuma8),
        _ => None,
    };
    // CMYK and 16-bit JPEGs are rare enough to decode whole.
    match decoded {
        Some(image) => Ok(image),
        None => image::open(path),
    }
}

fn scale(path: &Path, max_width: u32, filter: FilterType) -> Handle {
    try_scale(path, max_width, filter).unwrap_or_else(placeholder)
}

#[allow(clippy::cast_possible_truncation, reason = "scaled down, so no wider than the u32 it came from")]
fn try_scale(path: &Path, max_width: u32, filter: FilterType) -> Option<Handle> {
    let decoded = match decode(path, max_width) {
        Ok(decoded) => decoded,
        Err(e) => {
            crate::trace::mark(format_args!("decode failed for {}: {e}", path.display()));
            return None;
        }
    };

    let max_height = max_width.saturating_mul(MAX_TALL);
    let (w, h) = (decoded.width(), decoded.height());
    let decoded = if w > max_width || h > max_height {
        // Bound by whichever side is further over, in integers so a 1px
        // rounding never pushes the other side past its own limit.
        let (width, height) = match u64::from(w) * u64::from(max_height)
            >= u64::from(h) * u64::from(max_width)
        {
            true => (max_width, (u64::from(h) * u64::from(max_width) / u64::from(w)) as u32),
            false => ((u64::from(w) * u64::from(max_height) / u64::from(h)) as u32, max_height),
        };
        decoded.resize_exact(width.max(1), height.max(1), filter)
    } else {
        decoded
    };

    let rgba = decoded.into_rgba8();
    Some(Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba_size(handle: &Handle) -> Option<(u32, u32)> {
        match handle {
            Handle::Rgba { width, height, .. } => Some((*width, *height)),
            _ => None,
        }
    }

    fn write_jpeg(name: &str, width: u32, height: u32) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("lightforge-art-{}-{name}.jpg", std::process::id()));
        image::RgbImage::new(width, height).save(&path).unwrap();
        path
    }

    #[test]
    fn upright_art_is_mirrored_to_the_right_and_its_edge_carried_on() {
        let path = std::env::temp_dir().join(format!("lightforge-art-{}-upright.png", std::process::id()));
        let (scene, faded) = (image::Rgba([200, 0, 0, 255]), image::Rgba([22, 23, 29, 255]));
        image::RgbaImage::from_fn(768, 1000, |x, _| if x < 300 { scene } else { faded }).save(&path).unwrap();
        let handle = background(&path);
        let _ = std::fs::remove_file(&path);

        let Handle::Rgba { width, height, pixels, .. } = handle else { panic!("not decoded") };
        assert_eq!((width, height), (1280, 720));
        assert_eq!(pixels[..4], faded.0);
        assert_eq!(pixels[pixels.len() - 4..], scene.0);
    }

    #[test]
    fn a_vector_mark_is_centred_in_a_square() {
        let path = std::env::temp_dir().join(format!("lightforge-art-{}-mark", std::process::id()));
        let svg = r##"<svg width="20" height="10" xmlns="http://www.w3.org/2000/svg"><rect width="20" height="10" fill="#0000ff"/></svg>"##;
        std::fs::write(&path, svg).unwrap();
        let mark = decode(&path, 80).unwrap().into_rgba8();
        let _ = std::fs::remove_file(&path);
        assert_eq!(mark.dimensions(), (256, 256));
        assert_eq!((mark.get_pixel(128, 128).0, mark.get_pixel(128, 10).0), ([0, 0, 255, 255], [0; 4]));
    }

    #[test]
    fn wide_art_is_capped_keeping_its_aspect() {
        let path = write_jpeg("wide", 3840, 1600);
        let handle = load(&path, BACKGROUND_MAX_WIDTH);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((2560, 1066)));
    }

    /// The point of the JPEG path: the buffer that comes out of the decoder
    /// is already close to the size wanted, so the 33 MB full-resolution one
    /// is never allocated. A thumbnail is 320 wide, and 3840/8 = 480 is the
    /// smallest eighth that still covers it.
    #[test]
    fn a_large_jpeg_is_decoded_small_rather_than_decoded_and_shrunk() {
        let path = write_jpeg("dct", 3840, 2160);
        let decoded = decode(&path, 320).unwrap();
        let _ = std::fs::remove_file(&path);

        assert!(
            decoded.width() < 3840,
            "decoded at full size ({}x{}): the DCT scale was not applied",
            decoded.width(),
            decoded.height(),
        );
        assert!(
            decoded.width() >= 320,
            "decoded smaller than asked for ({}), which would soften the result",
            decoded.width(),
        );
        // Still the same picture, so the aspect has to survive.
        assert_eq!(decoded.width() * 2160 / 3840, decoded.height());
    }

    /// And the result is the same size it always was: the decoder gets it
    /// close, the resize lands it exactly.
    #[test]
    fn a_scaled_decode_still_ends_at_the_width_asked_for() {
        let path = write_jpeg("thumb", 2560, 1440);
        let width = 320;
        let handle = scale(&path, width, FilterType::Lanczos3);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((width, width * 1440 / 2560)));
    }

    /// A PNG has no such trick and must still come through whole.
    #[test]
    fn a_png_is_decoded_and_resized_as_before() {
        let path = std::env::temp_dir()
            .join(format!("lightforge-art-{}-plain.png", std::process::id()));
        image::RgbaImage::new(1024, 512).save(&path).unwrap();
        let handle = scale(&path, 256, FilterType::Triangle);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((256, 128)));
    }

    #[test]
    fn narrow_art_is_left_alone() {
        let path = write_jpeg("narrow", 1920, 1080);
        let handle = load(&path, BACKGROUND_MAX_WIDTH);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((1920, 1080)));
    }

    /// A wordmark on a canvas of empty space comes back as the wordmark.
    #[test]
    fn a_logos_transparent_border_is_cropped_away() {
        let mut canvas = image::RgbaImage::new(704, 440);
        for y in 150..280 {
            for x in 40..664 {
                canvas.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let path = std::env::temp_dir()
            .join(format!("lightforge-art-{}-padded.png", std::process::id()));
        canvas.save(&path).unwrap();
        let (handle, _, _) = logo(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((624, 130)));
    }

    /// Nothing to crop to is not a reason to crop to nothing.
    #[test]
    fn an_entirely_transparent_logo_is_left_whole() {
        let path = std::env::temp_dir()
            .join(format!("lightforge-art-{}-empty.png", std::process::id()));
        image::RgbaImage::new(64, 32).save(&path).unwrap();
        let (handle, _, _) = logo(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(rgba_size(&handle), Some((64, 32)));
    }

    /// A mark inside a halo is measured by the mark, not by the halo.
    #[test]
    fn a_soft_halo_does_not_count_toward_a_logos_size() {
        let mut canvas = image::RgbaImage::new(200, 100);
        // A faint wash over the whole canvas, with a solid block in the middle.
        for pixel in canvas.pixels_mut() {
            *pixel = image::Rgba([255, 255, 255, 8]);
        }
        for y in 25..75 {
            for x in 50..150 {
                canvas.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let path =
            std::env::temp_dir().join(format!("lightforge-art-{}-halo.png", std::process::id()));
        canvas.save(&path).unwrap();
        let (handle, aspect, ink) = logo(&path);
        let _ = std::fs::remove_file(&path);
        // The wash reaches the edges, so nothing is cropped and the aspect is
        // the canvas's, but only a quarter of it is the mark.
        assert_eq!(rgba_size(&handle), Some((200, 100)));
        assert!((aspect - 2.0).abs() < 0.01, "{aspect}");
        assert!((ink - 0.25).abs() < 0.01, "{ink}");
    }

    /// iced has no codecs of its own, so a path handed on would draw nothing
    /// anyway; what comes back is the one shared placeholder.
    #[test]
    fn unreadable_art_becomes_the_placeholder() {
        let path = std::env::temp_dir().join("lightforge-art-missing.jpg");
        let empty = placeholder();
        assert_eq!(load(&path, BACKGROUND_MAX_WIDTH).id(), empty.id());
        assert_eq!(logo(&path).0.id(), empty.id());
        assert!(try_mark(&path).is_none());

        let garbage = std::env::temp_dir()
            .join(format!("lightforge-art-{}-garbage.png", std::process::id()));
        std::fs::write(&garbage, b"\x89PNG not really").unwrap();
        let handle = scale(&garbage, 320, FilterType::Lanczos3);
        let _ = std::fs::remove_file(&garbage);
        assert_eq!(handle.id(), empty.id());
    }

    /// A tall JPEG is bounded by its height, in the decoder and in the fit.
    #[test]
    fn a_tall_jpeg_is_capped_by_its_height() {
        let path = write_jpeg("tall", 320, 8000);
        let decoded = decode(&path, 320).unwrap();
        let handle = scale(&path, 320, FilterType::Triangle);
        let _ = std::fs::remove_file(&path);
        assert!(decoded.height() < 8000, "decoded at full height ({})", decoded.height());
        assert_eq!(rgba_size(&handle), Some((25, 640)));
    }

    /// The generic path's allocation limit holds on the JPEG path too.
    #[test]
    fn a_jpeg_over_the_allocation_limit_is_refused() {
        // 40000x40000 RGB is 4.8 GB; even at an eighth it is 75 MB, so ask
        // for the full size and let only the limit stand in the way.
        let path = write_jpeg("huge-header", 8, 8);
        let mut bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        // Rewrite the frame header's height and width (SOF0, big-endian).
        let sof = bytes.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        bytes[sof + 5..sof + 7].copy_from_slice(&40000_u16.to_be_bytes());
        bytes[sof + 7..sof + 9].copy_from_slice(&40000_u16.to_be_bytes());
        let path = std::env::temp_dir()
            .join(format!("lightforge-art-{}-huge.jpg", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let result = decode(&path, u32::from(u16::MAX));
        let _ = std::fs::remove_file(&path);
        assert!(
            matches!(result, Err(image::ImageError::Limits(_))),
            "{:?}",
            result.map(|d| (d.width(), d.height())),
        );
    }
}

// ------------------------------------------------------- report screenshots --

/// Size and quality steps, tried in order until one fits [`SHOT_MAX_BYTES`].
///
/// The last pair is sent whatever it weighs.
const SHOT_STEPS: [(u32, u8); 4] = [(1280, 75), (1280, 55), (960, 55), (720, 45)];

/// What an embedded screenshot may weigh before it is squeezed again.
///
/// Embedded, because **GlitchTip drops envelope attachments** (hard-coded
/// `IgnoredItemType`). 400 KiB of JPEG is about 533 KiB of base64.
const SHOT_MAX_BYTES: usize = 400 * 1024;

/// A screenshot somebody chose for a bug report.
#[derive(Debug, Clone)]
pub struct Shot {
    /// The file's own name, which is what the report calls it.
    pub name: String,
    /// Encoded bytes exactly as they will be sent.
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
    pub size: (u32, u32),
    /// The same image, for the thumbnail in the dialog.
    pub preview: Handle,
}

/// Read an image from disk and re-encode it small enough to travel.
///
/// Fails on anything that is not an image.
#[allow(clippy::cast_possible_truncation, reason = "scaled down, so no wider than the u32 it came from")]
pub fn load_shot(path: &Path) -> Result<Shot, String> {
    let decoded = image::open(path).map_err(|e| format!("not an image: {e}"))?;
    let original = decoded.into_rgb8();

    let mut best: Option<(Vec<u8>, image::RgbImage)> = None;
    for (edge, quality) in SHOT_STEPS {
        let longest = original.width().max(original.height());
        let scaled = match longest > edge {
            true => {
                let scale = f64::from(edge) / f64::from(longest);
                let width = ((f64::from(original.width()) * scale) as u32).max(1);
                let height = ((f64::from(original.height()) * scale) as u32).max(1);
                image::imageops::resize(&original, width, height, FilterType::Triangle)
            }
            false => original.clone(),
        };

        // JPEG throughout: alpha is meaningless in a screenshot, and PNG of a
        // photographed monitor is several times the size for no gain.
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode_image(&scaled)
            .map_err(|e| format!("could not encode it: {e}"))?;
        let bytes = out.into_inner();

        let fits = bytes.len() <= SHOT_MAX_BYTES;
        best = Some((bytes, scaled));
        if fits {
            break;
        }
    }

    let (bytes, scaled) = best.expect("SHOT_STEPS is not empty");
    let size = (scaled.width(), scaled.height());
    // From the pixels already in hand, not the JPEG: iced has no
    // decoder of its own, and these are the same pixels the encoder was given.
    let rgba = image::DynamicImage::ImageRgb8(scaled).into_rgba8();
    let preview = Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "screenshot".to_owned());

    Ok(Shot { name, preview, bytes, media_type: "image/jpeg", size })
}
