//! Cooks the graph on the GPU, off the GUI thread.
//!
//! One thread serves the viewer and one serves exports. The viewer thread holds at most one waiting
//! request, so the latest always wins. It first cooks a reduced preview, which is fast enough to
//! finish for every slider move, then the full image in short GPU submissions that a newer request
//! can interrupt. Cached results are keyed by everything that decides their pixels.
//!
//! When only a part of the image is in sight, the quick cook does just that part, as sharp as the screen
//! can show it. Runs of pixel ops go through the GPU in one pass, and only their last result is kept.
mod cache;
mod cook;
mod gpu;
pub mod kernels;
mod layers;
pub mod starnet;
pub mod stars;
/// The key that a bypassed node has when it is on.
fn turned_on(doc: &Doc, id: NodeId) -> u64 {
    let mut on = doc.clone();
    if let Ok(n) = on.node_mut(id) {
        n.bypass = false;
    }
    Keys::new(&stat).key(&on, id)
}

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::wgpu::{self, util::DeviceExt as _};

use crate::application::engine::stars::Stars;
use crate::application::graph::doc::{
    Depths, Doc, Frozen, Keys, Kind, Node, NodeId, heritage, loads, resolve, target, written,
};
use crate::application::graph::expr::Program;
use crate::application::io::image_io::{self, Format, Planes, Save, Stats};
use crate::application::io::{color, meta};
use crate::application::math::{Mtf, median};
use crate::application::reel::{self, Step};
use crate::application::sequence::numbered;
use crate::application::spec::{At, Chain, Channels, Drawing, Kernel, Measured, Ty, Warp, Work};

use cache::*;
pub use cache::{Area, Img};
use cook::*;
pub use gpu::Gate;
use gpu::*;

const PREVIEW_SIZE: u32 = 2048; // longest side of the preview cook
/// Pause between a preview and the full cook, so a drag spends its GPU time on previews.
const SETTLE: Duration = Duration::from_millis(60);
/// Least time between two histograms while dragging. One that takes long waits longer, as it takes time from the drag.
const SCOPE: Duration = Duration::from_millis(50);
/// Texel reads per GPU submission. Keeps each one to a few milliseconds on integrated graphics.
const BATCH: f32 = 25e6;
/// Texel reads per millisecond, roughly. Only to compare what results cost to make again.
const READS_PER_MS: f32 = 5e6;
/// Most nodes in one run, and most extra images (masks and layers) that one pass can read.
const RUN: usize = 32;
const EXTRAS: usize = 8;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

const GB: f32 = (1u64 << 30) as f32;

/// A cache size in bytes that leaves room for other programs. `memory` is used and total, in GB.
/// `held` is what the cache holds now, in bytes. `shared` is for a graphics chip without its own memory.
pub fn fair_budget(memory: Option<(f32, f32)>, held: u64, shared: bool) -> u64 {
    let (used, total) = memory.unwrap_or((8.0, 16.0));
    let gb = if shared {
        // An eighth of the memory stays free. What the cache holds counts as used now.
        (total - used + held as f32 / GB - total / 8.0).min(total / 3.0)
    } else {
        (total / 4.0).min(8.0) // Windows does not say how much of a card's memory is free
    };
    (gb.max(1.0) as f64 * GB as f64) as u64
}

/// The part of the image in sight, and how large it is shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Left, top, right and bottom as fractions of the image.
    pub part: [f32; 4],
    /// Screen pixels per image pixel.
    pub zoom: f32,
}

impl Look {
    /// Halvings after which a pixel is still no larger than one on the screen.
    pub fn level(&self) -> u32 {
        (1.0 / self.zoom).log2().floor().max(0.0) as u32
    }

    /// How to cook first what is in sight of an image: the halvings, and the pixels at that size.
    /// Never more pixels than a whole preview can have.
    fn first(look: Option<Self>, full: [u32; 2]) -> (u32, Area) {
        let size = |level: u32| full.map(|v| (v >> level).max(1));
        let Some(look) = look else {
            let level = (0..).find(|l| size(*l)[0].max(size(*l)[1]) <= PREVIEW_SIZE);
            return (level.unwrap(), Area::ALL);
        };
        let count = |[w, h]: [u32; 2]| w as u64 * h as u64;
        for level in look.level().. {
            let size = size(level);
            let at = |i: usize, side: usize| (look.part[side * 2 + i].clamp(0.0, 1.0) * size[i] as f32) as u32;
            // A little more than what is in sight, for smoothing at its edge.
            let part = Area { at: [at(0, 0), at(1, 0)], to: [at(0, 1), at(1, 1)] }.grow([2, 2]).inside(size);
            let pixels = count([0, 1].map(|i| part.to[i].saturating_sub(part.at[i])));
            let most = count([PREVIEW_SIZE; 2]);
            // The whole image is better than most of it, if it is not too much.
            if count(size) <= most && (pixels * 3 > count(size) * 2 || pixels == 0) {
                return (level, Area::ALL);
            }
            if pixels <= most && pixels > 0 {
                return (level, part);
            }
        }
        unreachable!("a small enough size is always found")
    }
}

impl Area {
    const ALL: Self = Self { at: [0; 2], to: [u32::MAX; 2] };

