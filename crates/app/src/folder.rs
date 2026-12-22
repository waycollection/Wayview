//! The pictures beside the one that's open, in the order people count them.

use std::{cmp::Ordering, path::{Path, PathBuf}};

#[derive(Debug, Default)]
pub struct Folder {
    pub paths: Vec<PathBuf>,
    pub at: usize,
}

impl Folder {
    /// The pictures in `path`'s folder, at `path`. A folder: its pictures, at the first. `path`
    /// itself is there whatever it's called, as it was asked for.
    pub fn around(path: &Path) -> Self {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let is_folder = path.is_dir();
        let folder = if is_folder { Some(path.as_path()) } else { path.parent() };
        let mut paths: Vec<PathBuf> = folder
            .and_then(|folder| std::fs::read_dir(folder).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| waypicture::is_picture(&entry.file_name()) && entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        if !is_folder && !paths.contains(&path) {
            paths.push(path.clone());
        }
        paths.sort_by(|a, b| natural(&name(a), &name(b)));
        let at = paths.iter().position(|p| *p == path).unwrap_or(0);
        Self { paths, at }
    }

    pub fn current(&self) -> Option<&PathBuf> {
        self.paths.get(self.at)
    }

    /// The picture `by` away, going round at the ends.
    pub fn beside(&self, by: isize) -> Option<usize> {
        let count = self.paths.len() as isize;
        (count > 0).then(|| (self.at as isize + by).rem_euclid(count) as usize)
    }

    /// Takes `path` out. What came after it is current, or the last one.
    pub fn remove(&mut self, path: &Path) {
        if let Some(at) = self.paths.iter().position(|p| p == path) {
            self.paths.remove(at);
            if at < self.at {
                self.at -= 1;
            }
            self.at = self.at.min(self.paths.len().saturating_sub(1));
        }
    }

    /// The range of `count` pictures to show in the strip, with the current one in the middle
    /// where there's room.
    pub fn strip(&self, count: usize) -> std::ops::Range<usize> {
        let count = count.min(self.paths.len());
        let start = self.at.saturating_sub(count / 2).min(self.paths.len() - count);
        start..start + count
    }
}

pub fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// "2.png" before "10.png", whatever the letters' case.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let digits: String = std::iter::from_fn(|| chars.next_if(char::is_ascii_digit)).collect();
                    let digits = digits.trim_start_matches('0').to_string();
                    (digits.len(), digits)
                };
                match number(&mut x).cmp(&number(&mut y)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(p), Some(q)) => match p.to_lowercase().cmp(q.to_lowercase()) {
                Ordering::Equal => {
                    x.next();
                    y.next();
                }
                other => return other,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_as_people_do() {
        let mut names = ["b.png", "10.png", "2.png", "A.png", "shot 9.png", "shot 010.png", "002.png"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["002.png", "2.png", "10.png", "A.png", "b.png", "shot 9.png", "shot 010.png"]);
    }

    #[test]
    fn the_folder_around_a_picture() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["1.png", "2.jpg", "notes.txt", "10.webp"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        std::fs::create_dir(folder.path().join("sub.png")).unwrap();
        let mut around = Folder::around(&folder.path().join("2.jpg"));
        let names: Vec<_> = around.paths.iter().map(|p| name(p)).collect();
        assert_eq!((names, around.at), (vec!["1.png".into(), "2.jpg".to_string(), "10.webp".into()], 1));
        assert_eq!((around.beside(1), around.beside(2), around.beside(-2)), (Some(2), Some(0), Some(2)));
        around.remove(&folder.path().join("2.jpg"));
        assert_eq!(name(around.current().unwrap()), "10.webp");
        around.remove(&folder.path().join("10.webp"));
        assert_eq!(name(around.current().unwrap()), "1.png");
        around.remove(&folder.path().join("1.png"));
        assert_eq!((around.current(), around.beside(1)), (None, None));
        // A file without a picture's name was still asked for.
        assert_eq!(Folder::around(&folder.path().join("notes.txt")).paths.len(), 4);
    }

    #[test]
    fn the_strip_keeps_the_current_one_in_the_middle() {
        let folder = |count: usize, at| Folder { paths: vec![PathBuf::new(); count], at };
        assert_eq!(folder(100, 50).strip(9), 46..55);
        assert_eq!(folder(100, 1).strip(9), 0..9);
        assert_eq!(folder(100, 99).strip(9), 91..100);
        assert_eq!(folder(3, 2).strip(9), 0..3);
        assert_eq!(folder(0, 0).strip(9), 0..0);
    }
}
