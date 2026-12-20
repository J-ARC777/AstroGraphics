//! Cooks the graph on the GPU, off the GUI thread.
//!
//! One thread serves the viewer and one serves exports. The viewer thread holds at most one waiting
//! request, so the latest always wins. It first cooks a reduced preview, which is fast enough to
//! finish for every slider move, then the full image in short GPU submissions that a newer request
//! can interrupt. Cached results are keyed by everything that decides their pixels.
//!
//! When only a part of the image is in sight, the quick cook does just that part, as sharp as the screen
//! can show it. Runs of pixel ops go through the GPU in one pass, and only their last result is kept.
pub mod filters;
pub mod starnet;
pub mod stars;
pub mod stretch;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::wgpu::{self, util::DeviceExt as _};

use crate::application::engine::filters::Measured;
use crate::application::engine::stars::Stars;
use crate::application::graph::doc::{DEPTHS, Doc, Keys, Kind, Node, NodeId, Value, resolve, sources};
use crate::application::graph::expr::Program;
use crate::application::io::image_io::{self, Planes, Stats};
use crate::application::spec::Work;

const PREVIEW_SIZE: u32 = 2048; // longest side of the preview cook
/// Pause between a preview and the full cook, so a drag spends its GPU time on previews.
const SETTLE: Duration = Duration::from_millis(60);
/// Texel reads per GPU submission. Keeps each one to a few milliseconds on integrated graphics.
const BATCH: f32 = 25e6;
/// Texel reads per millisecond, roughly. Only to compare what results cost to make again.
const READS_PER_MS: f32 = 5e6;
/// Most nodes in one run, and most extra images (masks and layers) that one pass can read.
const RUN: usize = 32;
const EXTRAS: usize = 8;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

struct Tex {
    texture: wgpu::Texture,
    levels: u32,
}

impl Tex {
    fn shape(&self) -> [u32; 3] {
        [self.texture.width(), self.texture.height(), self.texture.depth_or_array_layers()]
    }
    fn bytes(&self) -> u64 {
        if self.levels > 1 { bytes(self.shape()) } else { bytes(self.shape()) * 3 / 4 }
    }
    fn view(&self, level: u32, count: u32) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_mip_level: level,
            mip_level_count: Some(count),
            ..Default::default()
        })
    }
}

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

/// With all smaller versions.
fn bytes([w, h, c]: [u32; 3]) -> u64 {
    w as u64 * h as u64 * c as u64 * 16 / 3
}

/// A rectangle of pixels, from `at` up to but not including `to`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    at: [u32; 2],
    to: [u32; 2],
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

/// One node's output, or a reduced version of it.
pub struct Img {
    tex: Arc<Tex>,
    /// Mip level of `tex` this image starts at. A preview of a Read shares the full texture.
    base: u32,
    pub view: wgpu::TextureView,
    pub size: [u32; 2],
    /// Size of the image this is a reduction of.
    pub full: [u32; 2],
    pub channels: u32,
    pub levels: u32,
    /// How many times it was halved.
    pub reduced: u32,
    pub depth: &'static str,
    mipped: AtomicBool,
    /// The pixels it has. When these are not all, the texture holds just them.
    area: Area,
}

impl Img {
    fn new(tex: Arc<Tex>, base: u32, full: [u32; 2], reduced: u32, depth: &'static str, mipped: bool) -> Self {
        let [w, h, channels] = tex.shape();
        Self {
            view: tex.view(base, tex.levels - base),
            size: [(w >> base).max(1), (h >> base).max(1)],
            full,
            channels,
            levels: tex.levels - base,
            reduced,
            depth,
            mipped: AtomicBool::new(mipped),
            area: Area::ALL,
            base,
            tex,
        }
    }

    fn has(&self, area: Area) -> bool {
        self.area.covers(&area.inside(self.size))
    }

    /// Where a part starts, at its own size.
    pub fn start(&self) -> [u32; 2] {
        self.area.at
    }

    /// For a kernel to read.
    fn pic(&self) -> Pic {
        Pic { view: self.view.clone(), at: self.area.at }
    }
    /// For a kernel to write.
    fn target(&self) -> Pic {
        Pic { view: self.tex.view(self.base, 1), at: self.area.at }
    }
}

/// A texture for a kernel, and where in the image it starts.
#[derive(Clone)]
struct Pic {
    view: wgpu::TextureView,
    at: [u32; 2],
}

/// A node and the number of halvings it was cooked at.
type Owner = (NodeId, u32);

/// Results kept of the viewed node: the current one, one the viewer may still show, and one to undo to.
/// Of other nodes only the current one stays. While a slider moves, the ones before are of no use.
const KEEP: usize = 3;
/// Most bytes of new textures in one submission, unless a single one is larger.
const FRESH: u64 = 128 << 20;
/// How much more a reduced result counts than a full one: a slider waits for it.
const QUICK: f32 = 16.0;

struct Entry {
    img: Arc<Img>,
    used: u64,
    size: u64,
    owner: Owner,
    /// Milliseconds it takes to make this again.
    cost: f32,
    /// What it was worth to keep at its last use. The lowest goes first.
    score: f64,
}

/// Results by key. Their score weighs the time to make one again against its size ("GreedyDual-Size").
/// Scores count up from that of the last result thrown out, so what is not used ages.
#[derive(Default)]
struct Cache {
    map: HashMap<u64, Entry>,
    /// Textures to reuse. A new one costs a full clear.
    spare: Vec<Tex>,
    /// Textures thrown out. Drop them after unlocking: that can take long, and the GUI thread reads the cache.
    gone: Vec<Tex>,
    clock: u64,
    age: f64,
    budget: u64,
    /// What the node being edited reads. These stay as long as anything else can go.
    pinned: HashSet<u64>,
    /// The viewed node and its reference.
    viewed: Vec<NodeId>,
}

impl Cache {
    fn get(&mut self, key: u64) -> Option<Arc<Img>> {
        self.clock += 1;
        let e = self.map.get_mut(&key)?;
        e.used = self.clock;
        e.score = self.age + e.cost as f64 / (e.size.max(1) as f64 * 1e-9);
        Some(e.img.clone())
    }

    fn insert(&mut self, key: u64, img: Arc<Img>, owner: Owner, cost: f32) {
        let size = img.tex.bytes();
        self.map.insert(key, Entry { img, used: 0, size, owner, cost, score: 0.0 });
        self.get(key);
        // Recycle older results of this node now. New textures are slow to make.
        let keep = if self.viewed.contains(&owner.0) { KEEP } else { 1 };
        let own = self.map.iter().filter(|(k, e)| e.owner == owner && !self.pinned.contains(k));
        let mut own: Vec<_> = own.map(|(k, e)| (e.used, *k)).collect();
        own.sort_unstable();
        own.iter().rev().skip(keep).for_each(|(_, k)| self.recycle(*k));
    }

    fn used(&self) -> u64 {
        self.map.values().map(|e| e.size).sum::<u64>() + self.spare.iter().map(Tex::bytes).sum::<u64>()
    }

    /// Makes room, and returns a texture like this if one became free.
    fn make_room(&mut self, shape: [u32; 3], levels: u32) -> Option<Tex> {
        loop {
            if let Some(i) = self.spare.iter().position(|t| t.shape() == shape && t.levels == levels) {
                return Some(self.spare.swap_remove(i));
            }
            if self.used() + bytes(shape) <= self.budget || !self.shrink(bytes(shape)) {
                return None;
            }
        }
    }

    /// Frees one texture, if it can. `need` is the size to make room for.
    fn shrink(&mut self, need: u64) -> bool {
        let largest = self.spare.iter().enumerate().max_by_key(|(_, t)| t.bytes()).map(|(i, t)| (i, t.bytes()));
        // Small ones serve the previews, and would not help much here.
        if let Some((i, _)) = largest.filter(|(_, size)| size * 8 >= need) {
            self.gone.push(self.spare.swap_remove(i));
            return true;
        }
        // What somebody still holds, such as the viewer, gives no memory back.
        let free = |e: &Entry| Arc::strong_count(&e.img) == 1 && Arc::strong_count(&e.img.tex) == 1;
        let rank = |k: &u64, e: &Entry| (self.pinned.contains(k), e.score);
        let worst = (self.map.iter().filter(|(_, e)| free(e)))
            .min_by(|a, b| rank(a.0, a.1).partial_cmp(&rank(b.0, b.1)).expect("scores are numbers"));
        let Some((&key, e)) = worst else {
            self.gone.extend(largest.map(|(i, _)| self.spare.swap_remove(i)));
            return largest.is_some();
        };
        self.age = self.age.max(e.score);
        self.recycle(key);
        true
    }

    /// Drops a result and keeps its texture, unless somebody still holds it.
    fn recycle(&mut self, key: u64) {
        let Some(e) = self.map.remove(&key) else { return };
        self.spare.extend(Arc::into_inner(e.img).and_then(|i| Arc::into_inner(i.tex)));
    }