    fn is_empty(&self) -> bool {
        (0..2).any(|i| self.at[i] >= self.to[i])
    }
    fn inside(&self, size: [u32; 2]) -> Self {
        Self { at: self.at, to: [0, 1].map(|i| self.to[i].min(size[i])) }
    }
    fn covers(&self, o: &Self) -> bool {
        o.is_empty() || (0..2).all(|i| self.at[i] <= o.at[i] && self.to[i] >= o.to[i])
    }
    /// Wider on every side, and up to the next multiple of 8, because kernels write blocks of 8 x 8.
    fn grow(&self, [x, y]: [u32; 2]) -> Self {
        if self.is_empty() {
            return *self;
        }
        let up = |v: u32| v.checked_next_multiple_of(8).unwrap_or(u32::MAX);
        Self {
            at: [self.at[0].saturating_sub(x) / 8 * 8, self.at[1].saturating_sub(y) / 8 * 8],
            to: [up(self.to[0].saturating_add(x)), up(self.to[1].saturating_add(y))],
        }
    }
}

#[derive(Debug)]
pub enum Fail {
    Cancelled,
    Node(NodeId, String),
}

struct Shared {
    gpu: Gpu,
    cache: Mutex<Cache>,
    found: Mutex<Found>,
    /// What nodes have to say about their last cook.
    notes: Mutex<HashMap<NodeId, String>>,
    /// What a fit found, by `Keys::of` its node, so that it is right after undo too.
    fits: Mutex<HashMap<u64, String>>,
}

/// The key of a result at a number of halvings.
fn at_level(key: u64, level: u32) -> u64 {
    key ^ (level as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// What a node's last full cook took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cooked {
    pub ms: f32,
    pub depth: &'static str,
    /// It ran in one pass with others, and `ms` is its share by the amount of work.
    pub shared: bool,
}

/// All channels together.
#[derive(Clone)]
pub struct Histogram {
    /// They go from 0 to 1 for every image. The last one has all that is brighter too.
    pub bins: Vec<u32>,
}

#[derive(Clone)]
pub struct Summary {
    pub stats: Vec<Stats>,
    pub histogram: Histogram,
    pub small: Arc<Small>,
}

/// Some pixels of an image, in rows and columns, for the scopes.
pub struct Small {
    pub size: [usize; 2],
    pub channels: Vec<Vec<f32>>,
}

/// What the properties of a node show about its input. Made from a small copy.
pub struct Plot {
    /// How the values of each channel are spread.
    pub tones: Vec<crate::application::math::Tones>,
    /// Some pixels of a color image.
    pub some: Vec<[f32; 3]>,
    /// Bright enough to see, whatever the data is.
    pub picture: egui::ColorImage,
    /// The whole image.
    pub size: [u32; 2],
}

/// News from the engine, in the order it happened.
pub enum Msg {
    /// The viewed node's image. `at` is the time of the input it answers.
    Image {
        /// The number `Engine::view` gave.
        id: u64,
        img: Arc<Img>,
        /// The image to compare with, at the same size.
        reference: Option<Arc<Img>>,
        /// The mask to lay over the image, at the same size.
        mask: Option<Arc<Img>>,
        /// The part that is done, if not all of it: left, top, right and bottom as fractions.
        part: Option<[f32; 4]>,
        /// Of a Star Detect node.
        stars: Option<Arc<Stars>>,
        at: Option<Instant>,
        summary: Option<Summary>,
    },
    /// Statistics for the image sent before.
    Summary {
        id: u64,
        summary: Summary,
    },
    /// The histogram of a preview, until that of the whole image comes.
    Scope {
        id: u64,
        histogram: Histogram,
        small: Arc<Small>,
    },
    Failed {
        node: NodeId,
        text: String,
        export: bool,
    },
    Cancelled(&'static str),
    /// One image of a sequence that could not be exported. The others go on.
    Skipped {
        file: PathBuf,
        text: String,
    },
    /// The end of an export of a sequence.
    Swept {
        node: NodeId,
        /// What was asked for with it.
        key: u64,
        folder: PathBuf,
        written: usize,
        count: usize,
        stopped: bool,
        seconds: f32,
    },
    /// The answer to [`Engine::plot`], with the key that was asked for.
    Plot {
        key: u64,
        plot: Plot,
    },
    /// The answer to [`Engine::thumb`], with the key that was asked for.
    Thumb {
        key: u64,
        picture: Result<egui::ColorImage, String>,
    },
    /// The pixels of a baked node are in a file now.
    Baked {
        node: NodeId,
        frozen: Frozen,
        path: PathBuf,
        seconds: f32,
    },
    /// A StarNet run is done.
    Ran {
        node: NodeId,
        path: PathBuf,
        key: u64,
        made: starnet::Made,
        seconds: f32,
    },
    /// A reel is done: how many images, and where they are.
    Reeled {
        node: NodeId,
        key: u64,
        folder: PathBuf,
        count: usize,
        seconds: f32,
    },
    Exported {
        node: NodeId,
        key: u64,
        path: PathBuf,
        seconds: f32,
    },
}

#[derive(Clone)]
pub struct Job {
    pub node: NodeId,
    pub verb: &'static str,
    pub progress: f32,
    pub started: Instant,
}

/// Progress the GUI may read at any time.
#[derive(Clone, Default)]
pub struct Status {
    /// Viewer job and export job.
    pub jobs: [Option<Job>; 2],
    /// Exports and StarNet runs that are not done, the running one included.
    pub queue: Vec<NodeId>,
    /// An export of a sequence: the Write node, the images that are done, and all.
    pub sweep: Option<(NodeId, usize, usize)>,
    /// Each node's last full cook.
    pub cooked: HashMap<NodeId, Cooked>,
    /// What nodes have to say about their last cook.
    pub notes: HashMap<NodeId, String>,
}

struct Request {
    doc: Arc<Doc>,
    target: NodeId,
    /// A node to compare the target with.
    reference: Option<NodeId>,
    /// A mask to lay over the target.
    mask: Option<NodeId>,
    at: Option<Instant>,
    /// Nothing comparable is on screen: skip the preview and send statistics with the image.
    fresh: bool,
}

impl Request {
    fn nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        [Some(self.target), self.reference, self.mask].into_iter().flatten()
    }
}

/// Graph, node, key, and whether the data is linear.
type ThumbJob = (Arc<Doc>, NodeId, u64, Option<bool>);

#[derive(Default)]
struct Mailbox {
    look: Mutex<Option<Look>>,
    waiting: Mutex<Option<Request>>,
    /// The graph, node and key for the next [`Plot`]. Images go first. Written while `waiting` is locked.
    plot: Mutex<Option<(Arc<Doc>, NodeId, u64)>>,
    /// The same for a picture in the filmstrip, and whether its data is linear. These come last.
    thumb: Mutex<Option<ThumbJob>>,
    wake: Condvar,
    /// Counts requests and cancels; a cook that sees it change gives up.
    latest: AtomicU64,
    stops: AtomicU64,
    quit: AtomicBool,
}

/// What the thread for long jobs does.
enum Task {
    Export,
    /// Small images of these. The number comes back.
    Reel(Vec<Step>, u64),
    /// Exports for each image of the sequences: the file of every Read Sequence node. The number comes back.
    All(Vec<Turn>, u64),
    StarNet(Tool),
    /// Puts the pixels of a baked node into a file in this folder.
    Bake(Frozen, PathBuf),
}

impl Task {
    fn name(&self) -> &'static str {
        match self {
            Task::Export | Task::All(..) | Task::Reel(..) => "export",
            Task::StarNet(_) => "StarNet",
            Task::Bake(..) => "bake",
        }
    }
}

