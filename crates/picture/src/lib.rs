//! Opening pictures for the Way apps: PNG, JPEG, GIF, WebP, AVIF, JPEG XL, SVG, BMP, TIFF, ICO
//! and QOI, told apart by what's in the file rather than its name, turned the way the camera
//! was held, and scaled quickly. Everything here is slow work: call it off the window's thread.

mod avif;
mod details;
mod svg;

pub use details::{Details, details};

use fast_image_resize as fir;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, metadata::Orientation};
use std::{
    ffi::OsStr,
    fmt,
    io::Cursor,
    path::Path,
    time::Duration,
};

/// The most memory an animation's pictures may take together: later ones are left out.
const MAX_ANIMATION: usize = 1 << 30;
/// Frames shorter than this are shown for a tenth of a second, as browsers do.
const MIN_DELAY: Duration = Duration::from_millis(20);

/// Why a picture couldn't be opened, in words for people.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(why: impl fmt::Display) -> Self {
        Self(why.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Pixels: 8 bits each of blue, green, red and (not multiplied in) alpha, row after row.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pixels({}x{})", self.width, self.height)
    }
}

/// One picture of an animation, or the only one.
#[derive(Clone, Debug)]
pub struct Frame {
    pub pixels: Pixels,
    /// How long it's shown. Zero for a picture that doesn't move.
    pub delay: Duration,
}

#[derive(Clone, Debug)]
pub struct Picture {
    /// Never empty.
    pub frames: Vec<Frame>,
    /// The kind of file: "PNG", "JPEG"…
    pub kind: &'static str,
}

impl Picture {
    pub fn first(&self) -> &Pixels {
        &self.frames[0].pixels
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    fn still(image: DynamicImage, kind: &'static str) -> Self {
        Self { frames: vec![Frame { pixels: Pixels::from_image(image), delay: Duration::ZERO }], kind }
    }
}

const EXTENSIONS: [&str; 18] = [
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "avif", "jxl", "svg", "svgz", "bmp", "tif", "tiff",
    "ico", "qoi", "dib",
];

/// Whether a file looks like a picture this opens, by its name.
pub fn is_picture(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

pub fn open(path: &Path) -> Result<Picture> {
    decode(&std::fs::read(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Error::new("the file isn't there anymore"),
        std::io::ErrorKind::PermissionDenied => Error::new("this file isn't yours to read"),
        _ => Error::new(error),
    })?)
}

/// The major brand of an ISO media file (AVIF, HEIC), else nothing.
fn iso_brand(data: &[u8]) -> Option<&[u8]> {
    (data.get(4..8)? == b"ftyp").then(|| &data[8..data.len().min(12)])
}

pub fn decode(data: &[u8]) -> Result<Picture> {
    if data.is_empty() {
        return Err(Error::new("the file is empty"));
    }
    if data.starts_with(&[0xFF, 0x0A]) || data.starts_with(b"\0\0\0\x0CJXL ") {
        return jxl(data);
    }
    match iso_brand(data) {
        Some(b"avif" | b"avis") => return avif::decode(data),
        Some(b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"mif1") => {
            return Err(Error::new("HEIC pictures can't be opened yet"));
        }
        _ => {}
    }
    match image::guess_format(data) {
        Ok(ImageFormat::Gif) => {
            let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(data)).map_err(broken)?;
            animation(decoder.into_frames(), "GIF")
        }
        Ok(ImageFormat::WebP) => {
            let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(data)).map_err(broken)?;
            if decoder.has_animation() { animation(decoder.into_frames(), "WebP") } else { still(decoder, "WebP") }
        }
        Ok(ImageFormat::Png) => {
            let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(data), limits()).map_err(broken)?;
            if decoder.is_apng().map_err(broken)? {
                animation(decoder.apng().map_err(broken)?.into_frames(), "PNG")
            } else {
                still(decoder, "PNG")
            }
        }
        Ok(format) => {
            let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
            reader.limits(limits());
            still(reader.into_decoder().map_err(broken)?, kind(format))
        }
        Err(_) if svg::looks_like(data) => svg::decode(data),
        Err(_) => Err(Error::new("it isn't a kind of picture Wayview knows")),
    }
}

fn kind(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Ico => "ICO",
        ImageFormat::Qoi => "QOI",
        _ => "Picture",
    }
}

fn broken(error: impl fmt::Display) -> Error {
    Error::new(format!("the file is damaged ({error})"))
}

/// Large enough for a 500-megapixel picture.
fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(4 << 30);
    limits
}