    /// Returns what no longer fits.
    fn set_budget(&mut self, budget: u64) -> Vec<Tex> {
        self.budget = budget;
        while self.used() > self.budget && self.shrink(0) {}
        std::mem::take(&mut self.gone)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Host {
    y0: u32,
    channels: u32,
    src_channels: u32,
    other_channels: u32,
    size: [u32; 2],
    mix: f32,
    has_mask: u32,
    x0: u32,
    third_channels: u32,
    pad: [u32; 2],
    /// See `kernels.wgsl`.
    starts: [[u32; 2]; 2 + EXTRAS],
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kernel {
    Run,
    BlurH,
    BlurV,
    Mip,
    Luma,
    MaskMerge,
    Grow,
    Refine,
    // In `filters.wgsl`.
    Atrous,
    Line,
    Motion,
    Bilateral,
    Median,
    Combine,
    Warp,
    Pick,
}

/// Ops of the run kernel, in its order.
#[derive(Clone, Copy)]
enum Code {
    Exposure,
    Curves,
    Stretch,
    Blend,
    Color,
    Insert,
}

/// Numbers before the arguments of each op.
const HEAD: usize = 8;

/// One pixel op of a run.
struct Op {
    code: Code,
    args: Vec<f32>,
    mix: f32,
    mask: Option<Arc<Img>>,
    other: Option<Arc<Img>>,
    /// Channels of the image this op gets, and of its result.
    channels: [u32; 2],
}

impl Op {
    /// In texel reads per pixel. The arithmetic of an op counts as one.
    fn cost(&self) -> f32 {
        (1 + self.mask.is_some() as u32 + self.other.as_ref().map_or(0, |o| o.channels)) as f32
    }
}

/// Whether a node is nothing but pixel ops, so that it can share a pass with its neighbors.
fn in_runs(kind: Kind) -> bool {
    use Kind::*;
    matches!(kind, Exposure | Curves | Mtf | Ghs | Asinh | Blend | StarNet) || kind.work() == Some(Work::Pixel)
}

/// Holds back the engine's GPU work while the window changes size.
///
/// wgpu waits for the GPU to finish before it resizes the window's surface, and fails if another
/// thread submits work during that wait. There is no event before that wait, so the engine compares
/// the window's real size with the size of the last frame.
#[derive(Default)]
pub struct Gate {
    /// The window handle, or 0 to never wait.
    window: isize,
    painted: Mutex<[u32; 2]>,
    /// Set when a resize failed anyway, so the next try succeeds.
    hold: Mutex<Option<Instant>>,
}

impl Gate {
    /// Longest wait for the GUI to paint at a new size.
    const PATIENCE: Duration = Duration::from_secs(1);

    pub fn new(window: isize) -> Self {
        Self { window, ..Default::default() }
    }

    /// The window has finished a frame at this size.
    pub fn painted(&self, size: [u32; 2]) {
        *self.painted.lock().unwrap() = size;
    }

    pub fn hold(&self) {
        *self.hold.lock().unwrap() = Some(Instant::now() + Duration::from_millis(300));
    }

    fn pass(&self) {
        if self.window == 0 {
            return;
        }
        let started = Instant::now();
        loop {
            let held = self.hold.lock().unwrap().is_some_and(|until| Instant::now() < until);
            let size = crate::application::win::client_size(self.window).filter(|s| s[0] > 0 && s[1] > 0);
            let changed = size.filter(|s| *s != *self.painted.lock().unwrap());
            if !held && changed.is_none() {
                return;
            }
            if started.elapsed() > Self::PATIENCE {
                changed.into_iter().for_each(|s| self.painted(s)); // do not wait again for this size
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

struct Gpu {
    gate: Arc<Gate>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    kernels: Vec<wgpu::ComputePipeline>,
    kernel_layout: wgpu::PipelineLayout,
    /// Pixel Math kernels by their shader code.
    math: Mutex<HashMap<String, wgpu::ComputePipeline>>,
    stats_layout: wgpu::BindGroupLayout,
    stats: wgpu::ComputePipeline,
    /// Bound where a kernel has no image to read.
    none: wgpu::TextureView,
}

impl Gpu {
    fn new(device: wgpu::Device, queue: wgpu::Queue, gate: Arc<Gate>) -> Self {
        use wgpu::{BindingType as B, BufferBindingType as Buf};
        let buffer = |ty, dynamic| B::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: None };
        let sampled = B::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        };
        let target = B::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: FORMAT,
            view_dimension: wgpu::TextureViewDimension::D2Array,
        };
        let layout = |types: &[B]| {
            let entries: Vec<_> = (0..)
                .zip(types)
                .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: *ty,
                    count: None,
                })
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries })
        };
        let read = buffer(Buf::Storage { read_only: true }, false);
        let mut types = vec![buffer(Buf::Uniform, true), read, target];
        types.resize(4 + EXTRAS, sampled);
        let kernel_layout = layout(&types);
        let stats_layout =
            layout(&[buffer(Buf::Uniform, true), buffer(Buf::Storage { read_only: false }, false), sampled]);
        let pipeline_layout = |layout: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        };
        let for_kernels = pipeline_layout(&kernel_layout);
        let module = device.create_shader_module(wgpu::include_wgsl!("kernels.wgsl"));
        let stats_module = device.create_shader_module(wgpu::include_wgsl!("stats.wgsl"));
        let names = [
            "run_main",
            "blur_h_main",
            "blur_v_main",
            "mip_main",
            "luma_main",
            "mask_merge_main",
            "grow_main",
            "refine_main",
        ];
        let more = [
            "atrous_main",
            "line_main",
            "motion_main",
            "bilateral_main",
            "median_main",
            "combine_main",
            "warp_main",
            "pick_main",
        ];
        let filters = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("filters"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("kernels.wgsl"), include_str!("filters.wgsl")).into(),
            ),
        });
        let none = device.create_texture(&texture([1, 1, 1], 1));
        Self {
            kernels: (names.iter().map(|n| pipeline(&device, &for_kernels, &module, n)))
                .chain(more.iter().map(|n| pipeline(&device, &for_kernels, &filters, n)))
                .collect(),
            stats: pipeline(&device, &pipeline_layout(&stats_layout), &stats_module, "main"),
            kernel_layout: for_kernels,
            math: Mutex::default(),
            none: Tex { texture: none, levels: 1 }.view(0, 1),
            layout: kernel_layout,
            stats_layout,
            gate,
            device,
            queue,
        }
    }
}

/// Set when the GPU has finished a submission.
type Done = Arc<AtomicBool>;

impl Gpu {
    fn submit(&self, work: wgpu::CommandEncoder) -> Done {
        let done = Done::default();
        let set = done.clone();
        work.on_submitted_work_done(move || set.store(true, SeqCst));
        let work = work.finish();
        self.gate.pass();
        self.queue.submit([work]);
        done
    }

    /// Whether the GPU has finished a submission.
    ///
    /// The callback alone is not enough: when wgpu 30 fails to resize the window's surface, it loses those
    /// for work that finished meanwhile. An empty queue answers then. Asking for one submission by its
    /// number is no way out: wgpu 30 panics if another thread clears finished work at the same moment.
    fn finished(&self, work: &Done) -> bool {
        let state = self.device.poll(wgpu::PollType::Poll);
        work.load(SeqCst) || matches!(state, Ok(wgpu::PollStatus::QueueEmpty))
    }

    fn kernel(&self, k: Kernel) -> &wgpu::ComputePipeline {
        &self.kernels[k as usize]
    }

    /// The kernel for a Pixel Math shader, compiled at its first use.
    fn math(&self, code: String) -> Result<wgpu::ComputePipeline, String> {
        if let Some(p) = self.math.lock().unwrap().get(&code) {
            return Ok(p.clone());
        }
        let source = format!("{}{code}", include_str!("kernels.wgsl"));
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pixel math"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let p = pipeline(&self.device, &self.kernel_layout, &module, "math_main");
        let mut failed = std::pin::pin!(scope.pop());
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        if let std::task::Poll::Ready(Some(e)) = failed.as_mut().poll(&mut cx) {
            return Err(format!("the expression could not be compiled: {e}"));
        }
        let mut kept = self.math.lock().unwrap();
        if kept.len() >= 200 {
            kept.clear(); // typing makes many that are never used again
        }
        kept.insert(code, p.clone());
        Ok(p)
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    entry: &str,
) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

fn texture(shape: [u32; 3], levels: u32) -> wgpu::TextureDescriptor<'static> {
    let [width, height, depth_or_array_layers] = shape;
    use wgpu::TextureUsages as U;
    wgpu::TextureDescriptor {
        label: Some("node output"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: U::TEXTURE_BINDING | U::STORAGE_BINDING | U::COPY_DST | U::COPY_SRC,
        view_formats: &[],
    }
}

#[derive(Debug)]
pub enum Fail {
    Cancelled,
    Node(NodeId, String),
}

type Cook<T> = Result<T, Fail>;

/// Star lists and the brightness planes they came from, newest last.
#[derive(Default)]
struct Found {
    stars: VecDeque<(u64, Arc<Stars>)>,
    planes: VecDeque<(u64, Arc<Planes>)>,
    /// By the input and its size.
    measured: VecDeque<(u64, Arc<Measured>)>,
}

/// Keeps the newest `most` entries.
fn keep<T>(list: &mut VecDeque<(u64, T)>, key: u64, value: T, most: usize) {
    list.push_back((key, value));
    while list.len() > most {
        list.pop_front();
    }
}
fn kept<T: Clone>(list: &VecDeque<(u64, T)>, key: u64) -> Option<T> {
    list.iter().find(|e| e.0 == key).map(|e| e.1.clone())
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

/// Receives the node, its progress, and at the end its time.
type Report<'a> = &'a dyn Fn(NodeId, Option<f32>, Option<Cooked>);

/// A finished result: key, image, owner and cost.
type Ready = (u64, Arc<Img>, Owner, f32);

/// Stops a cook. `load` applies while a file is read, which is worth finishing more often.
struct Stop<'a> {
    cook: &'a dyn Fn() -> bool,
    load: &'a dyn Fn(&Path) -> bool,
}

/// One walk through the graph, recording GPU work as it goes.
struct Cooker<'a> {
    shared: &'a Shared,
    stop: Stop<'a>,
    report: Report<'a>,
    level: u32,
    timed: bool,
    keys: Keys<'a>,
    encoder: Option<wgpu::CommandEncoder>,
    cost: f32,
    /// Bytes of new textures since the last submission.
    fresh: u64,
    batch: f32,
    running: VecDeque<Done>,
    /// Finished nodes whose GPU work is not submitted yet. Other threads must not see them before.
    ready: Vec<Ready>,
    /// Images the unsubmitted work reads, kept so their textures are not reused under it.
    held: Vec<Arc<Img>>,
    temps: Vec<Tex>,
    /// How many nodes read each result. One that several read is worth keeping.
    readers: HashMap<u64, u32>,
    /// Results below the edited node, in a quick cook. The next move makes them all again, so they are
    /// not cached, and their textures go on to the next node as soon as the last reader is done.
    passing: Vec<(u64, Arc<Img>)>,
    /// Keys of the edited nodes, and of everything below them. Empty when this is no quick cook.
    moving: HashMap<u64, bool>,
    /// Keys of the nodes this cook is for.
    wanted: Vec<u64>,
    /// Texel reads recorded so far.
    work: f32,
    /// Most nodes in one run.
    longest: usize,
}

impl<'a> Cooker<'a> {
    fn new(shared: &'a Shared, stop: Stop<'a>, report: Report<'a>) -> Self {
        Self {
            shared,
            stop,
            report,
            level: 0,
            timed: true,
            keys: Keys::new(&stat),
            encoder: None,
            cost: 0.0,
            fresh: 0,
            batch: BATCH,
            running: VecDeque::new(),
            ready: vec![],
            held: vec![],
            temps: vec![],
            readers: HashMap::new(),
            passing: vec![],
            moving: HashMap::new(),
            wanted: vec![],
            work: 0.0,
            longest: RUN,
        }
    }

    fn check(&self) -> Cook<()> {
        if (self.stop.cook)() { Err(Fail::Cancelled) } else { Ok(()) }
    }

