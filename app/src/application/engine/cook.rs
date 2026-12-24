//! Makes the result of a node, and of what is above it.
use super::*;

/// Numbers before the arguments of each op.
pub(super) const HEAD: usize = 8;

/// One pixel op of a run.
pub(super) struct Op {
    /// The number of the node's kind, which is also that of its op in the shader.
    pub(super) code: usize,
    pub(super) args: Vec<f32>,
    pub(super) mix: f32,
    pub(super) mask: Option<Arc<Img>>,
    pub(super) other: Option<Arc<Img>>,
    /// Channels of the image this op gets, and of its result.
    pub(super) channels: [u32; 2],
}

impl Op {
    /// In texel reads per pixel. The arithmetic of an op counts as one.
    pub(super) fn cost(&self) -> f32 {
        (1 + self.mask.is_some() as u32 + self.other.as_ref().map_or(0, |o| o.channels)) as f32
    }
}

fn histogram(all: &[f32]) -> Histogram {
    let mut bins = vec![0u32; 256];
    for v in all.iter().filter(|v| v.is_finite()) {
        bins[((v * 256.0).max(0.0) as usize).min(255)] += 1;
    }
    Histogram { bins }
}

/// The halvings after which an image is small enough for a histogram. A thousand pixels say enough.
pub(super) fn small_level(size: [u32; 2]) -> u32 {
    (0..6).find(|l| size[0].max(size[1]) >> l <= 1280).unwrap_or(6)
}

/// Whether a node is nothing but pixel ops, so that it can share a pass with its neighbors.
pub(super) fn in_runs(kind: Kind) -> bool {
    matches!(kind.spec().work, Work::Pixel(_) | Work::Layers(..) | Work::StarNet(_))
}

pub(super) type Cook<T> = Result<T, Fail>;

/// Star lists and the brightness planes they came from, newest last.
#[derive(Default)]
pub(super) struct Found {
    pub(super) stars: VecDeque<(u64, Arc<Stars>)>,
    pub(super) planes: VecDeque<(u64, Arc<Planes>)>,
    /// By the input and its size.
    pub(super) measured: VecDeque<(u64, Arc<Measured>)>,
}

/// Keeps the newest `most` entries.
pub(super) fn keep<T>(list: &mut VecDeque<(u64, T)>, key: u64, value: T, most: usize) {
    list.push_back((key, value));
    while list.len() > most {
        list.pop_front();
    }
}
pub(super) fn kept<T: Clone>(list: &VecDeque<(u64, T)>, key: u64) -> Option<T> {
    list.iter().find(|e| e.0 == key).map(|e| e.1.clone())
}

/// Receives the node, its progress, and at the end its time.
pub(super) type Report<'a> = &'a dyn Fn(NodeId, Option<f32>, Option<Cooked>);

/// A finished result: key, image, owner and cost.
pub(super) type Ready = (u64, Arc<Img>, Owner, f32);

/// Stops a cook. `load` applies while a file is read, which is worth finishing more often.
pub(super) struct Stop<'a> {
    pub(super) cook: &'a dyn Fn() -> bool,
    pub(super) load: &'a dyn Fn(&Path) -> bool,
}

/// One walk through the graph, recording GPU work as it goes.
pub(super) struct Cooker<'a> {
    pub(super) shared: &'a Shared,
    pub(super) stop: Stop<'a>,
    pub(super) report: Report<'a>,
    pub(super) level: u32,
    pub(super) timed: bool,
    pub(super) keys: Keys<'a>,
    pub(super) encoder: Option<wgpu::CommandEncoder>,
    pub(super) cost: f32,
    /// Bytes of new textures since the last submission.
    pub(super) fresh: u64,
    pub(super) batch: f32,
    pub(super) running: VecDeque<Done>,
    /// Finished nodes whose GPU work is not submitted yet. Other threads must not see them before.
    pub(super) ready: Vec<Ready>,
    /// Images the unsubmitted work reads, kept so their textures are not reused under it.
    pub(super) held: Vec<Arc<Img>>,
    pub(super) temps: Vec<Tex>,
    /// How many nodes read each result. One that several read is worth keeping.
    pub(super) readers: HashMap<u64, u32>,
    /// Results below the edited node, in a quick cook. The next move makes them all again, so they are
    /// not cached, and their textures go on to the next node as soon as the last reader is done.
    pub(super) passing: Vec<(u64, Arc<Img>)>,
    /// Keys of the edited nodes, and of everything below them. Empty when this is no quick cook.
    pub(super) moving: HashMap<u64, bool>,
    /// Keys of the nodes this cook is for.
    pub(super) wanted: Vec<u64>,
    /// Texel reads recorded so far.
    pub(super) work: f32,
    /// Most nodes in one run.
    pub(super) longest: usize,
}

