//! What a file says about its picture: when it was taken, and with what.

use exif::{In, Tag, Value};
use std::{fs::File, io::BufReader, path::Path};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub bytes: u64,
    /// "2026-11-14 17:12", as the camera's clock had it.
    pub taken: Option<String>,
    /// "Apple iPhone 15".
    pub camera: Option<String>,
    /// "f/1.8, 1/250 s, ISO 100".
    pub exposure: Option<String>,
}

/// Quick, but reads the file: call it off the window's thread.
pub fn details(path: &Path) -> Details {
    let mut out = Details { bytes: path.metadata().map_or(0, |m| m.len()), ..Default::default() };
    let Ok(file) = File::open(path) else { return out };
    let Ok(exif) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else { return out };
    let text = |tag| match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(parts) => Some(String::from_utf8_lossy(parts.first()?).trim_matches(['\0', ' ']).to_string()).filter(|t| !t.is_empty()),
        _ => None,
    };
    let number = |tag| match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first().map(|r| r.to_f64()).filter(|v| v.is_finite() && *v > 0.),
        value => value.get_uint(0).map(f64::from),
    };
    // Written "2026:11:14 17:12:09".
    out.taken = text(Tag::DateTimeOriginal).or_else(|| text(Tag::DateTime)).filter(|t| t.is_ascii() && t.len() >= 16 && !t.starts_with("0000")).map(|t| format!("{} {}", t[..10].replace(':', "-"), &t[11..16]));
    out.camera = match (text(Tag::Make), text(Tag::Model)) {
        // Many models name their maker already.
        (Some(make), Some(model)) if !model.to_lowercase().starts_with(&make.to_lowercase()) => Some(format!("{make} {model}")),
        (make, model) => model.or(make),
    };
    let exposure: Vec<String> = [
        number(Tag::FNumber).map(|f| format!("f/{}", (f * 10.).round() / 10.)),
        number(Tag::ExposureTime).map(|s| if s < 0.4 { format!("1/{} s", (1. / s).round()) } else { format!("{} s", (s * 10.).round() / 10.) }),
        number(Tag::PhotographicSensitivity).map(|iso| format!("ISO {iso}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    out.exposure = (!exposure.is_empty()).then(|| exposure.join(", "));
    out
}
