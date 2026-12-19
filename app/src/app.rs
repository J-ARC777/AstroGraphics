//! Window layout and application state.
use std::path::PathBuf;
use std::sync::{Arc, atomic::Ordering::Relaxed, mpsc};
use std::time::Instant;

use eframe::{egui_wgpu, wgpu};
use egui::{Color32, Frame, Key, Margin, Modifiers, Panel, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::bench::Bench;
use crate::graph::{Class, Graph, Ty};
use crate::image_io::{LoadJob, LoadedImage, is_image};
use crate::menus::{Cmd, MENUS};
use crate::metrics::{FrameClock, Latency};
use crate::theme::{self, *};
use crate::viewer::{self, Mode, Stretch, View};
use crate::{Args, win};

pub struct App {
    gpu: egui_wgpu::RenderState,
    gpu_name: String,
    image: Option<LoadedImage>,
    job: Option<LoadJob>,
    picked: Option<mpsc::Receiver<PathBuf>>,
    view: View,
    stretch: Stretch,
    graph: Graph,
    /// Time of the input behind a stretch change made this frame.
    changed_at: Option<Instant>,
    frame_start: Instant,
    latency: Arc<Latency>,
    clock: FrameClock,
    memory: Option<(f32, f32)>,
    memory_at: Instant,
    log: Vec<(String, String, Color32)>,
    show: [bool; 3], // filmstrip, properties, console
    aoi: bool,
    mix: f32,
    bench: Option<Bench>,
    args: Args,
    frames_shown: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::apply(&cc.egui_ctx);
        let gpu = cc.wgpu_render_state.clone().expect("started with the wgpu renderer");
        let viewer_gpu = viewer::Gpu::new(&gpu.device, gpu.target_format);
        gpu.renderer.write().callback_resources.insert(viewer_gpu);
        let info = gpu.adapter.get_info();
        let kind = if info.device_type == wgpu::DeviceType::IntegratedGpu { "iGPU" } else { "GPU" };
        let mut app = Self {
            gpu_name: format!("{kind} · {}", format!("{:?}", info.backend).to_uppercase()),
            latency: Latency::new(gpu.device.clone(), cc.egui_ctx.clone()),
            gpu,
            image: None,
            job: None,
            picked: None,
            view: View { zoom: 1.0, center: Vec2::ZERO, fit: true },
            stretch: Stretch { mode: Mode::Autostretch, linked: true, lo: 0.0, hi: 1.0 },
            graph: Graph::demo(),
            changed_at: None,
            frame_start: Instant::now(),
            clock: FrameClock::default(),
            memory: win::memory_gb(),
            memory_at: Instant::now(),
            log: vec![],
            show: [true; 3],
            aoi: true,
            mix: 80.0,
            bench: args.bench.then(Bench::new),
            args,
            frames_shown: 0,
        };
        app.log(format!("gpu   {} ({:?}, driver {})", info.name, info.backend, info.driver_info), TEXT);
        if let Some(f) = app.args.file.clone() {
            app.open(&cc.egui_ctx, f);
        }
        app
    }

    fn log(&mut self, text: String, color: Color32) {
        self.log.push((win::clock(), text, color));
    }

    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        if let Some(old) = self.job.take() {
            old.cancel.store(true, Relaxed); // latest wins
        }
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());
        self.job = Some(LoadJob::start(path, device, queue, ctx.clone()));
    }

    fn pick_file(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("TIFF image", &["tif", "tiff"]);
            if let Some(p) = dialog.pick_file() {
                let _ = tx.send(p);
                ctx.request_repaint();
            }
        });
        self.picked = Some(rx);
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Open => self.pick_file(ctx),
            Cmd::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::Linked => {
                self.stretch.linked ^= true;
                self.changed_at = Some(self.frame_start);
            }
            Cmd::ZoomIn => self.view.set_zoom(self.view.zoom * 1.25, Vec2::ZERO),
            Cmd::ZoomOut => self.view.set_zoom(self.view.zoom / 1.25, Vec2::ZERO),
            Cmd::Fit => self.view.fit = true,
            Cmd::Actual => self.view.set_zoom(1.0, Vec2::ZERO),
            Cmd::Aoi => self.aoi ^= true,
            Cmd::Filmstrip => self.show[0] ^= true,
            Cmd::Properties => self.show[1] ^= true,
            Cmd::Console => self.show[2] ^= true,
            Cmd::ResetLayout => {
                self.show = [true; 3];
                ctx.data_mut(|d| d.remove_by_type::<egui::containers::panel::PanelState>());
            }
        }
        ctx.request_repaint();
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.picked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.picked = None;
            self.open(ctx, p);
        }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
            if is_image(&p) {
                self.open(ctx, p);
            } else {
                self.log(format!("error {}: only TIFF loads for now", p.display()), ERROR);
            }
        }
        let Some(job) = &self.job else { return };
        let Ok(result) = job.result.try_recv() else { return };
        let took = job.started.elapsed().as_secs_f32();
        self.job = None;
        match result {
            Ok(img) => {
                let gpu = self.gpu.clone();
                if let Some(v) = gpu.renderer.write().callback_resources.get_mut::<viewer::Gpu>() {
                    v.set_image(&gpu.device, &img.texture);
                }
                self.stretch.reset(&img.stats);
                self.view.fit = true;
                let [w, h] = img.size;
                let text = format!("load  {}   {w} × {h} × {} · {} · {took:.2} s", img.name, img.channels, img.depth);
                self.log(text, TEXT);
                self.image = Some(img);
            }
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let none = Modifiers::NONE;
        let keys = [
            (Modifiers::CTRL, Key::O, Cmd::Open),
            (none, Key::L, Cmd::Linked),
            (none, Key::F, Cmd::Fit),
            (none, Key::Num1, Cmd::Actual),
            (none, Key::Plus, Cmd::ZoomIn),
            (none, Key::Minus, Cmd::ZoomOut),
            (none, Key::Q, Cmd::Aoi),
            (none, Key::F1, Cmd::Filmstrip),
            (none, Key::F3, Cmd::Properties),
            (none, Key::F4, Cmd::Console),
        ];
        for (m, k, cmd) in keys {
            if ctx.input_mut(|i| i.consume_key(m, k)) {
                self.run(ctx, cmd);
            }
        }
    }

    fn run_bench(&mut self, ctx: &egui::Context, dt: Option<f32>, cpu: Option<f32>) {
        let Some(bench) = &mut self.bench else { return };
        let step = bench.step(ctx, self.image.is_some(), &self.latency, dt, cpu);
        if let Some((v, at)) = step.slider {
            self.stretch.lo = v * 0.01;
            self.changed_at = Some(at);
        }
        if let Some(t) = step.motion {
            self.stretch.lo = 0.005 + 0.005 * (t * 3.0).sin();
            self.view.fit = false;
            self.view.zoom = 0.45 + 0.3 * (t * 0.9).sin();
            self.view.center = vec2((t * 1.3).sin() * 500.0, (t * 1.7).cos() * 300.0);
            self.graph.fit = false;
            self.graph.zoom = 0.42 + 0.14 * (t * 0.8).sin(); // keeps most of the 50 nodes on screen
            self.graph.pan = vec2(-60.0 + 60.0 * (t * 1.1).sin(), -80.0 + 80.0 * (t * 1.9).cos());
        }
        if let Some(report) = step.report {
            let info = self.gpu.adapter.get_info();
            let px = ctx.content_rect().size() * ctx.pixels_per_point();
            let text = format!(
                "{} · {:?} · {}x{} px · vsync {} · 50 nodes\n{report}",
                info.name, info.backend, px.x, px.y, self.args.vsync
            );
            match &self.args.report {
                Some(p) => std::fs::write(p, text).expect("could not write the report"),
                None => println!("{text}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// `--screenshot out.tif`: saves one frame once the image is in, then quits.
    fn run_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.args.screenshot.clone() else { return };
        match self.args.graph_zoom {
            Some(z) => (self.graph.zoom, self.graph.fit) = (z, false),
            None => self.graph.fit = true, // show all nodes
        }
        ctx.request_repaint();
        if self.job.is_none() {
            self.frames_shown += 1;
        }
        if self.frames_shown != 20 {
            return;
        }
        let done = ctx.clone();
        ctx.request_screenshot(move |img| {
            let rgb: Vec<u8> = img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
            let [w, h] = img.resolution().map(|v| v as u32);
            let file = std::fs::File::create(path).expect("could not create the screenshot");
            tiff::encoder::TiffEncoder::new(file)
                .and_then(|mut e| e.write_image::<tiff::encoder::colortype::RGB8>(w, h, &rgb))
                .expect("could not write the screenshot");
            done.send_viewport_cmd(egui::ViewportCommand::Close);
        });
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, _: &mut egui::RawInput) {
        self.frame_start = Instant::now();
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dt = self.clock.tick();
        self.changed_at = None;
        self.poll_jobs(&ctx);
        self.shortcuts(&ctx);
        self.run_bench(&ctx, dt, frame.info().cpu_usage.map(|s| s * 1e3));
        self.run_screenshot(&ctx);
        if self.memory_at.elapsed().as_secs() >= 2 {
            self.memory = win::memory_gb();
            self.memory_at = Instant::now();
        }

        let bar = |fill| Frame::NONE.fill(fill).inner_margin(Margin::symmetric(10, 0));
        let plain = |fill| Frame::NONE.fill(fill);
        // Resizable panels start at the brief's 1440 px sizes and shrink on smaller windows.
        let scale = (ui.available_height() / 1440.0).clamp(0.6, 1.0);
        Panel::top("menu").exact_size(28.0).frame(bar(BG)).show(ui, |ui| self.menu_bar(ui));
        Panel::bottom("status").exact_size(26.0).frame(bar(PANEL)).show(ui, |ui| self.status_bar(ui));
        if self.show[2] {
            Panel::bottom("console")
                .resizable(true)
                .default_size(152.0 * scale)
                .min_size(70.0)
                .frame(plain(BG))
                .show(ui, |ui| self.console(ui));
        }
        Panel::bottom("process").exact_size(40.0).frame(bar(PANEL)).show(ui, |ui| self.process_bar(ui));
        if self.show[0] {
            Panel::left("filmstrip")
                .resizable(true)
                .default_size(240.0)
                .size_range(180.0..=300.0)
                .frame(plain(PANEL))
                .show(ui, |ui| self.filmstrip(ui));
        }
        if self.show[1] {
            Panel::right("properties")
                .resizable(true)
                .default_size(360.0)
                .size_range(300.0..=440.0)
                .frame(plain(PANEL))
                .show(ui, |ui| self.properties(ui));
        }
        egui::CentralPanel::default().frame(plain(SURROUND)).show(ui, |ui| {
            Panel::top("viewer_bar").frame(plain(PANEL)).show(ui, |ui| self.viewer_bar(ui));
            Panel::bottom("graph").resizable(true).default_size(402.0 * scale).min_size(140.0).frame(plain(BG)).show(
                ui,
                |ui| {
                    self.graph_bar(ui);
                    self.graph.ui(ui);
                },
            );
            Panel::bottom("stretch")
                .frame(plain(PANEL).inner_margin(Margin::symmetric(10, 6)))
                .show(ui, |ui| self.stretch_strip(ui));
            egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                let image = self.image.as_ref();
                viewer::ui(ui, &mut self.view, image, &self.stretch, self.aoi, self.changed_at, &self.latency);
            });
        });
    }
}