/// Where StarNet is, and the folder for its results.
#[derive(Clone)]
pub struct Tool {
    pub program: PathBuf,
    pub results: PathBuf,
}

/// The time keeps a new result from taking the place of one that undo can bring back.
fn new_file(folder: &Path, what: &str, key: u64) -> PathBuf {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    image_io::free(&folder.join(format!("{what}-{key:016x}-{now}.tif")))
}

/// The files that Read Sequence nodes read for one image of the export.
pub type Turn = Vec<(NodeId, PathBuf)>;

struct ExportJob {
    doc: Arc<Doc>,
    node: NodeId,
    task: Task,
}

pub struct Engine {
    shared: Arc<Shared>,
    mail: Arc<Mailbox>,
    status: Arc<Mutex<Status>>,
    messages: mpsc::Receiver<Msg>,
    exports: mpsc::Sender<ExportJob>,
    stop_export: Arc<AtomicU64>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Worker {
    shared: Arc<Shared>,
    status: Arc<Mutex<Status>>,
    send: mpsc::Sender<Msg>,
    wake: Wake,
    woke: Mutex<Instant>,
    /// The graph of the last request, to see which nodes are being edited, and those nodes.
    edited: Mutex<(Option<Arc<Doc>>, Vec<NodeId>)>,
    /// When the next histogram of a preview is due.
    scope: Mutex<Instant>,
}

impl Worker {
    fn post(&self, m: Msg) {
        let _ = self.send.send(m);
        (self.wake)();
    }

    fn report(&self, slot: usize, verb: &'static str, node: NodeId, progress: Option<f32>, ms: Option<Cooked>) {
        let mut s = self.status.lock().unwrap();
        if let Some(ms) = ms {
            s.cooked.insert(node, ms);
        }
        if let Some(mut progress) = progress {
            let (mut node, mut verb) = (node, verb);
            if let Some((to, done, count)) = s.sweep.filter(|_| slot == 1) {
                (node, verb, progress) = (to, "export", done as f32 / count.max(1) as f32);
            }
            let started = s.jobs[slot].as_ref().map_or_else(Instant::now, |j| j.started);
            s.jobs[slot] = Some(Job { node, verb, progress, started });
        }
        drop(s);
        // Drawing progress uses the same GPU, so do not ask for a frame at every step.
        let mut woke = self.woke.lock().unwrap();
        if woke.elapsed() > Duration::from_millis(50) {
            *woke = Instant::now();
            (self.wake)();
        }
    }

    fn finish(&self, slot: usize) {
        self.status.lock().unwrap().jobs[slot] = None;
        (self.wake)();
    }

