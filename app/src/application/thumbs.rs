//! Small pictures for the filmstrip. A thread in the background makes those of files, and keeps all of them on
//! disk, so that a folder that was open before shows at once.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use egui::{ColorImage, TextureHandle};

use crate::application::io::image_io;
use crate::application::ui::viewer::picture;
use crate::application::win;

/// Longest side in pixels. About twice as large as a tile.
pub const SIDE: u32 = 256;
/// Most pictures in memory, and most bytes on disk.
const MOST: usize = 600;
const ROOM: u64 = 200 << 20;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    File(PathBuf),
    /// What a node makes, by its key in the engine and the files it comes from.
    Cooked(u64, Vec<PathBuf>),
}

pub enum Thumb {
    Ready(TextureHandle),
    /// Not on disk either. Somebody has to cook it, and then call [`Thumbs::keep`].
    Missing,
    Bad(String),
}

#[derive(Default)]
struct Queue {
    /// What is in sight, in that order.
    wanted: Vec<Key>,
    working: Option<Key>,
    keep: Vec<(Key, ColorImage)>,
    quit: bool,
}

type Shared = Arc<(Mutex<Queue>, Condvar)>;
type Answer = (Key, Result<Option<ColorImage>, String>);

pub struct Thumbs {
    queue: Shared,
    answers: mpsc::Receiver<Answer>,
    /// With the number of the last look at each.
    ready: HashMap<Key, (Thumb, u64)>,
    looks: u64,
}

impl Thumbs {
    pub fn new(folder: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let queue = Shared::default();
        let (send, answers) = mpsc::channel();
        let shared = queue.clone();
        std::thread::spawn(move || {
            win::stay_behind();
            tidy(&folder, ROOM);
            work(&shared, &folder, &|a| send.send(a).map(|_| wake()).is_ok());
        });
        Self { queue, answers, ready: HashMap::new(), looks: 0 }
    }

    /// Takes in what is done.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, answer)) = self.answers.try_recv() {
            self.put(ctx, key, answer);
        }
    }

    fn put(&mut self, ctx: &egui::Context, key: Key, answer: Result<Option<ColorImage>, String>) {
        let thumb = match answer {
            Ok(Some(p)) => Thumb::Ready(ctx.load_texture("thumb", p, egui::TextureOptions::LINEAR)),
            Ok(None) => Thumb::Missing,
            Err(e) => Thumb::Bad(e),
        };
        self.ready.insert(key, (thumb, self.looks));
    }

    pub fn get(&mut self, key: &Key) -> Option<&Thumb> {
        let looks = self.looks;
        self.ready.get_mut(key).map(|(t, at)| {
            *at = looks;
            &*t
        })
    }

    /// Call once a frame with what is in sight and not there yet. What scrolled away before its turn is
    /// forgotten.
    pub fn want(&mut self, keys: Vec<Key>) {
        self.looks += 1;
        let mut q = self.queue.0.lock().unwrap();
        let keys = keys.into_iter().filter(|k| !self.ready.contains_key(k) && q.working.as_ref() != Some(k));
        let keys: Vec<Key> = keys.collect();
        q.wanted = keys;
        if !q.wanted.is_empty() {
            self.queue.1.notify_all();
        }
        drop(q);
        if self.ready.len() > MOST {
            let mut ages: Vec<u64> = self.ready.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let old = ages[ages.len() - MOST * 3 / 4].min(self.looks - 1);
            self.ready.retain(|_, v| v.1 > old);
        }
    }

    /// The answer to a [`Thumb::Missing`].
    pub fn keep(&mut self, ctx: &egui::Context, key: Key, answer: Result<ColorImage, String>) {
        if let Ok(p) = &answer {
            self.queue.0.lock().unwrap().keep.push((key.clone(), p.clone()));
            self.queue.1.notify_all();
        }
        self.put(ctx, key, answer.map(Some));
    }

    /// Files on disk can have changed. What did not comes back from the disk at once.
    pub fn forget(&mut self) {
        self.ready.clear();
    }

    pub fn busy(&self) -> bool {
        let q = self.queue.0.lock().unwrap();
        !q.wanted.is_empty() || q.working.is_some()
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.queue.0.lock().unwrap().quit = true;
        self.queue.1.notify_all();
    }
}

fn work(shared: &Shared, folder: &Path, send: &dyn Fn(Answer) -> bool) {
    loop {
        let mut q = shared.0.lock().unwrap();
        q.working = None;
        while q.wanted.is_empty() && q.keep.is_empty() && !q.quit {
            q = shared.1.wait(q).unwrap();
        }
        if q.quit {
            return;
        }
        if let Some((key, picture)) = q.keep.pop() {
            drop(q);
            save(&place(folder, &key), &picture);
            continue;
        }
        let key = q.wanted.remove(0);
        q.working = Some(key.clone());
        drop(q);
        let place = place(folder, &key);
        let answer = match (load(&place), &key) {
            (Some(p), _) => Ok(Some(p)),
            (None, Key::Cooked(..)) => Ok(None),
            (None, Key::File(path)) => of_file(path).map(|p| {
                save(&place, &p);
                Some(p)
            }),
        };
        if !send((key, answer)) {
            return;
        }
    }
}

