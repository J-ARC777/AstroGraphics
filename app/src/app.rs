//! Window layout and application state.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::{egui_wgpu, wgpu};
use egui::{Color32, Frame, Margin, Panel, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::bench::Bench;
use crate::doc::{DEPTHS, Doc, Edit, History, Keys, Kind, NodeId, Ran, Value, sources};
use crate::engine::{Engine, Img, Msg, Status, Summary};
use crate::graph::{Class, Graph, Node, State, Wire};
use crate::image_io::{self, is_image};
use crate::menus::{Cmd, MENUS, SHORTCUTS};
use crate::metrics::{FrameClock, Latency};
use crate::play::{Act, Play};
use crate::props::{self, Ask};
use crate::theme::{self, *};
use crate::viewer::{self, Mode, Stretch, View};
use crate::{Args, win};

pub struct App {
    gpu: egui_wgpu::RenderState,
    gpu_name: String,
    doc: Doc,
    history: History,
    engine: Engine,
    status: Status,
    /// What the viewer shows.
    shown: Option<Arc<Img>>,
    summary: Option<Summary>,
    /// Text in place of the image.
    hint: String,
    /// The last request, to send a new one only when the pixels can differ.
    asked: Option<(NodeId, u64)>,
    /// Viewed node and its files. The view stretch is set again when these change.
    subject: (Option<NodeId>, Vec<PathBuf>),
    restretch: bool,
    errors: HashMap<NodeId, String>,
    /// Key of the pixels each Write node last exported.
    written: HashMap<NodeId, u64>,
    /// The last log line is an edit that the current gesture may still change.
    log_open: bool,
    picked: Option<mpsc::Receiver<(Pick, PathBuf)>>,
    /// The open file and the images next to it.
    folder: (PathBuf, Vec<PathBuf>),
    listing: Option<mpsc::Receiver<Vec<PathBuf>>>,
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
    graph_size: Vec2,
    bench: Option<Bench>,
    play: Option<Play>,
    args: Args,
    frames_shown: u32,
}

/// What a file dialog was opened for.
#[derive(Clone, Copy)]
enum Pick {
    /// Into a given Read node, or wherever it fits best.
    Open(Option<NodeId>),
    Save {
        node: NodeId,
        export: bool,
    },
}

const WELCOME: &str = "Drop a TIFF or FITS image here, or press Ctrl+O";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::apply(&cc.egui_ctx);
        let gpu = cc.wgpu_render_state.clone().expect("started with the wgpu renderer");
        let viewer_gpu = viewer::Gpu::new(&gpu.device, gpu.target_format);
        gpu.renderer.write().callback_resources.insert(viewer_gpu);
        let info = gpu.adapter.get_info();
        let kind = if info.device_type == wgpu::DeviceType::IntegratedGpu { "iGPU" } else { "GPU" };
        let memory = win::memory_gb();
        // A quarter of the memory: the graphics chip shares it with everything else.
        let budget = (memory.map_or(16.0, |m| m.1) / 4.0).clamp(1.0, 8.0) as f64 * (1u64 << 30) as f64;
        let ctx = cc.egui_ctx.clone();
        let wake = Arc::new(move || ctx.request_repaint());
        let mut app = Self {
            engine: Engine::new(gpu.device.clone(), gpu.queue.clone(), budget as u64, wake),
            doc: if args.bench { Doc::fifty() } else { Doc::starter() },
            history: History::default(),
            status: Status::default(),
            shown: None,
            summary: None,
            hint: WELCOME.into(),
            asked: None,
            subject: Default::default(),
            restretch: true,
            errors: HashMap::new(),
            written: HashMap::new(),
            log_open: false,
            folder: Default::default(),
            listing: None,
            gpu_name: format!("{kind} · {}", format!("{:?}", info.backend).to_uppercase()),
            latency: Latency::new(gpu.device.clone(), cc.egui_ctx.clone()),
            gpu,
            picked: None,
            view: View { zoom: 1.0, center: Vec2::ZERO, fit: true },
            stretch: Stretch { mode: Mode::Autostretch, linked: true, lo: 0.0, hi: 1.0, stats: vec![] },
            graph: Graph::new(Some(1)),
            changed_at: None,
            frame_start: Instant::now(),
            clock: FrameClock::default(),
            memory,
            memory_at: Instant::now(),
            log: vec![],
            show: [true; 3],
            graph_size: Vec2::ZERO,
            bench: args.bench.then(Bench::new),
            play: args.play.as_ref().map(|p| Play::new(&std::fs::read_to_string(p).expect("no script"))),
            args,
            frames_shown: 0,
        };
        app.log(format!("gpu   {} ({:?}, driver {})", info.name, info.backend, info.driver_info), TEXT);
        if let Some(f) = app.args.file.clone() {
            app.open(&cc.egui_ctx, None, f);
        }
        app
    }

    fn log(&mut self, text: String, color: Color32) {
        self.log_open = false;
        self.log.push((win::clock(), text, color));
        if self.log.len() > 2000 {
            self.log.drain(..500);
        }
    }

    /// Runs a graph command. Everything that changes the graph goes through here.
    /// False if it was refused.
    fn edit(&mut self, edit: Edit) -> bool {
        let added = matches!(edit, Edit::Add { .. } | Edit::Duplicate(_));
        match self.history.run(&mut self.doc, edit) {
            Ok(Ran::New(text)) => {
                self.log(format!("> {text}"), TEXT);
                self.log_open = true;
            }
            Ok(Ran::Joined(text)) => match self.log.last_mut().filter(|_| self.log_open) {
                Some(line) => line.1 = format!("> {text}"),
                None => self.log(format!("> {text}"), TEXT),
            },
            Ok(Ran::Nothing) => return true,
            Err(e) => {
                self.log(format!("error {e}"), ERROR);
                return false;
            }
        }
        if added {
            self.graph.selected = self.doc.last_added();
        }
        true
    }

    /// Puts a file into a Read node: the given one, the one that feeds the selected or viewed node,
    /// any other, or a new one.
    fn open(&mut self, ctx: &egui::Context, node: Option<NodeId>, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        let near = |id: Option<NodeId>| id.and_then(|i| self.doc.read_of(i));
        let any = || self.doc.nodes.iter().find(|(_, n)| n.kind == Kind::Read).map(|(i, _)| *i);
        let node = node.or_else(|| near(self.graph.selected)).or_else(|| near(self.doc.viewed)).or_else(any);
        let id = node.or_else(|| {
            self.edit(Edit::Add { kind: Kind::Read, pos: self.graph.center(self.graph_size) });
            self.doc.last_added()
        });
        let Some(id) = id else { return };
        self.history.end_gesture();
        self.edit(Edit::Set { id, param: 0, value: Value::Path(path.clone()) });
        if self.doc.viewed.is_none() {
            self.edit(Edit::View(id));
        }
        // List the folder elsewhere: a network drive can take its time.
        let (tx, rx) = mpsc::channel();
        let (p, ctx) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(image_io::list_folder(&p));
            ctx.request_repaint();
        });
        self.folder.0 = path;
        self.listing = Some(rx);
    }

    fn pick_file(&mut self, ctx: &egui::Context, pick: Pick) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let both: Vec<&str> = image_io::TIFF.iter().chain(image_io::FITS).copied().collect();
            let dialog = rfd::FileDialog::new();
            let path = match pick {
                Pick::Open(_) => dialog.add_filter("TIFF and FITS images", &both).pick_file(),
                Pick::Save { .. } => dialog
                    .add_filter("TIFF image", image_io::TIFF)
                    .add_filter("FITS image", image_io::FITS)
                    .set_file_name("output.tif")
                    .save_file(),
            };
            if let Some(p) = path {
                let _ = tx.send((pick, p));
                ctx.request_repaint();
            }
        });
        self.picked = Some(rx);
    }

    fn export(&mut self, ctx: &egui::Context, node: NodeId) {
        if self.doc.nodes[&node].path().as_os_str().is_empty() {
            return self.pick_file(ctx, Pick::Save { node, export: true });
        }
        self.errors.remove(&node);
        self.log(format!("> export {}", self.doc.nodes[&node].name.to_lowercase()), TEXT);
        self.engine.export(Arc::new(self.doc.clone()), node);
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        self.history.end_gesture();
        let selected = self.graph.selected;
        match cmd {
            Cmd::Open => self.pick_file(ctx, Pick::Open(None)),
            Cmd::Export => {
                let write = |id: &NodeId| self.doc.nodes.get(id).is_some_and(|n| n.kind == Kind::Write);
                match selected.filter(write).or_else(|| self.doc.nodes.keys().copied().find(write)) {
                    Some(id) => self.export(ctx, id),
                    None => self.log("error the graph has no Write node".into(), ERROR),
                }
            }
            Cmd::Undo => {
                if let Some(text) = self.history.undo(&mut self.doc) {
                    self.log(format!("> undo ({text})"), TEXT);
                }
            }
            Cmd::Redo => {
                if let Some(text) = self.history.redo(&mut self.doc) {
                    self.log(format!("> redo ({text})"), TEXT);
                }
            }
            Cmd::Duplicate => selected.into_iter().for_each(|id| _ = self.edit(Edit::Duplicate(id))),
            Cmd::Delete => selected.into_iter().for_each(|id| _ = self.edit(Edit::Delete(id))),
            Cmd::Add(kind) => {
                self.edit(Edit::Add { kind, pos: self.graph.center(self.graph_size) });
            }
            Cmd::Cook => self.asked = None, // also notices files that changed on disk
            Cmd::Cancel => self.engine.cancel(),
            Cmd::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::Linked => {
                self.stretch.linked ^= true;
                self.changed_at = Some(self.frame_start);
            }
            Cmd::ZoomIn => self.view.set_zoom(self.view.zoom * 1.25, Vec2::ZERO),
            Cmd::ZoomOut => self.view.set_zoom(self.view.zoom / 1.25, Vec2::ZERO),
            Cmd::Fit => self.view.fit = true,
            Cmd::Actual => self.view.set_zoom(1.0, Vec2::ZERO),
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

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((pick, path)) = self.picked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.picked = None;
            match pick {
                Pick::Open(node) => self.open(ctx, node, path),
                Pick::Save { node, export } => {
                    self.edit(Edit::Set { id: node, param: 0, value: Value::Path(path) });
                    if export && self.doc.nodes.contains_key(&node) {
                        self.export(ctx, node);
                    }
                }
            }
        }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
            if is_image(&p) {
                self.open(ctx, None, p);
            } else {
                self.log(format!("error {}: only TIFF and FITS load for now", p.display()), ERROR);
            }
        }
        if let Some(files) = self.listing.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.folder.1, self.listing) = (files, None);
        }
        while let Some(m) = self.engine.poll() {
            self.receive(m);
        }
        self.status = self.engine.status();
    }

    fn receive(&mut self, m: Msg) {
        match m {
            // An answer to a request that no longer stands.
            Msg::Image { .. } | Msg::Summary(_) if self.asked.is_none() => {}
            Msg::Image { img, at, summary } => {
                if let Some(v) = self.gpu.renderer.write().callback_resources.get_mut::<viewer::Gpu>() {
                    v.set_image(&self.gpu.device, &img.view);
                }
                if self.shown.as_ref().is_none_or(|s| s.full != img.full) {
                    let [w, h] = img.full;
                    self.log(format!("image {w} × {h} × {} · {}", img.channels, img.depth), TEXT);
                    self.view.fit = true;
                }
                self.shown = Some(img);
                self.changed_at = at.or(self.changed_at);
                summary.into_iter().for_each(|s| self.receive(Msg::Summary(s)));
            }
            Msg::Summary(s) => {
                if std::mem::take(&mut self.restretch) {
                    self.stretch.reset(&s.stats);
                }
                self.summary = Some(s);
            }
            Msg::Failed { node, text, export } => {
                let name = self.doc.nodes.get(&node).map_or("node", |n| &n.name).to_owned();
                self.log(format!("error {name}: {text}"), ERROR);
                if !export {
                    (self.shown, self.summary) = (None, None);
                    self.hint = format!("{name}: {text}");
                }
                self.errors.insert(node, text);
            }
            Msg::Cancelled(what) => self.log(format!("{what} cancelled"), WARN),
            Msg::Exported { node, key, path, seconds } => {
                self.written.insert(node, key);
                self.log(format!("write {} · {seconds:.2} s", path.display()), TEXT);
            }
        }
    }

    /// Asks the engine for the viewed node when its pixels can have changed.
    fn request(&mut self) {
        let Some(id) = self.doc.viewed.filter(|id| self.doc.nodes.contains_key(id)) else {
            (self.shown, self.summary, self.asked) = (None, None, None);
            self.hint = "Click V on a node to view it".into();
            return;
        };
        let want = (id, Keys::of(&self.doc, id));
        if self.asked == Some(want) {
            return;
        }
        let files = sources(&self.doc, id);
        self.errors.retain(|n, _| self.doc.nodes.get(n).is_some_and(|n| n.kind == Kind::Write));
        if !files.is_empty() && files.iter().all(|f| f.as_os_str().is_empty()) {
            (self.shown, self.summary, self.asked) = (None, None, None);
            self.hint = WELCOME.into();
            return;
        }
        self.asked = Some(want);
        let subject = (Some(id), files);
        let fresh = self.shown.is_none() || self.subject != subject;
        self.restretch |= self.subject != subject;
        self.subject = subject;
        // Opening a file or another node is no slider move.
        let at = (!fresh).then_some(self.frame_start);
        self.engine.view(Arc::new(self.doc.clone()), id, at, fresh);
    }

    /// Fills the canvas from the graph and the engine's progress.
    fn fill_canvas(&mut self) {
        let index: HashMap<NodeId, usize> = self.doc.nodes.keys().enumerate().map(|(i, id)| (*id, i)).collect();
        let jobs = &self.status.jobs;
        let job = |id| jobs.iter().flatten().find(|j| j.node == id && j.started.elapsed().as_millis() > 250);
        let node = |(&id, n): (&NodeId, &Arc<crate::doc::Node>)| {
            let cooked = self.status.cooked.get(&id);
            let mut detail = n.summary();
            if let Some((ms, _)) = cooked.filter(|_| n.kind != Kind::Write) {
                detail += &format!(" · {ms:.0} ms");
            }
            let mut state = State::Idle;
            if n.kind == Kind::Write && !n.path().as_os_str().is_empty() {
                let current = self.written.get(&id) == Some(&Keys::of(&self.doc, id));
                state = if current { State::Idle } else { State::Stale };
            }
            if let Some(e) = self.errors.get(&id) {
                (state, detail) = (State::Error, e.clone());
            }
            if let Some(j) = job(id) {
                state = State::Running(j.progress);
                detail = format!("RUNNING {:.0}% · {:.1} s", j.progress * 100.0, j.started.elapsed().as_secs_f32());
            }
            if detail.chars().count() > 34 {
                detail = detail.chars().take(33).chain(['…']).collect();
            }
            Node {
                id,
                pos: n.pos,
                name: n.name.clone(),
                detail,
                depth: match n.kind {
                    Kind::Read => cooked.map_or("", |c| c.1),
                    Kind::Write => DEPTHS[n.choice(1)],
                    _ => "32F",
                },
                class: n.kind.class(),
                state,
                inputs: n.sockets(),
                output: n.output(),
                bypass: n.bypass,
                freeze: n.frozen.is_some(),
            }
        };
        let nodes = self.doc.nodes.iter().map(node).collect();
        let wires = self.doc.nodes.iter().flat_map(|(id, n)| {
            let to = index[id];
            let from = n.inputs.iter().enumerate().filter_map(|(k, f)| Some((k, *index.get(&(*f)?)?)));
            from.map(move |(input, from)| Wire { from, to, input })
        });
        self.graph.wires = wires.collect();
        self.graph.nodes = nodes;
        self.graph.viewed = self.doc.viewed;
        self.graph.selected = self.graph.selected.filter(|id| self.doc.nodes.contains_key(id));
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        for &(m, k, cmd) in SHORTCUTS {
            if ctx.input_mut(|i| i.consume_key(m, k)) {
                self.run(ctx, cmd);
            }
        }
    }

    fn run_bench(&mut self, ctx: &egui::Context, dt: Option<f32>, cpu: Option<f32>) {
        let Some(bench) = &mut self.bench else { return };
        let step = bench.step(ctx, self.shown.is_some() && self.status.jobs[0].is_none(), &self.latency, dt, cpu);
        if let Some((v, at)) = step.slider {
            self.stretch.lo = v * 0.01;
            self.changed_at = Some(at);
        }
        if let Some((v, at)) = step.param {
            self.frame_start = at;
            self.edit(Edit::Set { id: 1, param: 0, value: Value::Float(v) });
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
        if self.args.file.is_none() || !self.restretch && self.status.jobs[0].is_none() {
            self.frames_shown += 1;
        }
        if self.frames_shown != 20 {
            return;
        }
        save_screen(ctx, path, true);
    }

    /// `--play script`: see the module.
    fn run_play(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(play) = &mut self.play else { return };
        ctx.request_repaint();
        // The real mouse must not disturb the script.
        raw.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone));
        raw.focused = true;
        match play.next(self.status.jobs.iter().all(|j| j.is_none()) && self.status.exports_waiting == 0) {
            Ok(Some(Act::Input(events))) => raw.events.extend(events),
            Ok(Some(Act::Shot(path))) => save_screen(ctx, path, false),
            Ok(_) => {}
            Err(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
}

fn save_screen(ctx: &egui::Context, path: PathBuf, close: bool) {
    let done = ctx.clone();
    ctx.request_screenshot(move |img| {
        let rgb: Vec<u8> = img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
        let [w, h] = img.resolution().map(|v| v as u32);
        let file = std::fs::File::create(path).expect("could not create the screenshot");
        tiff::encoder::TiffEncoder::new(file)
            .and_then(|mut e| e.write_image::<tiff::encoder::colortype::RGB8>(w, h, &rgb))
            .expect("could not write the screenshot");
        if close {
            done.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.run_play(ctx, raw);
        self.frame_start = Instant::now();
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dt = self.clock.tick();
        self.changed_at = None;
        if !ctx.input(|i| i.pointer.any_down()) && !self.args.bench {
            self.history.end_gesture();
        }
        self.poll(&ctx);
        self.shortcuts(&ctx);
        self.run_bench(&ctx, dt, frame.info().cpu_usage.map(|s| s * 1e3));
        self.run_screenshot(&ctx);
        self.request();
        self.fill_canvas();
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
                    self.graph_size = ui.available_size();
                    let edits = self.graph.ui(ui);
                    self.run_edits(ui.ctx(), edits);
                },
            );
            Panel::bottom("stretch")
                .frame(plain(PANEL).inner_margin(Margin::symmetric(10, 6)))
                .show(ui, |ui| self.stretch_strip(ui));
            egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                let image = self.shown.as_deref().ok_or(self.hint.as_str());
                viewer::ui(ui, &mut self.view, image, &self.stretch, self.changed_at, &self.latency);
            });
        });
    }
}