    fn view_loop(&self, mail: &Mailbox) {
        loop {
            let mut waiting = mail.waiting.lock().unwrap();
            let nothing = || mail.plot.lock().unwrap().is_none() && mail.thumb.lock().unwrap().is_none();
            while waiting.is_none() && nothing() && !mail.quit.load(SeqCst) {
                waiting = mail.wake.wait(waiting).unwrap();
            }
            if mail.quit.load(SeqCst) {
                return;
            }
            let (id, stops) = (mail.latest.load(SeqCst), mail.stops.load(SeqCst));
            let Some(req) = waiting.take() else {
                let Some((doc, node, key)) = mail.plot.lock().unwrap().take() else {
                    let Some((doc, node, key, linear)) = mail.thumb.lock().unwrap().take() else { continue };
                    drop(waiting);
                    let newer = || {
                        mail.latest.load(SeqCst) != id || mail.quit.load(SeqCst) || mail.plot.lock().unwrap().is_some()
                    };
                    let load = |_: &Path| newer();
                    let mut k = Cooker::new(&self.shared, Stop { cook: &newer, load: &load }, &|_, _, _| ());
                    match k.thumb(&doc, node, linear) {
                        Ok(picture) => self.post(Msg::Thumb { key, picture: Ok(picture) }),
                        Err(Fail::Node(_, e)) => self.post(Msg::Thumb { key, picture: Err(e) }),
                        Err(Fail::Cancelled) => {
                            _ = mail.thumb.lock().unwrap().get_or_insert((doc, node, key, linear));
                        }
                    }
                    continue;
                };
                drop(waiting);
                let newer = || mail.latest.load(SeqCst) != id || mail.quit.load(SeqCst);
                let load = |_: &Path| newer();
                let mut k = Cooker::new(&self.shared, Stop { cook: &newer, load: &load }, &|_, _, _| ());
                match k.plot(&doc, node) {
                    Ok(plot) => self.post(Msg::Plot { key, plot }),
                    // An image came first. After it, this one gets its turn, unless another one was asked for.
                    Err(Fail::Cancelled) => _ = mail.plot.lock().unwrap().get_or_insert((doc, node, key)),
                    Err(_) => {} // the viewer says what is wrong
                }
                continue;
            };
            drop(waiting);
            let result = self.view(mail, &req, id, stops);
            self.finish(0);
            match result {
                Err(Fail::Node(node, text)) => self.post(Msg::Failed { node, text, export: false }),
                Err(Fail::Cancelled) if mail.stops.load(SeqCst) != stops => self.post(Msg::Cancelled("cook")),
                _ => {}
            }
        }
    }

    /// The nodes being edited. They stay the same until another one is.
    fn edited(&self, doc: &Arc<Doc>) -> Vec<NodeId> {
        let mut e = self.edited.lock().unwrap();
        let before = e.0.replace(doc.clone());
        let same = |id, n: &Arc<Node>| before.as_ref().and_then(|b| b.nodes.get(id)).is_some_and(|o| *o == *n);
        let changed: Vec<NodeId> = doc.nodes.iter().filter(|(id, n)| !same(id, n)).map(|(id, _)| *id).collect();
        // Many at once is another project, or a paste: nobody drags a slider there yet.
        if (1..=4).contains(&changed.len()) {
            e.1 = changed;
        }
        e.1.clone()
    }

    fn view(&self, mail: &Mailbox, req: &Request, id: u64, stops: u64) -> Cook<()> {
        let stopped = || mail.stops.load(SeqCst) != stops || mail.quit.load(SeqCst);
        let newer = || mail.latest.load(SeqCst) != id || stopped();
        // A newer request that needs the same file should not make it load twice.
        let load = |path: &Path| {
            stopped()
                || newer()
                    && !mail
                        .waiting
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|r| loads(&r.doc, r.target).iter().any(|p| p == path))
        };
        let report = |node, progress, ms| self.report(0, "cook", node, progress, ms);
        let mut at = req.at;
        let cooker = |cook| Cooker::new(&self.shared, Stop { cook, load: &load }, &report);

