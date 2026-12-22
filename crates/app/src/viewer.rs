//! The window: the picture, and the glass controls over it.

use crate::{
    files,
    folder::{Folder, name},
    fonts, icons, settings,
    view::{Place, Space},
};
use image::{Frame, RgbaImage};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use waykit::{
    ActiveTheme as _, App, Bounds, ClipboardEntry, ClipboardFileOperation, ClipboardItem, Context, Corners, CursorStyle, Div,
    ExternalPaths, FocusHandle, FontWeight, Image, ImageFormat, ImageSource, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PathPromptOptions, PinchEvent, Pixels as Px, Point, Render,
    RenderImage, ScrollDelta, ScrollWheelEvent, SharedString, Stateful, Window, canvas,
    components::{Menu, MenuAlign, MenuItem, MenuPlacement, ShowToast as _, Toast, ToastKind, toasts},
    div, img, point, prelude::*, px, size, svg,
};
use waypicture::{Details, Picture, Pixels};

/// Pieces of a picture larger than this (each way) are given to the graphics card separately.
const TILE: u32 = 4096;
/// Thumbnails kept.
const THUMBS: usize = 400;
/// How long "Copied" stays.
const COPIED: Duration = Duration::from_millis(1600);
/// How long the controls stay in fullscreen once the pointer rests.
const REST: Duration = Duration::from_millis(2500);

/// The picture in the window.
struct Shown {
    path: PathBuf,
    /// As it's drawn, turned.
    picture: Arc<Picture>,
    turns: u32,
    /// Pieces of it at its own size, made as they're needed.
    tiles: HashMap<(u32, u32), Arc<RenderImage>>,
    /// It at the size it's shown, when that's smaller than its own.
    sized: Option<Arc<RenderImage>>,
    /// The size `sized` has, or is being made at.
    sizing: (u32, u32),
    /// Every frame of an animation, and which is on.
    moving: Option<Arc<RenderImage>>,
    frame: usize,
}

impl Shown {
    fn size(&self) -> (u32, u32) {
        let first = self.picture.first();
        (first.width, first.height)
    }
}

/// What opening a picture made, off the window's thread.
struct Opened {
    picture: Arc<Picture>,
    sized: Option<(Arc<RenderImage>, (u32, u32))>,
    moving: Option<Arc<RenderImage>>,
}

pub struct Viewer {
    focus: FocusHandle,
    folder: Folder,
    shown: Option<Shown>,
    /// Why the current file isn't shown.
    problem: Option<SharedString>,
    /// Goes up with every picture asked for, so late answers are dropped.
    asked: u64,
    /// Pictures opened lately, and the next ones, opened ahead.
    ready: Vec<(PathBuf, Arc<Picture>)>,
    space: Space,
    /// Where the picture is, and where it's going.
    place: Place,
    target: Place,
    /// It fits the window, and keeps fitting as the window changes.
    fitted: bool,
    stepped: Instant,
    dragging: Option<Point<Px>>,
    /// `None` while one is being made, or if it can't be.
    thumbs: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    details: Option<(PathBuf, Details)>,
    info: bool,
    menu: Option<(Point<Px>, Instant)>,
    copied: Option<Instant>,
    pointer_moved: Instant,
}

fn drawable(pixels: &Pixels) -> Frame {
    Frame::new(RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra.clone()).expect("four bytes a pixel"))
}

fn render_image(pixels: &Pixels) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![drawable(pixels)]))
}

/// Everything slow about showing a picture. `space` is where it goes.
fn opened(picture: Arc<Picture>, space: Space) -> Opened {
    let first = picture.first();
    let moving = picture.is_animated().then(|| Arc::new(RenderImage::new(picture.frames.iter().map(|f| drawable(&f.pixels)).collect::<Vec<_>>())));
    let size = (first.width, first.height);
    let (_, _, width, height) = Place::fitting(&space, size).bounds(&space, size);
    let small = (width as u32, height as u32);
    let sized = (moving.is_none() && small.0 < size.0).then(|| first.scaled(small.0, small.1).ok()).flatten();
    Opened { sized: sized.map(|p| (render_image(&p), small)), moving, picture }
}

