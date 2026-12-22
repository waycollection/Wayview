use super::*;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};

/// 3 × 2: red, green, blue / white, black, see-through.
fn sample() -> RgbaImage {
    let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255], [0, 0, 0, 0]];
    RgbaImage::from_fn(3, 2, |x, y| Rgba(colors[(y * 3 + x) as usize]))
}

fn encoded(format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    sample().write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn pixel(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * p.width + x) * 4) as usize;
    p.bgra[at..at + 4].try_into().unwrap()
}

#[test]
fn lossless_formats_come_back_exactly() {
    for (format, name) in [(ImageFormat::Png, "PNG"), (ImageFormat::WebP, "WebP"), (ImageFormat::Tiff, "TIFF"), (ImageFormat::Qoi, "QOI")] {
        let picture = decode(&encoded(format)).unwrap();
        let p = picture.first();
        assert_eq!((picture.kind, p.width, p.height, picture.is_animated()), (name, 3, 2, false));
        assert_eq!(pixel(p, 0, 0), [0, 0, 255, 255], "{name}: red, as BGRA");
        assert_eq!(pixel(p, 2, 0), [255, 0, 0, 255], "{name}: blue");
        assert_eq!(pixel(p, 2, 1)[3], 0, "{name}: see-through");
    }
}

#[test]
fn turning_is_clockwise() {
    let picture = decode(&encoded(ImageFormat::Png)).unwrap();
    let p = picture.first();
    let once = p.turned(1);
    assert_eq!((once.width, once.height), (2, 3));
    assert_eq!(pixel(&once, 1, 0), pixel(p, 0, 0), "top left goes top right");
    assert_eq!(pixel(&once, 0, 0), pixel(p, 0, 1), "bottom left goes top left");
    assert_eq!(p.turned(2), once.turned(1));
    assert_eq!(p.turned(3), p.turned(2).turned(1));
    assert_eq!(&once.turned(3), p, "all the way round");
}

/// A JPEG whose camera was held sideways (orientation 6: turn it clockwise to see it).
#[test]
fn photos_are_turned_the_way_the_camera_was_held() {
    let photo = RgbaImage::from_fn(32, 16, |x, _| if x < 16 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
    let mut jpeg = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95);
    let mut exif = b"MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
    encoder.set_exif_metadata(std::mem::take(&mut exif)).unwrap();
    let rgb = DynamicImage::from(photo).into_rgb8();
    encoder.write_image(&rgb, 32, 16, ExtendedColorType::Rgb8).unwrap();
    let picture = decode(&jpeg).unwrap();
    let p = picture.first();
    assert_eq!((picture.kind, p.width, p.height), ("JPEG", 16, 32));
    let (top, bottom) = (pixel(p, 8, 4), pixel(p, 8, 28));
    assert!(top[2] > 200 && top[0] < 60, "the left half (red) is on top: {top:?}");
    assert!(bottom[0] > 200 && bottom[2] < 60, "the right half (blue) is below: {bottom:?}");
}

#[test]
fn animations_keep_their_frames_and_times() {
    let mut gif = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        for ms in [50, 0] {
            encoder.encode_frame(image::Frame::from_parts(sample(), 0, 0, image::Delay::from_numer_denom_ms(ms, 1))).unwrap();
        }
    }
    let picture = decode(&gif).unwrap();
    assert!(picture.is_animated());
    let delays: Vec<_> = picture.frames.iter().map(|f| f.delay.as_millis()).collect();
    assert_eq!(delays, [50, 100], "no time given means a tenth of a second");
}

#[test]
fn drawings_are_sharp_and_read_no_other_files() {
    let svg = br##"<?xml version="1.0"?><!-- a note --><svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#ff0000"/><image href="/etc/hostname" width="5" height="5"/></svg>"##;
    let picture = decode(svg).unwrap();
    let p = picture.first();
    assert_eq!((picture.kind, p.width, p.height), ("SVG", 2048, 1024));
    assert_eq!(pixel(p, 100, 900), [0, 0, 255, 255]);
    assert_eq!(pixel(p, 2000, 900)[3], 0);
}

#[test]
fn scaling_keeps_edges_clean() {
    // Red beside see-through: scaled, the see-through side mustn't darken the red.
    let half = RgbaImage::from_fn(64, 64, |x, _| if x < 32 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 0, 0]) });
    let small = Pixels::from_image(half.into()).scaled(15, 15).unwrap();
    assert_eq!((small.width, small.height, small.bgra.len()), (15, 15, 900));
    for p in small.bgra.as_chunks::<4>().0.iter().filter(|p| p[3] > 20) {
        assert!(p[2] > 240, "{p:?}");
    }
}

#[test]
fn fitting_never_enlarges() {
    let p = Pixels { width: 400, height: 100, bgra: vec![] };
    assert_eq!(p.fitting(200, 200), (200, 50));
    assert_eq!(p.fitting(4000, 4000), (400, 100));
    assert_eq!(p.fitting(1, 1), (1, 1));
}

#[test]
fn a_part_is_cut_out() {
    let picture = decode(&encoded(ImageFormat::Png)).unwrap();
    let part = picture.first().part(1, 0, 2, 2);
    assert_eq!((part.width, part.height), (2, 2));
    assert_eq!(pixel(&part, 0, 0), [0, 255, 0, 255]);
    assert_eq!(pixel(&part, 1, 1)[3], 0);
}

#[test]
fn a_png_for_the_clipboard_is_the_same_picture() {
    let picture = decode(&encoded(ImageFormat::Png)).unwrap();
    assert_eq!(decode(&picture.first().to_png().unwrap()).unwrap().first(), picture.first());
}

#[test]
fn what_isnt_a_picture_says_so() {
    for (data, words) in [(&b""[..], "empty"), (b"hello there", "kind of picture"), (b"\x89PNG\r\n\x1a\nxx", "damaged"), (b"\0\0\0\x18ftypheic\0\0\0\0", "HEIC")] {
        let error = decode(data).unwrap_err().to_string();
        assert!(error.contains(words), "{error}");
    }
}

#[test]
fn names() {
    for name in ["a.png", "A.JPG", "x.y.WebP", "drawing.svg", "new.jxl"] {
        assert!(is_picture(OsStr::new(name)), "{name}");
    }
    for name in ["png", ".png", "a.mp4", "a.png.txt"] {
        assert!(!is_picture(OsStr::new(name)), "{name}");
    }
}