    /// Hands recorded work to the GPU.
    fn submit(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            self.running.push_back(self.shared.gpu.submit(encoder));
            (self.cost, self.fresh) = (0.0, 0);
        }
    }

    /// Hands recorded work to the GPU, then waits until at most `pending` submissions are unfinished.
    fn flush(&mut self, pending: usize) -> Cook<()> {
        self.submit();
        {
            let mut cache = self.shared.cache.lock().unwrap();
            self.ready.drain(..).for_each(|(key, img, owner, cost)| cache.insert(key, img, owner, cost));
            cache.spare.append(&mut self.temps);
        }
        self.held.clear();
        while self.running.len() > pending {
            while self.running.front().is_some_and(|w| self.shared.gpu.finished(w)) {
                self.running.pop_front();
            }
            if self.running.len() > pending {
                self.check()?;
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        Ok(())
    }

    /// A texture for a part of an image of this size, and where it starts.
    fn room(&mut self, size: [u32; 2], channels: u32, area: Area, id: NodeId) -> Cook<(Tex, Area)> {
        let part = area.grow([0, 0]).inside(size);
        if part.covers(&Area::ALL.inside(size)) {
            let levels = size[0].max(size[1]).ilog2() + 1;
            return Ok((self.alloc(size, channels, levels, id)?, Area::ALL));
        }
        // Few different sizes, so that textures can be used again while somebody moves around.
        let size = [0, 1].map(|i| (part.to[i].max(part.at[i] + 1) - part.at[i]).next_multiple_of(64));
        Ok((self.alloc(size, channels, 1, id)?, part))
    }

    fn alloc(&mut self, size: [u32; 2], channels: u32, levels: u32, id: NodeId) -> Cook<Tex> {
        let shape = [size[0], size[1], channels];
        // Everything that reads one of these is recorded already, so the next pass can write it.
        if let Some(i) = self.temps.iter().position(|t| t.shape() == shape && t.levels == levels) {
            return Ok(self.temps.swap_remove(i));
        }
        let gpu = &self.shared.gpu;
        let max = gpu.device.limits().max_texture_dimension_2d;
        if size[0].max(size[1]) > max {
            let text = format!("{} x {} is larger than this GPU's {max} px limit", size[0], size[1]);
            return Err(Fail::Node(id, text));
        }
        for retry in [false, true] {
            if retry {
                let mut c = self.shared.cache.lock().unwrap();
                c.map.clear();
                c.spare.clear();
                drop(c);
                let _ = gpu.device.poll(wgpu::PollType::Poll); // frees the dropped textures
            }
            let (room, gone) = {
                let mut c = self.shared.cache.lock().unwrap();
                (c.make_room(shape, levels), std::mem::take(&mut c.gone))
            };
            drop(gone);
            if let Some(t) = room {
                return Ok(t);
            }
            // The first use of 300 MB takes some 50 ms, and the window cannot paint during a submission.
            if self.fresh + bytes(shape) > FRESH {
                self.submit();
            }
            let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let texture = gpu.device.create_texture(&texture(shape, levels));
            let mut failed = std::pin::pin!(scope.pop());
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            if !matches!(failed.as_mut().poll(&mut cx), std::task::Poll::Ready(Some(_))) {
                self.fresh += bytes(shape);
                return Ok(Tex { texture, levels });
            }
        }
        Err(Fail::Node(id, "not enough graphics memory".into()))
    }

    /// Records one kernel over a part of the image, in strips. `cost` is texel reads per pixel.
    #[expect(clippy::too_many_arguments)]
    fn run(
        &mut self,
        id: NodeId,
        kernel: &wgpu::ComputePipeline,
        args: &[f32],
        host: Host,
        area: Area,
        dst: &Pic,
        src: &Pic,
        extras: &[Option<Pic>],
        cost: f32,
    ) -> Cook<()> {
        let gpu = &self.shared.gpu;
        let area = area.grow([0, 0]).inside(host.size);
        let mut host = Host { starts: [[0; 2]; 2 + EXTRAS], ..host };
        (host.starts[0], host.starts[1]) = (src.at, dst.at);
        for (start, extra) in host.starts[2..].iter_mut().zip(extras) {
            *start = extra.as_ref().map_or([0; 2], |e| e.at);
        }
        if area.is_empty() {
            return Ok(());
        }
        let ([left, top], [w, h]) = (area.at, area.to);
        let row = (w - left) as f32 * cost;
        let rows = ((self.batch / row) as u32 / 8 * 8).clamp(8, (h - top).next_multiple_of(8));
        // A wide blur can make even the thinnest strip too much work, so cut that into columns.
        let cols = ((self.batch / (8.0 * cost)) as u32 / 8 * 8).clamp(8, (w - left).next_multiple_of(8));
        let strips: Vec<[u32; 2]> = (top..h)
            .step_by(rows as usize)
            .flat_map(|y| (left..w).step_by(cols as usize).map(move |x| [x, y]))
            .collect();
        let mut uniforms = vec![0u8; strips.len() * 256];
        for (slot, [x0, y0]) in uniforms.as_chunks_mut::<256>().0.iter_mut().zip(&strips) {
            slot[..size_of::<Host>()].copy_from_slice(bytemuck::bytes_of(&Host { x0: *x0, y0: *y0, ..host }));
        }
        let buffer = |contents: &[u8], usage| {
            gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage })
        };
        let uniforms = buffer(&uniforms, wgpu::BufferUsages::UNIFORM);
        let args = buffer(bytemuck::cast_slice(args), wgpu::BufferUsages::STORAGE);
        let image = |v| wgpu::BindingResource::TextureView(v);
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: slot(&uniforms, size_of::<Host>()) },
            wgpu::BindGroupEntry { binding: 1, resource: args.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: image(&dst.view) },
            wgpu::BindGroupEntry { binding: 3, resource: image(&src.view) },
        ];
        entries.extend((0..EXTRAS).map(|i| {
            let view = extras.get(i).and_then(|e| e.as_ref()).map_or(&gpu.none, |e| &e.view);
            wgpu::BindGroupEntry { binding: 4 + i as u32, resource: image(view) }
        }));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.layout,
            entries: &entries,
        });
        for (i, [x0, y0]) in strips.iter().enumerate() {
            let (m, n) = (cols.min(w - x0), rows.min(h - y0));
            let cost = m as f32 * n as f32 * cost;
            if self.cost > 0.0 && self.cost + cost > self.batch {
                // Finished nodes may enter the cache here, but this one is not in `ready` yet.
                let held = std::mem::take(&mut self.held);
                let temps = std::mem::take(&mut self.temps);
                let result = self.flush(1);
                (self.held, self.temps) = (held, temps);
                result?;
                self.check()?;
                (self.report)(id, Some(i as f32 / strips.len() as f32), None);
            }
            let encoder = self.encoder.get_or_insert_with(|| gpu.device.create_command_encoder(&Default::default()));
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(kernel);
            pass.set_bind_group(0, &bind, &[i as u32 * 256]);
            pass.dispatch_workgroups(m.div_ceil(8), n.div_ceil(8), 1);
            drop(pass);
            self.cost += cost;
            self.work += cost;
        }
        Ok(())
    }

    /// Cooks a node at `self.level` halvings. `id` is the node the user sees, for messages.
    fn cook(&mut self, doc: &Doc, id: NodeId) -> Cook<Arc<Img>> {
        self.count(doc, &[id]);
        self.cook_part(doc, id, Area::ALL)
    }

    /// Counts the readers of every result above these nodes. Each of the nodes is wanted for itself too.
    fn count(&mut self, doc: &Doc, wanted: &[NodeId]) {
        self.readers.clear();
        self.wanted = wanted.iter().map(|i| self.keys.key(doc, *i)).collect();
        if !self.moving.is_empty() {
            wanted.iter().for_each(|i| _ = self.moves(doc, *i));
        }
        let mut todo: Vec<(&Doc, NodeId)> = wanted.iter().map(|i| (doc, *i)).collect();
        while let Some((doc, id)) = todo.pop() {
            let Some((doc, id, n)) = resolve(doc, id) else { continue };
            let readers = self.readers.entry(self.keys.key(doc, id)).or_default();
            *readers += 1;
            if *readers == 1 {
                todo.extend(n.inputs.iter().flatten().map(|i| (doc, *i)));
            }
        }
    }

    /// Whether a node is below the edited one.
    fn moves(&mut self, doc: &Doc, id: NodeId) -> bool {
        let Some((doc, id, n)) = resolve(doc, id) else { return false };
        let key = self.keys.key(doc, id);
        if let Some(m) = self.moving.get(&key) {
            return *m;
        }
        // Look at all inputs, so that every node above gets its answer.
        let moves = n.inputs.iter().flatten().fold(false, |m, i| self.moves(doc, *i) | m);
        self.moving.insert(key, moves);
        moves
    }

    /// Keeps images until the GPU has their work. Passing ones are nobody else's, so they need no keeping.
    fn hold(&mut self, images: impl IntoIterator<Item = Arc<Img>>) {
        let shared = images.into_iter().filter(|i| !self.passing.iter().any(|p| Arc::ptr_eq(&p.1, i)));
        self.held.extend(shared);
    }

    /// A finished result that has this area.
    fn find(&self, key: u64, area: Area) -> Option<Arc<Img>> {
        if let Some(p) = self.passing.iter().find(|p| p.0 == key && p.1.has(area)) {
            return Some(p.1.clone());
        }
        let ready = self.ready.iter().find(|r| r.0 == key && r.1.has(area)).map(|r| r.1.clone());
        ready.or_else(|| self.shared.cache.lock().unwrap().get(key).filter(|i| i.has(area)))
    }

    /// How far a node looks sideways for each pixel, at the current size.
    fn reach(&self, node: &Node) -> u32 {
        let scale = (1 << self.level) as f32;
        match node.kind {
            Kind::Blur => gaussian(node.float(0) / scale).len() as u32,
            Kind::MaskRefine => ((node.float(0).abs() + node.float(1) * 3.0) / scale).ceil() as u32 + 4,
            k if k.work() == Some(Work::Passes) => filters::reach(&filters::passes(node, scale, None)),
            _ => 0,
        }
    }

    /// The part of a node's input that one part of a geometry node needs, and the numbers for its shader.
    /// The full size of the result is the last one.
    fn warp(&self, node: &Node, full: [u32; 2], area: Area) -> (Area, Vec<f32>, [u32; 2]) {
        let w = filters::warp(node, full);
        let small = |full: [u32; 2]| full.map(|v| (v >> self.level).max(1));
        let (from, to) = (small(full), small(w.size));
        // Between pixels of the halved images. Their sizes were rounded down.
        let k = [0, 1].map(|i| from[i] as f32 / full[i] as f32);
        let l = [0, 1].map(|i| w.size[i] as f32 / to[i] as f32);
        let m = [0, 1].map(|r| [0, 1].map(|c| w.m[r][c] * k[r] * l[c]));
        let t = [0, 1].map(|r| w.t[r] * k[r]);
        // A halved image does not line up with whole pixels any more.
        let sampling = if self.level > 0 && w.sampling == 3 { 2 } else { w.sampling };
        let shrink = (m[0][0].hypot(m[1][0])).max(m[0][1].hypot(m[1][1])).max(1.0);
        let shrink = if shrink < 1.001 { 1.0 } else { shrink };
        let support = filters::Warp { sampling, ..w }.support(shrink);
        let [w0, h0] = from.map(|v| v as f32);
        let args = vec![m[0][0], m[0][1], m[1][0], m[1][1], t[0], t[1], w0, h0, sampling as f32, shrink, support];
        let part = area.inside(to);
        if part.covers(&Area::ALL.inside(to)) || part.is_empty() {
            return (Area::ALL, args, w.size);
        }
        let mut at = [f32::MAX; 2];
        let mut end = [f32::MIN; 2];
        for x in [part.at[0], part.to[0]] {
            for y in [part.at[1], part.to[1]] {
                for r in 0..2 {
                    let v = m[r][0] * x as f32 + m[r][1] * y as f32 + t[r];
                    (at[r], end[r]) = (at[r].min(v), end[r].max(v));
                }
            }
        }
        let far = support.ceil() + 2.0;
        // What lies outside the source still needs a pixel of it, so that the part is not empty.
        let low = |r: usize| ((at[r] - far).max(0.0) as u32).min(from[r] - 1);
        let high = |r: usize| ((end[r] + far).max(0.0) as u32).clamp(low(r) + 1, from[r]);
        (Area { at: [low(0), low(1)], to: [high(0), high(1)] }, args, w.size)
    }

    /// The full size of a node's result. Loads the files above it, but cooks nothing.
    fn size(&mut self, doc: &Doc, id: NodeId) -> Cook<[u32; 2]> {
        let Some((doc, id, node)) = resolve(doc, id) else { return Ok([1; 2]) };
        if node.kind == Kind::Read {
            let key = self.keys.key(doc, id);
            return Ok(self.load(key, node.path(), id)?.full);
        }
        let Some(input) = node.inputs.first().copied().flatten() else { return Ok([1; 2]) };
        let size = self.size(doc, input)?;
        Ok(if node.kind.moves_pixels() { filters::warp(node, size).size } else { size })
    }

    /// A look at all of a node's input, at the current size.
    fn measure(&mut self, doc: &Doc, input: NodeId, id: NodeId) -> Cook<Arc<Measured>> {
        let key = at_level(self.keys.key(doc, input), self.level);
        if let Some(m) = kept(&self.shared.found.lock().unwrap().measured, key) {
            return Ok(m);
        }
        let src = self.cook_part(doc, input, Area::ALL)?;
        let c = src.channels;
        let block = src.size[0].max(src.size[1]).div_ceil(768).max(1);
        let size = src.size.map(|v| v.div_ceil(block));
        let mut found = vec![];
        for what in 0..3 {
            let out = self.image(id, size, size, 0, c, Area::ALL)?;
            let host = Host { channels: c, src_channels: c, size, ..Default::default() };
            let reads = if what == 0 { (block * block * c) as f32 } else { 9.0 * c as f32 };
            let kernel = self.shared.gpu.kernel(Kernel::Pick);
            let args = [block as f32, what as f32];
            self.run(id, kernel, &args, host, Area::ALL, &out.target(), &src.pic(), &[], reads)?;
            found.push(out);
        }
        self.hold([src]);
        let planes = found.iter().map(|i| self.read_back(id, i)).collect::<Cook<Vec<_>>>()?;
        let Ok([small, some, rest]) = <[Planes; 3]>::try_from(planes) else { unreachable!("three looks") };
        let middle = |p: Planes| p.data.into_iter().map(|mut v| filters::median(&mut v)).collect::<Vec<f32>>();
        // The middle of the sizes of a bell curve is 0.6745 of its width, and this kernel makes it 6 times as wide.
        let noise = middle(rest).iter().map(|v| v / 0.6745 / 6.0).collect();
        let m = Arc::new(Measured { median: middle(some), noise, small });
        keep(&mut self.shared.found.lock().unwrap().measured, key, m.clone(), 8);
        Ok(m)
    }

    fn cook_part(&mut self, doc: &Doc, id: NodeId, area: Area) -> Cook<Arc<Img>> {
        let shown = id;
        let Some((doc, id, node)) = resolve(doc, id) else {
            return Err(Fail::Node(shown, "an input is not connected".into()));
        };
        let key = self.keys.key(doc, id);
        if node.kind == Kind::Read {
            let img = self.load(key, node.path(), id)?;
            return Ok(self.reduced(img));
        }
        let own_key = at_level(key, self.level);
        if let Some(img) = self.find(own_key, area) {
            return Ok(img);
        }
        self.check()?;
        // The processor makes star masks, and always whole ones.
        let area = if node.kind == Kind::StarMask { Area::ALL } else { area.grow([0, 0]) };

        // The nodes to do in one go: this one, and above it all pixel ops that nothing else needs.
        let mut members = vec![(doc, id, node)];
        while members.len() < self.longest && in_runs(node.kind) {
            let (doc, _, node) = members[members.len() - 1];
            let Some(above) = node.inputs[0].and_then(|i| resolve(doc, i)) else { break };
            let plain = self.keys.key(above.0, above.1);
            let key = at_level(plain, self.level);
            let wanted = self.readers.get(&plain).is_some_and(|n| *n > 1)
                || self.shared.cache.lock().unwrap().pinned.contains(&key);
            if !in_runs(above.2.kind) || wanted || self.find(key, area).is_some() {
                break;
            }
            members.push(above);
        }
        members.reverse();

        let fail = |id, text: &str| Err(Fail::Node(id, text.into()));
        let (doc, first, top) = members[0];
        let Some(input) = top.inputs[0] else { return fail(first, "the first input is not connected") };
        let mut need = area.grow([self.reach(node); 2]);
        let mut full = [0; 2];
        if node.kind.moves_pixels() {
            full = self.size(doc, input)?;
            need = self.warp(node, full, area).0;
        }
        let looks = node.kind.work() == Some(Work::Measured) || filters::needs_noise(node);
        let measured = if looks { Some(self.measure(doc, input, id)?) } else { None };
        let src = self.cook_part(doc, input, need)?;
        if top.sockets()[0] == crate::application::ui::graph_view::Ty::Mask && src.channels != 1 {
            return fail(first, "a mask must be a mono image");
        }
        let mut inputs = vec![];
        for (doc, id, node) in &members {
            let mut own = vec![Some(src.clone())];
            for (i, ty) in node.inputs.iter().zip(node.sockets()).skip(1) {
                let img = i.map(|i| self.cook_part(doc, i, area)).transpose()?;
                if let Some(img) = &img {
                    if img.size != src.size {
                        let [[w, h], [a, b]] = [img.full, src.full];
                        return fail(*id, &format!("the inputs differ in size: {w} x {h} and {a} x {b}"));
                    }
                    if ty == crate::application::ui::graph_view::Ty::Mask && img.channels != 1 {
                        return fail(*id, "a mask must be a mono image");
                    }
                }
                own.push(img);
            }
            inputs.push(own);
        }
        let (started, work) = (Instant::now(), self.work);
        (self.report)(id, Some(0.0), None);
        let (img, shares) = if in_runs(node.kind) {
            self.run_ops(&members, src.clone(), &inputs, area)?
        } else if let Some(work) = node.kind.work() {
            let img = match work {
                Work::Geometry => self.geometry(id, node, &src, full, area)?,
                Work::Measured => {
                    self.measured(id, Keys::of(doc, id), node, src.clone(), &inputs[0], &measured.unwrap(), area)?
                }
                _ => self.filter(id, node, &src, &inputs[0], measured.as_deref(), area)?,
            };
            (img, vec![1.0])
        } else {
            let stars = match node.kind {
                Kind::Stars => Some(self.stars(doc, id)?),
                Kind::StarMask => Some(self.stars(doc, input)?),
                _ => None,
            };
            (self.process(id, node, src.clone(), &inputs[0], stars, area)?, vec![1.0])
        };
        if Arc::ptr_eq(&img, &src) {
            return Ok(img); // no layer connected, or no pixels changed: nothing to keep or time
        }
        drop(src);
        self.hold(inputs.into_iter().flatten().flatten());
        for (i, (doc, _, node)) in members.iter().enumerate() {
            // Inside a run, the first input never became an image.
            for from in node.inputs.iter().skip((i > 0) as usize).flatten() {
                let key = self.keys.key(doc, *from);
                let Some(readers) = self.readers.get_mut(&key) else { continue };
                *readers = readers.saturating_sub(1);
                if *readers == 0 {
                    let last = self.passing.iter().position(|p| p.0 == at_level(key, self.level));
                    let img = last.and_then(|i| Arc::into_inner(self.passing.swap_remove(i).1));
                    self.temps.extend(img.and_then(|i| Arc::into_inner(i.tex)));
                }
            }
        }
        if self.moving.get(&key) == Some(&true) && !self.wanted.contains(&key) {
            self.passing.push((own_key, img.clone()));
            return Ok(img);
        }
        let on_cpu = if node.kind == Kind::StarMask { started.elapsed().as_secs_f32() * 1e3 } else { 0.0 };
        let quick = if self.level > 0 { QUICK } else { 1.0 };
        let cost = ((self.work - work) / READS_PER_MS + on_cpu) * quick;
        self.ready.push((own_key, img.clone(), (id, self.level), cost));
        if self.timed {
            self.flush(0)?; // wait, so the time belongs to these nodes
            let ms = started.elapsed().as_secs_f32() * 1e3;
            for ((_, id, _), share) in members.iter().zip(shares) {
                (self.report)(*id, None, Some(Cooked { ms: ms * share, depth: img.depth, shared: share < 1.0 }));
            }
        } else if self.ready.len() + self.temps.len() > 8 {
            self.flush(2)?; // so that their textures can be used again
        }
        Ok(img)
    }

    /// A texture for a step in between.
    fn temp(&mut self, id: NodeId, src: &Img, channels: u32, area: Area) -> Cook<(Tex, Pic)> {
        let (tex, area) = self.room(src.size, channels, area, id)?;
        let pic = Pic { view: tex.view(0, 1), at: area.at };
        Ok((tex, pic))
    }

    /// A new image for a node's result.
    fn output(&mut self, id: NodeId, src: &Img, channels: u32, area: Area) -> Cook<Arc<Img>> {
        self.image(id, src.size, src.full, src.reduced, channels, area)
    }
    fn image(
        &mut self,
        id: NodeId,
        size: [u32; 2],
        full: [u32; 2],
        reduced: u32,
        channels: u32,
        area: Area,
    ) -> Cook<Arc<Img>> {
        let (tex, area) = self.room(size, channels, area, id)?;
        let img = Img::new(Arc::new(tex), 0, full, reduced, "32F", false);
        Ok(Arc::new(Img { size, area, ..img }))
    }

    /// Turns, cuts or scales an image.
    fn geometry(&mut self, id: NodeId, node: &Node, src: &Arc<Img>, full: [u32; 2], area: Area) -> Cook<Arc<Img>> {
        let (_, args, to) = self.warp(node, full, area);
        if to == full && args[..6] == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            return Ok(src.clone());
        }
        let c = src.channels;
        let out = self.image(id, to.map(|v| (v >> self.level).max(1)), to, src.reduced, c, area)?;
        let host = Host { channels: c, src_channels: c, size: out.size, ..Default::default() };
        let kernel = self.shared.gpu.kernel(Kernel::Warp);
        let cost = (2.0 * args[10] + 1.0).powi(2) * c as f32 + c as f32;
        self.run(id, kernel, &args, host, area, &out.target(), &src.pic(), &[], cost)?;
        Ok(out)
    }

    /// A pixel op whose numbers come from a look at the whole image.
    #[allow(clippy::too_many_arguments)]
    fn measured(
        &mut self,
        id: NodeId,
        key: u64,
        node: &Node,
        src: Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        look: &Measured,
        area: Area,
    ) -> Cook<Arc<Img>> {
        if src.channels < 3 && filters::only_color(node.kind) {
            return Ok(src);
        }
        let (args, note) = filters::measured(node, look);
        if let Some(note) = note {
            let mut fits = self.shared.fits.lock().unwrap();
            if fits.len() > 5000 {
                fits.clear(); // a long drag makes many
            }
            fits.insert(key, note);
        }
        let mask = inputs.get(1).cloned().flatten();
        let channels = [src.channels; 2];
        let op = Op { code: Code::Color, args, mix: node.mix, mask, other: None, channels };
        self.run_list(id, src, vec![op], area)
    }

    /// The nodes that are a chain of passes.
    fn filter(
        &mut self,
        id: NodeId,
        node: &Node,
        src: &Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        look: Option<&Measured>,
        area: Area,
    ) -> Cook<Arc<Img>> {
        let passes = filters::passes(node, (1 << self.level) as f32, look);
        if passes.is_empty() {
            return Ok(src.clone());
        }
        let c = src.channels;
        let need = area.grow([filters::reach(&passes); 2]);
        let mask = inputs.get(1).and_then(|i| i.as_ref()).map(|m| m.pic());
        let plain = Host {
            channels: c,
            src_channels: c,
            other_channels: c,
            third_channels: c,
            size: src.size,
            mix: 1.0,
            ..Default::default()
        };
        let result = self.output(id, src, c, area)?;
        let mut last_use = vec![0; passes.len() + 1];
        for (i, p) in passes.iter().enumerate() {
            p.with.iter().chain([&p.from]).for_each(|k| last_use[*k] = i);
        }
        // Image 0 is the input, and pass i makes image i + 1.
        let mut images: Vec<(Option<Tex>, Pic)> = vec![(None, src.pic())];
        for (i, p) in passes.iter().enumerate() {
            let last = i + 1 == passes.len();
            let (tex, to) = if last {
                (None, result.target())
            } else {
                let (tex, pic) = self.temp(id, src, c, need)?;
                (Some(tex), pic)
            };
            let has_mask = (last && mask.is_some()) as u32;
            let host = if last { Host { mix: node.mix, has_mask, ..plain } } else { plain };
            let mut extra = vec![Some(src.pic()), mask.clone().filter(|_| last)];
            extra.extend(p.with.iter().map(|k| Some(images[*k].1.clone())));
            let from = images[p.from].1.clone();
            let part = if last { area } else { need };
            let cost = (p.cost + 1.0) * c as f32 + has_mask as f32;
            self.run(id, self.shared.gpu.kernel(p.kernel), &p.args, host, part, &to, &from, &extra, cost)?;
            images.push((tex, to));
            for k in 1..=i {
                if last_use[k] == i {
                    self.temps.extend(images[k].0.take());
                }
            }
        }
        Ok(result)
    }

    /// Does the pixel ops of these nodes, in as few passes as their masks and layers allow.
    /// Also returns each node's share of the work.
    fn run_ops(
        &mut self,
        members: &[(&Doc, NodeId, &Node)],
        src: Arc<Img>,
        inputs: &[Vec<Option<Arc<Img>>>],
        area: Area,
    ) -> Cook<(Arc<Img>, Vec<f32>)> {
        let mut channels = src.channels;
        let (mut ops, mut shares) = (vec![], vec![]);
        for ((_, id, node), inputs) in members.iter().zip(inputs) {
            let before = ops.len();
            self.ops(*id, node, &src, channels, inputs, &mut ops)?;
            channels = ops.last().map_or(channels, |o: &Op| o.channels[1]);
            shares.push(ops[before..].iter().map(Op::cost).sum::<f32>());
        }
        if ops.is_empty() {
            return Ok((src, shares));
        }
        let total = shares.iter().sum::<f32>();
        shares.iter_mut().for_each(|s| *s /= total);
        Ok((self.run_list(members[members.len() - 1].1, src, ops, area)?, shares))
    }

    /// Does a list of pixel ops.
    fn run_list(&mut self, id: NodeId, src: Arc<Img>, ops: Vec<Op>, area: Area) -> Cook<Arc<Img>> {
        let channels = ops[ops.len() - 1].channels[1];
        let result = self.output(id, &src, channels, area)?;
        let mut acc: Option<(Tex, Pic)> = None;
        let mut rest = &ops[..];
        while !rest.is_empty() {
            let mut extras: Vec<&Arc<Img>> = vec![];
            let (mut args, mut count) = (vec![], 0);
            for op in rest {
                let mut places = [-1.0; 2];
                for (place, img) in places.iter_mut().zip([&op.mask, &op.other]) {
                    let Some(img) = img else { continue };
                    let known = extras.iter().position(|e| Arc::ptr_eq(e, img));
                    *place = known.unwrap_or(extras.len()) as f32;
                    if known.is_none() {
                        extras.push(img);
                    }
                }
                if extras.len() > EXTRAS {
                    break; // this op starts the next pass
                }
                let next = args.len() + HEAD + op.args.len();
                let other = op.other.as_ref().map_or(0, |o| o.channels) as f32;
                let head = [op.code as u32 as f32, next as f32, op.channels[0] as f32, op.mix];
                args.extend(head.into_iter().chain(places).chain([other, 0.0]).chain(op.args.iter().copied()));
                count += 1;
            }
            extras.truncate(EXTRAS);
            let (now, later) = rest.split_at(count);
            rest = later;
            let host = Host {
                channels: now[count - 1].channels[1],
                src_channels: now[0].channels[0],
                size: src.size,
                ..Default::default()
            };
            let cost = now.iter().map(Op::cost).sum::<f32>() + (host.channels + host.src_channels) as f32;
            let extras: Vec<_> = extras.iter().map(|i| Some(i.pic())).collect();
            let kernel = self.shared.gpu.kernel(Kernel::Run);
            let next = if rest.is_empty() { None } else { Some(self.temp(id, &src, host.channels, area)?) };
            let to = next.as_ref().map_or(result.target(), |n| n.1.clone());
            let from = acc.as_ref().map_or(src.pic(), |a| a.1.clone());
            self.run(id, kernel, &args, host, area, &to, &from, &extras, cost)?;
            self.temps.extend(std::mem::replace(&mut acc, next).map(|a| a.0));
        }
        self.hold(ops.into_iter().flat_map(|o| [o.mask, o.other]).flatten());
        Ok(result)
    }

    /// The pixel ops of one node, for an image that has `channels` by then.
    fn ops(
        &mut self,
        id: NodeId,
        node: &Node,
        src: &Img,
        channels: u32,
        inputs: &[Option<Arc<Img>>],
        ops: &mut Vec<Op>,
    ) -> Cook<()> {
        let input = |i: usize| inputs.get(i).cloned().flatten();
        let mut op = |code, args, mix, mask, other, channels| ops.push(Op { code, args, mix, mask, other, channels });
        let same = [channels; 2];
        match node.kind {
            Kind::Exposure => {
                let args = vec![node.float(0).exp2(), node.float(1), 1.0 / node.float(2)];
                op(Code::Exposure, args, node.mix, input(1), None, same);
            }
            Kind::Curves => op(Code::Curves, curve_args(node), node.mix, input(1), None, same),
            Kind::Mtf | Kind::Ghs | Kind::Asinh => {
                op(Code::Stretch, stretch::args(node), node.mix, input(1), None, same);
            }
            Kind::Blend => {
                let out = inputs.iter().skip(1).flatten().map(|i| i.channels).fold(channels, u32::max);
                let mut c = channels;
                for row in 0..node.rows() {
                    let Some(layer) = input(row * 2 + 1) else { continue };
                    let args = vec![node.choice(row * 2) as f32];
                    op(Code::Blend, args, node.float(row * 2 + 1), input(row * 2 + 2), Some(layer), [c, out]);
                    c = out;
                }
            }
            Kind::StarNet => {
                let fail = |text: &str| Err(Fail::Node(id, text.into()));
                let Some(r) = &node.result else { return fail("StarNet has not run yet. Press RUN in its properties") };
                if !r.path.exists() {
                    return fail("the StarNet result file is gone. Press RUN to make it again");
                }
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                ("starnet", &r.path, stat(&r.path)).hash(&mut h);
                let starless = self.load(h.finish(), &r.path, id)?;
                if starless.full != src.full {
                    return fail("the StarNet result is for an image of another size. Press RUN again");
                }
                // The layer itself, or what is left of the image without it.
                let mode = if node.choice(1) == 0 { 0.0 } else { 2.0 };
                op(Code::Blend, vec![mode], node.mix, input(1), Some(self.reduced(starless)), same);
            }
            Kind::Combine => {
                for (k, name) in [(1, "green"), (2, "blue")] {
                    let Some(other) = input(k) else {
                        return Err(Fail::Node(id, format!("the {name} input is not connected")));
                    };
                    let before = if k == 1 { channels } else { 3 };
                    op(Code::Insert, vec![k as f32], 1.0, None, Some(other), [before, 3]);
                }
            }
            Kind::LumInsert => {
                let Some(other) = input(2) else {
                    return Err(Fail::Node(id, "the luminance input is not connected".into()));
                };
                op(Code::Insert, vec![3.0 + node.choice(0) as f32], node.mix, input(1), Some(other), same);
            }
            k if channels < 3 && filters::only_color(k) => {}
            k => {
                let Some(args) = filters::color(node, (1u32 << src.reduced) as f32, src.full) else { return Ok(()) };
                let one = k == Kind::Extract || node.output() == Some(crate::application::ui::graph_view::Ty::Mask);
                let mask = input(1).filter(|_| k.has_strip());
                op(Code::Color, args, node.mix, mask, None, [channels, if one { 1 } else { channels }]);
            }
        }
        Ok(())
    }

    /// A file's image at the current number of halvings. It shares the full texture.
    fn reduced(&self, img: Arc<Img>) -> Arc<Img> {
        match self.level.min(img.tex.levels - 1) {
            0 => img,
            base => Arc::new(Img::new(img.tex.clone(), base, img.full, base, img.depth, true)),
        }
    }

    /// The stars that a Star Detect node finds. A quick cook also uses the full image if its
    /// brightness is at hand: searching it again takes less time than one missed frame would show.
    fn stars(&mut self, doc: &Doc, id: NodeId) -> Cook<Arc<Stars>> {
        let shown = id;
        let Some((doc, id, node)) = resolve(doc, id).filter(|r| r.2.kind == Kind::Stars) else {
            return Err(Fail::Node(shown, "its input is no Star Detect node".into()));
        };
        let Some(input) = node.inputs[0] else {
            return Err(Fail::Node(id, "the first input is not connected".into()));
        };
        let (key, from) = (self.keys.key(doc, id), self.keys.key(doc, input));
        let levels = [0, self.level];
        let found = |f: &Found| levels.iter().find_map(|l| kept(&f.stars, at_level(key, *l)));
        if let Some(s) = found(&self.shared.found.lock().unwrap()) {
            return Ok(s);
        }
        let started = Instant::now();
        let ready = levels.into_iter().find_map(|l| {
            let plane = kept(&self.shared.found.lock().unwrap().planes, at_level(from, l))?;
            Some((l, plane))
        });
        let (level, plane) = match ready {
            Some(p) => p,
            None => {
                let src = self.cook_part(doc, input, Area::ALL)?;
                let grey = if src.channels == 1 {
                    src
                } else {
                    let out = self.output(id, &src, 1, Area::ALL)?;
                    let host = Host { channels: 1, src_channels: 3, size: src.size, ..Default::default() };
                    let kernel = self.shared.gpu.kernel(Kernel::Luma);
                    self.run(id, kernel, &[0.0; 5], host, Area::ALL, &out.target(), &src.pic(), &[], 4.0)?;
                    self.held.push(src.clone());
                    out
                };
                let plane = Arc::new(self.read_back(id, &grey)?);
                if let Some(t) = Arc::into_inner(grey).and_then(|i| Arc::into_inner(i.tex)) {
                    self.shared.cache.lock().unwrap().spare.push(t);
                }
                keep(&mut self.shared.found.lock().unwrap().planes, at_level(from, self.level), plane.clone(), 2);
                (self.level, plane)
            }
        };
        self.check()?;
        let limits = stars::Limits { threshold: node.float(0), smallest: node.float(1), largest: node.float(2) };
        let size = plane.size.map(|v| v as usize);
        let list = Arc::new(stars::detect(&plane.data[0], size, &limits, level));
        keep(&mut self.shared.found.lock().unwrap().stars, at_level(key, level), list.clone(), 8);
        if level == 0 {
            self.shared.notes.lock().unwrap().insert(id, list.summary());
            let ms = started.elapsed().as_secs_f32() * 1e3;
            (self.report)(id, None, Some(Cooked { ms, depth: "", shared: false }));
        }
        Ok(list)
    }

    /// Every node that is not just pixel ops.
    fn process(
        &mut self,
        id: NodeId,
        node: &Node,
        src: Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        stars: Option<Arc<Stars>>,
        area: Area,
    ) -> Cook<Arc<Img>> {
        let input = |i: usize| inputs.get(i).and_then(|i| i.as_ref());
        let mask = input(1).filter(|_| node.kind.has_strip());
        let c = src.channels;
        let gpu = &self.shared.gpu;
        let mut host = Host {
            channels: c,
            src_channels: c,
            other_channels: c,
            size: src.size,
            mix: node.mix,
            has_mask: mask.is_some() as u32,
            ..Default::default()
        };
        let mask = mask.map(|m| m.pic());
        let cost = (c * 2 + host.has_mask) as f32;
        match node.kind {
            Kind::Blur => {
                let args = gaussian(node.float(0) / (1 << src.reduced) as f32);
                let taps = (c as usize * (args.len() * 2 + 1)) as f32;
                let tall = area.grow([0, args.len() as u32]);
                let ((tmp, mid), out) = (self.temp(id, &src, c, tall)?, self.output(id, &src, c, area)?);
                self.run(id, gpu.kernel(Kernel::BlurH), &args, host, tall, &mid, &src.pic(), &[], taps)?;
                let extra = [Some(src.pic()), mask];
                self.run(id, gpu.kernel(Kernel::BlurV), &args, host, area, &out.target(), &mid, &extra, taps + cost)?;
                self.temps.push(tmp);
                Ok(out)
            }
            Kind::Math => {
                let fail = |text: String| Fail::Node(id, text);
                let program = Program::parse(node.expr()).map_err(fail)?;
                let extra = [input(2), input(3)];
                for (i, img) in extra.iter().enumerate() {
                    if img.is_none() && program.uses(i + 1) {
                        return Err(fail(format!("the expression uses in{}, which is not connected", i + 2)));
                    }
                }
                let used = |i: usize| extra[i].filter(|_| program.uses(i + 1));
                let channels = |i: usize| used(i).map_or(1, |m| m.channels);
                (host.other_channels, host.third_channels) = (channels(0), channels(1));
                host.channels = program.channels(c.max(channels(0)).max(channels(1)));
                let scale = (1u32 << src.reduced) as f32;
                let mut args = vec![scale, src.full[0] as f32, src.full[1] as f32];
                let kernel = gpu.math(program.shader(&mut args)).map_err(fail)?;
                let out = self.output(id, &src, host.channels, area)?;
                let images = [used(0).map(|m| m.pic()), mask, used(1).map(|m| m.pic())];
                let reads = c + host.channels + host.has_mask + channels(0) + channels(1);
                let cost = reads as f32 + program.len() as f32 * 0.2;
                self.run(id, &kernel, &args, host, area, &out.target(), &src.pic(), &images, cost)?;
                Ok(out)
            }
            Kind::Stars => Ok(src), // the viewer shows the stars over the image they are from
            Kind::StarMask => {
                let stars = stars.expect("found before");
                let size = src.size.map(|v| v as usize);
                let plane = stars::mask(&stars, size, src.reduced, node.float(0), node.float(1));
                let out = self.output(id, &src, 1, area)?;
                let submit = || {
                    gpu.gate.pass();
                    gpu.queue.submit([]);
                };
                let report = |_| if (self.stop.cook)() { Err(String::new()) } else { Ok(()) };
                image_io::upload(&gpu.queue, &gpu.device, &out.tex.texture, 0, &plane, &submit, &report)
                    .map_err(|_| Fail::Cancelled)?;
                Ok(out)
            }
            Kind::Luma => {
                host.channels = 1;
                let out = self.output(id, &src, 1, area)?;
                let args = [1.0, node.float(0), node.float(1), node.float(2), node.choice(3) as f32];
                let kernel = gpu.kernel(Kernel::Luma);
                self.run(id, kernel, &args, host, area, &out.target(), &src.pic(), &[], cost)?;
                Ok(out)
            }
            Kind::MaskMerge => {
                let Some(other) = input(1) else {
                    return Err(Fail::Node(id, "the second mask is not connected".into()));
                };
                let out = self.output(id, &src, 1, area)?;
                let args = [node.choice(0) as f32, node.choice(1) as f32];
                let (kernel, extra) = (gpu.kernel(Kernel::MaskMerge), [Some(other.pic())]);
                self.run(id, kernel, &args, host, area, &out.target(), &src.pic(), &extra, 3.0)?;
                Ok(out)
            }
            Kind::MaskRefine => {
                host.mix = 1.0;
                let scale = (1 << src.reduced) as f32;
                let need = area.grow([self.reach(node); 2]);
                let grow = (node.float(0) / scale).round();
                let mut passes: Vec<(Kernel, Vec<f32>, f32)> = vec![];
                // Lines in four directions, one after the other, reach an octagon, which is nearly round.
                let slant = (grow.abs() * 0.2929).round();
                let straight = grow.abs() - 2.0 * slant;
                for (dir, reach) in
                    [([1.0, 0.0], straight), ([0.0, 1.0], straight), ([1.0, 1.0], slant), ([1.0, -1.0], slant)]
                {
                    if reach > 0.0 {
                        let args = vec![dir[0], dir[1], reach, grow.signum()];
                        passes.push((Kernel::Grow, args, reach * 2.0 + 2.0));
                    }
                }
                if node.float(1) > 0.0 {
                    let weights = gaussian(node.float(1) / scale);
                    let cost = weights.len() as f32 * 2.0 + 1.0;
                    passes.extend([(Kernel::BlurH, weights.clone(), cost), (Kernel::BlurV, weights, cost)]);
                }
                let range = (node.float(3) - node.float(2)).max(1e-4);
                passes.push((Kernel::Refine, vec![node.float(2), 1.0 / range, node.choice(4) as f32], 2.0));
                let result = self.output(id, &src, 1, area)?;
                let mut acc: Option<(Tex, Pic)> = None;
                let last = passes.len() - 1;
                for (i, (kernel, args, cost)) in passes.into_iter().enumerate() {
                    // Later passes look sideways, so do everything they could need.
                    let next = if i == last { None } else { Some(self.temp(id, &src, 1, need)?) };
                    let part = if i == last { area } else { need };
                    let to = next.as_ref().map_or(result.target(), |n| n.1.clone());
                    let from = acc.as_ref().map_or(src.pic(), |a| a.1.clone());
                    self.run(id, gpu.kernel(kernel), &args, host, part, &to, &from, &[], cost)?;
                    self.temps.extend(std::mem::replace(&mut acc, next).map(|a| a.0));
                }
                Ok(result)
            }
            _ => unreachable!("handled before"),
        }
    }

    /// Loads a file, always at full size and with mips.
    fn load(&mut self, key: u64, path: &Path, id: NodeId) -> Cook<Arc<Img>> {
        if let Some(img) = self.shared.cache.lock().unwrap().get(key) {
            return Ok(img);
        }
        if path.as_os_str().is_empty() {
            return Err(Fail::Node(id, "no file chosen".into()));
        }
        let started = Instant::now();
        let stopped = || (self.stop.load)(path);
        let step = |f: f32| {
            (self.report)(id, Some(f), None);
            if stopped() { Err("cancelled".to_owned()) } else { Ok(()) }
        };
        let fail = |e: String| if stopped() { Fail::Cancelled } else { Fail::Node(id, e) };
        let planes = image_io::read(path, &|f| step(f * 0.7)).map_err(fail)?;
        let n = planes.data.len() as u32;
        let tex = self.room(planes.size, n, Area::ALL, id)?.0;
        let gpu = &self.shared.gpu;
        for (c, plane) in planes.data.iter().enumerate() {
            let at = |f: f32| step(0.7 + 0.3 * (c as f32 + f) / n as f32);
            let submit = || {
                gpu.gate.pass();
                gpu.queue.submit([]);
            };
            image_io::upload(&gpu.queue, &gpu.device, &tex.texture, c as u32, plane, &submit, &at).map_err(fail)?;
        }
        let img = Arc::new(Img::new(Arc::new(tex), 0, planes.size, 0, planes.depth, false));
        // The file is in: a newer request must not throw it away now.
        let stop = std::mem::replace(&mut self.stop.cook, &|| false);
        let done = self.mips(id, &img);
        self.stop.cook = stop;
        done?;
        let ms = started.elapsed().as_secs_f32() * 1e3;
        // Not the owner that a node's own results have.
        self.shared.cache.lock().unwrap().insert(key, img.clone(), (id, u32::MAX), ms);
        (self.report)(id, None, Some(Cooked { ms, depth: img.depth, shared: false }));
        Ok(img)
    }

    /// Fills in the smaller versions the viewer shows when zoomed out, and submits everything.
    fn mips(&mut self, id: NodeId, img: &Arc<Img>) -> Cook<()> {
        if !img.mipped.load(SeqCst) {
            for level in 1..img.tex.levels {
                let [w, h, channels] = img.tex.shape();
                let size = [(w >> level).max(1), (h >> level).max(1)];
                let host = Host { channels, src_channels: channels, size, ..Default::default() };
                let [src, dst] = [level - 1, level].map(|l| Pic { view: img.tex.view(l, 1), at: [0; 2] });
                let kernel = self.shared.gpu.kernel(Kernel::Mip);
                self.run(id, kernel, &[0.0], host, Area::ALL, &dst, &src, &[], channels as f32 * 5.0)?;
            }
        }
        self.held.push(img.clone());
        self.flush(2)?;
        img.mipped.store(true, SeqCst);
        Ok(())
    }

    /// Copies a GPU buffer back, without blocking the device for others.
    fn fetch(&mut self, buffer: &wgpu::Buffer, work: &Done, use_it: impl FnOnce(&[u8])) -> Cook<()> {
        let done = Arc::new(Mutex::new(None));
        let d = done.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| *d.lock().unwrap() = Some(r.is_ok()));
        loop {
            let finished = self.shared.gpu.finished(work);
            let state = *done.lock().unwrap();
            match state {
                Some(true) => break,
                // The callback can get lost, see `finished`. The buffer is readable all the same.
                None if finished && buffer.get_mapped_range(..).is_ok() => break,
                Some(false) => return Err(Fail::Node(0, "the GPU result could not be read".into())),
                None => {
                    self.check()?;
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        }
        use_it(&buffer.get_mapped_range(..).map_err(|e| Fail::Node(0, e.to_string()))?);
        Ok(())
    }

    fn staging(&self, size: u64) -> wgpu::Buffer {
        self.shared.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn read_back(&mut self, id: NodeId, img: &Arc<Img>) -> Cook<Planes> {
        self.flush(1)?;
        let part = img.area.inside(img.size);
        let [w, h] = [0, 1].map(|i| part.to[i] - part.at[i]);
        let stride = (w * 4).next_multiple_of(256);
        let rows = ((32 << 20) / stride).clamp(1, h);
        let mut data = vec![Vec::with_capacity(w as usize * h as usize); img.channels as usize];
        for (layer, plane) in data.iter_mut().enumerate() {
            for y in (0..h).step_by(rows as usize) {
                let n = rows.min(h - y);
                let buffer = self.staging(stride as u64 * n as u64);
                let gpu = &self.shared.gpu;
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &img.tex.texture,
                        mip_level: img.base,
                        origin: wgpu::Origin3d { x: 0, y, z: layer as u32 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(stride),
                            rows_per_image: None,
                        },
                    },
                    wgpu::Extent3d { width: w, height: n, depth_or_array_layers: 1 },
                );
                let work = gpu.submit(encoder);
                self.fetch(&buffer, &work, |b| {
                    for row in b.chunks_exact(stride as usize) {
                        plane.extend_from_slice(bytemuck::cast_slice(&row[..w as usize * 4]));
                    }
                })?;
                let part = (layer as f32 + (y + n) as f32 / h as f32) / img.channels as f32;
                (self.report)(id, Some(part), None);
            }
        }
        Ok(Planes { size: [w, h], data, depth: img.depth })
    }

    /// Statistics of the data itself. The maximum counts every pixel; the rest use about a million.
    fn stats(&mut self, img: &Arc<Img>) -> Cook<Summary> {
        let (top, all, size) = self.samples(img)?;
        let each = size[0] * size[1];
        let mut stats: Vec<Stats> = std::thread::scope(|s| {
            let jobs: Vec<_> = all.chunks_exact(each).map(|p| s.spawn(|| image_io::stats(p))).collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        stats.iter_mut().zip(top).for_each(|(s, t)| s.max = t);
        let top = stats.iter().fold(1.0f32, |a, s| a.max(s.max));
        let mut histogram = vec![0u32; 256];
        for v in all.iter().filter(|v| v.is_finite()) {
            histogram[((v / top * 256.0).max(0.0) as usize).min(255)] += 1;
        }
        Ok(Summary { stats, histogram })
    }

    fn plot(&mut self, doc: &Doc, id: NodeId) -> Cook<Plot> {
        let size = self.size(doc, id)?;
        // A thousand pixels say enough.
        self.level = (0..6).find(|l| size[0].max(size[1]) >> l <= 1280).unwrap_or(6);
        self.timed = false;
        self.count(doc, &[id]);
        let img = self.cook_part(doc, id, Area::ALL)?;
        let (_, all, [w, h]) = self.samples(&img)?;
        let channels: Vec<&[f32]> = all.chunks_exact(w * h).collect();
        let bins = channels.iter().map(|c| {
            let mut bins = vec![0u32; 4096];
            let inside = c.iter().filter(|v| (0.0..=1.0).contains(*v));
            inside.for_each(|v| bins[((v * 4096.0) as usize).min(4095)] += 1);
            bins
        });
        let bins = bins.collect();
        let step = w.max(h).div_ceil(512);
        let places = (0..h).step_by(step).flat_map(|y| (0..w).step_by(step).map(move |x| y * w + x));
        let places: Vec<usize> = places.collect();
        // Linear data gets its middle value to a quarter, as the viewer does.
        let mut some: Vec<f32> = places.iter().flat_map(|i| channels.iter().map(move |c| c[*i])).collect();
        some.retain(|v| v.is_finite());
        let mid = filters::median(&mut some).clamp(1e-4, 0.25) as f64;
        let midtones = mid * (1.0 - 0.25) / (mid * (1.0 - 2.0 * 0.25) + 0.25);
        let t = stretch::Mtf { shadows: 0.0, midtones, highlights: 1.0 };
        let shade = |v: f32| if v.is_finite() { (t.at(v as f64).clamp(0.0, 1.0) * 255.0) as u8 } else { 0 };
        let pixel = |i: &usize| {
            let [r, g, b] = [0, 1, 2].map(|c| shade(channels[c.min(channels.len() - 1)][*i]));
            egui::Color32::from_rgb(r, g, b)
        };
        let picture = egui::ColorImage::new([w.div_ceil(step), h.div_ceil(step)], places.iter().map(pixel).collect());
        Ok(Plot { bins, picture, size })
    }

    /// The largest value of each channel, and an even sample of the pixels with its width and height.
    fn samples(&mut self, img: &Arc<Img>) -> Cook<(Vec<f32>, Vec<f32>, [usize; 2])> {
        self.flush(1)?;
        let gpu = &self.shared.gpu;
        let [w, h] = img.size;
        let step = ((w as f32 * h as f32 / 1e6).sqrt().ceil() as u32).max(1) | 1; // odd: no beat with patterns
        let samples = w.div_ceil(step) * h.div_ceil(step);
        let size = 16 + samples as u64 * img.channels as u64 * 4;
        let out = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let rows = ((self.batch / (w * img.channels) as f32) as u32 / 8 * 8).clamp(8, h.next_multiple_of(8));
        let strips: Vec<u32> = (0..h).step_by(rows as usize).collect();
        let mut uniforms = vec![0u32; strips.len() * 64];
        for (slot, y0) in uniforms.as_chunks_mut::<64>().0.iter_mut().zip(&strips) {
            slot[..8].copy_from_slice(&[*y0, step, samples, img.channels, w, h, 0, 0]);
        }
        let uniforms = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gpu.stats_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: slot(&uniforms, 32) },
                wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&img.view) },
            ],
        });
        for (i, y0) in strips.iter().enumerate() {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&gpu.stats);
            pass.set_bind_group(0, &bind, &[i as u32 * 256]);
            pass.dispatch_workgroups(w.div_ceil(8), rows.min(h - y0).div_ceil(8), 1);
            drop(pass);
            self.encoder = Some(encoder);
            self.flush(1)?;
            self.check()?;
        }
        let buffer = self.staging(size);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&out, 0, &buffer, 0, size);
        let work = gpu.submit(encoder);
        let mut all: Vec<f32> = vec![];
        self.fetch(&buffer, &work, |b| all.extend_from_slice(bytemuck::cast_slice(b)))?;
        let rest = all.split_off(4);
        Ok((all, rest, [w.div_ceil(step), h.div_ceil(step)].map(|v| v as usize)))
    }
}

