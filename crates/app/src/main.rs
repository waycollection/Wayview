//! Wayview: a picture viewer for Wayland.

mod files;
mod folder;
mod fonts;
mod icons;
mod settings;
mod view;
mod viewer;

use std::path::PathBuf;
use waykit::{App, Bounds, Theme, WindowBounds, WindowOptions, application, prelude::*, px, size};

fn main() {
    let path = std::env::args_os().skip(1).find(|argument| !argument.to_string_lossy().starts_with("--")).map(PathBuf::from);
    application().run(move |cx: &mut App| {
        Theme::follow_settings(Theme::black(), cx);
        cx.text_system().set_default_family(Some(fonts::TEXT.into()));
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("wayview".into()),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| viewer::Viewer::new(path, window, cx)),
        )
        .expect("a window could not be opened");
    });
}