impl Viewer {
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            focus: cx.focus_handle(),
            folder: Folder::default(),
            shown: None,
            problem: None,
            asked: 0,
            ready: Vec::new(),
            space: Space::default(),
            place: Place { scale: 1., x: 0., y: 0. },
            target: Place { scale: 1., x: 0., y: 0. },
            fitted: true,
            stepped: Instant::now(),
            dragging: None,
            thumbs: HashMap::new(),
            details: None,
            info: false,
            menu: None,
            copied: None,
            pointer_moved: Instant::now(),
        };
        window.focus(&this.focus, cx);
        window.set_zoom(settings::zoom(), cx);
        this.space = this.space_in(window);
        if let Some(path) = path {
            this.open(&path, window, cx);
        }
        this
    }

    fn space_in(&self, window: &Window) -> Space {
        let scale = window.scale_factor() as f64;
        let viewport = window.viewport_size();
        let (top, bottom, sides) = if window.is_fullscreen() { (0., 0., 0.) } else { (68., 96., 12.) };
        Space {
            width: f32::from(viewport.width) as f64 * scale,
            height: f32::from(viewport.height) as f64 * scale,
            top: top * scale,
            bottom: bottom * scale,
            sides: sides * scale,
        }
    }

    /// Opens a picture, or a folder of them.
    fn open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.folder = Folder::around(path);
        if self.folder.paths.is_empty() {
            self.clear(window, cx);
            self.problem = Some("There are no pictures in that folder".into());
            cx.notify();
        } else {
            self.show(self.folder.at, window, cx);
        }
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder.paths.len() > 1
            && let Some(at) = self.folder.beside(by)
        {
            self.show(at, window, cx);
        }
    }

    /// Shows the folder's picture `at`. The one before stays until it's ready, which is usually
    /// within a frame or two.
    fn show(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.folder.paths.get(at).cloned() else { return };
        self.folder.at = at;
        self.asked += 1;
        self.menu = None;
        self.copied = None;
        window.set_window_title(&name(&path));
        let (asked, space) = (self.asked, self.space);
        let known = self.ready.iter().find(|(p, _)| *p == path).map(|(_, picture)| picture.clone());
        cx.spawn_in(window, async move |this, cx| {
            let from = path.clone();
            let work = cx.background_executor().spawn(async move {
                let picture = match known {
                    Some(picture) => picture,
                    None => Arc::new(waypicture::open(&from)?),
                };
                Ok::<_, waypicture::Error>((opened(picture, space), waypicture::details(&from)))
            });
            let made = work.await;
            this.update_in(cx, |this, window, cx| {
                if this.asked != asked {
                    return;
                }
                this.clear(window, cx);
                match made {
                    Ok((opened, details)) => {
                        this.keep(path.clone(), opened.picture.clone());
                        this.details = Some((path.clone(), details));
                        this.present(path, opened, 0, window, cx);
                        this.open_ahead(cx);
                    }
                    Err(error) => this.problem = Some(format!("Can't open {}: {error}", name(&path)).into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes the picture out of the window, and its pixels off the graphics card.
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        if let Some(shown) = self.shown.take() {
            for image in shown.tiles.into_values().chain(shown.sized).chain(shown.moving) {
                cx.drop_image(image, Some(window));
            }
        }
    }

    fn present(&mut self, path: PathBuf, opened: Opened, turns: u32, window: &mut Window, cx: &mut Context<Self>) {
        let size = (opened.picture.first().width, opened.picture.first().height);
        self.fitted = true;
        self.space = self.space_in(window);
        self.target = Place::fitting(&self.space, size);
        self.place = self.target;
        let (sized, sizing) = opened.sized.map_or((None, (0, 0)), |(image, size)| (Some(image), size));
        let animated = opened.moving.is_some();
        self.shown = Some(Shown { path, picture: opened.picture, turns, tiles: HashMap::new(), sized, sizing, moving: opened.moving, frame: 0 });
        if animated {
            self.play(cx);
        }
    }

    /// Goes through an animation's frames while it's shown.
    fn play(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let picture = shown.picture.clone();
        cx.spawn(async move |this, cx| {
            let mut frame = 0;
            loop {
                cx.background_executor().timer(picture.frames[frame].delay).await;
                frame = (frame + 1) % picture.frames.len();
                let on = this.update(cx, |this, cx| {
                    let shown = this.shown.as_mut().filter(|s| Arc::ptr_eq(&s.picture, &picture));
                    let on = shown.is_some();
                    if let Some(shown) = shown {
                        shown.frame = frame;
                        cx.notify();
                    }
                    on
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn keep(&mut self, path: PathBuf, picture: Arc<Picture>) {
        self.ready.retain(|(p, _)| *p != path);
        self.ready.push((path, picture));
        // This one and those around it. The oldest go first.
        while self.ready.len() > 5 {
            self.ready.remove(0);
        }
    }

    /// Opens the pictures on either side, so going to them is instant.
    fn open_ahead(&mut self, cx: &mut Context<Self>) {
        let asked = self.asked;
        let beside: Vec<PathBuf> = [1, -1].into_iter().filter_map(|by| self.folder.beside(by)).map(|at| self.folder.paths[at].clone()).filter(|p| !self.ready.iter().any(|(r, _)| r == p)).collect();
        cx.spawn(async move |this, cx| {
            for path in beside {
                let from = path.clone();
                let made = cx.background_executor().spawn(async move { waypicture::open(&from) }).await;
                let go_on = this.update(cx, |this, _| {
                    if let Ok(picture) = made
                        && this.asked == asked
                    {
                        this.keep(path, Arc::new(picture));
                    }
                    this.asked == asked
                });
                if !go_on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn turn(&mut self, turns: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let (path, picture, space, asked) = (shown.path.clone(), shown.picture.clone(), self.space, self.asked);
        let total = (shown.turns + turns) % 4;
        cx.spawn_in(window, async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                let frames = picture.frames.iter().map(|f| waypicture::Frame { pixels: f.pixels.turned(turns), delay: f.delay }).collect();
                opened(Arc::new(Picture { frames, kind: picture.kind }), space)
            });
            let made = work.await;
            this.update_in(cx, |this, window, cx| {
                if this.asked == asked {
                    this.clear(window, cx);
                    this.present(path, made, total, window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // Zooming and moving.

    /// `at` in screen pixels, from the middle of the space.
    fn from_middle(&self, at: Point<Px>, window: &Window) -> (f64, f64) {
        let scale = window.scale_factor() as f64;
        let (x, y) = self.space.middle();
        (f32::from(at.x) as f64 * scale - x, f32::from(at.y) as f64 * scale - y)
    }

    fn zoom(&mut self, by: f64, at: Option<Point<Px>>, window: &Window, cx: &mut Context<Self>) {
        let Some(size) = self.shown.as_ref().map(Shown::size) else { return };
        let at = at.map_or((0., 0.), |at| self.from_middle(at, window));
        self.go_to(self.target.zoomed(by, at, &self.space, size), cx);
        self.fitted = false;
    }

    /// 100%: one of the picture's pixels to one of the screen's.
    fn actual_size(&mut self, at: Option<Point<Px>>, window: &Window, cx: &mut Context<Self>) {
        self.zoom(1. / self.target.scale, at, window, cx);
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        let Some(size) = self.shown.as_ref().map(Shown::size) else { return };
        self.go_to(Place::fitting(&self.space, size), cx);
        self.fitted = true;
    }

    fn go_to(&mut self, target: Place, cx: &mut Context<Self>) {
        if self.place == self.target {
            self.stepped = Instant::now();
        }
        self.target = target;
        cx.notify();
    }

    /// Moves the picture on toward where it's going, and follows the window's size.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.space_in(window);
        let Some(size) = self.shown.as_ref().map(Shown::size) else {
            self.space = space;
            return;
        };
        if space != self.space {
            self.space = space;
            self.target = if self.fitted { Place::fitting(&space, size) } else { self.target.kept_in(&space, size) };
            self.place = self.target;
        }
        let now = Instant::now();
        if self.place != self.target {
            let passed = now.duration_since(self.stepped).as_secs_f64().min(0.05);
            self.place = self.place.toward(self.target, 1. - (-passed * 22.).exp());
            if self.place.is_near(self.target, size) {
                self.place = self.target;
            }
            window.request_animation_frame();
        }
        self.stepped = now;
        if self.place == self.target {
            self.sharpen(window, cx);
        }
    }

    /// Makes the picture at exactly the size it's shown, when that's smaller than its own: the
    /// graphics card alone would leave it jagged.
    fn sharpen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (place, space, asked) = (self.place, self.space, self.asked);
        let Some(shown) = &mut self.shown else { return };
        let size = shown.size();
        let (_, _, width, height) = place.bounds(&space, size);
        let wanted = (width as u32, height as u32);
        if place.scale >= 1. || shown.moving.is_some() || shown.sizing == wanted {
            return;
        }
        shown.sizing = wanted;
        let picture = shown.picture.clone();
        cx.spawn_in(window, async move |this, cx| {
            // Waits a moment: while a window is being resized, every size but the last is wasted.
            cx.background_executor().timer(Duration::from_millis(40)).await;
            let still = this.update(cx, |this, _| this.asked == asked && this.shown.as_ref().is_some_and(|s| s.sizing == wanted));
            if !still.unwrap_or(false) {
                return;
            }
            let from = picture.clone();
            let made = cx.background_executor().spawn(async move { from.first().scaled(wanted.0, wanted.1).ok().map(|p| render_image(&p)) }).await;
            this.update_in(cx, |this, window, cx| {
                if let Some(shown) = this.shown.as_mut().filter(|s| s.sizing == wanted && Arc::ptr_eq(&s.picture, &picture))
                    && let Some(old) = std::mem::replace(&mut shown.sized, made)
                {
                    cx.drop_image(old, Some(window));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What to draw, and where in the window.
    fn pieces(&mut self, window: &Window) -> Vec<(Bounds<Px>, Arc<RenderImage>, usize)> {
        let (place, space) = (self.place, self.space);
        let Some(shown) = &mut self.shown else { return Vec::new() };
        let whole = shown.size();
        let (left, top, width, height) = place.bounds(&space, whole);
        let scale = window.scale_factor();
        let bounds = |x: f64, y: f64, w: f64, h: f64| Bounds { origin: point(px(x as f32 / scale), px(y as f32 / scale)), size: size(px(w as f32 / scale), px(h as f32 / scale)) };
        if let Some(moving) = &shown.moving {
            return vec![(bounds(left, top, width, height), moving.clone(), shown.frame)];
        }
        if place.scale < 1.
            && let Some(sized) = &shown.sized
        {
            return vec![(bounds(left, top, width, height), sized.clone(), 0)];
        }
        let mut out = Vec::new();
        let edge = |start: f64, at: u32, whole: u32, length: f64| start + (at as f64 / whole as f64 * length).round();
        for ty in 0..whole.1.div_ceil(TILE) {
            for tx in 0..whole.0.div_ceil(TILE) {
                let (x, y) = (tx * TILE, ty * TILE);
                let (w, h) = (TILE.min(whole.0 - x), TILE.min(whole.1 - y));
                let (l, r) = (edge(left, x, whole.0, width), edge(left, x + w, whole.0, width));
                let (t, b) = (edge(top, y, whole.1, height), edge(top, y + h, whole.1, height));
                if r <= 0. || b <= 0. || l >= space.width || t >= space.height {
                    continue;
                }
                let picture = &shown.picture;
                let image = shown.tiles.entry((tx, ty)).or_insert_with(|| {
                    let first = picture.first();
                    if (w, h) == whole { render_image(first) } else { render_image(&first.part(x, y, w, h)) }
                });
                out.push((bounds(l, t, r - l, b - t), image.clone(), 0));
            }
        }
        out
    }

    // What the buttons do.

    fn path(&self) -> Option<PathBuf> {
        self.folder.current().cloned()
    }

    /// Puts the picture on the clipboard, as a PNG: what nearly every app pastes.
    fn copy_picture(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let (picture, path, turned) = (shown.picture.clone(), shown.path.clone(), shown.turns != 0);
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                // A PNG goes as it is, colors and all.
                if picture.kind == "PNG" && !turned && let Ok(bytes) = std::fs::read(&path) {
                    return Ok(bytes);
                }
                picture.first().to_png()
            });
            let made = work.await;
            this.update(cx, |this, cx| match made {
                Ok(bytes) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes)));
                    this.copied = Some(Instant::now());
                    cx.notify();
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(COPIED).await;
                        this.update(cx, |_, cx| cx.notify()).ok();
                    })
                    .detach();
                }
                Err(error) => cx.show_toast(Toast::new(format!("Couldn't copy it: {error}")).kind(ToastKind::Error)),
            })
            .ok();
        })
        .detach();
    }

    fn copy_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path() else { return };
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![path].into()))],
            file_operation: ClipboardFileOperation::Copy,
        });
        cx.show_toast(Toast::new("File copied").kind(ToastKind::Success));
    }

    fn copy_path(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path() else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(path.to_string_lossy().into_owned()));
        cx.show_toast(Toast::new("Path copied").kind(ToastKind::Success));
    }

    fn show_in_folder(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path() else { return };
        cx.spawn(async move |_, cx| {
            let done = cx.background_executor().spawn(async move { files::show_in_folder(&path) }).await;
            if let Err(error) = done {
                cx.update(|cx| cx.show_toast(Toast::new(format!("No file manager answered: {error}")).kind(ToastKind::Error)));
            }
        })
        .detach();
    }

    fn throw_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let from = path.clone();
            let done = cx.background_executor().spawn(async move { files::to_trash(&from) }).await;
            this.update_in(cx, |this, window, cx| {
                if let Err(error) = done {
                    cx.show_toast(Toast::new(format!("Couldn't move it to the Trash: {error}")).kind(ToastKind::Error));
                    return;
                }
                let was_current = this.folder.current() == Some(&path);
                this.folder.remove(&path);
                if this.folder.paths.is_empty() {
                    this.clear(window, cx);
                    this.asked += 1;
                    this.problem = Some("No more pictures here".into());
                } else if was_current {
                    this.show(this.folder.at, window, cx);
                }
                let viewer = cx.entity().downgrade();
                cx.show_toast(Toast::new("Moved to Trash").action("Undo", move |window, cx| {
                    let path = path.clone();
                    let viewer = viewer.clone();
                    window
                        .spawn(cx, async move |cx| {
                            let from = path.clone();
                            let done = cx.background_executor().spawn(async move { files::put_back(&from) }).await;
                            viewer
                                .update_in(cx, |this, window, cx| match done {
                                    Ok(()) => this.open(&path, window, cx),
                                    Err(error) => cx.show_toast(Toast::new(format!("Couldn't put it back: {error}")).kind(ToastKind::Error)),
                                })
                                .ok();
                        })
                        .detach();
                }));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks which picture to open.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asked.await
                && let Some(path) = paths.first()
            {
                this.update_in(cx, |this, window, cx| this.open(path, window, cx)).ok();
            }
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let (control, shift, alt) = (stroke.modifiers.control, stroke.modifiers.shift, stroke.modifiers.alt);
        match (control, stroke.key.as_str()) {
            (true, "c") if shift => self.copy_file(cx),
            (true, "c") if alt => self.copy_path(cx),
            (true, "c") => self.copy_picture(cx),
            (true, "e") => self.show_in_folder(cx),
            (true, "o") => self.ask(window, cx),
            (true, "w" | "q") => window.remove_window(),
            // With Ctrl the app itself, alone the picture.
            (true, "+" | "=") => self.zoom_app(1, window, cx),
            (true, "-" | "_") => self.zoom_app(-1, window, cx),
            (true, "0") => self.zoom_app(0, window, cx),
            (false, "+" | "=") => self.zoom(1.25, None, window, cx),
            (false, "-") => self.zoom(0.8, None, window, cx),
            (false, "0") => self.fit(cx),
            (false, "1") => self.actual_size(None, window, cx),
            (false, "left" | "backspace") => self.step(-1, window, cx),
            (false, "right" | "space") => self.step(1, window, cx),
            (false, "home") => self.show(0, window, cx),
            (false, "end") => self.show(self.folder.paths.len().saturating_sub(1), window, cx),
            (false, "r") => self.turn(if shift { 3 } else { 1 }, window, cx),
            (false, "i") => {
                self.info = !self.info;
                cx.notify();
            }
            (false, "delete") => self.throw_away(window, cx),
            (false, "f" | "f11") => window.toggle_fullscreen(),
            (false, "escape") if window.is_fullscreen() => window.toggle_fullscreen(),
            (false, "escape") => window.remove_window(),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Makes the controls and words larger (1), smaller (-1), or their own size (0). Kept for the
    /// next time. The picture stays as it is.
    fn zoom_app(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = settings::stepped(window.zoom(), step);
        window.set_zoom(zoom, cx);
        cx.background_executor().spawn(async move { settings::keep_zoom(zoom) }).detach();
        cx.show_toast(Toast::new(format!("{}%", (zoom * 100.).round())));
        cx.notify();
    }

    // Thumbnails.

    fn thumbnail(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(known) = self.thumbs.get(path) {
            return known.clone();
        }
        if self.thumbs.len() >= THUMBS {
            let near: Vec<PathBuf> = self.folder.paths[self.folder.strip(60)].to_vec();
            let far: Vec<PathBuf> = self.thumbs.keys().filter(|p| !near.contains(p)).cloned().collect();
            for path in far {
                if let Some(Some(image)) = self.thumbs.remove(&path) {
                    cx.drop_image(image, Some(window));
                }
            }
        }
        self.thumbs.insert(path.to_path_buf(), None);
        let path = path.to_path_buf();
        let known = self.ready.iter().find(|(p, _)| *p == path).map(|(_, picture)| picture.clone());
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let work = cx.background_executor().spawn(async move {
                let picture = known.or_else(|| waypicture::open(&from).ok().map(Arc::new))?;
                let first = picture.first();
                // Covers 76 × 56 on a screen at 200%.
                let scale = (152. / first.width as f64).max(112. / first.height as f64).min(1.);
                let side = |length: u32| ((length as f64 * scale).round() as u32).clamp(1, 1024);
                first.scaled(side(first.width), side(first.height)).ok().map(|p| render_image(&p))
            });
            let made = work.await;
            this.update(cx, |this, cx| {
                this.thumbs.insert(path, made);
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    // How it looks.

    fn glass(&self, cx: &App) -> Div {
        let theme = cx.theme();
        div().bg(theme.glass).backdrop_blur(px(30.)).border_1().border_color(theme.separator).occlude()
    }

    fn round_button(&self, id: &'static str, icon: &'static [u8], cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let theme = cx.theme();
        let (label, over, down) = (theme.label, theme.control_hover, theme.control_active);
        div()
            .id(id)
            .w(px(44.))
            .h(px(36.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .hover_style(move |style| style.bg(over))
            .active_style(move |style| style.bg(down))
            .child(svg().data(icon).size(px(18.)).text_color(label))
            .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
    }

    fn top(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (second, accent, accent_over, accent_down, on_accent, over, down) = (theme.secondary_label, theme.accent, theme.accent_hover, theme.accent_active, theme.on_accent, theme.control_hover, theme.control_active);
        let label = theme.label;
        let roomy = window.viewport_size().width > px(820.);
        let copied = self.copied.is_some_and(|at| at.elapsed() < COPIED);
        let title: SharedString = self.folder.current().map(|p| name(p)).unwrap_or_default().into();
        let count = format!("{} of {}", self.folder.at + 1, self.folder.paths.len());
        div()
            .absolute()
            .top(px(12.))
            .left(px(12.))
            .right(px(12.))
            .flex()
            .justify_between()
            .gap(px(8.))
            .child(
                self.glass(cx)
                    .h(px(44.))
                    .min_w_0()
                    .px(px(18.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().flex_none().text_color(second).child(count)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(
                        self.glass(cx)
                            .h(px(44.))
                            .px(px(3.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .child(self.round_button("rotate", icons::ROTATE, cx, |this, window, cx| this.turn(3, window, cx)))
                            .child(self.round_button("details", icons::INFO, cx, |this, _, cx| {
                                this.info = !this.info;
                                cx.notify();
                            }))
                            .child(self.round_button("trash", icons::TRASH, cx, |this, window, cx| this.throw_away(window, cx))),
                    )
                    .child(
                        self.glass(cx)
                            .h(px(44.))
                            .px(px(3.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("show-in-folder")
                                    .h(px(36.))
                                    .px(px(13.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .hover_style(move |style| style.bg(over))
                                    .active_style(move |style| style.bg(down))
                                    .child(svg().data(icons::FOLDER).size(px(18.)).text_color(label))
                                    .when(roomy, |this| this.child("Show in folder"))
                                    .on_click(cx.listener(|this, _, _, cx| this.show_in_folder(cx))),
                            )
                            .child(
                                div()
                                    .id("copy")
                                    .h(px(36.))
                                    .min_w(px(96.))
                                    .px(px(13.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(7.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(accent)
                                    .text_color(on_accent)
                                    .hover_style(move |style| style.bg(accent_over))
                                    .active_style(move |style| style.bg(accent_down))
                                    .child(svg().data(if copied { icons::DONE } else { icons::COPY }).size(px(18.)).text_color(on_accent))
                                    .child(if copied { "Copied" } else { "Copy" })
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_picture(cx))),
                            ),
                    ),
            )
    }

    fn zoom_control(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (over, down) = (theme.control_hover, theme.control_active);
        let words: SharedString = if self.fitted { "Fit".into() } else { format!("{}%", (self.target.scale * 100.).round()).into() };
        self.glass(cx)
            .absolute()
            .right(px(12.))
            .bottom(px(12.))
            .h(px(44.))
            .px(px(3.))
            .rounded_full()
            .flex()
            .items_center()
            .child(self.round_button("zoom-out", icons::MINUS, cx, |this, window, cx| this.zoom(0.8, None, window, cx)))
            .child(
                div()
                    .id("fit")
                    .w(px(60.))
                    .h(px(36.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(FontWeight::MEDIUM)
                    .hover_style(move |style| style.bg(over))
                    .active_style(move |style| style.bg(down))
                    .child(words)
                    .on_click(cx.listener(|this, _, window, cx| if this.fitted { this.actual_size(None, window, cx) } else { this.fit(cx) })),
            )
            .child(self.round_button("zoom-in", icons::PLUS, cx, |this, window, cx| this.zoom(1.25, None, window, cx)))
    }

    /// The folder's pictures around this one.
    fn strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Between equal margins, so it stays in the middle and clears the zoom control.
        let room = f32::from(window.viewport_size().width) - 2. * 180.;
        let count = ((room / 82.) as usize).clamp(1, 21);
        let range = self.folder.strip(count);
        let accent = cx.theme().accent;
        let blank = cx.theme().control;
        let mut row = self.glass(cx).p(px(8.)).rounded(px(20.)).rounded_smoothing(1.).flex().gap(px(6.));
        for at in range {
            let path = self.folder.paths[at].clone();
            let current = at == self.folder.at;
            let image = self.thumbnail(&path, window, cx);
            row = row.child(
                div()
                    .id(("thumbnail", at))
                    .w(px(76.))
                    .h(px(56.))
                    .rounded(px(12.))
                    .rounded_smoothing(1.)
                    .overflow_hidden()
                    .bg(blank)
                    .border_3()
                    .border_color(if current { accent } else { waykit::rgba(0) })
                    .when(!current, |this| this.opacity(0.75).hover_style(|style| style.opacity(1.)))
                    .when_some(image, |this, image| this.child(img(ImageSource::Render(image)).size_full().object_fit(ObjectFit::Cover).rounded(px(9.))))
                    .on_click(cx.listener(move |this, _, window, cx| this.show(at, window, cx))),
            );
        }
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(12.))
            .flex()
            .justify_center()
            .child(row.on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                cx.stop_propagation();
                let delta = event.delta.pixel_delta(px(20.));
                let along = f32::from(delta.x) + f32::from(delta.y);
                if along.abs() >= 1. {
                    this.step(if along > 0. { -1 } else { 1 }, window, cx);
                }
            })))
    }

    fn details_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let shown = self.shown.as_ref().filter(|_| self.info)?;
        let (_, details) = self.details.as_ref().filter(|(path, _)| *path == shown.path)?;
        let second = cx.theme().secondary_label;
        let (width, height) = shown.size();
        let folder = shown.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = match std::env::home_dir().map(|home| home.to_string_lossy().into_owned()) {
            Some(home) if folder.starts_with(&home) => folder.replacen(&home, "~", 1),
            _ => folder,
        };
        let bytes = details.bytes as f64;
        let weight = if bytes >= 1e6 { format!("{:.1} MB", bytes / 1e6) } else { format!("{:.0} KB", (bytes / 1e3).max(1.)) };
        let kind = shown.picture.kind;
        // A drawing has no size of its own in pixels.
        let size = (kind != "SVG").then(|| format!("{width} × {height}"));
        let frames = shown.picture.is_animated().then(|| shown.picture.frames.len().to_string());
        let rows = [("Size", size), ("File", Some(format!("{kind}, {weight}"))), ("Frames", frames), ("Taken", details.taken.clone()), ("Camera", details.camera.clone()), ("Settings", details.exposure.clone()), ("Folder", Some(folder))];
        Some(
            self.glass(cx)
                .id("details-panel")
                .absolute()
                .right(px(12.))
                .top(px(68.))
                .w(px(272.))
                // Ends above the arrow in the middle of the edge, which stays where it is.
                .max_h((window.viewport_size().height / 2. - px(68. + 22. + 12.)).max(px(96.)))
                .overflow_y_scroll()
                .p(px(18.))
                .rounded(px(22.))
                .rounded_smoothing(1.)
                .flex()
                .flex_col()
                .gap(px(9.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).pb(px(4.)).child("Details"))
                .children(rows.into_iter().filter_map(|(what, value)| Some((what, value?))).map(move |(what, value)| {
                    div().flex().gap(px(8.)).child(div().w(px(68.)).flex_none().text_color(second).child(what)).child(div().flex_1().min_w_0().child(value))
                })),
        )
    }

    fn context_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (at, opened_at) = self.menu?;
        let viewer = cx.entity().downgrade();
        let item = |label: &'static str, icon: &'static [u8], act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let viewer = viewer.clone();
            MenuItem::new(label, move |window, cx| {
                viewer
                    .update(cx, |this, cx| {
                        this.menu = None;
                        act(this, window, cx);
                        cx.notify();
                    })
                    .ok();
            })
            .icon(icon)
        };
        let items = [
            item("Copy picture", icons::COPY, |this, _, cx| this.copy_picture(cx)),
            item("Copy file", icons::COPY, |this, _, cx| this.copy_file(cx)),
            item("Copy path", icons::COPY, |this, _, cx| this.copy_path(cx)),
            item("Show in folder", icons::FOLDER, |this, _, cx| this.show_in_folder(cx)),
            item("Details", icons::INFO, |this, _, _| this.info = !this.info),
            item("Move to Trash", icons::TRASH, |this, window, cx| this.throw_away(window, cx)),
        ];
        let dismissed = viewer.clone();
        Some(div().absolute().left(at.x).top(at.y - px(8.)).child(
            Menu::new("picture-menu").placement(MenuPlacement::Below).align(MenuAlign::Start).opened_at(opened_at).items(items).on_dismiss(move |_, cx| {
                dismissed
                    .update(cx, |this, cx| {
                        this.menu = None;
                        cx.notify();
                    })
                    .ok();
            }),
        ))
    }

    /// Keeps the controls while the pointer moves in fullscreen, and hides them once it rests.
    fn pointer(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hidden = self.pointer_moved.elapsed() >= REST;
        self.pointer_moved = Instant::now();
        if window.is_fullscreen() {
            if hidden {
                cx.notify();
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                this.update(cx, |this, cx| {
                    if this.pointer_moved.elapsed() >= REST {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle(window, cx);
        let pieces = self.pieces(window);
        let theme = cx.theme();
        let (background, label, second) = (theme.window, theme.label, theme.secondary_label);
        let empty = self.folder.paths.is_empty();
        let several = self.folder.paths.len() > 1;
        let controls = !window.is_fullscreen() || self.pointer_moved.elapsed() < REST || self.menu.is_some();
        let larger = self.shown.as_ref().is_some_and(|s| self.target.scale > self.space.fit(s.size()) * 1.001);
        let words = self.problem.clone().or_else(|| (empty && self.shown.is_none()).then(|| "Drop a picture here".into()));

        div()
            .id("viewer")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(background)
            .text_color(label)
            .font(fonts::ui())
            .text_size(px(13.))
            .line_height(px(18.))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.pointer(window, cx);
                if let (Some(from), Some(size)) = (this.dragging, this.shown.as_ref().map(Shown::size)) {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.dragging = None;
                        return;
                    }
                    let scale = window.scale_factor() as f64;
                    let moved = event.position - from;
                    this.dragging = Some(event.position);
                    // Under the hand at once, without easing.
                    this.target = this.target.moved(f32::from(moved.x) as f64 * scale, f32::from(moved.y) as f64 * scale, &this.space, size);
                    this.place = this.target;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| {
                if let Some(path) = dropped.paths().first() {
                    this.open(path, window, cx);
                }
            }))
            .child(
                div()
                    .id("picture")
                    .absolute()
                    .inset_0()
                    .when(larger, |this| this.cursor(if self.dragging.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand }))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                for (bounds, image, frame) in pieces {
                                    window.paint_image(bounds, bounds, Corners::default(), 0., image, frame, false).ok();
                                }
                            },
                        )
                        .size_full(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            if event.click_count == 2 {
                                if this.fitted { this.actual_size(Some(event.position), window, cx) } else { this.fit(cx) }
                            } else {
                                this.dragging = Some(event.position);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            this.dragging = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            if this.shown.is_some() {
                                this.menu = Some((event.position, Instant::now()));
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                        // A notch of a wheel is a clear step; a touchpad follows the fingers.
                        let by = match event.delta {
                            ScrollDelta::Lines(lines) => 1.2f64.powf(lines.y.clamp(-3., 3.) as f64),
                            ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) as f64 * 0.006).exp(),
                        };
                        this.zoom(by, Some(event.position), window, cx);
                    }))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| this.zoom(1. + event.delta.max(-0.9) as f64, Some(event.position), window, cx))),
            )
            .when_some(words, |this, words| {
                this.child(
                    div().absolute().inset_0().flex().flex_col().items_center().justify_center().gap(px(14.)).child(div().text_size(px(17.)).line_height(px(22.)).text_color(second).child(words)).when(empty, |this| {
                        this.child(waykit::components::Button::new("open", "Open a picture…").on_click(cx.listener(|this, _, window, cx| this.ask(window, cx))))
                    }),
                )
            })
            .when(controls && !empty, |this| {
                this.child(self.top(window, cx))
                    .when(several, |this| {
                        let side = |div: Div| div.absolute().top_0().bottom_0().flex().items_center();
                        this.child(side(div()).left(px(12.)).child(self.glass(cx).h(px(44.)).w(px(44.)).rounded_full().flex().items_center().justify_center().child(self.round_button("previous", icons::PREVIOUS, cx, |this, window, cx| this.step(-1, window, cx)).size(px(42.)))))
                            .child(side(div()).right(px(12.)).child(self.glass(cx).h(px(44.)).w(px(44.)).rounded_full().flex().items_center().justify_center().child(self.round_button("next", icons::NEXT, cx, |this, window, cx| this.step(1, window, cx)).size(px(42.)))))
                            .child(self.strip(window, cx))
                    })
                    .child(self.zoom_control(cx))
                    .children(self.details_panel(window, cx))
            })
            .children(self.context_menu(cx))
            .child(toasts())
    }
}