        // Every preview runs to its end. If newer moves could stop it, a fast drag would show nothing.
        let mut k = cooker(&stopped);
        let full_key = k.keys.key(&req.doc, req.target);
        let edited = self.edited(&req.doc);
        let edited: Vec<_> = edited.iter().filter_map(|i| resolve(&req.doc, *i)).collect();
        let inputs = edited.iter().flat_map(|(d, _, n)| n.inputs.iter().flatten().map(move |i| (*d, *i)));
        let inputs: Vec<u64> = inputs.map(|(d, i)| k.keys.key(d, i)).collect();
        let edited: Vec<u64> = edited.iter().map(|(d, i, _)| k.keys.key(d, *i)).collect();
        // What a bypassed node makes when it is on. Turning it on again should not take the time once more.
        let off = req.doc.nodes.iter().filter(|(_, n)| n.bypass).map(|(id, _)| *id);
        let off: Vec<u64> = off.map(|id| turned_on(&req.doc, id)).collect();
        let pin = |level: u32| {
            let mut c = self.shared.cache.lock().unwrap();
            c.pinned = inputs.iter().flat_map(|key| [*key, at_level(*key, level)]).collect();
            let dear = |key: &&u64| c.map.get(key).is_some_and(|e| e.cost >= DEAR);
            let dear: Vec<u64> = off.iter().filter(dear).copied().collect();
            c.pinned.extend(dear);
            c.viewed = req.nodes().collect();
            c.viewed.extend(req.nodes().filter_map(|i| Some(resolve(&req.doc, i)?.1)));
            c.get(full_key).is_some_and(|i| i.has(Area::ALL))
        };
        let cached = pin(0);
        if !cached && !req.fresh {
            let full = k.size(&req.doc, req.target)?;
            let (level, area) = Look::first(*mail.look.lock().unwrap(), full);
            pin(level);
            (k.level, k.timed) = (level, level == 0 && area == Area::ALL); // a small image needs no reduced version
            if !k.timed {
                k.moving = edited.into_iter().map(|key| (key, true)).collect();
            }
            let (img, [reference, mask]) = k.pair(req, area)?;
            let stars = k.overlay(req)?;
            let part = (area != Area::ALL).then(|| {
                let of = |v: u32, i: usize| v as f32 / img.size[i] as f32;
                [of(area.at[0], 0), of(area.at[1], 1), of(area.to[0], 0), of(area.to[1], 1)]
            });
            self.post(Msg::Image { id, img: img.clone(), reference, mask, part, stars, at: at.take(), summary: None });
            if !k.timed {
                let scope = |k: &mut Cooker| -> Cook<()> {
                    let started = Instant::now();
                    let whole = if part.is_none() {
                        img.clone()
                    } else {
                        k.level = small_level(full);
                        k.cook_part(&req.doc, req.target, Area::ALL)?
                    };
                    let (histogram, small) = k.histogram(&whole)?;
                    self.post(Msg::Scope { id, histogram, small });
                    *self.scope.lock().unwrap() = Instant::now() + SCOPE.max(started.elapsed() * 8);
                    Ok(())
                };
                let due = Instant::now() >= *self.scope.lock().unwrap();
                if due {
                    scope(&mut k)?;
                }
                let waiting = mail.waiting.lock().unwrap();
                drop(mail.wake.wait_timeout_while(waiting, SETTLE, |_| !newer()).unwrap());
                // The last move of a drag, before the whole image takes its time.
                if !due && !newer() {
                    scope(&mut k)?;
                }
            }
        }
        let mut k = cooker(&newer);
        let (img, [reference, mask]) = k.pair(req, Area::ALL)?;
        let stars = k.overlay(req)?;
        let part = None;
        if req.fresh {
            let summary = Some(k.stats(&img)?);
            self.post(Msg::Image { id, img, reference, mask, part, stars, at, summary });
        } else {
            self.post(Msg::Image { id, img: img.clone(), reference, mask, part, stars, at, summary: None });
            let s = k.stats(&img)?;
            self.post(Msg::Summary { id, summary: s });
        }
        Ok(())
    }

    fn export_loop(&self, jobs: mpsc::Receiver<ExportJob>, stops: &AtomicU64, quit: &AtomicBool) {
        while let Ok(job) = jobs.recv() {
            let before = stops.load(SeqCst);
            let started = Instant::now();
            let stop = || stops.load(SeqCst) != before || quit.load(SeqCst);
            let seconds = || started.elapsed().as_secs_f32();
            let result = match &job.task {
                Task::Bake(f, folder) => self.bake(&job, f, folder, &stop).map(|path| Msg::Baked {
                    node: job.node,
                    frozen: f.clone(),
                    path,
                    seconds: seconds(),
                }),
                Task::StarNet(tool) => self.starnet(&job, tool, &stop).map(|(key, path, made)| Msg::Ran {
                    node: job.node,
                    path,
                    key,
                    made,
                    seconds: seconds(),
                }),
                Task::All(turns, key) => Ok(self.sweep(&job, turns, *key, &stop)),
                Task::Reel(steps, key) => self.reel(&job, steps, &stop).map(|(folder, count)| Msg::Reeled {
                    node: job.node,
                    key: *key,
                    folder,
                    count,
                    seconds: seconds(),
                }),
                Task::Export => (self.export(&job, None, &stop)).map(|(key, path)| Msg::Exported {
                    node: job.node,
                    key,
                    path,
                    seconds: seconds(),
                }),
            };
            self.status.lock().unwrap().queue.remove(0);
            self.finish(1);
            self.post(match result {
                Ok(m) => m,
                Err(Fail::Cancelled) => Msg::Cancelled(job.task.name()),
                Err(Fail::Node(node, text)) => Msg::Failed { node, text, export: true },
            });
        }
    }

    /// Exports the graph for one image after the other.
    fn sweep(&self, job: &ExportJob, turns: &[Turn], key: u64, stop: &dyn Fn() -> bool) -> Msg {
        let started = Instant::now();
        let count = turns.len();
        let made = |turn: &Turn| target(&job.doc.with_files(turn), job.node);
        // Names after the images are different. Others get numbers.
        let alike = matches!(turns, [a, b, ..] if made(a) == made(b));
        let (mut written, mut stopped) = (0, false);
        for (i, turn) in turns.iter().enumerate() {
            self.status.lock().unwrap().sweep = Some((job.node, i, count));
            let doc = Arc::new(job.doc.with_files(turn));
            let one = ExportJob { doc, node: job.node, task: Task::Export };
            match self.export(&one, alike.then_some((i + 1, count)), stop) {
                Ok(_) => written += 1,
                Err(Fail::Cancelled) => {
                    stopped = true;
                    break;
                }
                Err(Fail::Node(_, text)) => {
                    let file = turn.first().map(|t| t.1.clone()).unwrap_or_default();
                    self.post(Msg::Skipped { file, text });
                    // Then it is not about the images.
                    if written == 0 && i == 2 {
                        stopped = count > 3;
                        break;
                    }
                }
            }
        }
        self.status.lock().unwrap().sweep = None;
        let folder = made(&vec![]).and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default();
        let seconds = started.elapsed().as_secs_f32();
        Msg::Swept { node: job.node, key, folder, written, count, stopped, seconds }
    }

