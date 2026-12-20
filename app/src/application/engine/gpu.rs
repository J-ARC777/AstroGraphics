//! The device, its compute kernels, and the gate that holds back work while the window changes size.
use super::*;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Host {
    pub(super) y0: u32,
    pub(super) channels: u32,
    pub(super) src_channels: u32,
    pub(super) other_channels: u32,
    pub(super) size: [u32; 2],
    pub(super) mix: f32,
    pub(super) has_mask: u32,
    pub(super) x0: u32,
    pub(super) third_channels: u32,
    pub(super) pad: [u32; 2],
    /// See `nodes.wgsl`.
    pub(super) starts: [[u32; 2]; 2 + EXTRAS],
}

impl Default for Host {
    fn default() -> Self {
        Self { mix: 1.0, ..bytemuck::Zeroable::zeroed() }
    }
}

/// Holds back the engine's GPU work while the window changes size.
///
/// wgpu waits for the GPU to finish before it resizes the window's surface, and fails if another
/// thread submits work during that wait. There is no event before that wait, so the engine compares
/// the window's real size with the size of the last frame.
#[derive(Default)]
pub struct Gate {
    /// The window handle, or 0 to never wait.
    pub(super) window: isize,
    pub(super) painted: Mutex<[u32; 2]>,
    /// Set when a resize failed anyway, so the next try succeeds.
    pub(super) hold: Mutex<Option<Instant>>,
}

impl Gate {
    /// Longest wait for the GUI to paint at a new size.
    pub(super) const PATIENCE: Duration = Duration::from_secs(1);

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

    pub(super) fn pass(&self) {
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

pub(super) struct Gpu {
    pub(super) gate: Arc<Gate>,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) layout: wgpu::BindGroupLayout,
    /// Does every run of pixel ops.
    pub(super) runs: wgpu::ComputePipeline,
    /// The other kernels, by their place in memory. Compiled at their first use.
    pub(super) kernels: Mutex<HashMap<usize, wgpu::ComputePipeline>>,
    pub(super) kernel_layout: wgpu::PipelineLayout,
    /// Pixel Math kernels by their shader code.
    pub(super) math: Mutex<HashMap<String, wgpu::ComputePipeline>>,
    pub(super) stats_layout: wgpu::BindGroupLayout,
    pub(super) stats: wgpu::ComputePipeline,
    /// Bound where a kernel has no image to read.
    pub(super) none: wgpu::TextureView,
}

impl Gpu {
    pub(super) fn new(device: wgpu::Device, queue: wgpu::Queue, gate: Arc<Gate>) -> Self {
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
        let runs = module(&device, "pixel ops", kernels::run_shader());
        let stats_module = device.create_shader_module(wgpu::include_wgsl!("stats.wgsl"));
        let none = device.create_texture(&texture([1, 1, 1], 1));
        Self {
            runs: pipeline(&device, &for_kernels, &runs, "main"),
            kernels: Mutex::default(),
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
pub(super) type Done = Arc<AtomicBool>;

impl Gpu {
    pub(super) fn submit(&self, work: wgpu::CommandEncoder) -> Done {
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
    pub(super) fn finished(&self, work: &Done) -> bool {
        let state = self.device.poll(wgpu::PollType::Poll);
        work.load(SeqCst) || matches!(state, Ok(wgpu::PollStatus::QueueEmpty))
    }

    pub(super) fn kernel(&self, k: &'static Kernel) -> wgpu::ComputePipeline {
        let new = || {
            let code = module(&self.device, "kernel", kernels::kernel_shader(k));
            pipeline(&self.device, &self.kernel_layout, &code, "main")
        };
        self.kernels.lock().unwrap().entry(std::ptr::from_ref(k) as usize).or_insert_with(new).clone()
    }

    /// The kernel for a Pixel Math shader, compiled at its first use.
    pub(super) fn math(&self, code: String) -> Result<wgpu::ComputePipeline, String> {
        if let Some(p) = self.math.lock().unwrap().get(&code) {
            return Ok(p.clone());
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = module(&self.device, "pixel math", format!("{}{code}", kernels::BASE));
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

pub(super) fn module(device: &wgpu::Device, label: &str, code: String) -> wgpu::ShaderModule {
    let source = wgpu::ShaderSource::Wgsl(code.into());
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source })
}

pub(super) fn pipeline(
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

pub(super) fn texture(shape: [u32; 3], levels: u32) -> wgpu::TextureDescriptor<'static> {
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
