//! What's done with the file itself: showing it in the file manager, the Trash.

use std::path::Path;

/// The file's address: `file://` and the path, URL-encoded.
fn address(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let mut out = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Opens the file manager at the file, with it selected: Wayplorer, or whichever answers for
/// file managers. Waits for it to answer.
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    let bus = zbus::blocking::Connection::session().map_err(|error| error.to_string())?;
    bus.call_method(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        Some("org.freedesktop.FileManager1"),
        "ShowItems",
        &(vec![address(path)], ""),
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

pub fn to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|error| error.to_string())
}

/// Puts back what was last thrown away from `path`.
pub fn put_back(path: &Path) -> Result<(), String> {
    let mut items = trash::os_limited::list().map_err(|error| error.to_string())?;
    items.retain(|item| item.original_path() == path);
    let last = items.into_iter().max_by_key(|item| item.time_deleted).ok_or("it isn't in the Trash anymore")?;
    trash::os_limited::restore_all([last]).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address(Path::new("/a b/صورة#1%.png")), "file:///a%20b/%D8%B5%D9%88%D8%B1%D8%A9%231%25.png");
    }
}