    /// Runs StarNet on the node's input. Returns the key of what it worked on, and the file it made.
    fn starnet(&self, job: &ExportJob, tool: &Tool, stop: &dyn Fn() -> bool) -> Cook<(u64, PathBuf, starnet::Made)> {
        if stop() {
            return Err(Fail::Cancelled);
        }
        let id = job.node;
        let fail = |text: &str| Err(Fail::Node(id, text.into()));
        let Some(node) = job.doc.nodes.get(&id) else { return fail("that node no longer exists") };
        let Some(input) = node.inputs[0] else { return fail("the first input is not connected") };
        self.report(1, "starnet", id, Some(0.0), None);
        let load = |_: &Path| stop();
        // Cooking the input shows as this job, not as a job of its own.
        let quiet = |_, _, _| ();
        let mut k = Cooker::new(&self.shared, Stop { cook: stop, load: &load }, &quiet);
        let planes = k.render(&job.doc, input)?;
        let key = job.doc.starnet_key(id);
        let to = new_file(&tool.results, "starnet", key);
        let linear = node.choice(0) == 1;
        let stride = [256, 128, 64][node.choice(2)];
        let report = |f| {
            self.report(1, "starnet", id, Some(f), None);
            if stop() { Err("cancelled".into()) } else { Ok(()) }
        };
        match starnet::run(starnet::Job { program: &tool.program, planes, linear, stride, to: &to }, &report) {
            Ok(made) => Ok((key, to, made)),
            Err(_) if stop() => Err(Fail::Cancelled),
            Err(e) => fail(&e),
        }
    }

    /// Writes the pixels that a baked node had when it was baked, bit for bit.
    fn bake(&self, job: &ExportJob, f: &Frozen, folder: &Path, stop: &dyn Fn() -> bool) -> Cook<PathBuf> {
        if stop() {
            return Err(Fail::Cancelled);
        }
        let id = job.node;
        let fail = |text: String| Err(Fail::Node(id, text));
        self.report(1, "bake", id, Some(0.0), None);
        let load = |_: &Path| stop();
        let quiet = |_, _, _| ();
        let mut k = Cooker::new(&self.shared, Stop { cook: stop, load: &load }, &quiet);
        // The numbers of the nodes inside mean nothing to anybody else.
        let planes = match k.render(&f.doc, f.id) {
            Err(Fail::Node(_, text)) => return fail(text),
            r => r?,
        };
        if let Err(e) = std::fs::create_dir_all(folder) {
            return fail(format!("{}: {e}", folder.display()));
        }
        let to = new_file(folder, "bake", Keys::of(&f.doc, f.id));
        let save = |f| {
            self.report(1, "bake", id, Some(f), None);
            if stop() { Err("cancelled".into()) } else { Ok(()) }
        };
        match image_io::write(&to, &planes, "32F", &save) {
            Ok(()) => Ok(to),
            Err(_) if stop() => Err(Fail::Cancelled),
            Err(e) => fail(e),
        }
    }

    /// Writes a small image of every step. Returns the folder and the number of files.
    fn reel(&self, job: &ExportJob, steps: &[Step], stop: &dyn Fn() -> bool) -> Cook<(PathBuf, usize)> {
        use crate::nodes::io::reel as at;
        let fail = |text: &str| Err(Fail::Node(job.node, text.into()));
        let Some(node) = job.doc.nodes.get(&job.node) else { return fail("that node no longer exists") };
        let folder = node.path();
        if folder.as_os_str().is_empty() {
            return fail("no folder chosen");
        }
        if steps.is_empty() {
            return fail("connect the steps to show first");
        }
        let names = reel::names(node, steps);
        let total = (steps.len() + names.len()) as f32;
        let report = |done: usize| self.report(1, "export", job.node, Some(done as f32 / total), None);
        let load = |_: &Path| stop();
        // All of them first, so that a step that fails leaves no files.
        let mut pictures = vec![];
        let mut pen = (node.choice(at::TEXT_ON) == 1).then(reel::Pen::new);
        for (i, s) in steps.iter().enumerate() {
            if stop() {
                return Err(Fail::Cancelled);
            }
            report(i);
            let quiet = |_, _, _| ();
            let mut k = Cooker::new(&self.shared, Stop { cook: stop, load: &load }, &quiet);
            let small = k.small(&job.doc, s.node, node.float(at::SIZE).round() as u32)?;
            let linear = if node.choice(at::LINEAR) == 1 { Some(false) } else { s.linear };
            let mut picture = crate::application::ui::viewer::picture(&small.data, small.size, linear);
            if let Some(pen) = &mut pen {
                pen.write(&mut picture, &s.text, node.float(at::TEXT_SIZE), node.choice(at::POSITION));
            }
            pictures.push(picture);
        }
        if names.len() > pictures.len() {
            pictures.push(reel::sheet(&pictures, node.choice(at::REEL) == 2));
        }
        if let Err(e) = std::fs::create_dir_all(folder) {
            return fail(&format!("{}: {e}", folder.display()));
        }
        for (i, (path, p)) in reel::free(folder, &names).iter().zip(&pictures).enumerate() {
            report(steps.len() + i);
            let plane = |c: usize| p.pixels().iter().map(|v| v[c] as f32 / 255.0).collect();
            let mut planes =
                Planes { size: p.resolution().map(|v| v as u32), data: (0..3).map(plane).collect(), depth: "8" };
            let profile = color::to_file(&mut planes, 0);
            let how = Save { quality: node.float(at::QUALITY).round() as u8, profile, ..Save::plain("8") };
            let go = |_| if stop() { Err("cancelled".into()) } else { Ok(()) };
            match image_io::save(path, &planes, &how, &go) {
                Ok(()) => {}
                Err(e) if e == "cancelled" => return Err(Fail::Cancelled),
                Err(e) => return fail(&e),
            }
        }
        Ok((folder.to_path_buf(), names.len()))
    }