fn still(mut decoder: impl ImageDecoder, kind: &'static str) -> Result<Picture> {
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    decoder.set_limits(limits()).map_err(broken)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(broken)?;
    image.apply_orientation(orientation);
    Ok(Picture::still(image, kind))
}

fn animation(frames: image::Frames<'_>, kind: &'static str) -> Result<Picture> {
    let mut out: Vec<Frame> = Vec::new();
    let mut memory = 0;
    for frame in frames {
        let frame = match frame {
            Ok(frame) => frame,
            // What came before a damaged part is still worth showing.
            Err(_) if !out.is_empty() => break,
            Err(error) => return Err(broken(error)),
        };
        let delay = Duration::from(frame.delay());
        let delay = if delay < MIN_DELAY { Duration::from_millis(100) } else { delay };
        let pixels = Pixels::from_image(frame.into_buffer().into());
        memory += pixels.bgra.len();
        if memory > MAX_ANIMATION && !out.is_empty() {
            break;
        }
        out.push(Frame { pixels, delay });
    }
    match out.as_mut_slice() {
        [] => return Err(Error::new("there's no picture in the file")),
        [only] => only.delay = Duration::ZERO,
        _ => {}
    }
    Ok(Picture { frames: out, kind })
}

fn jxl(data: &[u8]) -> Result<Picture> {
    // Turned the right way up by the decoder.
    let decoder = jxl_oxide::integration::JxlDecoder::new(Cursor::new(data)).map_err(broken)?;
    Ok(Picture::still(DynamicImage::from_decoder(decoder).map_err(broken)?, "JPEG XL"))
}

impl Pixels {
    fn from_image(image: DynamicImage) -> Self {
        let image = image.into_rgba8();
        let (width, height) = image.dimensions();
        let mut bgra = image.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Self { width, height, bgra }
    }

    /// The same picture at another size, sharp and without shimmer.
    pub fn scaled(&self, width: u32, height: u32) -> Result<Pixels> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return Ok(self.clone());
        }
        let from = fir::images::ImageRef::new(self.width, self.height, &self.bgra, fir::PixelType::U8x4).map_err(Error::new)?;
        let mut to = fir::images::Image::new(width, height, fir::PixelType::U8x4);
        let filter = if width < self.width { fir::FilterType::Lanczos3 } else { fir::FilterType::CatmullRom };
        // Alpha is multiplied in for the scaling, so see-through edges don't get dark rims.
        let options = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(filter));
        fir::Resizer::new().resize(&from, &mut to, &options).map_err(Error::new)?;
        Ok(Pixels { width, height, bgra: to.into_vec() })
    }

    /// The largest size with these proportions that fits in `width` × `height`, never larger than
    /// the picture itself.
    pub fn fitting(&self, width: u32, height: u32) -> (u32, u32) {
        let scale = (width as f64 / self.width as f64).min(height as f64 / self.height as f64).min(1.);
        let side = |length: u32| ((length as f64 * scale).round() as u32).max(1);
        (side(self.width), side(self.height))
    }

    /// A part of it. The part must be inside.
    pub fn part(&self, left: u32, top: u32, width: u32, height: u32) -> Pixels {
        let row = self.width as usize * 4;
        let (from, length) = (left as usize * 4, width as usize * 4);
        let bgra = self.bgra.chunks_exact(row).skip(top as usize).take(height as usize).flat_map(|r| &r[from..from + length]).copied().collect();
        Pixels { width, height, bgra }
    }

    /// Turned clockwise by `turns` quarter turns.
    pub fn turned(&self, turns: u32) -> Pixels {
        let (w, h) = (self.width as usize, self.height as usize);
        let from = self.bgra.as_chunks::<4>().0;
        let (width, height) = if turns % 2 == 1 { (h, w) } else { (w, h) };
        let mut bgra = Vec::with_capacity(self.bgra.len());
        for y in 0..height {
            for x in 0..width {
                let at = match turns % 4 {
                    0 => y * w + x,
                    1 => (h - 1 - x) * w + y,
                    2 => (h - 1 - y) * w + (w - 1 - x),
                    _ => x * w + (w - 1 - y),
                };
                bgra.extend_from_slice(&from[at]);
            }
        }
        Pixels { width: width as u32, height: height as u32, bgra }
    }

    /// As a PNG file, quickly made: for the clipboard.
    pub fn to_png(&self) -> Result<Vec<u8>> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        let mut rgba = self.bgra.clone();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let mut out = Vec::new();
        let encoder = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
        image::ImageEncoder::write_image(encoder, &rgba, self.width, self.height, image::ExtendedColorType::Rgba8).map_err(Error::new)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