impl App {
    /// Edits made while drawing. The request goes out at once; the image follows in a later frame.
    fn run_edits(&mut self, ctx: &egui::Context, edits: Vec<Edit>) {
        if edits.is_empty() {
            return;
        }
        let _ = edits.into_iter().all(|e| self.edit(e)); // stops at the first refusal
        self.request();
        ctx.request_repaint();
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
                        let [undo, redo] = self.history.can();
                        let ready = match cmd {
                            Some(Cmd::Undo) => undo,
                            Some(Cmd::Redo) => redo,
                            Some(Cmd::Delete | Cmd::Duplicate) => self.graph.selected.is_some(),
                            c => c.is_some(),
                        };
                        if ui.add_enabled(ready, item).clicked()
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
                let name = self.folder.0.file_name().map(|n| n.to_string_lossy().into_owned());
                ui.label(quiet(name.unwrap_or("untitled".into())));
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
            let (used, budget) = self.engine.memory();
            ui.label(quiet(format!("CACHE {:.1}/{:.0} GB", used as f32 / 1e9, budget as f32 / 1e9)));
            let fps = self.clock.fps().map_or("IDLE".into(), |f| format!("{f:.0} FPS"));
            let ms = self.latency.recent().map_or("– ms".into(), |m| format!("{m:.1} ms"));
            ui.label(small(format!("{fps} · SLIDER {ms}"))).on_hover_text(
                "Frame rate while drawing, and the median time from a slider move to the finished GPU frame that shows it.\n\
                 Display scan-out is not included.",
            );
            let jobs = self.status.jobs[0].is_some() as usize + self.status.exports_waiting;
            ui.label(quiet(format!("JOBS {jobs}")).color(if jobs > 0 { FOCUS } else { QUIET }));
            ui.with_layout(rtl(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let hints =
                    [("F4", "CONSOLE"), ("F3", "PROPERTIES"), ("F", "FIT"), ("CTRL+Z", "UNDO"), ("CTRL+O", "OPEN")];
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
            // Short cooks come and go with every slider move; showing them would only flicker.
            let long = |j: &&crate::engine::Job| j.verb == "write" || j.started.elapsed().as_millis() > 250;
            let Some(job) = self.status.jobs.iter().rev().flatten().find(long) else {
                ui.label(quiet("IDLE"));
                return;
            };
            let f = job.progress;
            let name = self.doc.nodes.get(&job.node).map_or("", |n| &n.name);
            ui.label(small(format!("{} {name} · RUNNING", job.verb)).color(FOCUS));
            ui.with_layout(rtl(), |ui| {
                if ui.button("CANCEL").clicked() {
                    self.engine.cancel();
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
            let (current, files) = &self.folder;
            let Some(dir) = current.parent() else {
                ui.label(quiet("No folder open"));
                return;
            };
            ui.add(egui::Label::new(quiet(dir.display().to_string())).truncate());
            egui::ScrollArea::vertical().max_height(ui.available_height() * 0.6).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 10.0);
                    for path in files {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        if thumb(ui, &name, path == current) {
                            open = Some(path.clone());
                        }
                    }
                });
            });
        });
        section(ui, "CACHED / MERGED", |ui| {
            ui.label(quiet("Merged results arrive in M3"));
        });
        if let Some(p) = open {
            self.open(ui.ctx(), None, p);
        }
    }

    fn properties(&mut self, ui: &mut Ui) {
        header(ui, "PROPERTIES", |_| ());
        let (mut edits, mut ask) = (vec![], None);
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let Some((id, node)) = self.graph.selected.and_then(|i| Some((i, self.doc.nodes.get(&i)?))) else {
                ui.label(quiet("Select a node"));
                return;
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(&node.name).font(semibold(17.0)));
                ui.label(quiet(if node.kind.class() == Class::Buffer { "BUFFER / I/O" } else { "PIXEL OP" }));
            });
            if let Some(e) = self.errors.get(&id) {
                ui.label(small(e).color(ERROR));
            }
            ui.horizontal(|ui| {
                let flags = [
                    (self.doc.viewed == Some(id), "VIEW", Edit::View(id), true),
                    (node.bypass, "BYPASS", Edit::Bypass(id), !matches!(node.kind, Kind::Read | Kind::Write)),
                    (node.frozen.is_some(), "FREEZE", Edit::Freeze(id), node.kind != Kind::Write),
                ];
                for (on, label, edit, possible) in flags {
                    if ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner.clicked() {
                        edits.push(edit);
                    }
                }
            });
            if node.frozen.is_some() {
                ui.label(quiet("Frozen: changes here and upstream wait until you unfreeze it."));
            }
            ask = props::params(ui, &self.doc, id, &mut edits);
            ui.separator();
            ui.label(quiet("SCOPE · HISTOGRAM OF THE VIEWED NODE (DATA, LOG)"));
            props::histogram(ui, self.summary.as_ref().map(|s| s.histogram.as_slice()));
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(10).show(ui, body));
        let ctx = ui.ctx().clone();
        self.run_edits(&ctx, edits);
        match ask {
            Some(Ask::Open(id)) => self.pick_file(&ctx, Pick::Open(Some(id))),
            Some(Ask::Save(node)) => self.pick_file(&ctx, Pick::Save { node, export: false }),
            Some(Ask::Export(id)) => self.export(&ctx, id),
            None => {}
        }
    }

    fn viewer_bar(&mut self, ui: &mut Ui) {
        header(ui, "VIEWER", |ui| {
            let out = self.doc.viewed.and_then(|i| self.doc.nodes.get(&i)).map_or("none", |n| &n.name);
            ui.label(quiet(format!("OUT: {out}")));
            ui.with_layout(rtl(), |ui| {
                if let Some(img) = &self.shown {
                    let label = match (img.reduced > 0, self.view.zoom >= 1.0) {
                        (true, _) => quiet("PREVIEW").color(WARN),
                        (_, true) => small("EXACT"),
                        _ => quiet("REDUCED"),
                    };
                    ui.label(label).on_hover_text(
                        "EXACT shows data pixels one to one or larger. REDUCED averages them to fit.\n\
                         PREVIEW is a quick cook at lower resolution; the full one follows at once.",
                    );
                    ui.label(quiet(format!("{:.0}%", self.view.zoom * 100.0)));
                }
                let ctx = ui.ctx().clone();
                if ui.button("1:1").clicked() {
                    self.run(&ctx, Cmd::Actual);
                }
                if ui.button("FIT").clicked() {
                    self.run(&ctx, Cmd::Fit);
                }
                ui.add_enabled(false, egui::Button::new("AOI"));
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
            if let (true, Some(s)) = (changed, &self.summary) {
                self.stretch.reset(&s.stats);
            }
            if toggle(ui, self.stretch.linked, "LINKED").clicked() {
                self.stretch.linked ^= true;
                changed = true;
            }
            let top = self.summary.as_ref().map_or(1.0, |i| i.stats.iter().fold(1.0f32, |a, s| a.max(s.max)));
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