    /// `number` is the place of the image and the number of images, for names that would all be the same.
    fn export(&self, job: &ExportJob, number: Option<(usize, usize)>, stop: &dyn Fn() -> bool) -> Cook<(u64, PathBuf)> {
        if stop() {
            return Err(Fail::Cancelled);
        }
        let fail = |text: &str| Err(Fail::Node(job.node, text.into()));
        let Some(node) = job.doc.nodes.get(&job.node) else { return fail("that node no longer exists") };
        let Some(path) = target(&job.doc, job.node) else { return fail("no folder chosen") };
        let path = number.map_or(path.clone(), |(i, count)| numbered(&path, i, count));
        let report = |n, p, _ms| self.report(1, "cook", n, p, None);
        let load = |_: &Path| stop();
        let mut k = Cooker::new(&self.shared, Stop { cook: stop, load: &load }, &report);
        let mut planes = k.render(&job.doc, job.node)?;
        let save = |f| {
            self.report(1, "write", job.node, Some(f), None);
            if stop() { Err("cancelled".into()) } else { Ok(()) }
        };
        if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty())
            && let Err(e) = std::fs::create_dir_all(folder)
        {
            return fail(&format!("{}: {e}", folder.display()));
        }
        // No file is ever written over: not the sources, and not what was exported before.
        let path = image_io::free(&path);
        let file = |p: &Path| image_io::info(p).ok().map(|i| i.depth);
        let depth = written(Depths::to_write(&file).of(&job.doc, job.node));
        let (from, moved) = heritage(&job.doc, job.node);
        let format = node.format();
        let meta = from.as_deref().and_then(|f| meta::read(f).for_export(node.choice(7), moved));
        // A profile is for pictures. FITS holds measured values.
        let profile = if format == Format::Fits { color::PROFILES.len() - 1 } else { node.choice(6) };
        let icc = color::to_file(&mut planes, profile);
        // Only where every pixel is still the one it was.
        let alpha = from.filter(|_| format == Format::Png && node.choice(5) == 1 && !moved);
        let alpha = alpha.and_then(|f| image_io::alpha(&f as &Path)).filter(|a| a.0 == planes.size).map(|a| a.1);
        let how = Save {
            depth,
            compression: node.choice(3),
            quality: node.float(4).round() as u8,
            alpha,
            profile: icc,
            srgb: color::PROFILES[profile] == "sRGB",
            meta: meta.as_ref(),
        };
        match image_io::save(&path, &planes, &how, &save) {
            Ok(()) => Ok((Keys::of(&job.doc, job.node), path)),
            Err(e) if e == "cancelled" => Err(Fail::Cancelled),
            Err(e) => fail(&e),
        }
    }
}