fn slot(buffer: &wgpu::Buffer, size: usize) -> wgpu::BindingResource<'_> {
    let size = wgpu::BufferSize::new(size as u64);
    wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size })
}

/// A file's identity: rewriting it changes the key, so the old pixels are not reused.
fn stat(path: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    if let Ok(m) = std::fs::metadata(path) {
        (m.len(), m.modified().ok()).hash(&mut h);
    }
    h.finish()
}

/// Half of a normalized Gaussian, from the center out to three deviations.
pub fn gaussian(sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil() as i32;
    let s = sigma.max(1e-6) as f64;
    let w: Vec<f64> = (0..=r).map(|i| (-(i as f64).powi(2) / (2.0 * s * s)).exp()).collect();
    let sum = w[0] + 2.0 * w[1..].iter().sum::<f64>();
    w.iter().map(|v| (v / sum) as f32).collect()
}

/// Slopes of a smooth curve through the points that never overshoots them (Fritsch-Carlson).
pub fn slopes(p: &[[f32; 2]]) -> Vec<f32> {
    let d: Vec<f32> = p.windows(2).map(|q| (q[1][1] - q[0][1]) / (q[1][0] - q[0][0])).collect();
    let mut m: Vec<f32> = (0..p.len())
        .map(|i| match (i.checked_sub(1).map(|j| d[j]), d.get(i)) {
            (Some(a), Some(b)) if a * b <= 0.0 => 0.0,
            (Some(a), Some(b)) => (a + b) * 0.5,
            (Some(a), None) => a,
            (None, b) => *b.unwrap(),
        })
        .collect();
    for (i, d) in d.iter().enumerate() {
        if *d == 0.0 {
            (m[i], m[i + 1]) = (0.0, 0.0);
            continue;
        }
        let (a, b) = (m[i] / d, m[i + 1] / d);
        let r = a.hypot(b);
        if r > 3.0 {
            (m[i], m[i + 1]) = (3.0 / r * a * d, 3.0 / r * b * d);
        }
    }
    m
}

