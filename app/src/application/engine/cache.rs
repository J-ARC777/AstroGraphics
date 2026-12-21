//! Images on the GPU, and which of them to keep.
use super::*;

pub(super) struct Tex {
    pub(super) texture: wgpu::Texture,
    pub(super) levels: u32,
}

impl Tex {
    pub(super) fn shape(&self) -> [u32; 3] {
        [self.texture.width(), self.texture.height(), self.texture.depth_or_array_layers()]
    }
    pub(super) fn bytes(&self) -> u64 {
        if self.levels > 1 { bytes(self.shape()) } else { bytes(self.shape()) * 3 / 4 }
    }
    pub(super) fn view(&self, level: u32, count: u32) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_mip_level: level,
            mip_level_count: Some(count),
            ..Default::default()
        })
    }
}

/// With all smaller versions.
pub(super) fn bytes([w, h, c]: [u32; 3]) -> u64 {
    w as u64 * h as u64 * c as u64 * 16 / 3
}

/// A rectangle of pixels, from `at` up to but not including `to`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub(super) at: [u32; 2],
    pub(super) to: [u32; 2],
}

/// One node's output, or a reduced version of it.
pub struct Img {
    pub(super) tex: Arc<Tex>,
    /// Mip level of `tex` this image starts at. A preview of a Read shares the full texture.
    pub(super) base: u32,
    pub view: wgpu::TextureView,
    pub size: [u32; 2],
    /// Size of the image this is a reduction of.
    pub full: [u32; 2],
    pub channels: u32,
    pub levels: u32,
    /// How many times it was halved.
    pub reduced: u32,
    pub depth: &'static str,
    pub(super) mipped: AtomicBool,
    /// The pixels it has. When these are not all, the texture holds just them.
    pub(super) area: Area,
}

impl Img {
    pub(super) fn new(
        tex: Arc<Tex>,
        base: u32,
        full: [u32; 2],
        reduced: u32,
        depth: &'static str,
        mipped: bool,
    ) -> Self {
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

    pub(super) fn has(&self, area: Area) -> bool {
        self.area.covers(&area.inside(self.size))
    }

    /// Where a part starts, at its own size.
    pub fn start(&self) -> [u32; 2] {
        self.area.at
    }

    /// For a kernel to read.
    pub(super) fn pic(&self) -> Pic {
        Pic { view: self.view.clone(), at: self.area.at }
    }
    /// For a kernel to write.
    pub(super) fn target(&self) -> Pic {
        Pic { view: self.tex.view(self.base, 1), at: self.area.at }
    }
}

/// A texture for a kernel, and where in the image it starts.
#[derive(Clone)]
pub(super) struct Pic {
    pub(super) view: wgpu::TextureView,
    pub(super) at: [u32; 2],
}

/// A node and the number of halvings it was cooked at.
pub(super) type Owner = (NodeId, u32);

/// Results kept of the viewed node: the current one, one the viewer may still show, and one to undo to.
/// Of other nodes only the current one stays. While a slider moves, the ones before are of no use.
pub(super) const KEEP: usize = 3;
/// Most bytes of new textures in one submission, unless a single one is larger.
pub(super) const FRESH: u64 = 128 << 20;
/// How much more a reduced result counts than a full one: a slider waits for it.
pub(super) const QUICK: f32 = 16.0;

/// Milliseconds from which the result of a bypassed node is worth its memory.
pub(super) const DEAR: f32 = 50.0;

pub(super) struct Entry {
    pub(super) img: Arc<Img>,
    pub(super) used: u64,
    pub(super) size: u64,
    pub(super) owner: Owner,
    /// Milliseconds it takes to make this again.
    pub(super) cost: f32,
    /// What it was worth to keep at its last use. The lowest goes first.
    pub(super) score: f64,
}

/// Results by key. Their score weighs the time to make one again against its size ("GreedyDual-Size").
/// Scores count up from that of the last result thrown out, so what is not used ages.
#[derive(Default)]
pub(super) struct Cache {
    pub(super) map: HashMap<u64, Entry>,
    /// Textures to reuse. A new one costs a full clear.
    pub(super) spare: Vec<Tex>,
    /// Textures thrown out. Drop them after unlocking: that can take long, and the GUI thread reads the cache.
    pub(super) gone: Vec<Tex>,
    pub(super) clock: u64,
    pub(super) age: f64,
    pub(super) budget: u64,
    /// What the node being edited reads. These stay as long as anything else can go.
    pub(super) pinned: HashSet<u64>,
    /// The viewed node and its reference.
    pub(super) viewed: Vec<NodeId>,
}

impl Cache {
    pub(super) fn get(&mut self, key: u64) -> Option<Arc<Img>> {
        self.clock += 1;
        let e = self.map.get_mut(&key)?;
        e.used = self.clock;
        e.score = self.age + e.cost as f64 / (e.size.max(1) as f64 * 1e-9);
        Some(e.img.clone())
    }

    pub(super) fn insert(&mut self, key: u64, img: Arc<Img>, owner: Owner, cost: f32) {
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

    pub(super) fn used(&self) -> u64 {
        self.map.values().map(|e| e.size).sum::<u64>() + self.spare.iter().map(Tex::bytes).sum::<u64>()
    }

    /// Makes room, and returns a texture like this if one became free.
    pub(super) fn make_room(&mut self, shape: [u32; 3], levels: u32) -> Option<Tex> {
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
    pub(super) fn shrink(&mut self, need: u64) -> bool {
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
    pub(super) fn recycle(&mut self, key: u64) {
        let Some(e) = self.map.remove(&key) else { return };
        self.spare.extend(Arc::into_inner(e.img).and_then(|i| Arc::into_inner(i.tex)));
    }

    /// Returns what no longer fits.
    pub(super) fn set_budget(&mut self, budget: u64) -> Vec<Tex> {
        self.budget = budget;
        while self.used() > self.budget && self.shrink(0) {}
        std::mem::take(&mut self.gone)
    }
}