fn rtl() -> egui::Layout {
    egui::Layout::right_to_left(egui::Align::Center)
}

// Panels.
impl App {
    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            badge(ui, "[APP NAME]", TEXT);
            for (name, items) in MENUS {
                ui.menu_button(hotkey(name), |ui| {
                    ui.set_min_width(230.0);
                    ui.spacing_mut().interact_size.y = 26.0;
                    for &(label, key, cmd) in items {
                        if label.is_empty() {
                            ui.separator();
                            continue;
                        }
                        let on = match cmd {
                            Some(Cmd::Linked) => Some(self.stretch.linked),
                            Some(Cmd::Aoi) => Some(self.aoi),
                            Some(Cmd::Filmstrip) => Some(self.show[0]),
                            Some(Cmd::Properties) => Some(self.show[1]),
                            Some(Cmd::Console) => Some(self.show[2]),
                            _ => None,
                        };
                        let label = match on {
                            Some(true) => format!("[x] {label}"),
                            Some(false) => format!("[ ] {label}"),
                            None => label.into(),
                        };
                        let item = egui::Button::new(label).shortcut_text(quiet(key));
                        if ui.add_enabled(cmd.is_some(), item).clicked()
                            && let Some(cmd) = cmd
                        {
                            let ctx = ui.ctx().clone();
                            self.run(&ctx, cmd);
                            ui.close();
                        }
                    }
                });
            }
            ui.with_layout(rtl(), |ui| {
                ui.label(quiet(self.image.as_ref().map_or("untitled", |i| &i.name)));
            });
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.label(quiet(&self.gpu_name));
            if let Some((used, total)) = self.memory {
                ui.label(quiet(format!("MEM {used:.1}/{total:.0} GB")));
            }
            let fps = self.clock.fps().map_or("IDLE".into(), |f| format!("{f:.0} FPS"));
            let ms = self.latency.recent().map_or("– ms".into(), |m| format!("{m:.1} ms"));
            ui.label(small(format!("{fps} · SLIDER {ms}"))).on_hover_text(
                "Frame rate while drawing, and the median time from a stretch change to a finished GPU frame.\n\
                 Display scan-out is not included.",
            );
            let jobs = self.job.is_some() as u8;
            ui.label(quiet(format!("JOBS {jobs}")).color(if jobs > 0 { FOCUS } else { QUIET }));
            ui.with_layout(rtl(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let hints =
                    [("F4", "CONSOLE"), ("F3", "PROPERTIES"), ("F1", "FILMSTRIP"), ("F", "FIT"), ("CTRL+O", "OPEN")];
                for (key, what) in hints {
                    ui.label(quiet(what));
                    ui.label(RichText::new(key).font(semibold(13.0)).color(TEXT));
                    ui.add_space(6.0);
                }
            });
        });
    }

    fn process_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(small("PROCESS").extra_letter_spacing(1.0));
            let Some(job) = &self.job else {
                ui.label(quiet("IDLE"));
                return;
            };
            let f = job.progress.load(Relaxed) as f32 / 1000.0;
            let name = job.path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(small(format!("load {name} · RUNNING")).color(FOCUS));
            ui.with_layout(rtl(), |ui| {
                if ui.button("CANCEL").clicked() {
                    job.cancel.store(true, Relaxed);
                }
                ui.label(quiet(format!("{:.1} s ELAPSED", job.started.elapsed().as_secs_f32())));
                ui.label(small(format!("{:3.0}%", f * 100.0)));
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, BORDER_STRONG), StrokeKind::Inside);
                ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * f), 0.0, FOCUS);
            });
        });
    }

    fn console(&mut self, ui: &mut Ui) {
        header(ui, "CONSOLE", |_| ());
        Frame::NONE.inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 18.0;
                for (time, text, color) in &self.log {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(time).color(QUIET));
                        ui.label(RichText::new(text).color(*color));
                    });
                }
            });
        });
    }

    fn filmstrip(&mut self, ui: &mut Ui) {
        header(ui, "FILMSTRIP", |_| ());
        let mut open = None;
        section(ui, "FILES", |ui| {
            let Some(img) = &self.image else {
                ui.label(quiet("No folder open"));
                return;
            };
            if let Some(dir) = img.folder.first().and_then(|p| p.parent()) {
                ui.add(egui::Label::new(quiet(dir.display().to_string())).truncate());
            }
            egui::ScrollArea::vertical().max_height(ui.available_height() * 0.6).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 10.0);
                    for path in &img.folder {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        if thumb(ui, &name, name == img.name) {
                            open = Some(path.clone());
                        }
                    }
                });
            });
        });
        section(ui, "CACHED / MERGED", |ui| {
            ui.label(quiet("Nothing cached yet"));
        });
        if let Some(p) = open {
            self.open(ui.ctx(), p);
        }
    }

    fn properties(&mut self, ui: &mut Ui) {
        header(ui, "PROPERTIES", |_| ());
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let i = self.graph.selected;
            let masked = self.graph.nodes[i].inputs.contains(&Ty::Mask);
            let node = &mut self.graph.nodes[i];
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(node.name).font(semibold(17.0)));
                ui.label(quiet(format!("{} · PLACEHOLDER", node.class_name())));
            });
            ui.horizontal(|ui| {
                if toggle(ui, self.graph.viewed == i, "VIEW").clicked() {
                    self.graph.viewed = i;
                }
                if toggle(ui, node.bypass, "BYPASS").clicked() {
                    node.bypass ^= true;
                }
                if toggle(ui, node.freeze, "FREEZE").clicked() {
                    node.freeze ^= true;
                }
            });
            if node.class == Class::Live {
                Frame::NONE.stroke(Stroke::new(1.0, BORDER)).inner_margin(8).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label("MIX ");
                        ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(60.0);
                        ui.add(egui::Slider::new(&mut self.mix, 0.0..=100.0).show_value(false));
                        ui.label(format!("{:.0}%", self.mix));
                    });
                    ui.horizontal(|ui| {
                        ui.label("MASK");
                        if masked {
                            legend(ui, Glyph::HalfCircle, theme::MASK, "connected");
                        } else {
                            ui.label(quiet("none"));
                        }
                    });
                });
            }
            curve(ui);
            ui.separator();
            ui.label(quiet("SCOPE · HISTOGRAM (DATA, LOG)"));
            histogram(ui, self.image.as_ref().map(|i| i.histogram.as_slice()));
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(10).show(ui, body));
    }

    fn viewer_bar(&mut self, ui: &mut Ui) {
        header(ui, "VIEWER", |ui| {
            ui.label(quiet(format!("OUT: {}", self.graph.nodes[self.graph.viewed].name)));
            ui.with_layout(rtl(), |ui| {
                if self.image.is_some() {
                    let exact = self.view.zoom >= 1.0;
                    ui.label(if exact { small("EXACT") } else { quiet("REDUCED") })
                        .on_hover_text("EXACT shows data pixels one to one or larger. REDUCED averages them to fit.");
                    ui.label(quiet(format!("{:.0}%", self.view.zoom * 100.0)));
                }
                let ctx = ui.ctx().clone();
                if ui.button("1:1").clicked() {
                    self.run(&ctx, Cmd::Actual);
                }
                if ui.button("FIT").clicked() {
                    self.run(&ctx, Cmd::Fit);
                }
                if toggle(ui, self.aoi, "AOI").clicked() {
                    self.aoi ^= true;
                }
                ui.add_enabled(false, egui::Button::new("A/B"));
            });
        });
    }

    fn stretch_strip(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            badge(ui, "VIEW STRETCH", WARN);
            let before = self.stretch.mode;
            egui::ComboBox::from_id_salt("mode")
                .width(150.0)
                .selected_text(if before == Mode::Linear { "LINEAR" } else { "AUTOSTRETCH" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.stretch.mode, Mode::Linear, "LINEAR");
                    ui.selectable_value(&mut self.stretch.mode, Mode::Autostretch, "AUTOSTRETCH");
                });
            let mut changed = self.stretch.mode != before;
            if let (true, Some(img)) = (changed, &self.image) {
                self.stretch.reset(&img.stats);
            }
            if toggle(ui, self.stretch.linked, "LINKED").clicked() {
                self.stretch.linked ^= true;
                changed = true;
            }
            let top = self.image.as_ref().map_or(1.0, |i| i.stats.iter().fold(1.0f32, |a, s| a.max(s.max)));
            let wide = (ui.available_width() - 160.0).max(140.0);
            ui.allocate_ui(vec2(wide, 40.0), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spacing_mut().slider_width = wide - 92.0;
                    ui.spacing_mut().button_padding = vec2(4.0, 1.0);
                    for (name, value) in [("LO", &mut self.stretch.lo), ("HI", &mut self.stretch.hi)] {
                        ui.horizontal(|ui| {
                            ui.label(quiet(name));
                            let a = ui.add(egui::Slider::new(value, 0.0..=top).show_value(false));
                            let number = egui::DragValue::new(value).range(0.0..=top).speed(0.0002).fixed_decimals(4);
                            let b = ui.add(number);
                            changed |= a.changed() || b.changed();
                        });
                    }
                });
            });
            if changed {
                self.changed_at = Some(self.frame_start);
            }
            ui.add_enabled(false, egui::Button::new("APPLY AS NODE"));
        });
    }

    fn graph_bar(&mut self, ui: &mut Ui) {
        header(ui, "IMAGE GRAPH", |ui| {
            ui.label(quiet("/obj/m42"));
            ui.with_layout(rtl(), |ui| {
                let g = &mut self.graph;
                let mid = vec2(ui.max_rect().width() * 0.5, 150.0);
                if ui.button("1:1").clicked() {
                    g.zoom_about(1.0, mid);
                }
                if toggle(ui, g.fit, "FIT").clicked() {
                    g.fit = true;
                }
                if ui.button("+").clicked() {
                    g.zoom_about((g.zoom * 10.0).round() / 10.0 + 0.1, mid);
                }
                ui.label(small(format!("{:3.0}%", g.zoom * 100.0)));
                if ui.button("−").clicked() {
                    g.zoom_about((g.zoom * 10.0).round() / 10.0 - 0.1, mid);
                }
                if ui.available_width() > 640.0 {
                    // Right to left, so listed in reverse.
                    legend(ui, Glyph::Diamond, ANALYSIS, "DATA");
                    legend(ui, Glyph::Circle, theme::MASK, "MASK");
                    legend(ui, Glyph::Square, TEXT, "IMAGE");
                    ui.label(RichText::new("|").color(BORDER_STRONG));
                    ui.add_space(9.0);
                    legend(ui, Glyph::Open, QUIET, "LIVE OP");
                    legend(ui, Glyph::HalfCircle, theme::MASK, "MASK");
                    legend(ui, Glyph::Diamond, ANALYSIS, "ANALYSIS");
                    legend(ui, Glyph::Square, BUFFER, "BUFFER");
                }
            });
        });
    }
}