/// The curve at `v`, as the shader computes it. For drawing the editor.
pub fn curve_at(p: &[[f32; 2]], m: &[f32], v: f32) -> f32 {
    let last = p.len() - 1;
    if v <= p[0][0] {
        return p[0][1] + m[0] * (v - p[0][0]);
    }
    let Some(i) = (0..last).find(|i| v < p[i + 1][0]) else { return p[last][1] + m[last] * (v - p[last][0]) };
    let h = p[i + 1][0] - p[i][0];
    let t = (v - p[i][0]) / h;
    let s = 1.0 - t;
    p[i][1] * (1.0 + 2.0 * t) * s * s + p[i + 1][1] * t * t * (3.0 - 2.0 * t) + h * s * t * (m[i] * s - m[i + 1] * t)
}

fn curve_args(node: &Node) -> Vec<f32> {
    let Value::Curve(p) = &node.params[1] else { unreachable!() };
    if p.iter().all(|[x, y]| x == y) {
        return vec![0.0; 2]; // the identity changes no bit
    }
    let mut args = vec![p.len() as f32, node.choice(0) as f32];
    p.iter().zip(slopes(p)).for_each(|([x, y], m)| args.extend([*x, *y, m]));
    args
}

#[derive(Clone)]
pub struct Summary {
    pub stats: Vec<Stats>,
    /// 256 bins from 0 to the data maximum (at least 1), all channels together.
    pub histogram: Vec<u32>,
}

