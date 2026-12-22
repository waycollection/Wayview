//! Opens every picture under some folders and says how it went: `open_all <seconds> <folder>…`.
//! Each is opened and scaled to a 1440p window, as showing it does. Stops after `seconds`.

use std::{collections::BTreeMap, path::PathBuf, sync::{Mutex, atomic::{AtomicUsize, Ordering}}, time::{Duration, Instant}};

fn find(folder: PathBuf, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => find(entry.path(), out),
            Ok(kind) if kind.is_file() && waypicture::is_picture(&entry.file_name()) => out.push(entry.path()),
            _ => {}
        }
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let limit = Duration::from_secs(arguments.next().and_then(|s| s.parse().ok()).expect("seconds"));
    let mut files = Vec::new();
    arguments.for_each(|folder| find(folder.into(), &mut files));
    let (started, next) = (Instant::now(), AtomicUsize::new(0));
    // Kind → times (opening, scaling, megapixels); and what failed.
    let done: Mutex<BTreeMap<&str, Vec<(f64, f64, f64)>>> = Mutex::default();
    let failed: Mutex<Vec<(PathBuf, String)>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while started.elapsed() < limit
                    && let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    let at = Instant::now();
                    match waypicture::open(path) {
                        Ok(picture) => {
                            let opened = at.elapsed().as_secs_f64() * 1000.;
                            let p = picture.first();
                            let (w, h) = p.fitting(2560, 1440);
                            let at = Instant::now();
                            p.scaled(w, h).expect("scales");
                            done.lock().unwrap().entry(picture.kind).or_default().push((opened, at.elapsed().as_secs_f64() * 1000., p.width as f64 * p.height as f64 / 1e6));
                        }
                        Err(error) => failed.lock().unwrap().push((path.clone(), error.to_string())),
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    let count: usize = done.values().map(Vec::len).sum();
    let failed = failed.into_inner().unwrap();
    println!("{count} opened, {} failed, of {} in {:.1?}", failed.len(), files.len(), started.elapsed());
    for (kind, mut times) in done {
        times.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (middle, slow, last) = (times[times.len() / 2], times[times.len() * 95 / 100], times[times.len() - 1]);
        let scaling = times.iter().map(|t| t.1).sum::<f64>() / times.len() as f64;
        println!("{kind:8} {:5}  open: middle {:.0} ms, 95% under {:.0} ms, slowest {:.0} ms ({:.1} MP); scale {scaling:.1} ms", times.len(), middle.0, slow.0, last.0, last.2);
    }
    let mut why: BTreeMap<String, (usize, PathBuf)> = BTreeMap::new();
    for (path, error) in failed {
        why.entry(error).or_insert((0, path)).0 += 1;
    }
    for (error, (count, path)) in why {
        println!("{count} × {error}, such as {}", path.display());
    }
}