impl<'a> Cooker<'a> {
    pub(super) fn new(shared: &'a Shared, stop: Stop<'a>, report: Report<'a>) -> Self {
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

    pub(super) fn check(&self) -> Cook<()> {
        if (self.stop.cook)() { Err(Fail::Cancelled) } else { Ok(()) }
    }

    /// Hands recorded work to the GPU.
    pub(super) fn submit(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            self.running.push_back(self.shared.gpu.submit(encoder));
            (self.cost, self.fresh) = (0.0, 0);
        }
    }

    /// Hands recorded work to the GPU, then waits until at most `pending` submissions are unfinished.
    pub(super) fn flush(&mut self, pending: usize) -> Cook<()> {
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
    pub(super) fn room(&mut self, size: [u32; 2], channels: u32, area: Area, id: NodeId) -> Cook<(Tex, Area)> {
        let part = area.grow([0, 0]).inside(size);
        if part.covers(&Area::ALL.inside(size)) {
            let levels = size[0].max(size[1]).ilog2() + 1;
            return Ok((self.alloc(size, channels, levels, id)?, Area::ALL));
        }
        // Few different sizes, so that textures can be used again while somebody moves around.
        let size = [0, 1].map(|i| (part.to[i].max(part.at[i] + 1) - part.at[i]).next_multiple_of(64));
        Ok((self.alloc(size, channels, 1, id)?, part))
    }

    pub(super) fn alloc(&mut self, size: [u32; 2], channels: u32, levels: u32, id: NodeId) -> Cook<Tex> {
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
    pub(super) fn run(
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
    pub(super) fn cook(&mut self, doc: &Doc, id: NodeId) -> Cook<Arc<Img>> {
        self.count(doc, &[id]);
        self.cook_part(doc, id, Area::ALL)
    }

    /// Counts the readers of every result above these nodes. Each of the nodes is wanted for itself too.
    pub(super) fn count(&mut self, doc: &Doc, wanted: &[NodeId]) {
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
    pub(super) fn moves(&mut self, doc: &Doc, id: NodeId) -> bool {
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
    pub(super) fn hold(&mut self, images: impl IntoIterator<Item = Arc<Img>>) {
        let shared = images.into_iter().filter(|i| !self.passing.iter().any(|p| Arc::ptr_eq(&p.1, i)));
        self.held.extend(shared);
    }

    /// A finished result that has this area.
    pub(super) fn find(&self, key: u64, area: Area) -> Option<Arc<Img>> {
        if let Some(p) = self.passing.iter().find(|p| p.0 == key && p.1.has(area)) {
            return Some(p.1.clone());
        }
        let ready = self.ready.iter().find(|r| r.0 == key && r.1.has(area)).map(|r| r.1.clone());
        ready.or_else(|| self.shared.cache.lock().unwrap().get(key).filter(|i| i.has(area)))
    }

    /// How far a node looks sideways for each pixel, at the current size.
    pub(super) fn reach(&self, node: &Node) -> u32 {
        self.passes(node, [1; 2], None).map_or(0, |c| c.reach())
    }

    /// The passes of a node at the current size, if it is made of them.
    pub(super) fn passes(&self, node: &Node, full: [u32; 2], look: Option<&Measured>) -> Option<Chain> {
        let Work::Passes(f) = node.kind.spec().work else { return None };
        let mut chain = Chain::default();
        f(node, &At { scale: (1 << self.level) as f32, full, look }, &mut chain);
        Some(chain)
    }

    /// The part of a node's input that one part of a geometry node needs, and the numbers for its shader.
    /// The full size of the result is the last one.
    pub(super) fn warp(&self, w: Warp, full: [u32; 2], area: Area) -> (Area, Vec<f32>, [u32; 2]) {
        let small = |full: [u32; 2]| full.map(|v| (v >> self.level).max(1));
        let (from, to) = (small(full), small(w.size));
        // Between pixels of the halved images. Their sizes were rounded down.
        let k = [0, 1].map(|i| from[i] as f32 / full[i] as f32);
        let l = [0, 1].map(|i| w.size[i] as f32 / to[i] as f32);
        let m = [0, 1].map(|r| [0, 1].map(|c| w.m[r][c] * k[r] * l[c]));
        let t = [0, 1].map(|r| w.t[r] * k[r]);
        // A halved image does not line up with whole pixels any more.
        let sampling = if self.level > 0 && w.sampling == crate::application::spec::NEAREST { 2 } else { w.sampling };
        let shrink = (m[0][0].hypot(m[1][0])).max(m[0][1].hypot(m[1][1])).max(1.0);
        let shrink = if shrink < 1.001 { 1.0 } else { shrink };
        let support = Warp { sampling, ..w }.support(shrink);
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
    pub(super) fn size(&mut self, doc: &Doc, id: NodeId) -> Cook<[u32; 2]> {
        let Some((doc, id, node)) = resolve(doc, id) else { return Ok([1; 2]) };
        if node.kind.reads() {
            let key = self.keys.key(doc, id);
            return Ok(self.load(key, node.path(), (node.bayer(), node.raw_colors()), id)?.full);
        }
        let Some(input) = node.inputs.first().copied().flatten() else { return Ok([1; 2]) };
        let size = self.size(doc, input)?;
        Ok(if let Work::Geometry(f) = node.kind.spec().work { f(node, size).size } else { size })
    }

    /// A look at all of a node's input, at the current size.
    pub(super) fn measure(&mut self, doc: &Doc, input: NodeId, id: NodeId, layers: bool) -> Cook<Arc<Measured>> {
        let key = at_level(self.keys.key(doc, input), self.level);
        // With the layers it is another measurement.
        let key = if layers { key ^ 0x9e37_79b9_7f4a_7c15 } else { key };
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
            let reads = if what == 0 { (block * block * c) as f32 } else { 25.0 * c as f32 };
            let kernel = self.shared.gpu.kernel(&kernels::PICK);
            let args = [block as f32, what as f32];
            self.run(id, &kernel, &args, host, Area::ALL, &out.target(), &src.pic(), &[], reads)?;
            found.push(out);
        }
        let tiles = if layers { Some(self.tiles(id, &src)?) } else { None };
        self.hold([src]);
        let planes = found.iter().map(|i| self.read_back(id, i)).collect::<Cook<Vec<_>>>()?;
        let Ok([small, some, rest]) = <[Planes; 3]>::try_from(planes) else { unreachable!("three looks") };
        let middle = |p: Planes| p.data.into_iter().map(|mut v| median(&mut v)).collect::<Vec<f32>>();
        // The middle of the sizes of a bell curve is 0.6745 of its width.
        let noise = middle(rest).iter().map(|v| v / 0.6745 / kernels::LAYER_NOISE[0]).collect();
        let layers = match tiles {
            Some((img, part)) => crate::application::engine::layers::noise(&self.read_back(id, &img)?, part),
            None => vec![],
        };
        let m = Arc::new(Measured { median: middle(some), noise, layers, small });
        keep(&mut self.shared.found.lock().unwrap().measured, key, m.clone(), 8);
        Ok(m)
    }

    /// Some parts of an image side by side, and their size.
    fn tiles(&mut self, id: NodeId, src: &Arc<Img>) -> Cook<(Arc<Img>, [u32; 2])> {
        const TILE: u32 = 512;
        let part = src.size.map(|v| v.min(TILE));
        let [across, down] = [src.size[0].div_ceil(TILE).min(4), src.size[1].div_ceil(TILE).min(3)];
        let (size, c) = ([part[0] * across, part[1] * down], src.channels);
        let out = self.image(id, size, size, 0, c, Area::ALL)?;
        let host = Host { channels: c, src_channels: c, size, ..Default::default() };
        let kernel = self.shared.gpu.kernel(&kernels::TILES);
        let args = [part[0], part[1], across, down].map(|v| v as f32);
        self.run(id, &kernel, &args, host, Area::ALL, &out.target(), &src.pic(), &[], c as f32)?;
        Ok((out, part))
    }

    pub(super) fn cook_part(&mut self, doc: &Doc, id: NodeId, area: Area) -> Cook<Arc<Img>> {
        let shown = id;
        let Some((doc, id, node)) = resolve(doc, id) else {
            return Err(Fail::Node(shown, "an input is not connected".into()));
        };
        let key = self.keys.key(doc, id);
        if node.kind.reads() {
            let img = self.load(key, node.path(), (node.bayer(), node.raw_colors()), id)?;
            return Ok(self.reduced(img));
        }
        let own_key = at_level(key, self.level);
        if let Some(img) = self.find(own_key, area) {
            return Ok(img);
        }
        self.check()?;
        // The processor makes star masks, and always whole ones.
        let work = node.kind.spec().work;
        let area = if matches!(work, Work::Drawn(_)) { Area::ALL } else { area.grow([0, 0]) };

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
        let Some(input) = top.inputs[0] else {
            let free = top.kind.spec().free;
            let text =
                if free { "there is no image yet to take the size from" } else { "the first input is not connected" };
            return fail(first, text);
        };
        let mut need = area.grow([self.reach(node); 2]);
        let mut warp = None;
        if let Work::Geometry(f) = work {
            let full = self.size(doc, input)?;
            if node.kind == crate::nodes::Kind::Resample {
                self.keep_fit(Keys::of(doc, first), crate::nodes::geometry::resample::note(node, full));
            }
            let (part, args, to) = self.warp(f(node, full), full, area);
            need = part;
            warp = Some((args, full, to));
        }
        let chain = self.passes(node, [1; 2], None).unwrap_or_default();
        let looks = matches!(work, Work::Measured(..)) || chain.noise;
        let measured = if looks { Some(self.measure(doc, input, id, chain.layers)?) } else { None };
        let src = self.cook_part(doc, input, need)?;
        if top.sockets()[0] == Ty::Mask && src.channels != 1 {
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
                    if ty == Ty::Mask && img.channels != 1 {
                        return fail(*id, "a mask must be a mono image");
                    }
                }
                own.push(img);
            }
            inputs.push(own);
        }
        let (started, before) = (Instant::now(), self.work);
        (self.report)(id, Some(0.0), None);
        let alone = |img| (img, vec![1.0]);
        let (img, shares) = match work {
            _ if in_runs(node.kind) => self.run_ops(&members, src.clone(), &inputs, area)?,
            Work::Geometry(_) => alone(self.geometry(id, &src, warp.expect("made before"), area)?),
            Work::Measured(_, numbers) => {
                let (args, note) = numbers(node, measured.as_deref().expect("a look came first"));
                self.keep_fit(Keys::of(doc, id), note);
                alone(self.measured(id, node, src.clone(), &inputs[0], args, area)?)
            }
            Work::Passes(_) => alone(self.filter(id, node, &src, &inputs[0], measured.as_deref(), area)?),
            Work::Math => alone(self.math(id, node, &src, &inputs[0], area)?),
            Work::Stars => {
                self.stars(doc, id)?;
                alone(src.clone()) // the viewer shows the stars over the image they are from
            }
            Work::Drawn(draw) => {
                let stars = self.stars(doc, input)?;
                let draw = if node.bypass { |_: &_, _: &_, [w, h]: [usize; 2], _| vec![0.0; w * h] } else { draw };
                alone(self.drawn(id, draw, node, &src, &stars, area)?)
            }
            _ => unreachable!("makes no image"),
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
        let on_cpu = if matches!(work, Work::Drawn(_)) { started.elapsed().as_secs_f32() * 1e3 } else { 0.0 };
        let quick = if self.level > 0 { QUICK } else { 1.0 };
        let cost = ((self.work - before) / READS_PER_MS + on_cpu) * quick;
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
    pub(super) fn temp(&mut self, id: NodeId, src: &Img, channels: u32, area: Area) -> Cook<(Tex, Pic)> {
        let (tex, area) = self.room(src.size, channels, area, id)?;
        let pic = Pic { view: tex.view(0, 1), at: area.at };
        Ok((tex, pic))
    }

    /// A new image for a node's result.
    pub(super) fn output(&mut self, id: NodeId, src: &Img, channels: u32, area: Area) -> Cook<Arc<Img>> {
        self.image(id, src.size, src.full, src.reduced, channels, area)
    }
    pub(super) fn image(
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
    pub(super) fn geometry(
        &mut self,
        id: NodeId,
        src: &Arc<Img>,
        (args, full, to): (Vec<f32>, [u32; 2], [u32; 2]),
        area: Area,
    ) -> Cook<Arc<Img>> {
        if to == full && args[..6] == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            return Ok(src.clone());
        }
        let c = src.channels;
        let out = self.image(id, to.map(|v| (v >> self.level).max(1)), to, src.reduced, c, area)?;
        let host = Host { channels: c, src_channels: c, size: out.size, ..Default::default() };
        let kernel = self.shared.gpu.kernel(&kernels::WARP);
        let cost = (2.0 * args[10] + 1.0).powi(2) * c as f32 + c as f32;
        self.run(id, &kernel, &args, host, area, &out.target(), &src.pic(), &[], cost)?;
        Ok(out)
    }

    /// Remembers what a fit has to say.
    pub(super) fn keep_fit(&self, key: u64, note: Option<String>) {
        let Some(note) = note else { return };
        let mut fits = self.shared.fits.lock().unwrap();
        if fits.len() > 5000 {
            fits.clear(); // a long drag makes many
        }
        fits.insert(key, note);
    }

    /// A pixel op whose numbers come from a look at the whole image.
    pub(super) fn measured(
        &mut self,
        id: NodeId,
        node: &Node,
        src: Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        args: Vec<f32>,
        area: Area,
    ) -> Cook<Arc<Img>> {
        if src.channels < 3 && node.kind.spec().only_color {
            return Ok(src);
        }
        let mask = inputs.get(1).cloned().flatten();
        let channels = [src.channels; 2];
        let op = Op { code: node.kind as usize, args, mix: node.mix, mask, other: None, channels };
        self.run_list(id, src, vec![op], area)
    }

    /// The nodes that are a chain of passes.
    pub(super) fn filter(
        &mut self,
        id: NodeId,
        node: &Node,
        src: &Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        look: Option<&Measured>,
        area: Area,
    ) -> Cook<Arc<Img>> {
        let chain = self.passes(node, src.full, look).expect("made of passes");
        let passes = &chain.passes;
        if passes.is_empty() {
            return Ok(src.clone());
        }
        let c = src.channels;
        let need = area.grow([chain.reach(); 2]);
        let strip = node.kind.has_strip();
        let mask = inputs.get(1).and_then(|i| i.as_ref()).filter(|_| strip).map(|m| m.pic());
        let plain = Host {
            channels: c,
            src_channels: c,
            other_channels: c,
            third_channels: c,
            size: src.size,
            ..Default::default()
        };
        // A node that always makes colors writes three channels at the end, whatever it gets.
        let out = if matches!(node.kind.spec().channels, crate::application::spec::Channels::Three) { 3 } else { c };
        let result = self.output(id, src, out, area)?;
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
            let host = if last {
                Host { mix: if strip { node.mix } else { 1.0 }, has_mask, channels: out, ..plain }
            } else {
                plain
            };
            let mut extra = vec![Some(src.pic()), mask.clone().filter(|_| last)];
            extra.extend(p.with.iter().map(|k| Some(images[*k].1.clone())));
            let from = images[p.from].1.clone();
            let part = if last { area } else { need };
            let cost = (p.cost + 1.0) * c as f32 + has_mask as f32;
            self.run(id, &self.shared.gpu.kernel(p.kernel), &p.args, host, part, &to, &from, &extra, cost)?;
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
    pub(super) fn run_ops(
        &mut self,
        members: &[(&Doc, NodeId, &Node)],
        src: Arc<Img>,
        inputs: &[Vec<Option<Arc<Img>>>],
        area: Area,
    ) -> Cook<(Arc<Img>, Vec<f32>)> {
        let mut channels = src.channels;
        let (mut ops, mut shares) = (vec![], vec![]);
        for ((_, id, node), inputs) in members.iter().zip(inputs) {
            if node.sockets()[0] == Ty::Mask && channels != 1 {
                return Err(Fail::Node(*id, "a mask must be a mono image".into()));
            }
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
    pub(super) fn run_list(&mut self, id: NodeId, src: Arc<Img>, ops: Vec<Op>, area: Area) -> Cook<Arc<Img>> {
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
                let head = [op.code as f32, next as f32, op.channels[0] as f32, op.mix];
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
            let kernel = &self.shared.gpu.runs;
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
    pub(super) fn ops(
        &mut self,
        id: NodeId,
        node: &Node,
        src: &Img,
        channels: u32,
        inputs: &[Option<Arc<Img>>],
        ops: &mut Vec<Op>,
    ) -> Cook<()> {
        let input = |i: usize| inputs.get(i).cloned().flatten();
        let fail = |text: String| Err(Fail::Node(id, text));
        let spec = node.kind.spec();
        let out = match spec.channels {
            Channels::Same => channels,
            Channels::One => 1,
            Channels::Three => 3,
            Channels::Count(f) => f(node, channels),
            Channels::Most => inputs.iter().skip(1).flatten().map(|i| i.channels).fold(channels, u32::max),
        };
        let code = node.kind as usize;
        let at = At { scale: (1u32 << src.reduced) as f32, full: src.full, look: None };
        let strip = node.kind.has_strip();
        let (mix, mask) = (if strip { node.mix } else { 1.0 }, input(1).filter(|_| strip));
        match spec.work {
            Work::Pixel(_) if channels < 3 && spec.only_color => {}
            Work::Pixel(p) => {
                if let Some(args) = (p.args)(node, &at) {
                    ops.push(Op { code, args, mix, mask, other: None, channels: [channels, out] });
                }
            }
            Work::Layers(_, layers) => {
                let mut c = channels;
                for l in layers(node) {
                    let Some(other) = input(l.other) else {
                        let Some(name) = l.needs else { continue };
                        return fail(format!("the {name} is not connected"));
                    };
                    let mask = l.mask.and_then(input);
                    ops.push(Op { code, args: l.args, mix: l.mix, mask, other: Some(other), channels: [c, out] });
                    c = out;
                }
            }
            Work::StarNet(p) => {
                let Some(r) = &node.result else {
                    return fail("StarNet has not run yet. Press RUN in its properties".into());
                };
                if !r.path.exists() {
                    return fail("the StarNet result file is gone. Press RUN to make it again".into());
                }
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                ("starnet", &r.path, stat(&r.path)).hash(&mut h);
                let starless = self.load(h.finish(), &r.path, (0, true), id)?;
                if starless.full != src.full {
                    return fail("the StarNet result is for an image of another size. Press RUN again".into());
                }
                let (args, other) = ((p.args)(node, &at).unwrap_or_default(), Some(self.reduced(starless)));
                ops.push(Op { code, args, mix, mask, other, channels: [channels, out] });
            }
            _ => unreachable!("not a pixel op"),
        }
        Ok(())
    }

    /// A file's image at the current number of halvings. It shares the full texture.
    pub(super) fn reduced(&self, img: Arc<Img>) -> Arc<Img> {
        match self.level.min(img.tex.levels - 1) {
            0 => img,
            base => Arc::new(Img::new(img.tex.clone(), base, img.full, base, img.depth, true)),
        }
    }

    /// The stars that a Star Detect node finds. A quick cook also uses the full image if its
    /// brightness is at hand: searching it again takes less time than one missed frame would show.
    pub(super) fn stars(&mut self, doc: &Doc, id: NodeId) -> Cook<Arc<Stars>> {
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
                    let kernel = self.shared.gpu.kernel(&kernels::GREY);
                    self.run(id, &kernel, &[0.0], host, Area::ALL, &out.target(), &src.pic(), &[], 4.0)?;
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

    /// Pixel Math. Its formula becomes a kernel of its own.
    pub(super) fn math(
        &mut self,
        id: NodeId,
        node: &Node,
        src: &Arc<Img>,
        inputs: &[Option<Arc<Img>>],
        area: Area,
    ) -> Cook<Arc<Img>> {
        let fail = |text: String| Fail::Node(id, text);
        let input = |i: usize| inputs.get(i).and_then(|i| i.as_ref());
        let program = Program::parse(node.expr()).map_err(fail)?;
        let extra = [input(2), input(3)];
        for (i, img) in extra.iter().enumerate() {
            if img.is_none() && program.uses(i + 1) {
                return Err(fail(format!("the expression uses in{}, which is not connected", i + 2)));
            }
        }
        let used = |i: usize| extra[i].filter(|_| program.uses(i + 1));
        let channels = |i: usize| used(i).map_or(1, |m| m.channels);
        let (c, mask) = (src.channels, input(1));
        let host = Host {
            channels: program.channels(c.max(channels(0)).max(channels(1))),
            src_channels: c,
            other_channels: channels(0),
            third_channels: channels(1),
            size: src.size,
            mix: node.mix,
            has_mask: mask.is_some() as u32,
            ..Default::default()
        };
        let mut args = vec![(1u32 << src.reduced) as f32, src.full[0] as f32, src.full[1] as f32];
        let kernel = self.shared.gpu.math(program.shader(&mut args)).map_err(fail)?;
        let out = self.output(id, src, host.channels, area)?;
        let images = [used(0), mask, used(1)].map(|i| i.map(|m| m.pic()));
        let reads = c + host.channels + host.has_mask + channels(0) + channels(1);
        let cost = reads as f32 + program.len() as f32 * 0.2;
        self.run(id, &kernel, &args, host, area, &out.target(), &src.pic(), &images, cost)?;
        Ok(out)
    }

    /// The processor draws star masks.
    pub(super) fn drawn(
        &mut self,
        id: NodeId,
        draw: Drawing,
        node: &Node,
        src: &Arc<Img>,
        stars: &Stars,
        area: Area,
    ) -> Cook<Arc<Img>> {
        let plane = draw(node, stars, src.size.map(|v| v as usize), (1u32 << src.reduced) as f32);
        let out = self.output(id, src, 1, area)?;
        let gpu = &self.shared.gpu;
        let submit = || {
            gpu.gate.pass();
            gpu.queue.submit([]);
        };
        let report = |_| if (self.stop.cook)() { Err(String::new()) } else { Ok(()) };
        image_io::upload(&gpu.queue, &gpu.device, &out.tex.texture, 0, &plane, &submit, &report)
            .map_err(|_| Fail::Cancelled)?;
        Ok(out)
    }

    /// Loads a file, always at full size and with mips.
    /// `look` is the pattern of a raw sensor image, and whether to leave the numbers of a file with a profile alone.
    pub(super) fn load(&mut self, key: u64, path: &Path, look: (usize, bool), id: NodeId) -> Cook<Arc<Img>> {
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
        let planes = image_io::read_colors(path, look.1, &|f| step(f * 0.7)).map_err(fail)?;
        let planes = image_io::debayer(planes, look.0);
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
    pub(super) fn mips(&mut self, id: NodeId, img: &Arc<Img>) -> Cook<()> {
        if !img.mipped.load(SeqCst) {
            for level in 1..img.tex.levels {
                let [w, h, channels] = img.tex.shape();
                let size = [(w >> level).max(1), (h >> level).max(1)];
                let host = Host { channels, src_channels: channels, size, ..Default::default() };
                let [src, dst] = [level - 1, level].map(|l| Pic { view: img.tex.view(l, 1), at: [0; 2] });
                let kernel = self.shared.gpu.kernel(&kernels::MIP);
                self.run(id, &kernel, &[0.0], host, Area::ALL, &dst, &src, &[], channels as f32 * 5.0)?;
            }
        }
        self.held.push(img.clone());
        self.flush(2)?;
        img.mipped.store(true, SeqCst);
        Ok(())
    }

    /// Copies a GPU buffer back, without blocking the device for others.
    pub(super) fn fetch(&mut self, buffer: &wgpu::Buffer, work: &Done, use_it: impl FnOnce(&[u8])) -> Cook<()> {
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

    pub(super) fn staging(&self, size: u64) -> wgpu::Buffer {
        self.shared.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn read_back(&mut self, id: NodeId, img: &Arc<Img>) -> Cook<Planes> {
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
    pub(super) fn stats(&mut self, img: &Arc<Img>) -> Cook<Summary> {
        let (top, all, size) = self.samples(img)?;
        let each = size[0] * size[1];
        let mut stats: Vec<Stats> = std::thread::scope(|s| {
            let jobs: Vec<_> = all.chunks_exact(each).map(|p| s.spawn(|| image_io::stats(p))).collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        stats.iter_mut().zip(top).for_each(|(s, t)| s.max = t);
        let histogram = histogram(&all);
        Ok(Summary { stats, histogram, small: small(&all, size) })
    }

    /// Only what the scopes show, for a drag.
    pub(super) fn histogram(&mut self, img: &Arc<Img>) -> Cook<(Histogram, Arc<Small>)> {
        let (_, all, size) = self.samples(img)?;
        Ok((histogram(&all), small(&all, size)))
    }

    pub(super) fn plot(&mut self, doc: &Doc, id: NodeId) -> Cook<Plot> {
        let size = self.size(doc, id)?;
        // A thousand pixels say enough.
        self.level = small_level(size);
        self.timed = false;
        self.count(doc, &[id]);
        let img = self.cook_part(doc, id, Area::ALL)?;
        let (_, all, [w, h]) = self.samples(&img)?;
        let channels: Vec<&[f32]> = all.chunks_exact(w * h).collect();
        let tones = channels.iter().map(|c| crate::application::math::Tones::of(c)).collect();
        let every = (w * h).div_ceil(20_000) | 1;
        let color = channels.len() >= 3;
        let some = (0..w * h).step_by(every).filter(|_| color).map(|i| [0, 1, 2].map(|c| channels[c][i])).collect();
        let step = w.max(h).div_ceil(512);
        let places = (0..h).step_by(step).flat_map(|y| (0..w).step_by(step).map(move |x| y * w + x));
        let places: Vec<usize> = places.collect();
        // Linear data gets its middle value to a quarter, as the viewer does.
        let mut seen: Vec<f32> = places.iter().flat_map(|i| channels.iter().map(move |c| c[*i])).collect();
        seen.retain(|v| v.is_finite());
        let mid = median(&mut seen).clamp(1e-4, 0.25) as f64;
        let midtones = mid * (1.0 - 0.25) / (mid * (1.0 - 2.0 * 0.25) + 0.25);
        let t = Mtf { shadows: 0.0, midtones, highlights: 1.0 };
        let shade = |v: f32| if v.is_finite() { (t.at(v as f64).clamp(0.0, 1.0) * 255.0) as u8 } else { 0 };
        let pixel = |i: &usize| {
            let [r, g, b] = [0, 1, 2].map(|c| shade(channels[c.min(channels.len() - 1)][*i]));
            egui::Color32::from_rgb(r, g, b)
        };
        let picture = egui::ColorImage::new([w.div_ceil(step), h.div_ceil(step)], places.iter().map(pixel).collect());
        Ok(Plot { tones, some, picture, size })
    }

    /// A picture for the filmstrip, from a cook at a small size.
    pub(super) fn thumb(&mut self, doc: &Doc, id: NodeId, linear: Option<bool>) -> Cook<egui::ColorImage> {
        const SIDE: u32 = crate::application::thumbs::SIDE;
        let all = self.cook_at(doc, id, &|most| (0..6).find(|l| most >> l <= 2 * SIDE).unwrap_or(6))?.shrunk(SIDE);
        Ok(crate::application::ui::viewer::picture(&all.data, all.size, linear))
    }

    /// The image of a node with its longer side this long, or smaller if it is, cooked at about that size.
    pub(super) fn small(&mut self, doc: &Doc, id: NodeId, side: u32) -> Cook<Planes> {
        let level = |most: u32| (0..=6).rev().find(|l| most >> l >= side).unwrap_or(0);
        Ok(self.cook_at(doc, id, &level)?.fitted(side))
    }

    /// The image of a node at the level that is chosen for its longer side.
    fn cook_at(&mut self, doc: &Doc, id: NodeId, level: &dyn Fn(u32) -> u32) -> Cook<Planes> {
        let size = self.size(doc, id)?;
        self.level = level(size[0].max(size[1]));
        self.timed = false;
        self.count(doc, &[id]);
        let img = self.cook_part(doc, id, Area::ALL)?;
        self.flush(1)?;
        self.read_back(id, &img)
    }

    /// The largest value of each channel, and an even sample of the pixels with its width and height.
    pub(super) fn samples(&mut self, img: &Arc<Img>) -> Cook<(Vec<f32>, Vec<f32>, [usize; 2])> {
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

pub(super) fn slot(buffer: &wgpu::Buffer, size: usize) -> wgpu::BindingResource<'_> {
    let size = wgpu::BufferSize::new(size as u64);
    wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size })
}

/// An image, with its reference and the mask over it.
type Shown = (Arc<Img>, [Option<Arc<Img>>; 2]);

/// Evenly spaced samples, few enough to draw again for each move of a drag.
fn small(all: &[f32], [w, h]: [usize; 2]) -> Arc<Small> {
    let [dx, dy] = [w.div_ceil(400).max(1), h.div_ceil(260).max(1)];
    let rows =
        |plane: &[f32]| (0..h).step_by(dy).flat_map(|y| plane[y * w..][..w].iter().step_by(dx).copied()).collect();
    let channels = if w * h == 0 { vec![] } else { all.chunks_exact(w * h).map(rows).collect() };
    Arc::new(Small { size: [w.div_ceil(dx), h.div_ceil(dy)], channels })
}

/// A file's identity: rewriting it changes the key, so the old pixels are not reused.
pub(super) fn stat(path: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    if let Ok(m) = std::fs::metadata(path) {
        (m.len(), m.modified().ok()).hash(&mut h);
    }
    h.finish()
}

impl Cooker<'_> {
    /// The requested image, and its reference and the mask over it, ready for the viewer. Those are usually
    /// upstream, so by then they are in the cache.
    pub(super) fn pair(&mut self, req: &Request, area: Area) -> Cook<Shown> {
        let wanted: Vec<NodeId> = req.nodes().collect();
        self.count(&req.doc, &wanted);
        let first = self.ready(req, req.target, area)?;
        // Two images of different sizes cannot lie on top of each other.
        let fits = |i: &Arc<Img>| i.full == first.full;
        let reference = req.reference.map(|r| self.ready(req, r, area)).transpose()?.filter(fits);
        let mask = match req.mask.map(|m| self.ready(req, m, area)).transpose() {
            Err(Fail::Node(..)) => None, // without its mask, the image still shows
            mask => mask?.filter(fits),
        };
        Ok((first, [reference, mask]))
    }

    fn ready(&mut self, req: &Request, id: NodeId, area: Area) -> Cook<Arc<Img>> {
        let img = self.cook_part(&req.doc, id, area)?;
        if area == Area::ALL {
            self.mips(id, &img)?;
        } else {
            // The viewer shows a part at its own size only, so that needs no smaller versions.
            self.held.push(img.clone());
            self.flush(2)?;
        }
        Ok(img)
    }

    /// The stars to draw over the image.
    pub(super) fn overlay(&mut self, req: &Request) -> Cook<Option<Arc<Stars>>> {
        let kind = resolve(&req.doc, req.target).map(|r| r.2.kind);
        if kind == Some(Kind::Stars) { self.stars(&req.doc, req.target).map(Some) } else { Ok(None) }
    }

    /// Full-size pixels of a node. Exports use this, never a preview.
    pub(super) fn render(&mut self, doc: &Doc, id: NodeId) -> Cook<Planes> {
        let img = self.cook(doc, id)?;
        self.read_back(id, &img)
    }
}