/// What the properties of a node show about its input. Made from a small copy.
pub struct Plot {
    /// For each channel, 4096 steps from 0 to 1.
    pub bins: Vec<Vec<u32>>,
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
    Failed {
        node: NodeId,
        text: String,
        export: bool,
    },
    Cancelled(&'static str),
    /// The answer to [`Engine::plot`], with the key that was asked for.
    Plot {
        key: u64,
        plot: Plot,
    },
    /// A StarNet run is done.
    Ran {
        node: NodeId,
        path: PathBuf,
        key: u64,
        /// Values that were outside 0 to 1.
        cut: usize,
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
    at: Option<Instant>,
    /// Nothing comparable is on screen: skip the preview and send statistics with the image.
    fresh: bool,
}

#[derive(Default)]
struct Mailbox {
    look: Mutex<Option<Look>>,
    waiting: Mutex<Option<Request>>,
    /// The graph, node and key for the next [`Plot`]. Images go first. Written while `waiting` is locked.
    plot: Mutex<Option<(Arc<Doc>, NodeId, u64)>>,
    wake: Condvar,
    /// Counts requests and cancels; a cook that sees it change gives up.
    latest: AtomicU64,
    stops: AtomicU64,
    quit: AtomicBool,
}

/// Where StarNet is, and the folder for its results.
#[derive(Clone)]
pub struct Tool {
    pub program: PathBuf,
    pub results: PathBuf,
}

struct ExportJob {
    doc: Arc<Doc>,
    node: NodeId,
    /// Run StarNet instead.
    tool: Option<Tool>,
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
        if let Some(progress) = progress {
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
            while waiting.is_none() && mail.plot.lock().unwrap().is_none() && !mail.quit.load(SeqCst) {
                waiting = mail.wake.wait(waiting).unwrap();
            }
            if mail.quit.load(SeqCst) {
                return;
            }
            let (id, stops) = (mail.latest.load(SeqCst), mail.stops.load(SeqCst));
            let Some(req) = waiting.take() else {
                let Some((doc, node, key)) = mail.plot.lock().unwrap().take() else { continue };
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
                        .is_some_and(|r| sources(&r.doc, r.target).iter().any(|p| p == path))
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
        let pin = |level: u32| {
            let mut c = self.shared.cache.lock().unwrap();
            c.pinned = inputs.iter().flat_map(|key| [*key, at_level(*key, level)]).collect();
            c.viewed = [Some(req.target), req.reference].into_iter().flatten().collect();
            c.viewed
                .extend([req.target].into_iter().chain(req.reference).filter_map(|i| Some(resolve(&req.doc, i)?.1)));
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
            let (img, reference) = k.pair(req, area)?;
            let stars = k.overlay(req)?;
            let part = (area != Area::ALL).then(|| {
                let of = |v: u32, i: usize| v as f32 / img.size[i] as f32;
                [of(area.at[0], 0), of(area.at[1], 1), of(area.to[0], 0), of(area.to[1], 1)]
            });
            self.post(Msg::Image { id, img, reference, part, stars, at: at.take(), summary: None });
            if !k.timed {
                let waiting = mail.waiting.lock().unwrap();
                let _ = mail.wake.wait_timeout_while(waiting, SETTLE, |_| !newer()).unwrap();
            }
        }
        let mut k = cooker(&newer);
        let (img, reference) = k.pair(req, Area::ALL)?;
        let stars = k.overlay(req)?;
        let part = None;
        if req.fresh {
            let summary = Some(k.stats(&img)?);
            self.post(Msg::Image { id, img, reference, part, stars, at, summary });
        } else {
            self.post(Msg::Image { id, img: img.clone(), reference, part, stars, at, summary: None });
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
            let result = match &job.tool {
                Some(tool) => self.starnet(&job, tool, &stop).map(|(key, path, cut)| Msg::Ran {
                    node: job.node,
                    path,
                    key,
                    cut,
                    seconds: seconds(),
                }),
                None => (self.export(&job, &stop)).map(|(key, path)| Msg::Exported {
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
                Err(Fail::Cancelled) => Msg::Cancelled(if job.tool.is_some() { "StarNet" } else { "export" }),
                Err(Fail::Node(node, text)) => Msg::Failed { node, text, export: true },
            });
        }
    }

    /// Runs StarNet on the node's input. Returns the key of what it worked on, and the file it made.
    fn starnet(&self, job: &ExportJob, tool: &Tool, stop: &dyn Fn() -> bool) -> Cook<(u64, PathBuf, usize)> {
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
        // The time keeps a new run from writing over a result that undo can bring back.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let to = tool.results.join(format!("starnet-{key:016x}-{now}.tif"));
        let linear = node.choice(0) == 1;
        let stride = [256, 128, 64][node.choice(2)];
        let report = |f| {
            self.report(1, "starnet", id, Some(f), None);
            if stop() { Err("cancelled".into()) } else { Ok(()) }
        };
        match starnet::run(starnet::Job { program: &tool.program, planes, linear, stride, to: &to }, &report) {
            Ok(cut) => Ok((key, to, cut)),
            Err(_) if stop() => Err(Fail::Cancelled),
            Err(e) => fail(&e),
        }
    }

    fn export(&self, job: &ExportJob, stop: &dyn Fn() -> bool) -> Cook<(u64, PathBuf)> {
        if stop() {
            return Err(Fail::Cancelled);
        }
        let fail = |text: &str| Err(Fail::Node(job.node, text.into()));
        let Some(node) = job.doc.nodes.get(&job.node) else { return fail("that node no longer exists") };
        let path = node.path();
        if path.as_os_str().is_empty() {
            return fail("no file chosen");
        }
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
        if job.doc.nodes.values().any(|n| n.kind == Kind::Read && real(n.path()) == real(path)) {
            return fail("a Read node uses this file, so it will not be overwritten");
        }
        let report = |n, p, _ms| self.report(1, "cook", n, p, None);
        let load = |_: &Path| stop();
        let mut k = Cooker::new(&self.shared, Stop { cook: stop, load: &load }, &report);
        let planes = k.render(&job.doc, job.node)?;
        let save = |f| {
            self.report(1, "write", job.node, Some(f), None);
            if stop() { Err("cancelled".into()) } else { Ok(()) }
        };
        match image_io::write(path, &planes, DEPTHS[node.choice(1)], &save) {
            Ok(()) => Ok((Keys::of(&job.doc, job.node), path.to_owned())),
            Err(e) if e == "cancelled" => Err(Fail::Cancelled),
            Err(e) => fail(&e),
        }
    }
}

impl Cooker<'_> {
    /// The requested image and its reference, ready for the viewer. The reference is usually
    /// upstream, so by then it is in the cache.
    fn pair(&mut self, req: &Request, area: Area) -> Cook<(Arc<Img>, Option<Arc<Img>>)> {
        let wanted: Vec<NodeId> = [req.target].into_iter().chain(req.reference).collect();
        self.count(&req.doc, &wanted);
        let mut images = vec![];
        for id in wanted {
            let img = self.cook_part(&req.doc, id, area)?;
            if area == Area::ALL {
                self.mips(id, &img)?;
            } else {
                // The viewer shows a part at its own size only, so that needs no smaller versions.
                self.held.push(img.clone());
                self.flush(2)?;
            }
            images.push(img);
        }
        // Two images of different sizes cannot lie on top of each other.
        let reference = if images.len() > 1 { images.pop() } else { None }.filter(|r| r.full == images[0].full);
        Ok((images.remove(0), reference))
    }

    /// The stars to draw over the image.
    fn overlay(&mut self, req: &Request) -> Cook<Option<Arc<Stars>>> {
        let kind = resolve(&req.doc, req.target).map(|r| r.2.kind);
        if kind == Some(Kind::Stars) { self.stars(&req.doc, req.target).map(Some) } else { Ok(None) }
    }

    /// Full-size pixels of a node. Exports use this, never a preview.
    fn render(&mut self, doc: &Doc, id: NodeId) -> Cook<Planes> {
        let img = self.cook(doc, id)?;
        self.read_back(id, &img)
    }
}

impl Engine {
    /// `budget` is the cache size in bytes.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, budget: u64, wake: Wake, gate: Arc<Gate>) -> Self {
        let cache = Mutex::new(Cache { budget, ..Default::default() });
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
        at: Option<Instant>,
        fresh: bool,
    ) -> u64 {
        let mut w = self.mail.waiting.lock().unwrap();
        // Time from the oldest input not shown yet, and stay fresh if the replaced request was.
        let (old_at, old_fresh) = w.take().map_or((None, false), |r| (r.at, r.fresh));
        *w = Some(Request { doc, target, reference, at: old_at.or(at), fresh: fresh || old_fresh });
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

    /// What the fit of a Background Extract node found. `key` is from `Keys::of`.
    pub fn fit(&self, key: u64) -> Option<String> {
        self.shared.fits.lock().unwrap().get(&key).cloned()
    }

    pub fn export(&self, doc: Arc<Doc>, node: NodeId) {
        self.queue(ExportJob { doc, node, tool: None });
    }

    /// Runs StarNet on a node's input. The answer is [`Msg::Ran`].
    pub fn starnet(&self, doc: Arc<Doc>, node: NodeId, tool: Tool) {
        self.queue(ExportJob { doc, node, tool: Some(tool) });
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
