# Wayview

A picture viewer for Wayland, built with [waykit](https://github.com/waycollection/waykit), in Rust.

Opens PNG, JPEG, GIF, WebP, AVIF, JPEG XL, SVG, BMP, TIFF, ICO and QOI, and goes through the
folder with the arrow keys. Copy puts the picture on the clipboard; Show in folder selects it in
your file manager.

| Key | |
|---|---|
| ← → Home End | The picture before, after, first, last |
| + − 0 1 | Zoom the picture in, out, to fit, to 100% |
| Ctrl + − 0 | Make Wayview itself larger, smaller, its own size |
| Ctrl C | Copy the picture (with Shift the file, with Alt its path) |
| Ctrl E | Show in folder |
| R, Shift R | Turn it |
| I | Details |
| F | Fullscreen |
| Delete | Move to Trash |

## Colors

Wayview is black. To change that, make `~/.config/waykit/theme.toml`:

```toml
theme = "gtk"        # or "qt", "black", "gray", "white"
accent = "#5fe3d6"   # optional
```

Wayemail, Wayplorer, Wayview and Waydrop all use it, and open windows change with it. What else can
be in it is in [waykit's README](https://github.com/waycollection/waykit#colors).

## Build it

Build it beside waykit:

```sh
git clone https://github.com/waycollection/waykit
cargo build --release
```
