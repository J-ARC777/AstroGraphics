//! Image viewer: pan, zoom and the view stretch, drawn by a shader inside egui's render pass.
use std::sync::Arc;
use std::time::Instant;

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use egui::{Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::image_io::{LoadedImage, Stats};
use crate::metrics::Latency;
use crate::theme::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Linear,
    Autostretch,
}

/// View stretch settings. They affect the display only.
pub struct Stretch {
    pub mode: Mode,
    pub linked: bool,
    pub lo: f32,
    pub hi: f32,
}

const TARGET: f32 = 0.25; // where autostretch puts the background median
const SHADOW_CLIP: f32 = 2.8; // black point, in deviations below the median

/// Midtones transfer function. `mtf(mtf(t, x), x) == t`, which solves for the balance directly.
fn mtf(m: f32, x: f32) -> f32 {
    ((m - 1.0) * x / ((2.0 * m - 1.0) * x - m)).clamp(0.0, 1.0)
}

fn black_point(s: &Stats) -> f32 {
    (s.median - SHADOW_CLIP * s.madn).max(0.0)
}

fn average(stats: &[Stats]) -> Stats {
    let n = stats.len() as f32;
    Stats {
        median: stats.iter().map(|s| s.median).sum::<f32>() / n,
        madn: stats.iter().map(|s| s.madn).sum::<f32>() / n,
        max: stats.iter().fold(0.0, |a, s| s.max.max(a)),
    }
}

impl Stretch {
    /// Sets LO and HI to the mode's starting values for this image.
    pub fn reset(&mut self, stats: &[Stats]) {
        let all = average(stats);
        self.hi = all.max.max(1.0);
        self.lo = match self.mode {
            Mode::Linear => 0.0,
            Mode::Autostretch => black_point(&all),
        };
    }

    /// Per-channel [lo, hi, midtones] for the shader.
    fn params(&self, stats: &[Stats]) -> [[f32; 4]; 3] {
        let all = average(stats);
        let mut out = [[0.0; 4], [1.0; 4], [0.5; 4]];
        for ch in 0..4 {
            let own = if self.linked { all } else { stats[ch.min(stats.len() - 1)] };
            let mut lo = self.lo;
            if self.mode == Mode::Autostretch {
                lo += black_point(&own) - black_point(&all);
                let x = ((own.median - lo) / (self.hi - lo).max(1e-7)).clamp(1e-5, 1.0);
                out[2][ch] = mtf(TARGET, x).clamp(1e-5, 1.0 - 1e-5);
            }
            out[0][ch] = lo;
            out[1][ch] = self.hi;
        }
        out
    }
}

pub struct View {
    pub zoom: f32,    // physical pixels per image pixel
    pub center: Vec2, // image center relative to the viewer center, physical pixels
    pub fit: bool,
}

impl View {
    pub fn set_zoom(&mut self, zoom: f32, about: Vec2) {
        let z = zoom.clamp(0.01, 32.0);
        self.center = about - (about - self.center) * (z / self.zoom);
        self.zoom = z;
        self.fit = false;
    }
}