/// Label with its first letter underlined, DOS style.
fn hotkey(name: &str) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat { font_id: regular(14.0), color: TEXT, ..Default::default() };
    let first = egui::TextFormat { underline: Stroke::new(1.0, TEXT), ..format.clone() };
    job.append(&name[..1], 0.0, first);
    job.append(&name[1..], 0.0, format);
    job
}

fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(title);
    let mut open = ui.data(|d| d.get_temp(id).unwrap_or(true));
    let frame = Frame::NONE.fill(RAISED).inner_margin(Margin::symmetric(10, 4));
    let bar = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let tri =
                if open { [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)] } else { [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)] };
            let points = tri.map(|(x, y)| r.center() + vec2(x, y)).into();
            ui.painter().add(egui::Shape::convex_polygon(points, QUIET, Stroke::NONE));
            ui.add(egui::Label::new(quiet(title).extra_letter_spacing(1.0)).selectable(false));
        });
    });
    if ui.interact(bar.response.rect, id, Sense::click()).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        Frame::NONE.inner_margin(Margin::symmetric(10, 8)).show(ui, add);
    }
}

/// File tile; returns true when clicked. Thumbnail images come later.
fn thumb(ui: &mut Ui, name: &str, current: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(72.0, 70.0), Sense::click());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let edge = if current || resp.hovered() { TEXT } else { BORDER };
    p.rect(r.with_max_y(r.top() + 48.0), 0.0, CHIP, Stroke::new(1.0, edge), StrokeKind::Inside);
    let text = r.with_min_y(r.top() + 52.0);
    if current {
        p.rect_filled(text, 0.0, TEXT);
    }
    let ink = if current { BG } else { TEXT };
    p.text(text.left_top() + vec2(2.0, 0.0), egui::Align2::LEFT_TOP, name, regular(13.0), ink);
    resp.on_hover_text(name).clicked()
}