fn of_file(path: &Path) -> Result<ColorImage, String> {
    let img = image_io::small(path, SIDE)?;
    let linear = if image_io::is_raw(path) { Some(true) } else { img.linear() };
    Ok(picture(&img.data, img.size, linear))
}

/// Where a picture is kept. A file that is written again gets another place.
fn place(folder: &Path, key: &Key) -> PathBuf {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    let files = match key {
        Key::File(p) => std::slice::from_ref(p),
        Key::Cooked(_, all) => all,
    };
    for f in files {
        if let Ok(m) = std::fs::metadata(f) {
            (m.len(), m.modified().ok()).hash(&mut h);
        }
    }
    folder.join(format!("{:016x}.png", h.finish()))
}

fn load(path: &Path) -> Option<ColorImage> {
    let img = image::open(path).ok()?.into_rgb8();
    Some(ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw()))
}

/// A picture that cannot be kept is made again the next time.
fn save(path: &Path, p: &ColorImage) {
    let rgb: Vec<u8> = p.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
    let part = path.with_extension("part");
    let [w, h] = p.resolution().map(|v| v as u32);
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let done = image::save_buffer_with_format(&part, &rgb, w, h, image::ColorType::Rgb8, image::ImageFormat::Png);
    if done.is_err() || std::fs::rename(&part, path).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// Throws the oldest pictures out when there are too many. Touches nothing but files named as `place` does.
fn tidy(folder: &Path, room: u64) {
    let Ok(dir) = std::fs::read_dir(folder) else { return };
    let ours = |p: &Path| {
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let end = p.extension().is_some_and(|e| e == "png" || e == "part");
        end && name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let mut all: Vec<_> = (dir.flatten())
        .filter(|e| ours(&e.path()))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path())))
        .collect();
    let mut size: u64 = all.iter().map(|a| a.1).sum();
    if size <= room {
        return;
    }
    all.sort();
    for (_, bytes, path) in all {
        if size <= room * 3 / 4 {
            break;
        }
        let _ = std::fs::remove_file(path);
        size -= bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("thumbs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pictures_of_files_come_and_are_kept() {
        let dir = folder("files");
        let file = dir.join("a.tif");
        let data = vec![(0..800 * 400).map(|i| 0.01 + (i % 800) as f32 * 1e-5).collect::<Vec<f32>>(); 3];
        let img = image_io::Planes { size: [800, 400], data, depth: "32F" };
        image_io::write(&file, &img, "32F", &|_| Ok(())).unwrap();
        let bad = dir.join("b.tif");
        std::fs::write(&bad, "no image").unwrap();
        let cache = dir.join("cache");
        let ctx = egui::Context::default();
        for round in 0..2 {
            let mut t = Thumbs::new(cache.clone(), Arc::new(|| ()));
            let cooked = Key::Cooked(7, vec![file.clone()]);
            let keys = [Key::File(file.clone()), Key::File(bad.clone()), cooked.clone()];
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while keys.iter().any(|k| t.get(k).is_none()) {
                assert!(std::time::Instant::now() < until);
                t.want(keys.to_vec());
                std::thread::sleep(std::time::Duration::from_millis(5));
                t.poll(&ctx);
            }
            let Some(Thumb::Ready(p)) = t.get(&keys[0]) else { panic!() };
            assert_eq!(p.resolution(), [200, 100]);
            assert!(matches!(t.get(&keys[1]), Some(Thumb::Bad(_))));
            if round == 0 {
                assert!(matches!(t.get(&cooked), Some(Thumb::Missing)));
                t.keep(&ctx, cooked.clone(), Ok(ColorImage::filled([8, 4], egui::Color32::RED)));
                assert!(matches!(t.get(&cooked), Some(Thumb::Ready(_))));
                while !place(&cache, &cooked).exists() {
                    assert!(std::time::Instant::now() < until);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            } else {
                let Some(Thumb::Ready(p)) = t.get(&cooked) else { panic!("it is on disk") };
                assert_eq!(p.resolution(), [8, 4]);
            }
        }
        let before = place(&cache, &Key::File(file.clone()));
        std::fs::write(&file, "shorter").unwrap();
        assert_ne!(before, place(&cache, &Key::File(file)), "a changed file gets a new picture");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_old_pictures_are_thrown_out() {
        let dir = folder("tidy");
        std::fs::write(dir.join("mine.png"), [0; 900]).unwrap();
        let name = |i: u64| dir.join(format!("{i:016x}.png"));
        for i in 0..8 {
            std::fs::write(name(i), [0; 100]).unwrap();
            let at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i);
            std::fs::File::options().write(true).open(name(i)).unwrap().set_modified(at).unwrap();
        }
        tidy(&dir, 800);
        assert!(name(0).exists(), "there is room");
        tidy(&dir, 400);
        assert_eq!((0..8).filter(|i| name(*i).exists()).collect::<Vec<_>>(), [5, 6, 7]);
        assert!(dir.join("mine.png").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