impl Engine {
    /// `budget` is the cache size in bytes.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, budget: u64, wake: Wake, gate: Arc<Gate>) -> Self {
        let cache = Mutex::new(Cache { budget, ..Default::default() });
        let limit = device.limits().max_texture_dimension_2d;
        crate::application::spec::GPU_LIMIT.store(limit, std::sync::atomic::Ordering::Relaxed);
        let gpu = Gpu::new(device, queue, gate);
        let shared = Arc::new(Shared {
            gpu,
            cache,
            found: Default::default(),
            notes: Default::default(),
            fits: Default::default(),
        });
        let (send, messages) = mpsc::channel();
        let (exports, jobs) = mpsc::channel();
        let (mail, status): (Arc<Mailbox>, Arc<Mutex<Status>>) = Default::default();
        let stop_export = Arc::new(AtomicU64::new(0));
        let worker = |send| Worker {
            shared: shared.clone(),
            status: status.clone(),
            send,
            wake: wake.clone(),
            woke: Mutex::new(Instant::now()),
            edited: Default::default(),
            scope: Mutex::new(Instant::now()),
        };
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            // Cooking walks the graph recursively, so allow for long chains.
            std::thread::Builder::new().name(name.into()).stack_size(64 << 20).spawn(f).expect("no thread available");
        };
        let (w, m) = (worker(send.clone()), mail.clone());
        spawn("view cook", Box::new(move || w.view_loop(&m)));
        let (w, m, s) = (worker(send), mail.clone(), stop_export.clone());
        spawn("export", Box::new(move || w.export_loop(jobs, &s, &m.quit)));
        Self { shared, mail, status, messages, exports, stop_export }
    }

    /// Asks for a node's image. The graph must be flat, here and for `export`. Replaces any request still waiting and interrupts the running cook.
    /// `reference` is a node to compare it with. Returns the request's number.
    pub fn view(
        &self,
        doc: Arc<Doc>,
        target: NodeId,
        reference: Option<NodeId>,
        mask: Option<NodeId>,
        at: Option<Instant>,
        fresh: bool,
    ) -> u64 {
        let mut w = self.mail.waiting.lock().unwrap();
        // Time from the oldest input not shown yet, and stay fresh if the replaced request was.
        let (old_at, old_fresh) = w.take().map_or((None, false), |r| (r.at, r.fresh));
        *w = Some(Request { doc, target, reference, mask, at: old_at.or(at), fresh: fresh || old_fresh });
        let id = self.mail.latest.fetch_add(1, SeqCst) + 1;
        self.mail.wake.notify_all();
        id
    }

    /// Asks what a node's image looks like, for the properties. The answer is [`Msg::Plot`].
    pub fn plot(&self, doc: Arc<Doc>, node: NodeId, key: u64) {
        let waiting = self.mail.waiting.lock().unwrap();
        *self.mail.plot.lock().unwrap() = Some((doc, node, key));
        self.mail.wake.notify_all();
        drop(waiting);
    }

    /// Asks for a small picture of what a node makes. The answer is [`Msg::Thumb`]. The last one asked for
    /// counts.
    pub fn thumb(&self, doc: Arc<Doc>, node: NodeId, key: u64, linear: Option<bool>) {
        let waiting = self.mail.waiting.lock().unwrap();
        *self.mail.thumb.lock().unwrap() = Some((doc, node, key, linear));
        self.mail.wake.notify_all();
        drop(waiting);
    }

    /// What the fit of a Background Extract node found. `key` is from `Keys::of`.
    pub fn fit(&self, key: u64) -> Option<String> {
        self.shared.fits.lock().unwrap().get(&key).cloned()
    }

    pub fn export(&self, doc: Arc<Doc>, node: NodeId) {
        self.queue(ExportJob { doc, node, task: Task::Export });
    }

    /// Writes small images of these. The answer is [`Msg::Reeled`], with this key.
    pub fn reel(&self, doc: Arc<Doc>, node: NodeId, steps: Vec<Step>, key: u64) {
        self.queue(ExportJob { doc, node, task: Task::Reel(steps, key) });
    }

    /// Exports a node once for each of these. The answer is [`Msg::Swept`], with this key.
    pub fn export_all(&self, doc: Arc<Doc>, node: NodeId, turns: Vec<Turn>, key: u64) {
        self.queue(ExportJob { doc, node, task: Task::All(turns, key) });
    }

    /// Runs StarNet on a node's input. The answer is [`Msg::Ran`].
    pub fn starnet(&self, doc: Arc<Doc>, node: NodeId, tool: Tool) {
        self.queue(ExportJob { doc, node, task: Task::StarNet(tool) });
    }

    /// Makes the file of a baked node. The answer is [`Msg::Baked`].
    pub fn bake(&self, doc: Arc<Doc>, node: NodeId, frozen: Frozen, folder: PathBuf) {
        self.queue(ExportJob { doc, node, task: Task::Bake(frozen, folder) });
    }

    fn queue(&self, job: ExportJob) {
        self.status.lock().unwrap().queue.push(job.node);
        let _ = self.exports.send(job);
    }

    /// Stops the export if one runs (and all waiting ones), else the viewer's cook.
    pub fn cancel(&self) {
        if !self.status.lock().unwrap().queue.is_empty() {
            self.stop_export.fetch_add(1, SeqCst);
        } else {
            let mut w = self.mail.waiting.lock().unwrap();
            *w = None;
            self.mail.stops.fetch_add(1, SeqCst);
            self.mail.wake.notify_all();
        }
    }

    pub fn poll(&self) -> Option<Msg> {
        self.messages.try_recv().ok()
    }

    pub fn status(&self) -> Status {
        let notes = self.shared.notes.lock().unwrap().clone();
        Status { notes, ..self.status.lock().unwrap().clone() }
    }

    /// Forgets cook times, for when another project opens.
    pub fn forget(&self) {
        self.status.lock().unwrap().cooked.clear();
        self.shared.notes.lock().unwrap().clear();
    }

    /// Tells which part of the image is in sight. The next request cooks that first.
    pub fn look(&self, look: Look) {
        *self.mail.look.lock().unwrap() = Some(look);
    }

    /// Changes the cache size. Throws results out when it gets smaller.
    pub fn set_budget(&self, bytes: u64) {
        let gone = self.shared.cache.lock().unwrap().set_budget(bytes);
        if !gone.is_empty() {
            std::thread::spawn(move || drop(gone)); // too slow for the GUI thread
        }
    }

    /// Cache use and budget in bytes.
    pub fn memory(&self) -> (u64, u64) {
        let c = self.shared.cache.lock().unwrap();
        (c.used(), c.budget)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _w = self.mail.waiting.lock().unwrap();
        self.mail.quit.store(true, SeqCst);
        self.mail.wake.notify_all();
    }
}