/// Static S curve, as on the artboard. The Curves node arrives in M1.
fn curve(ui: &mut Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.6), Sense::hover());
    let p = ui.painter();
    p.rect(r, 0.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    for f in [0.25, 0.5, 0.75] {
        p.vline(r.left() + r.width() * f, r.y_range(), Stroke::new(1.0, CHIP));
        p.hline(r.x_range(), r.top() + r.height() * f, Stroke::new(1.0, CHIP));
    }
    let at = |x: f32| {
        let y = x - 0.07 * (std::f32::consts::TAU * x).sin();
        pos2(r.left() + r.width() * x, r.bottom() - r.height() * y)
    };
    p.line((0..=40).map(|i| at(i as f32 / 40.0)).collect(), Stroke::new(1.5, TEXT));
    for x in [0.25, 0.75] {
        p.rect_filled(egui::Rect::from_center_size(at(x), Vec2::splat(6.0)), 0.0, TEXT);
    }
}

fn histogram(ui: &mut Ui, bins: Option<&[u32]>) {
    let Some(bins) = bins else {
        ui.label(quiet("No image"));
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    // Logarithmic height: linear astro data has nearly every pixel in the first few bins.
    let log = |v: u32| (v as f32 + 1.0).ln();
    let top = log(*bins.iter().max().unwrap_or(&1)).max(1.0);
    let w = r.width() / bins.len() as f32;
    for (i, &v) in bins.iter().enumerate() {
        let [x, next] = [i, i + 1].map(|k| (r.left() + k as f32 * w).round()); // whole pixels, so bars touch
        let bar = egui::Rect::from_min_max(pos2(x, r.bottom() - r.height() * log(v) / top), pos2(next, r.bottom()));
        ui.painter().rect_filled(bar, 0.0, BORDER_STRONG);
    }
}
