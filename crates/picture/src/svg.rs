//! Drawings.

use crate::{Error, Frame, Picture, Pixels, Result};
use resvg::{tiny_skia, usvg};
use std::{
    io::Read as _,
    sync::{Arc, OnceLock},
    time::Duration,
};

/// Drawn at least this large (its longer side), so it's still sharp when the window is large.
const LEAST: f32 = 2048.;
const MOST: f32 = 8192.;

pub fn looks_like(data: &[u8]) -> bool {
    let start = &data[..data.len().min(4096)];
    // Compressed (.svgz), or an `<svg` near the start, after comments and declarations.
    data.starts_with(&[0x1F, 0x8B]) || start.windows(4).any(|w| w == b"<svg")
}

fn options() -> usvg::Options<'static> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    let mut options = usvg::Options { fontdb: fonts.clone(), ..Default::default() };
    // A drawing can name other files: none are read, so opening one can't show what's elsewhere.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options
}

/// The most a compressed drawing may unpack to.
const MOST_UNPACKED: u64 = 64 << 20;

pub fn decode(data: &[u8]) -> Result<Picture> {
    if data.starts_with(&[0x1F, 0x8B]) {
        let mut plain = Vec::new();
        flate2::read::GzDecoder::new(data).take(MOST_UNPACKED).read_to_end(&mut plain).map_err(crate::broken)?;
        return if looks_like(&plain) && !plain.starts_with(&[0x1F, 0x8B]) { decode(&plain) } else { Err(Error::new("it isn't a kind of picture Wayview knows")) };
    }
    let tree = usvg::Tree::from_data(data, &options()).map_err(|error| Error::new(format!("the drawing is damaged ({error})")))?;
    let size = tree.size();
    let longer = size.width().max(size.height());
    let scale = (LEAST / longer).max(1.).min(MOST / longer);
    let side = |length: f32| ((length * scale).round() as u32).max(1);
    let (width, height) = (side(size.width()), side(size.height()));
    let mut canvas = tiny_skia::Pixmap::new(width, height).ok_or_else(|| Error::new("the drawing has no size"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut canvas.as_mut());
    let bgra = canvas.pixels().iter().flat_map(|p| {
        let p = p.demultiply();
        [p.blue(), p.green(), p.red(), p.alpha()]
    });
    Ok(Picture { frames: vec![Frame { pixels: Pixels { width, height, bgra: bgra.collect() }, delay: Duration::ZERO }], kind: "SVG" })
}