pub fn ui(
    ui: &mut Ui,
    view: &mut View,
    image: Option<&LoadedImage>,
    stretch: &Stretch,
    aoi: bool,
    input_at: Option<Instant>,
    latency: &Arc<Latency>,
) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(rect);
    let Some(img) = image else {
        p.rect_filled(rect, 0.0, SURROUND);
        let hint = "Drop a TIFF here, or press Ctrl+O";
        p.text(rect.center(), egui::Align2::CENTER_CENTER, hint, regular(14.0), QUIET);
        return;
    };
    let ppp = ui.pixels_per_point();
    let size = vec2(img.size[0] as f32, img.size[1] as f32);
    let area = rect.size() * ppp;
    if view.fit {
        view.zoom = (area.x / size.x).min(area.y / size.y) * 0.96;
        view.center = Vec2::ZERO;
    }
    if resp.dragged() && resp.drag_delta() != Vec2::ZERO {
        view.center += resp.drag_delta() * ppp;
        view.fit = false;
    }
    if resp.contains_pointer()
        && let Some(at) = resp.hover_pos()
    {
        let wheel = ui.input(|i| i.smooth_scroll_delta().y + i.zoom_delta().ln() * 300.0);
        if wheel != 0.0 {
            view.set_zoom(view.zoom * (wheel / 300.0).exp(), (at - rect.center()) * ppp);
        }
    }
    // Whole-pixel origin, so 1:1 shows exact data pixels.
    let origin = (rect.center().to_vec2() * ppp + view.center - size * view.zoom * 0.5).round();
    let level = if view.zoom >= 1.0 { 0 } else { ((1.0 / view.zoom).log2().floor() as u32).min(img.levels - 1) };
    let [lo, hi, mid] = stretch.params(&img.stats);
    p.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        Paint {
            uniforms: Uniforms {
                origin: origin.into(),
                size: size.into(),
                lo,
                hi,
                mid,
                zoom: view.zoom,
                level,
                channels: img.channels,
                pad: 0,
            },
            input_at,
            latency: latency.clone(),
        },
    ));

    if aoi {
        // Fixed region in image space. Placeholder until nodes cook (M2).
        let corner = |u: f32, v: f32| ((origin + size * view.zoom * vec2(u, v)) / ppp).to_pos2();
        let r = Rect::from_min_max(corner(0.44, 0.22), corner(0.78, 0.60));
        p.rect_stroke(r, 0.0, Stroke::new(1.0, FOCUS), StrokeKind::Inside);
        let g = p.layout_no_wrap("AOI · curves1 / input".into(), semibold(13.0), BG);
        let tab = Rect::from_min_size(r.min - vec2(0.0, 18.0), vec2(g.size().x + 12.0, 18.0));
        p.rect_filled(tab, 0.0, FOCUS);
        p.galley(tab.min + vec2(6.0, 0.0), g, BG);
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    origin: [f32; 2],
    size: [f32; 2],
    lo: [f32; 4],
    hi: [f32; 4],
    mid: [f32; 4],
    zoom: f32,
    level: u32,
    channels: u32,
    pad: u32,
}

/// GPU objects kept by egui's renderer between frames.
pub struct Gpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    bind: Option<wgpu::BindGroup>,
}

impl Gpu {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("viewer.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, layout, uniforms, bind: None }
    }

    pub fn set_image(&mut self, device: &wgpu::Device, texture: &wgpu::TextureView) {
        self.bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewer"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(texture) },
            ],
        }));
    }
}

struct Paint {
    uniforms: Uniforms,
    input_at: Option<Instant>,
    latency: Arc<Latency>,
}

impl CallbackTrait for Paint {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<Gpu>() {
            queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&self.uniforms));
        }
        if let Some(t) = self.input_at {
            self.latency.track(encoder, t);
        }
        vec![]
    }

    fn paint(&self, _: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        if let Some(gpu) = resources.get::<Gpu>()
            && let Some(bind) = &gpu.bind
        {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostretch_puts_the_median_at_the_target() {
        let stats = [
            Stats { median: 0.010, madn: 0.0008, max: 0.9 },
            Stats { median: 0.014, madn: 0.0011, max: 1.0 },
            Stats { median: 0.012, madn: 0.0009, max: 0.8 },
        ];
        for linked in [true, false] {
            let mut s = Stretch { mode: Mode::Autostretch, linked, lo: 0.0, hi: 1.0 };
            s.reset(&stats);
            let [lo, hi, mid] = s.params(&stats);
            for ch in 0..3 {
                let median = if linked { 0.012 } else { stats[ch].median };
                let shown = mtf(mid[ch], (median - lo[ch]) / (hi[ch] - lo[ch]));
                assert!((shown - TARGET).abs() < 1e-3, "linked {linked}, channel {ch}: {shown}");
            }
        }
    }

    #[test]
    fn linear_is_the_identity() {
        let stats = [Stats { median: 0.1, madn: 0.01, max: 0.7 }];
        let mut s = Stretch { mode: Mode::Linear, linked: true, lo: 0.3, hi: 0.4 };
        s.reset(&stats);
        let [lo, hi, mid] = s.params(&stats);
        assert_eq!((lo[0], hi[0], mid[0]), (0.0, 1.0, 0.5));
        assert!((mtf(0.5, 0.37) - 0.37).abs() < 1e-6);
    }
}
