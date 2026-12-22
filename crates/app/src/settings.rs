//! What's kept between runs: how large the app itself is, in `~/.config/wayview/zoom`.

use std::path::PathBuf;

const STEPS: [f32; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2.];

fn file() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(config.join("wayview/zoom"))
}

pub fn zoom() -> f32 {
    let kept = file().and_then(|file| std::fs::read_to_string(file).ok()).and_then(|text| text.trim().parse::<f32>().ok());
    kept.filter(|zoom| (0.5..=2.).contains(zoom)).unwrap_or(1.)
}

pub fn keep_zoom(zoom: f32) {
    if let Some(file) = file() {
        std::fs::create_dir_all(file.parent().unwrap_or(&file)).ok();
        std::fs::write(file, zoom.to_string()).ok();
    }
}

/// The next step up (1) or down (-1) from `zoom`, or no zoom (0).
pub fn stepped(zoom: f32, step: i32) -> f32 {
    match step {
        0 => 1.,
        1.. => STEPS.into_iter().find(|s| *s > zoom + 0.01).unwrap_or(STEPS[STEPS.len() - 1]),
        _ => STEPS.into_iter().rev().find(|s| *s < zoom - 0.01).unwrap_or(STEPS[0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        assert_eq!((stepped(1., 1), stepped(1., -1), stepped(1.5, 0)), (1.1, 0.9, 1.));
        assert_eq!((stepped(2., 1), stepped(0.5, -1)), (2., 0.5));
        assert_eq!(stepped(1.05, 1), 1.1);
    }
}
