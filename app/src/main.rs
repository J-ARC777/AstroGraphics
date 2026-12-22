#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Node-based image editor: graph, GPU engine and the window around them.
mod application;
mod nodes;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu;

use application::io::image_io;
use application::{app, win};

/// What the app is called. In lowercase it names its folder for settings.
pub const NAME: &str = "AstroGraphics";

/// The logo, for the title bar and the taskbar of each window.
pub fn icon() -> Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
    let made = || {
        let logo = image::load_from_memory(include_bytes!("../assets/logo.png")).expect("the logo is a PNG").to_rgba8();
        let (width, height) = logo.dimensions();
        Arc::new(egui::IconData { rgba: logo.into_raw(), width, height })
    };
    ICON.get_or_init(made).clone()
}

#[derive(Default)]
pub struct Args {
    pub file: Option<PathBuf>,
    pub bench: bool,
    /// Size of the chain of nodes for `bench`, instead of the graph with branches.
    pub nodes: Option<usize>,
    pub vsync: bool,
    pub report: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    /// Scripts to play one after another in the same window.
    pub play: Vec<PathBuf>,
    pub size: Option<[f32; 2]>,
    /// Size of the interface for this run only.
    pub scale: Option<f32>,
    pub graph_zoom: Option<f32>,
    /// Panels that a script opens in windows of their own get real ones.
    pub windows: bool,
}

fn main() -> eframe::Result {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => args.bench = true,
            "--nodes" => args.nodes = it.next().and_then(|s| s.parse().ok()).filter(|n| (2..=2000).contains(n)),
            "--vsync" => args.vsync = true,
            "--windows" => args.windows = true,
            "--report" => args.report = it.next().map(Into::into),
            "--screenshot" => args.screenshot = it.next().map(Into::into),
            "--play" => args.play.extend(it.next().map(PathBuf::from)),
            "--graph-zoom" => args.graph_zoom = it.next().and_then(|s| s.parse().ok()),
            "--scale" => args.scale = it.next().and_then(|s| s.parse().ok()).filter(|s| (0.5..=3.0).contains(s)),
            "--size" => {
                args.size = it.next().and_then(|s| {
                    let (w, h) = s.split_once('x')?;
                    Some([w.parse().ok()?, h.parse().ok()?])
                })
            }
            "--make-sample" => {
                let path = PathBuf::from(it.next().expect("--make-sample needs a path"));
                image_io::write_sample(&path, 6000, 4000).expect("could not write the sample");
                return Ok(());
            }
            _ => args.file = Some(a.into()),
        }
    }
    let scripted = args.bench || args.screenshot.is_some() || !args.play.is_empty();
    let area = win::work_area();
    if scripted {
        // The whole window is in sight, unless the script needs a certain size.
        args.size.get_or_insert(area.map_or([1280.0, 800.0], |[_, _, w, h]| [w, h]));
    }

    let mut viewport =
        egui::ViewportBuilder::default().with_title(NAME).with_icon(icon()).with_min_inner_size([1000.0, 640.0]);
    viewport = match args.size {
        // An explicit maximum lets Windows make the window larger than the screen.
        Some(s) => viewport
            .with_inner_size(s)
            .with_max_inner_size(s)
            .with_clamp_size_to_monitor_size(false)
            .with_decorations(false)
            .with_position(area.map_or([0.0; 2], |[x, y, ..]| [x, y])),
        None => viewport.with_inner_size([1600.0, 1000.0]).with_maximized(true),
    };
    if scripted {
        win::full_speed();
        viewport = viewport.with_active(false); // do not take the keyboard from whoever is working
    }
    if scripted && !args.bench {
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    // Vsync makes a fast slider drag wait about 20 ms longer (see README). Frames are drawn on demand only.
    if !args.vsync {
        options.wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // The integrated GPU is the reference machine.
        setup.power_preference = wgpu::PowerPreference::LowPower;
        let default = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut d = default(adapter);
            // Let large sensor images in, up to what the GPU supports.
            d.required_limits.max_texture_dimension_2d = adapter.limits().max_texture_dimension_2d;
            d
        });
    }
    eframe::run_native(NAME, options, Box::new(|cc| Ok(Box::new(app::App::new(cc, args)))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_logo_loads() {
        let icon = super::icon();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (512, 512, 512 * 512 * 4));
    }
}
