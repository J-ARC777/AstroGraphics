//! Window layout and application state.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::{egui_wgpu, wgpu};
use egui::{
    Color32, Frame, Key, Margin, Modifiers, Panel, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::Args;
use crate::application::bench::Bench;
use crate::application::cli::{self, Line};
use crate::application::engine::stars::Stars;
use crate::application::engine::{Engine, Gate, Img, Look, Msg, Status, Summary, Tool, fair_budget};
use crate::application::graph::doc::{DEPTHS, Doc, Edit, History, Keys, Kind, NodeId, Ran, Value, sources};
use crate::application::graph::expr::{self, Program};
use crate::application::graph::merge::Places;
use crate::application::graph::project::{self, is_project};
use crate::application::io::image_io::{self, is_image};
use crate::application::menus::{Cmd, MENUS, NODES, SHORTCUTS};
use crate::application::metrics::{FrameClock, Latency};
use crate::application::play::{Act, Play};
use crate::application::settings::{Settings, USUAL_SCALE};
use crate::application::ui::graph_view::{Class, Graph, Node, State, Ty, Wire, kinds_menu};
use crate::application::ui::plots::{self, Behind};
use crate::application::ui::props::{self, Ask};
use crate::application::ui::search::{Did, Search};
use crate::application::ui::theme::{self, *};
use crate::application::ui::viewer::{self, Compare, Layout, Mode, Stretch, View};
use crate::application::win;

pub struct App {
    gpu: egui_wgpu::RenderState,
    gpu_name: String,
    /// The main graph, with everything in it.
    doc: Doc,
    /// The subgraphs one is in: numbers from the main graph inwards.
    path: Vec<NodeId>,
    /// The graph on the canvas: a copy of the one at `path`.
    level: Doc,
    live: Live,
    settings: Settings,
    sizes: Sizes,
    history: History,
    engine: Engine,
    gate: Arc<Gate>,
    /// Window size of the last frame, in pixels.
    size: [u32; 2],
    status: Status,
    /// What the viewer shows.
    shown: Option<Arc<Img>>,
    /// Newer than `shown`, but done only where the viewer looks.
    part: Option<viewer::Part>,
    /// What it is compared with.
    reference: Option<Arc<Img>>,
    stars: Option<Arc<Stars>>,
    layout: Layout,
    /// Split used when A/B is turned on.
    split: Compare,
    /// The reference node for A/B. None is the source.
    against: Option<NodeId>,
    summary: Option<Summary>,
    /// About the input of the selected node, and the key that was asked for last.
    behind: Option<Behind>,
    plotted: Option<u64>,
    plotting: bool,
    ctx: egui::Context,
    /// Text in place of the image.
    hint: String,
    /// The last request, to send a new one only when the pixels can differ.
    asked: Option<Want>,
    /// Answers to requests before this one are about another image.
    since: u64,
    /// The last request, until its full image, its failure or a cancel arrives.
    waiting: Option<u64>,
    /// What was in sight at that request.
    looked: Option<Look>,
    /// Viewed node and its files. The view stretch is set again when these change.
    subject: (Option<NodeId>, Vec<PathBuf>),
    restretch: bool,
    /// What went wrong, and whether it was in an export or a StarNet run. Those stay until the next try.
    errors: HashMap<Vec<NodeId>, (String, bool)>,
    /// Key of the pixels each Write node last exported.
    written: HashMap<NodeId, u64>,
    /// The last log line is an edit that the current gesture may still change.
    log_open: bool,
    /// Results of dialogs and file work on other threads, and how many are open.
    done: (mpsc::Sender<Done>, mpsc::Receiver<Done>),
    busy: usize,
    /// When `--play` last found nothing running.
    idle_at: Instant,
    /// The open file and the images next to it.
    folder: (PathBuf, Vec<PathBuf>),
    /// The project file, and the graph as it was last saved or opened.
    project: Option<PathBuf>,
    saved: Doc,
    /// Waits for an answer about unsaved changes.
    asking: Option<Leave>,
    /// Goes on once the project is saved.
    after_save: Option<Leave>,
    quitting: bool,
    search: Option<Search>,
    tab: bool,
    cli: Cli,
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
    graph_rect: Rect,
    bench: Option<Bench>,
    play: Option<Play>,
    args: Args,
    frames_shown: u32,
}

/// What follows from the graph. Made again after every change.
#[derive(Default)]
struct Live {
    /// The graph as the engine gets it for exports.
    flat: Arc<Doc>,
    /// The same for the viewer. It differs inside a merged or bypassed subgraph, which is live as long as
    /// somebody looks into it.
    seen: Arc<Doc>,
    /// Where the nodes of `seen` come from.
    places: Places,
    /// Paths of merged nodes whose input changed.
    stale: HashSet<Vec<NodeId>>,
}

fn join(path: &[NodeId], id: NodeId) -> Vec<NodeId> {
    path.iter().copied().chain([id]).collect()
}

/// What a file dialog was opened for.
#[derive(Clone)]
enum Pick {
    /// Into a Read File node, given by its path, or as a subgraph of its own.
    Open(Option<Vec<NodeId>>),
    Save {
        node: NodeId,
        export: bool,
    },
    Project,
    SaveProject,
    /// The StarNet program; then runs a node.
    StarNet(Option<Vec<NodeId>>),
}

/// What other threads report back.
enum Done {
    Picked(Pick, PathBuf),
    Dismissed,
    Listed(Vec<PathBuf>),
    Saved(PathBuf, Doc),
    Loaded(PathBuf, Doc),
    Failed(String),
}

/// Things that drop the current graph.
#[derive(Clone)]
enum Leave {
    New,
    Open(Option<PathBuf>),
    Exit,
}

/// A node, its key, and the same for its reference.
type Want = (NodeId, u64, Option<(NodeId, u64)>);

/// The command prompt.
#[derive(Default)]
struct Cli {
    text: String,
    past: Vec<String>,
    /// How far back in `past` the prompt is.
    back: usize,
    focus: bool,
}

const WELCOME: &str = "Drop a TIFF or FITS image here, or press Ctrl+O. It gets a subgraph of its own";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut args: Args) -> Self {
        theme::apply(&cc.egui_ctx);
        let settings = Settings::load();
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false); // it has commands of its own, and is remembered
        cc.egui_ctx.set_zoom_factor(args.scale.unwrap_or(settings.scale));
        let gpu = cc.wgpu_render_state.clone().expect("started with the wgpu renderer");
        let viewer_gpu = viewer::Gpu::new(&gpu.device, gpu.target_format);
        gpu.renderer.write().callback_resources.insert(viewer_gpu);
        let info = gpu.adapter.get_info();
        let kind = if info.device_type == wgpu::DeviceType::IntegratedGpu { "iGPU" } else { "GPU" };
        let memory = win::memory_gb();
        let budget = fair_budget(memory, 0, info.device_type == wgpu::DeviceType::IntegratedGpu);
        use wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
        let window = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let gate = Arc::new(Gate::new(window));
        let held = gate.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            // The gate makes this rare. The surface stays as it was, and egui tries again.
            if e.to_string().contains("before reconfiguring the Surface") {
                held.hold();
            } else {
                panic!("{e}");
            }
        }));
        let ctx = cc.egui_ctx.clone();
        let wake = Arc::new(move || ctx.request_repaint());
        let mut app = Self {
            engine: Engine::new(gpu.device.clone(), gpu.queue.clone(), budget, wake, gate.clone()),
            gate,
            size: [0; 2],
            doc: match args.nodes {
                _ if !args.bench => Doc::blank(),
                Some(n) => Doc::long(n),
                None => Doc::fifty(),
            },
            path: vec![],
            level: Doc::default(),
            live: Live::default(),
            settings,
            sizes: Sizes::default(),
            history: History::default(),
            status: Status::default(),
            shown: None,
            part: None,
            reference: None,
            stars: None,
            layout: Layout::default(),
            split: Compare::Wipe,
            against: None,
            summary: None,
            behind: None,
            plotted: None,
            plotting: false,
            ctx: cc.egui_ctx.clone(),
            hint: WELCOME.into(),
            asked: None,
            since: 0,
            waiting: None,
            looked: None,
            subject: Default::default(),
            restretch: true,
            errors: HashMap::new(),
            written: HashMap::new(),
            log_open: false,
            folder: Default::default(),
            project: None,
            saved: Doc::default(),
            asking: None,
            after_save: None,
            quitting: false,
            search: None,
            tab: false,
            cli: Cli::default(),
            gpu_name: format!("{kind} · {}", format!("{:?}", info.backend).to_uppercase()),
            latency: Latency::new(gpu.device.clone(), cc.egui_ctx.clone()),
            gpu,
            done: mpsc::channel(),
            busy: 0,
            idle_at: Instant::now(),
            view: View::start(),
            stretch: Stretch::start(),
            graph: Graph::new(args.bench.then_some(1)),
            changed_at: None,
            frame_start: Instant::now(),
            clock: FrameClock::default(),
            memory,
            memory_at: Instant::now(),
            log: vec![],
            show: [true; 3],
            graph_rect: Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 300.0)),
            bench: args.bench.then(Bench::new),
            play: (!args.play.is_empty()).then(|| Play::load(&args.play.remove(0))),
            args,
            frames_shown: 0,
        };
        app.log(format!("gpu   {} ({:?}, driver {})", info.name, info.backend, info.driver_info), TEXT);
        app.saved = app.doc.clone();
        app.refresh();
        match app.args.file.clone() {
            // The benchmark graphs have their own Read File node.
            Some(f) if app.args.bench => app.open(&cc.egui_ctx, Some(vec![0]), f),
            Some(f) => app.open_any(&cc.egui_ctx, f),
            None => {}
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

    /// Call after the graph changed.
    fn refresh(&mut self) {
        // An undo can take away the subgraph that is open.
        while self.doc.level(&self.path).is_none() {
            self.path.pop();
        }
        self.level = self.doc.level(&self.path).unwrap().clone();
        // Inside, the output shows until somebody views another node.
        self.level.viewed = self.level.viewed.or(self.doc.group_at(&self.path).map(|g| g.out));
        let (flat, mut places) = self.doc.flat();
        let flat = Arc::new(flat);
        let mut stale = self.doc.stale();
        let mut seen = flat.clone();
        let shut = |n| {
            let (id, above) = self.path[..n].split_last().unwrap();
            let node = &self.doc.level(above).unwrap().nodes[id];
            !node.is_live_group()
        };
        if (1..=self.path.len()).any(shut) {
            let open = self.doc.opened(&self.path);
            stale.extend(open.stale());
            let (doc, all) = open.flat();
            (seen, places) = (Arc::new(doc), all);
        }
        self.live = Live { flat, seen, places, stale };
    }

    /// The number in the flat graph of a node on the canvas.
    fn flat_id(&self, id: NodeId) -> NodeId {
        self.live.places.at.get(&join(&self.path, id)).copied().unwrap_or(id)
    }

    /// The node on the canvas that a node of the flat graph is, or is in.
    fn here(&self, flat: NodeId) -> Option<NodeId> {
        self.live.places.place.get(&flat)?.strip_prefix(self.path.as_slice())?.first().copied()
    }

    /// Shows another level of the graph.
    fn go(&mut self, path: Vec<NodeId>, select: Option<NodeId>) {
        self.history.end_gesture();
        self.path = path;
        self.refresh();
        self.graph.select(select.or(self.level.viewed));
        self.graph.fit = true;
        (self.against, self.search) = (None, None);
    }

    /// Opens a subgraph on the canvas.
    fn enter(&mut self, id: NodeId) {
        if self.level.nodes.get(&id).is_some_and(|n| n.group.is_some()) {
            self.go(join(&self.path, id), None);
        } else {
            self.log("error select a subgraph to open it".into(), ERROR);
        }
    }

    /// Goes back out of a subgraph.
    fn leave_level(&mut self) {
        if let Some((id, above)) = self.path.split_last() {
            self.go(above.to_vec(), Some(*id));
        }
    }

    /// Runs a graph command at the level that is open. False if it was refused.
    fn edit(&mut self, edit: Edit) -> bool {
        self.edit_at(self.path.clone(), edit)
    }

    /// Everything that changes the graph goes through here.
    fn edit_at(&mut self, path: Vec<NodeId>, edit: Edit) -> bool {
        use Edit::*;
        let path = if matches!(edit, Import(_)) { vec![] } else { path };
        let here = path == self.path;
        let added = here
            && matches!(edit, Add { .. } | Insert { .. } | Stretch { .. } | Duplicate(_) | Merge { .. } | Import(_));
        // The contents of a subgraph are selected when they come out.
        let unpack = here && matches!(edit, Unpack(_));
        let before: Option<Vec<NodeId>> = unpack.then(|| self.level.nodes.keys().copied().collect());
        match self.history.run_at(&mut self.doc, &path, edit) {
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
        self.refresh();
        if added {
            self.graph.select(self.level.last_added());
        }
        if let Some(before) = before {
            let new: Vec<_> = self.level.nodes.keys().copied().filter(|i| !before.contains(i)).collect();
            if !new.is_empty() {
                self.graph.select_all(new);
            }
        }
        true
    }

    /// Runs `work` on another thread; the result comes back through `poll`.
    fn background(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
        let (tx, ctx) = (self.done.0.clone(), ctx.clone());
        self.busy += 1;
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    /// A project or an image.
    fn open_any(&mut self, ctx: &egui::Context, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if is_project(&path) {
            self.leave(ctx, Leave::Open(Some(path)));
        } else if is_image(&path) {
            self.open(ctx, None, path);
        } else {
            self.log(format!("error {}: only projects, TIFF and FITS open for now", path.display()), ERROR);
        }
    }

    fn dirty(&self) -> bool {
        !self.doc.same_nodes(&self.saved)
    }

    /// Leaves the current graph, after asking about unsaved changes.
    fn leave(&mut self, ctx: &egui::Context, to: Leave) {
        if self.dirty() {
            self.asking = Some(to);
        } else {
            self.leave_now(ctx, to);
        }
        ctx.request_repaint();
    }

    fn leave_now(&mut self, ctx: &egui::Context, to: Leave) {
        match to {
            Leave::New => self.set_doc(ctx, Doc::blank(), None),
            Leave::Open(None) => self.pick_file(ctx, Pick::Project),
            Leave::Open(Some(path)) => self.background(ctx, move || match project::load(&path) {
                Ok(doc) => Done::Loaded(path, doc),
                Err(e) => Done::Failed(e),
            }),
            Leave::Exit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Replaces the whole graph. This cannot be undone.
    fn set_doc(&mut self, ctx: &egui::Context, doc: Doc, path: Option<PathBuf>) {
        let name = path.as_ref().map_or("new project".into(), |p| format!("project {}", p.display()));
        self.log(name, TEXT);
        self.engine.forget();
        (self.saved, self.doc, self.project) = (doc.clone(), doc, path);
        self.history = History::default();
        self.path.clear();
        self.refresh();
        (self.shown, self.part, self.reference, self.summary) = (None, None, None, None);
        (self.asked, self.subject, self.restretch) = (None, Default::default(), true);
        self.errors.clear();
        self.written.clear();
        self.graph.select(self.doc.viewed);
        self.graph.fit = true;
        (self.against, self.search) = (None, None);
        let mut reads = self.live.flat.nodes.values().filter(|n| n.kind == Kind::Read).map(|n| n.path().to_path_buf());
        match reads.find(|p| !p.as_os_str().is_empty()) {
            Some(p) => self.list_folder(ctx, p),
            None => self.folder = Default::default(),
        }
    }

    fn save(&mut self, ctx: &egui::Context, path: Option<PathBuf>) {
        let Some(path) = path else { return self.pick_file(ctx, Pick::SaveProject) };
        let path = std::path::absolute(&path).unwrap_or(path);
        let path = if is_project(&path) { path } else { path.with_added_extension(project::EXTENSION) };
        let doc = self.doc.clone();
        self.background(ctx, move || match project::save(&doc, &path) {
            Ok(()) => Done::Saved(path, doc),
            Err(e) => Done::Failed(e),
        });
    }

    /// Puts a file into the given Read File node. Without one, the image gets a subgraph of its own in the
    /// main graph, and that opens. An image that is there already just opens.
    fn open(&mut self, ctx: &egui::Context, node: Option<Vec<NodeId>>, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.history.end_gesture();
        if let Some(node) = node {
            let Some((id, above)) = node.split_last() else { return };
            self.edit_at(above.to_vec(), Edit::Set { id: *id, param: 0, value: Value::Path(path.clone()) });
            if self.path == above && self.level.viewed.is_none() {
                self.edit(Edit::View(*id));
            }
        } else {
            let there = self.doc.find_all(&|n| n.kind == Kind::Read && n.path() == path);
            let inside = there.into_iter().find(|p| p.len() > 1).map(|p| p[..p.len() - 1].to_vec());
            let place = inside.or_else(|| {
                self.edit(Edit::Import(path.clone())).then(|| self.doc.last_added()).flatten().map(|id| vec![id])
            });
            let Some(place) = place else { return };
            self.go(place, None);
        }
        self.list_folder(ctx, path);
    }

    /// On another thread: a network drive can take its time.
    fn list_folder(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.folder.0 = path.clone();
        self.background(ctx, move || Done::Listed(image_io::list_folder(&path)));
    }

    /// Where a node goes when nothing says where.
    fn middle(&self) -> egui::Pos2 {
        self.graph.center(self.graph_rect.size())
    }

    fn pick_file(&mut self, ctx: &egui::Context, pick: Pick) {
        let name = self.project.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        self.background(ctx, move || {
            let both: Vec<&str> = image_io::TIFF.iter().chain(image_io::FITS).copied().collect();
            let dialog = rfd::FileDialog::new();
            let path = match pick {
                Pick::Open(_) => dialog.add_filter("TIFF and FITS images", &both).pick_file(),
                Pick::Save { .. } => dialog
                    .add_filter("TIFF image", image_io::TIFF)
                    .add_filter("FITS image", image_io::FITS)
                    .set_file_name("output.tif")
                    .save_file(),
                Pick::Project => dialog.add_filter("Projects", &[project::EXTENSION]).pick_file(),
                Pick::SaveProject => dialog
                    .add_filter("Projects", &[project::EXTENSION])
                    .set_file_name(name.unwrap_or(format!("untitled.{}", project::EXTENSION)))
                    .save_file(),
                Pick::StarNet(_) => dialog.add_filter("StarNet program", &["exe", "cmd", "bat"]).pick_file(),
            };
            path.map_or(Done::Dismissed, |p| Done::Picked(pick, p))
        });
    }

    fn export(&mut self, ctx: &egui::Context, node: NodeId) {
        if self.doc.nodes[&node].path().as_os_str().is_empty() {
            return self.pick_file(ctx, Pick::Save { node, export: true });
        }
        self.errors.remove(&vec![node]);
        self.log(format!("> export {}", self.doc.nodes[&node].name.to_lowercase()), TEXT);
        self.engine.export(self.live.flat.clone(), node);
    }

    /// Runs the user's StarNet on a node's input.
    fn run_starnet(&mut self, ctx: &egui::Context, id: NodeId) {
        self.run_starnet_at(ctx, &join(&self.path, id));
    }

    fn run_starnet_at(&mut self, ctx: &egui::Context, path: &[NodeId]) {
        let Some((id, above)) = path.split_last() else { return };
        let Some(n) = self.doc.level(above).and_then(|d| d.nodes.get(id)).filter(|n| n.kind == Kind::StarNet) else {
            return self.log("error only StarNet nodes run; use rerun for merged ones".into(), ERROR);
        };
        let name = n.name.clone();
        let Some(program) = self.settings.starnet.clone() else {
            self.log("choose your StarNet command-line program first".into(), WARN);
            return self.pick_file(ctx, Pick::StarNet(Some(path.to_vec())));
        };
        let Some(flat) = self.live.places.at.get(path).copied() else { return };
        if self.status.queue.contains(&flat) {
            return;
        }
        self.errors.remove(path);
        self.log(format!("> starnet {}", crate::application::graph::doc::plain(&name)), TEXT);
        self.log(format!("warn  {name} works at 16 bits: 32F → 16 → 32F"), WARN);
        let tool = Tool { program, results: self.settings.results.clone() };
        self.engine.starnet(self.live.seen.clone(), flat, tool);
        self.status = self.engine.status();
    }

    fn set_starnet(&mut self, program: PathBuf) -> bool {
        let program = std::path::absolute(&program).unwrap_or(program);
        match self.settings.set_starnet(program) {
            Ok(()) => self.log("StarNet program set".into(), TEXT),
            Err(e) => {
                self.log(format!("error {e}"), ERROR);
                return false;
            }
        }
        true
    }

    /// Runs stale merged nodes at every level again, those above others first.
    fn rerun_stale(&mut self, ctx: &egui::Context) {
        let waits = |app: &Self, path: &Vec<NodeId>| {
            let flat = |p: &Vec<NodeId>| app.live.places.at.get(p).copied().unwrap_or(p[0]);
            app.live.stale.iter().any(|s| s != path && app.live.seen.is_upstream(flat(s), flat(path)))
        };
        let node = |app: &Self, path: &Vec<NodeId>| {
            let (id, above) = path.split_last().unwrap();
            app.doc.level(above).unwrap().nodes[id].clone()
        };
        for _ in 0..self.live.flat.nodes.len() {
            let ready = |p: &&Vec<NodeId>| node(self, p).group.is_some() && !waits(self, p);
            let Some(path) = self.live.stale.iter().filter(ready).min().cloned() else { break };
            let (id, above) = path.split_last().unwrap();
            if !self.edit_at(above.to_vec(), Edit::Rerun(*id)) {
                break;
            }
        }
        let mut left: Vec<_> = self.live.stale.iter().cloned().collect();
        left.sort();
        for path in left {
            let n = node(self, &path);
            if n.kind == Kind::StarNet && !waits(self, &path) {
                self.run_starnet_at(ctx, &path);
            } else {
                self.log(format!("warn  {} stays stale: a StarNet run above it comes first", n.name), WARN);
            }
        }
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        self.history.end_gesture();
        let selected = self.graph.selected;
        match cmd {
            Cmd::New => self.leave(ctx, Leave::New),
            Cmd::OpenProject => self.leave(ctx, Leave::Open(None)),
            Cmd::Save => self.save(ctx, self.project.clone()),
            Cmd::SaveAs => self.save(ctx, None),
            Cmd::CommandLine => (self.show[2], self.cli.focus) = (true, true),
            Cmd::AddNode => {
                let pointer = ctx.pointer_latest_pos().filter(|p| self.graph_rect.contains(*p));
                let at = pointer.map_or(self.middle(), |p| self.graph.under(self.graph_rect, p));
                self.search = Some(Search::new(at, pointer.is_none()));
            }
            Cmd::Compare(to) => self.compare(to),
            Cmd::StepBack => self.step(true),
            Cmd::StepForward => self.step(false),
            Cmd::Help => cli::help().into_iter().for_each(|l| self.log(l, QUIET)),
            Cmd::Syntax => expr::syntax().into_iter().for_each(|l| self.log(l, QUIET)),
            Cmd::Open => self.pick_file(ctx, Pick::Open(None)),
            Cmd::Export => {
                let write = |id: &NodeId| self.doc.nodes.get(id).is_some_and(|n| n.kind == Kind::Write);
                match selected
                    .filter(|_| self.path.is_empty())
                    .filter(write)
                    .or_else(|| self.doc.nodes.keys().copied().find(write))
                {
                    Some(id) => self.export(ctx, id),
                    None => self.log("error the graph has no Write node".into(), ERROR),
                }
            }
            Cmd::Undo => {
                if let Some((text, path)) = self.history.undo(&mut self.doc) {
                    self.show_step(path);
                    self.log(format!("> undo ({text})"), TEXT);
                }
            }
            Cmd::Redo => {
                if let Some((text, path)) = self.history.redo(&mut self.doc) {
                    self.show_step(path);
                    self.log(format!("> redo ({text})"), TEXT);
                }
            }
            Cmd::Duplicate => {
                let new = self.graph.selection().into_iter().filter(|id| self.edit(Edit::Duplicate(*id)));
                let new: Vec<_> = new.collect();
                // The copies are the newest nodes.
                self.graph.select_all(self.level.nodes.keys().rev().take(new.len()).copied().collect::<Vec<_>>());
            }
            Cmd::Delete => {
                let all = self.graph.selection();
                match all[..] {
                    [] => {}
                    [id] => _ = self.edit(Edit::Delete(id)),
                    _ => _ = self.edit(Edit::DeleteAll(all)),
                }
            }
            Cmd::Merge | Cmd::Subgraph => {
                self.edit(Edit::Merge { ids: self.graph.selection(), bake: cmd == Cmd::Merge });
            }
            Cmd::Unpack => selected.into_iter().for_each(|id| _ = self.edit(Edit::Unpack(id))),
            Cmd::Thaw => selected.into_iter().for_each(|id| _ = self.edit(Edit::Thaw(id))),
            Cmd::RerunStale => self.rerun_stale(ctx),
            Cmd::SelectAll => self.graph.select_all(self.level.nodes.keys().copied()),
            Cmd::SelectUp | Cmd::SelectDown => {
                let from = self.graph.selection();
                let linked = |i: &NodeId| {
                    from.iter().any(|f| {
                        if cmd == Cmd::SelectUp {
                            self.level.is_upstream(*i, *f)
                        } else {
                            self.level.is_upstream(*f, *i)
                        }
                    })
                };
                self.graph.select_all(self.level.nodes.keys().copied().filter(linked));
            }
            Cmd::ApplyView => {
                if let Some(after) = self.level.viewed.filter(|_| self.shown.is_some()) {
                    if !self.stretch.linked {
                        self.log("warn  the node uses one curve for all channels".into(), WARN);
                    }
                    if self.edit(Edit::Stretch { after, mtf: self.stretch.as_node() }) {
                        // Or the image would be stretched twice.
                        self.stretch.mode = Mode::Linear;
                    }
                }
            }
            Cmd::Add(kind) => {
                self.edit(Edit::Add { kind, pos: self.middle() });
            }
            Cmd::View | Cmd::Bypass | Cmd::Freeze => {
                if let Some(id) = selected {
                    self.edit(match cmd {
                        Cmd::View => Edit::View(id),
                        Cmd::Bypass => Edit::Bypass(id),
                        _ => Edit::Freeze(id),
                    });
                }
            }
            Cmd::Template => selected.into_iter().for_each(|id| self.template(id)),
            Cmd::Into => selected.into_iter().for_each(|id| self.enter(id)),
            Cmd::Up => self.leave_level(),
            Cmd::Arrow(dx, 0) if matches!(self.layout.compare, Compare::Wipe | Compare::Halves) => self.step(dx < 0),
            Cmd::Arrow(dx, dy) => self.graph.walk(dx, dy),
            Cmd::Cook => {
                self.asked = None; // also notices files that changed on disk
                self.refresh();
            }
            Cmd::Cancel => self.engine.cancel(),
            Cmd::Exit => self.leave(ctx, Leave::Exit),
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
                (self.show, self.sizes) = ([true; 3], Sizes::default());
                ctx.data_mut(|d| d.remove_by_type::<egui::containers::panel::PanelState>());
            }
            Cmd::Scale(by) => {
                let now = ctx.zoom_factor();
                let to = if by == 0 { USUAL_SCALE } else { now + by as f32 * 0.05 };
                match self.settings.set_scale(to) {
                    Ok(scale) => {
                        ctx.set_zoom_factor(scale);
                        self.log(format!("interface size {:.0}%", scale * 100.0), TEXT);
                    }
                    Err(e) => self.log(format!("error {e}"), ERROR),
                }
            }
        }
        ctx.request_repaint();
    }

    /// Turns a compare mode on, or off if it is on.
    fn compare(&mut self, to: Compare) {
        let ab = matches!(self.layout.compare, Compare::Wipe | Compare::Halves);
        self.layout.compare = match to {
            Compare::Region if self.layout.compare == to => Compare::Off,
            Compare::Region => {
                self.layout.find_region = true;
                to
            }
            // The A key and button bring back the last split.
            Compare::Wipe if !ab => self.split,
            _ if self.layout.compare == to => Compare::Off,
            _ => {
                self.split = to;
                to
            }
        };
    }

    /// After an undo or redo: goes to the level where it happened, so that it can be seen.
    fn show_step(&mut self, path: Vec<NodeId>) {
        let moved = path != self.path;
        self.path = path;
        self.refresh();
        if moved {
            (self.graph.fit, self.against) = (true, None);
            self.graph.select(self.level.viewed);
        }
    }

    /// Compares the viewed node with this one, or with the source again.
    fn template(&mut self, id: NodeId) {
        if self.against == Some(id) {
            self.against = None;
            return;
        }
        let Some(viewed) = self.level.viewed else { return };
        let files = |id| sources(&self.live.seen, self.flat_id(id));
        let pixels = self.level.nodes.get(&id).and_then(|n| n.output()).is_some_and(|t| t != Ty::Points);
        // Images of different sizes cannot lie on top of each other.
        let shared = files(id).iter().any(|f| files(viewed).contains(f));
        if !pixels || !shared {
            return self.log("error the reference must be an image or mask made from the viewed image".into(), ERROR);
        }
        self.against = Some(id);
        if !matches!(self.layout.compare, Compare::Wipe | Compare::Halves) {
            self.compare(Compare::Wipe);
        }
    }

    /// The nodes A/B can compare the viewed node with, nearest first. The last one is the source.
    fn references(&self) -> Vec<NodeId> {
        self.level.viewed.map_or(vec![], |v| self.level.chain(v).split_off(1))
    }

    /// Moves the reference one node up or down the graph, and around at the ends.
    fn step(&mut self, back: bool) {
        let nodes = self.references();
        if nodes.is_empty() || !matches!(self.layout.compare, Compare::Wipe | Compare::Halves) {
            return;
        }
        let last = nodes.len() - 1;
        let at = self.against.and_then(|a| nodes.iter().position(|n| *n == a)).unwrap_or(last);
        let to = if back { (at + 1) % nodes.len() } else { at.checked_sub(1).unwrap_or(last) };
        self.against = (to < last).then(|| nodes[to]);
    }

    /// The selected node and its input, if it can show a region.
    fn region_nodes(&self) -> Option<(NodeId, NodeId)> {
        let id = self.graph.selected?;
        self.level.nodes.get(&id).filter(|n| n.kind.previews())?;
        Some((id, self.level.before(id)?))
    }

    /// The node to show, and the one to show it against.
    fn target(&self) -> Option<(NodeId, Option<NodeId>)> {
        let viewed = self.level.viewed.filter(|id| self.level.nodes.contains_key(id));
        match self.layout.compare {
            Compare::Off => viewed.map(|v| (v, None)),
            Compare::Region => self.region_nodes().map(|(a, b)| (a, Some(b))).or(viewed.map(|v| (v, None))),
            Compare::Wipe | Compare::Halves => {
                let nodes = self.references();
                let chosen = self.against.filter(|a| self.level.nodes.contains_key(a)).or(nodes.last().copied());
                viewed.map(|v| (v, chosen))
            }
        }
    }

    /// Runs a typed command.
    fn run_line(&mut self, ctx: &egui::Context, text: &str) {
        self.history.end_gesture();
        let line = cli::parse(&self.level, text, self.middle());
        // Graph commands write their own line.
        if !matches!(line, Ok(Line::Edit(_) | Line::Cmd(Cmd::Undo | Cmd::Redo) | Line::Export(_) | Line::Run(_))) {
            self.log(format!("> {text}"), TEXT);
        }
        match line {
            Ok(Line::Edit(e)) => self.run_edits(ctx, vec![e]),
            Ok(Line::Cmd(c)) => self.run(ctx, c),
            Ok(Line::Open(p)) => self.open_any(ctx, p),
            Ok(Line::SaveAs(p)) => self.save(ctx, Some(p)),
            Ok(Line::Export(id)) => self.export_node(ctx, id),
            Ok(Line::Run(id)) => self.run_starnet(ctx, id),
            Ok(Line::Tool(p)) => _ = self.set_starnet(p),
            Ok(Line::Math(text)) => {
                if let Err(e) = Program::parse(&text) {
                    return self.log(format!("error {e}"), ERROR);
                }
                let math = |id: &NodeId| self.level.nodes.get(id).is_some_and(|n| n.kind == Kind::Math);
                let id = self.graph.selected.filter(math).or_else(|| {
                    let after = self.graph.selected.or(self.level.viewed)?;
                    self.edit(Edit::Insert { kind: Kind::Math, after }).then(|| self.level.last_added()).flatten()
                });
                let set = id.map(|id| Edit::Set { id, param: 0, value: Value::Expr(text) });
                self.run_edits(ctx, set.into_iter().collect());
            }
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
        ctx.request_repaint();
    }

    fn export_node(&mut self, ctx: &egui::Context, id: NodeId) {
        if self.doc.nodes[&id].kind == Kind::Write {
            self.export(ctx, id);
        } else {
            self.log("error only Write nodes export".into(), ERROR);
        }
    }

    fn finish(&mut self, ctx: &egui::Context, done: Done) {
        self.busy -= 1;
        match done {
            Done::Picked(Pick::Open(node), path) => self.open(ctx, node, path),
            Done::Picked(Pick::Save { node, export }, path) => {
                self.edit_at(vec![], Edit::Set { id: node, param: 0, value: Value::Path(path) });
                if export && self.doc.nodes.contains_key(&node) {
                    self.export(ctx, node);
                }
            }
            Done::Picked(Pick::Project, path) => self.leave_now(ctx, Leave::Open(Some(path))),
            Done::Picked(Pick::SaveProject, path) => self.save(ctx, Some(path)),
            Done::Picked(Pick::StarNet(node), path) => {
                if self.set_starnet(path)
                    && let Some((id, above)) = node.as_deref().and_then(|n| n.split_last())
                    && self.path == above
                {
                    self.run_starnet(ctx, *id);
                }
            }
            Done::Dismissed => self.after_save = None,
            Done::Listed(files) => self.folder.1 = files,
            Done::Saved(path, doc) => {
                self.log(format!("saved {}", path.display()), TEXT);
                (self.project, self.saved) = (Some(path), doc);
                if let Some(to) = self.after_save.take() {
                    self.leave(ctx, to);
                }
            }
            Done::Loaded(path, doc) => self.set_doc(ctx, doc, Some(path)),
            Done::Failed(e) => {
                self.after_save = None;
                self.log(format!("error {e}"), ERROR);
            }
        }
    }

    /// Asks what to do with unsaved changes.
    fn ask_about_changes(&mut self, ctx: &egui::Context) {
        let Some(to) = self.asking.clone() else { return };
        let name = self.project_name();
        let frame = Frame::NONE.fill(PANEL).stroke(Stroke::new(1.0, TEXT)).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("unsaved")).frame(frame).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("UNSAVED CHANGES").font(semibold(14.0)));
            ui.add_space(4.0);
            ui.label(format!("Save the changes to {name}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("SAVE").clicked() {
                    self.asking = None;
                    self.after_save = Some(to.clone());
                    self.save(ctx, self.project.clone());
                }
                if ui.button("DON'T SAVE").clicked() {
                    self.asking = None;
                    self.leave_now(ctx, to.clone());
                }
                if ui.button("CANCEL").clicked() {
                    self.asking = None;
                }
            });
        });
        if modal.should_close() {
            self.asking = None;
        }
    }

    fn project_name(&self) -> String {
        let name = self.project.as_ref().and_then(|p| p.file_name());
        name.map_or("untitled".into(), |n| n.to_string_lossy().into_owned())
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.done.1.try_recv() {
            self.finish(ctx, done);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let several = dropped.iter().filter(|p| is_image(p)).count() > 1;
        for p in dropped {
            self.open_any(ctx, p);
        }
        if several {
            self.go(vec![], None); // where all of them show
        }
        while let Some(m) = self.engine.poll() {
            self.receive(m);
        }
        self.status = self.engine.status();
    }

    fn receive(&mut self, m: Msg) {
        match &m {
            Msg::Image { id, img, part: None, .. } if img.reduced == 0 => {
                self.waiting = self.waiting.filter(|w| w != id)
            }
            Msg::Failed { export: false, .. } | Msg::Cancelled("cook") => self.waiting = None,
            _ => {}
        }
        match m {
            // An answer to a request that no longer stands.
            Msg::Image { id, .. } | Msg::Summary { id, .. } if self.asked.is_none() || id < self.since => {}
            Msg::Image { id, img, reference, part, stars, at, summary } => {
                self.stars = stars;
                if let Some(v) = self.gpu.renderer.write().callback_resources.get_mut::<viewer::Gpu>() {
                    let first = if part.is_some() { 2 } else { 0 };
                    v.set_image(&self.gpu.device, first, &img.view);
                    if let Some(r) = &reference {
                        v.set_image(&self.gpu.device, first + 1, &r.view);
                    }
                }
                if let Some([l, t, r, b]) = part {
                    let rect = Rect::from_min_max(pos2(l, t), pos2(r, b));
                    self.part = Some(viewer::Part { img, reference, rect });
                    self.changed_at = at.or(self.changed_at);
                    return;
                }
                self.part = None;
                if self.shown.as_ref().is_none_or(|s| s.full != img.full) {
                    // Not while somebody drags a crop frame.
                    if self.restretch {
                        let [w, h] = img.full;
                        self.log(format!("image {w} × {h} × {} · {}", img.channels, img.depth), TEXT);
                    }
                    self.view.fit = true;
                }
                (self.shown, self.reference) = (Some(img), reference);
                self.changed_at = at.or(self.changed_at);
                summary.into_iter().for_each(|summary| self.receive(Msg::Summary { id, summary }));
            }
            Msg::Summary { summary: s, .. } => {
                // A mask says nothing about the stretch of the images around it.
                if std::mem::take(&mut self.restretch) && !self.stretch.masks[0] {
                    self.stretch.reset(&s.stats);
                }
                self.summary = Some(s);
            }
            Msg::Failed { node, text, export } => {
                let path = self.live.places.place.get(&node).cloned().unwrap_or(vec![node]);
                let (id, above) = path.split_last().unwrap();
                let found = self.doc.level(above).and_then(|d| d.nodes.get(id));
                let name = found.map_or("merged node", |n| &n.name).to_owned();
                self.log(format!("error {name}: {text}"), ERROR);
                if !export {
                    (self.shown, self.part, self.reference, self.summary) = (None, None, None, None);
                    self.hint = format!("{name}: {text}");
                }
                self.errors.insert(path, (text, export));
            }
            Msg::Ran { node, path, key, cut, seconds } => {
                self.history.end_gesture();
                let Some(at) = self.live.places.place.get(&node).cloned() else { return };
                let (id, above) = at.split_last().unwrap();
                if self.edit_at(above.to_vec(), Edit::Result { id: *id, path, key: Some(key) }) {
                    self.errors.remove(&at);
                    self.log(format!("starnet done · {seconds:.1} s"), TEXT);
                    if cut > 0 {
                        let text = format!("warn  {cut} values outside 0 to 1 were cut off; stretch the input less");
                        self.log(text, WARN);
                    }
                }
            }
            Msg::Plot { key, plot } if self.plotted == Some(key) => {
                let picture = self.ctx.load_texture("input", plot.picture, Default::default());
                self.behind = Some(Behind { bins: plot.bins, picture, size: plot.size });
                self.plotting = false;
            }
            Msg::Plot { .. } => {}
            Msg::Cancelled(what) => self.log(format!("{what} cancelled"), WARN),
            Msg::Exported { node, key, path, seconds } => {
                self.written.insert(node, key);
                self.log(format!("write {} · {seconds:.2} s", path.display()), TEXT);
            }
        }
    }

    /// Asks for what the properties of the selected node show about its input.
    fn request_plot(&mut self) {
        let node = self.graph.selected.and_then(|id| self.level.nodes.get(&id));
        let input = node.filter(|n| plots::shows_input(n.kind)).and_then(|n| n.inputs[0]);
        let input = input.map(|i| self.flat_id(i)).filter(|i| self.live.seen.nodes.contains_key(i));
        let ready = |i: &NodeId| {
            let files = sources(&self.live.seen, *i);
            !files.is_empty() && files.iter().all(|f| !f.as_os_str().is_empty())
        };
        let Some(id) = input.filter(ready) else {
            (self.behind, self.plotted, self.plotting) = (None, None, false);
            return;
        };
        let key = Keys::of(&self.live.seen, id);
        if self.plotted != Some(key) {
            // What is there stays until the answer comes, so that nothing flickers.
            (self.plotted, self.plotting) = (Some(key), true);
            self.engine.plot(self.live.seen.clone(), id, key);
        }
    }

    /// Asks the engine for the viewed node when its pixels can have changed.
    fn request(&mut self) {
        self.request_plot();
        let Some((id, reference)) = self.target() else {
            (self.shown, self.part, self.summary, self.asked) = (None, None, None, None);
            let empty = self.doc.nodes.values().all(|n| n.kind == Kind::Write);
            self.hint = if empty { WELCOME } else { "Click V on a node to view it" }.into();
            return;
        };
        let mask = |id| self.level.nodes.get(&id).and_then(|n| n.output()) == Some(Ty::Mask);
        self.stretch.masks = [mask(id), reference.is_some_and(mask)];
        // From here on, nodes have their numbers in the flat graph.
        let (id, reference) = (self.flat_id(id), reference.map(|r| self.flat_id(r)));
        let flat = &self.live.seen;
        let key = |id| Keys::of(flat, id);
        let want = (id, key(id), reference.map(|r| (r, key(r))));
        let look = self.look();
        self.engine.look(look);
        if self.asked == Some(want) {
            // Somebody moved on to pixels that the first cook left out, and the whole image did not come yet.
            if let Some(p) = &self.part
                && self.looked != Some(look)
                && (!p.rect.contains_rect(self.view.seen) || look.level() < p.img.reduced)
            {
                self.looked = Some(look);
                self.waiting = Some(self.engine.view(flat.clone(), id, reference, None, false));
            }
            return;
        }
        self.looked = Some(look);
        let files = sources(flat, id);
        self.errors.retain(|n, (_, job)| *job && self.live.places.at.contains_key(n));
        if !files.is_empty() && files.iter().all(|f| f.as_os_str().is_empty()) {
            (self.shown, self.part, self.summary, self.asked) = (None, None, None, None);
            self.hint = WELCOME.into();
            return;
        }
        // Merging gives the viewed pixels to another node. The view must not jump then.
        if self.asked.is_some_and(|a| a.1 == want.1) && self.subject.0.is_some() {
            self.subject.0 = Some(id);
        }
        self.asked = Some(want);
        let subject = (Some(id), files);
        let fresh = self.shown.is_none() || self.subject != subject;
        self.restretch |= self.subject != subject;
        self.subject = subject;
        // Opening a file or another node is no slider move.
        let at = (!fresh).then_some(self.frame_start);
        let number = self.engine.view(flat.clone(), id, reference, at, fresh);
        self.waiting = Some(number);
        if fresh {
            self.since = number;
        }
    }

    /// What the viewer shows now, so that the engine can do that first.
    fn look(&self) -> Look {
        let s = self.view.seen;
        // Without a whole reference on screen, a part would have nothing around it.
        let missing = self.layout.compare != Compare::Off && self.reference.is_none();
        let s = if missing { viewer::WHOLE } else { s };
        Look { part: [s.min.x, s.min.y, s.max.x, s.max.y], zoom: self.view.zoom }
    }

    /// Fills the canvas from the graph and the engine's progress.
    fn fill_canvas(&mut self) {
        let index: HashMap<NodeId, usize> = self.level.nodes.keys().enumerate().map(|(i, id)| (*id, i)).collect();
        let jobs = &self.status.jobs;
        let long = |j: &&crate::application::engine::Job| j.started.elapsed().as_millis() > 250;
        let job = |id| jobs.iter().flatten().find(|j| self.here(j.node) == Some(id) && long(j));
        let error = |path: &[NodeId]| self.errors.iter().find(|(p, _)| p.starts_with(path)).map(|(_, e)| &e.0);
        let node = |(&id, n): (&NodeId, &Arc<crate::application::graph::doc::Node>)| {
            let (path, flat) = (join(&self.path, id), self.flat_id(id));
            let cooked = self.status.cooked.get(&flat);
            let mut detail = match self.status.notes.get(&flat).filter(|_| n.kind == Kind::Stars) {
                Some(note) => note.clone(),
                None => n.summary(),
            };
            if n.is_merged() {
                detail = format!("MERGED · {detail}");
            }
            if let Some(c) = cooked.filter(|_| !matches!(n.kind, Kind::Write | Kind::Stars | Kind::Input)) {
                let about = if c.shared { "~" } else { "" };
                detail += &format!(" · {about}{:.0} ms", c.ms);
            }
            let mut state = State::Idle;
            if n.kind == Kind::Write && !n.path().as_os_str().is_empty() {
                let current = self.written.get(&id) == Some(&Keys::of(&self.live.flat, id));
                state = if current { State::Idle } else { State::Stale };
            }
            if n.kind == Kind::StarNet && n.result.is_none() {
                state = State::DepthWarn;
            }
            if n.is_merged() {
                state = State::Merged;
            }
            if self.live.stale.contains(&path) {
                state = State::Stale;
            }
            if let Some(e) = error(&path) {
                (state, detail) = (State::Error, e.clone());
            }
            if let Some(place) = self.status.queue.iter().position(|q| *q == flat).filter(|p| *p > 0) {
                (state, detail) = (State::Queued, format!("QUEUED #{place}"));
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
                    Kind::Read => cooked.map_or("", |c| c.depth),
                    Kind::Write => DEPTHS[n.choice(1)],
                    _ if n.output() == Some(Ty::Image) => "32F",
                    _ => "",
                },
                class: if n.is_merged() { Class::Buffer } else { n.kind.class() },
                state,
                inputs: n.sockets(),
                output: n.output(),
                bypass: n.bypass,
                freeze: n.frozen.is_some(),
                holds: n.group.is_some() || n.result.is_some(),
                group: n.group.is_some(),
            }
        };
        let nodes = self.level.nodes.iter().map(node).collect();
        let wires = self.level.nodes.iter().flat_map(|(id, n)| {
            let to = index[id];
            let from = n.inputs.iter().enumerate().filter_map(|(k, f)| Some((k, *index.get(&(*f)?)?)));
            from.map(move |(input, from)| Wire { from, to, input })
        });
        self.graph.wires = wires.collect();
        self.graph.nodes = nodes;
        self.graph.viewed = self.level.viewed;
        self.graph.out = self.doc.group_at(&self.path).map(|g| g.out);
        let ab = matches!(self.layout.compare, Compare::Wipe | Compare::Halves);
        self.graph.template = self.against.filter(|_| ab);
        self.graph.keep(|id| self.level.nodes.contains_key(id));
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.tab) {
            self.run(ctx, Cmd::AddNode);
        }
        if self.search.is_some() || self.asking.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        for &(m, k, cmd) in SHORTCUTS {
            if ctx.input_mut(|i| i.consume_key(m, k)) {
                self.run(ctx, cmd);
                // The key must not also be typed into a field that just got the keyboard.
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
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
                "{} · {:?} · {}x{} px · vsync {} · {} nodes\n{report}",
                info.name,
                info.backend,
                px.x,
                px.y,
                self.args.vsync,
                self.doc.nodes.len()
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
        let jobs = self.status.jobs.iter().flatten().count() + self.status.queue.len();
        let idle = self.waiting.is_none() && !self.plotting && self.busy == 0 && jobs == 0;
        if idle {
            self.idle_at = Instant::now();
        } else if self.idle_at.elapsed().as_secs() >= 30 {
            let jobs: Vec<_> = self.status.jobs.iter().flatten().map(|j| (j.verb, j.node, j.progress)).collect();
            eprintln!("stuck: view {:?}, busy {}, jobs {jobs:?}", self.waiting, self.busy);
            eprintln!("queue {:?}, asked {:?}, viewed {:?}", self.status.queue, self.asked.is_some(), self.doc.viewed);
            std::process::exit(3);
        }
        match play.next(idle) {
            Ok(Some(Act::Input(events))) => raw.events.extend(events),
            Ok(Some(Act::Shot(path))) => save_screen(ctx, path, false),
            Ok(Some(Act::Size(s))) => {
                // Scripts count the window in points of the design, whatever the interface size.
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(s / ctx.zoom_factor()));
            }
            Ok(Some(Act::Restart)) => self.start_over(ctx),
            Ok(_) => {}
            Err(()) if self.args.play.is_empty() => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(()) => {
                let size = self.args.size.unwrap_or([1280.0, 800.0]);
                self.play = Some(Play::load(&self.args.play.remove(0)).afresh(size.into()));
            }
        }
    }

    /// Puts everything a script can change back as it was at the start, in the same window.
    fn start_over(&mut self, ctx: &egui::Context) {
        // Not all of egui's memory: the theme is in there too.
        ctx.memory_mut(|m| (m.stop_text_input(), m.data.clear(), m.reset_areas()));
        egui::Popup::close_all(ctx);
        (self.asking, self.after_save, self.waiting) = (None, None, None);
        (self.cli, self.layout, self.split, self.show) = (Cli::default(), Layout::default(), Compare::Wipe, [true; 3]);
        self.sizes = Sizes::default();
        (self.view, self.stretch, self.graph) = (View::start(), Stretch::start(), Graph::new(None));
        self.log.clear();
        self.set_doc(ctx, Doc::blank(), None);
        if let Some(f) = self.args.file.clone() {
            self.open_any(ctx, f);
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

/// Sizes of the panels as shares of the window, so that they follow it. Dragging an edge changes a share.
struct Sizes {
    window: egui::Vec2,
    shares: [f32; 4],
    /// Sizes in the last frame.
    seen: [f32; 4],
    /// Frames for which the panels must take their size from here.
    set: u8,
}
const FILMSTRIP: usize = 0;
const PROPERTIES: usize = 1;
const CONSOLE: usize = 2;
const GRAPH: usize = 3;
/// Least and most points of each panel.
const LIMITS: [[f32; 2]; 4] = [[130.0, 340.0], [250.0, 560.0], [128.0, 500.0], [130.0, 1200.0]];

impl Default for Sizes {
    fn default() -> Self {
        Self { window: egui::Vec2::ZERO, shares: [0.11, 0.17, 0.125, 0.28], seen: [0.0; 4], set: 2 }
    }
}

impl Sizes {
    fn whole(&self, i: usize) -> f32 {
        if i < CONSOLE { self.window.x } else { self.window.y }
    }
    fn limits(&self, i: usize) -> [f32; 2] {
        // The image always keeps some room.
        let most = self.whole(i) * if i == GRAPH { 0.6 } else { 0.35 };
        [LIMITS[i][0], LIMITS[i][1].min(most).max(LIMITS[i][0])]
    }
    /// Call once a frame with the window's size.
    fn follow(&mut self, window: egui::Vec2) {
        self.set = if window != self.window { 2 } else { self.set.saturating_sub(1) };
        self.window = window;
    }
    fn range(&self, i: usize) -> std::ops::RangeInclusive<f32> {
        let [least, most] = self.limits(i);
        let now = (self.shares[i] * self.whole(i)).clamp(least, most);
        if self.set > 0 { now..=now } else { least..=most }
    }
    /// Call inside a panel with its size. Its contents can make it larger too, and that changes no share.
    fn keep(&mut self, ui: &Ui, i: usize, size: f32) {
        let before = std::mem::replace(&mut self.seen[i], size);
        if self.set == 0 && (size - before).abs() > 0.5 && ui.input(|i| i.pointer.any_down()) {
            self.shares[i] = size / self.whole(i);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.run_play(ctx, raw);
        // Take Tab before egui uses it to move between buttons.
        let is_tab = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Tab, modifiers: Modifiers::NONE, .. });
        if self.search.is_some() || self.asking.is_none() && !ctx.egui_wants_keyboard_input() {
            self.tab |= self.search.is_none()
                && raw.events.iter().any(|e| is_tab(e) && matches!(e, egui::Event::Key { pressed: true, .. }));
            raw.events.retain(|e| !is_tab(e));
        }
        self.frame_start = Instant::now();
        // The frame before this one is out, so its size is safe for the engine.
        self.gate.painted(self.size);
        let ppp = ctx.pixels_per_point();
        let size = raw.screen_rect.map_or(self.size, |r| [r.width(), r.height()].map(|v| (v * ppp).round() as u32));
        if size != self.size {
            self.size = size;
            ctx.request_repaint(); // the next frame reports this size
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dt = self.clock.tick();
        self.changed_at = None;
        // Typing in one field is one step too, as a drag is.
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() && !self.args.bench {
            self.history.end_gesture();
        }
        let scripted = self.args.bench || self.args.screenshot.is_some() || self.play.is_some();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && !scripted && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking = Some(Leave::Exit);
        }
        self.poll(&ctx);
        self.shortcuts(&ctx);
        self.run_bench(&ctx, dt, frame.info().cpu_usage.map(|s| s * 1e3));
        self.run_screenshot(&ctx);
        self.request();
        self.fill_canvas();
        if self.memory_at.elapsed().as_secs() >= 2 {
            self.memory = win::memory_gb();
            let shared = self.gpu.adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu;
            self.engine.set_budget(fair_budget(self.memory, self.engine.memory().0, shared));
            self.memory_at = Instant::now();
        }

        let bar = |fill| Frame::NONE.fill(fill).inner_margin(Margin::symmetric(10, 0));
        let plain = |fill| Frame::NONE.fill(fill);
        let window = ui.available_size();
        self.sizes.follow(window);
        Panel::top("menu").exact_size(28.0).frame(bar(BG)).show(ui, |ui| self.menu_bar(ui));
        Panel::bottom("status").exact_size(26.0).frame(bar(PANEL)).show(ui, |ui| self.status_bar(ui));
        if self.show[2] {
            Panel::bottom("console").resizable(true).size_range(self.sizes.range(CONSOLE)).frame(plain(BG)).show(
                ui,
                |ui| {
                    self.sizes.keep(ui, CONSOLE, ui.max_rect().height());
                    self.console(ui);
                },
            );
        }
        Panel::bottom("process").exact_size(40.0).frame(bar(PANEL)).show(ui, |ui| self.process_bar(ui));
        if self.show[0] {
            Panel::left("filmstrip").resizable(true).size_range(self.sizes.range(FILMSTRIP)).frame(plain(PANEL)).show(
                ui,
                |ui| {
                    self.sizes.keep(ui, FILMSTRIP, ui.max_rect().width());
                    self.filmstrip(ui);
                },
            );
        }
        if self.show[1] {
            Panel::right("properties")
                .resizable(true)
                .size_range(self.sizes.range(PROPERTIES))
                .frame(plain(PANEL))
                .show(ui, |ui| {
                    self.sizes.keep(ui, PROPERTIES, ui.max_rect().width());
                    self.properties(ui);
                });
        }
        egui::CentralPanel::default().frame(plain(SURROUND)).show(ui, |ui| {
            Panel::top("viewer_bar").frame(plain(PANEL)).show(ui, |ui| self.viewer_bar(ui));
            Panel::bottom("graph").resizable(true).size_range(self.sizes.range(GRAPH)).frame(plain(BG)).show(
                ui,
                |ui| {
                    self.sizes.keep(ui, GRAPH, ui.max_rect().height());
                    self.graph_bar(ui);
                    self.graph_rect = ui.available_rect_before_wrap();
                    let edits = self.graph.ui(ui);
                    self.run_edits(ui.ctx(), edits);
                    if let Some(id) = self.graph.open.take() {
                        self.enter(id);
                        ui.ctx().request_repaint();
                    }
                },
            );
            Panel::bottom("stretch")
                .frame(plain(PANEL).inner_margin(Margin::symmetric(10, 6)))
                .show(ui, |ui| ui.add_enabled_ui(!self.stretch.masks[0], |ui| self.stretch_strip(ui)));
            egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                let (names, waiting) = self.names();
                // A reference that is no longer wanted must not stay on screen until the next image.
                let reference = self.reference.as_deref().filter(|_| !waiting);
                let image = self.shown.as_deref().map(|i| (i, reference)).ok_or(self.hint.as_str());
                let (view, layout) = (&mut self.view, &mut self.layout);
                let stars = self.stars.as_deref();
                let part = self.part.as_ref();
                viewer::ui(ui, view, layout, image, part, names, stars, &self.stretch, self.changed_at, &self.latency);
            });
        });
        self.add_dialog(&ctx);
        self.ask_about_changes(&ctx);
    }
}

impl App {
    /// Labels for the image and its reference, and whether there should be no reference.
    fn names(&self) -> ([String; 2], bool) {
        let name = |id: NodeId| self.level.nodes.get(&id).map_or("?", |n| &n.name).to_owned();
        match self.target() {
            Some((a, Some(b))) if self.layout.compare == Compare::Region => {
                ([format!("{} / input", crate::application::graph::doc::plain(&name(a))), name(b)], false)
            }
            Some((a, Some(b))) => ([name(a), name(b)], false),
            _ => (Default::default(), true),
        }
    }

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let Some(search) = &mut self.search else { return };
        let selected = self.graph.selected.and_then(|i| self.level.nodes.get(&i)).filter(|n| n.output().is_some());
        match search.ui(ctx, self.graph_rect, selected.map(|n| n.name.as_str())) {
            Did::Nothing => {}
            Did::Close => self.search = None,
            Did::Add(kind, after) => {
                let mut pos = search.at;
                // Not on top of another node.
                while self
                    .level
                    .nodes
                    .values()
                    .any(|n| (n.pos.x - pos.x).abs() < 310.0 && (n.pos.y - pos.y).abs() < 120.0)
                {
                    pos.y += 150.0;
                }
                let after = self.graph.selected.filter(|_| after);
                self.search = None;
                self.history.end_gesture();
                self.graph.fit &= after.is_some(); // keep the view still around the cursor
                let edit = after.map_or(Edit::Add { kind, pos }, |after| Edit::Insert { kind, after });
                self.run_edits(ctx, vec![edit]);
            }
        }
    }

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
                    if name == NODES
                        && let Some(kind) = kinds_menu(ui)
                    {
                        let ctx = ui.ctx().clone();
                        self.run(&ctx, Cmd::Add(kind));
                        ui.close();
                    }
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
                            Some(Cmd::Compare(c)) if label != "A/B compare" => Some(self.layout.compare == c),
                            _ => None,
                        };
                        let label = match on {
                            Some(true) => format!("[x] {label}"),
                            Some(false) => format!("[ ] {label}"),
                            None => label.into(),
                        };
                        let item = egui::Button::new(label).shortcut_text(quiet(key));
                        let [undo, redo] = self.history.can();
                        let chosen = self.graph.selected.and_then(|i| self.level.nodes.get(&i));
                        let ready = match cmd {
                            Some(Cmd::Undo) => undo,
                            Some(Cmd::Redo) => redo,
                            Some(Cmd::Unpack) => chosen.is_some_and(|n| n.group.is_some() || n.result.is_some()),
                            Some(Cmd::Thaw) => chosen.is_some_and(|n| n.group.is_some() && n.is_merged()),
                            Some(Cmd::RerunStale) => !self.live.stale.is_empty(),
                            Some(Cmd::ApplyView) => self.shown.is_some(),
                            Some(
                                Cmd::Delete
                                | Cmd::Duplicate
                                | Cmd::Merge
                                | Cmd::Subgraph
                                | Cmd::SelectUp
                                | Cmd::SelectDown
                                | Cmd::View
                                | Cmd::Bypass
                                | Cmd::Freeze
                                | Cmd::Template,
                            ) => chosen.is_some(),
                            Some(Cmd::Into) => chosen.is_some_and(|n| n.group.is_some()),
                            Some(Cmd::Up) => !self.path.is_empty(),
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
                let mark = if self.dirty() { " *" } else { "" };
                ui.add(egui::Label::new(quiet(self.project_name() + mark)).truncate())
                    .on_hover_text("The project. * means unsaved changes.");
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
            let jobs = self.status.jobs[0].is_some() as usize + self.status.queue.len();
            ui.label(quiet(format!("JOBS {jobs}")).color(if jobs > 0 { FOCUS } else { QUIET }));
            ui.with_layout(rtl(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let hints =
                    [("F4", "CONSOLE"), ("F3", "PROPERTIES"), ("H", "FIT"), ("CTRL+Z", "UNDO"), ("CTRL+O", "OPEN")];
                for (key, what) in hints {
                    if ui.available_width() < 130.0 {
                        break;
                    }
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
            let long = |j: &&crate::application::engine::Job| j.verb != "cook" || j.started.elapsed().as_millis() > 250;
            let Some(job) = self.status.jobs.iter().rev().flatten().find(long) else {
                ui.label(quiet("IDLE"));
                return;
            };
            let f = job.progress;
            let place = self.live.places.place.get(&job.node).and_then(|p| p.split_last());
            let node = place.and_then(|(id, above)| self.doc.level(above)?.nodes.get(id));
            let name = node.map_or("", |n| &n.name);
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
        Panel::bottom("prompt")
            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 2)))
            .show(ui, |ui| self.prompt(ui));
        Frame::NONE.inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).min_scrolled_height(0.0).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.spacing_mut().interact_size.y = 18.0;
                    for (time, text, color) in &self.log {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(time).color(QUIET));
                            ui.label(RichText::new(text).color(*color));
                        });
                    }
                },
            );
        });
    }

    fn prompt(&mut self, ui: &mut Ui) {
        let id = egui::Id::unique("prompt");
        let ctx = ui.ctx().clone();
        let cli = &mut self.cli;
        if std::mem::take(&mut cli.focus) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if ctx.memory(|m| m.has_focus(id)) {
            let [up, down] =
                [Key::ArrowUp, Key::ArrowDown].map(|k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k)));
            let back = if up { (cli.back + 1).min(cli.past.len()) } else { cli.back - (down && cli.back > 0) as usize };
            if back != cli.back {
                cli.back = back;
                let n = cli.past.len();
                cli.text = if back == 0 { String::new() } else { cli.past[n - back].clone() };
                let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
                let end = egui::text::CCursor::new(cli.text.chars().count());
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(&ctx, id);
            }
        }
        let line = ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            ui.label(small(">"));
            let hint = "Type a command, or help. The ` key comes here.";
            let field = egui::TextEdit::singleline(&mut cli.text)
                .id(id)
                .hint_text(hint)
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(0.0, 22.0));
            ui.add(field.desired_width(f32::INFINITY))
        });
        if line.inner.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let text = std::mem::take(&mut cli.text).trim().to_owned();
            (cli.back, cli.focus) = (0, true);
            if !text.is_empty() {
                if cli.past.last() != Some(&text) {
                    cli.past.push(text.clone());
                }
                self.run_line(&ctx, &text);
            }
            ctx.request_repaint();
        }
    }

    fn filmstrip(&mut self, ui: &mut Ui) {
        header(ui, "FILMSTRIP", |_| ());
        let (mut open, mut pick) = (None, None);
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
        section(ui, "SUBGRAPHS", |ui| {
            // StarNet results hold finished pixels, as merged subgraphs do.
            let all = self.doc.find_all(&|n| n.group.is_some() || n.result.is_some());
            if all.is_empty() {
                ui.label(quiet("None yet"))
                    .on_hover_text("Drop an image here, or select nodes and press Ctrl+G or F9.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for path in all {
                    let (id, above) = path.split_last().unwrap();
                    let n = &self.doc.level(above).unwrap().nodes[id];
                    ui.horizontal(|ui| {
                        ui.add_space(14.0 * above.len() as f32);
                        let on = self.path.starts_with(&path) || self.path == above && self.level.viewed == Some(*id);
                        let tip = "Click to view it. Double-click to open it.";
                        let button = toggle(ui, on, &n.name).on_hover_text(format!("{}\n{tip}", n.summary()));
                        // Quick clicks elsewhere just before count as well.
                        if (button.double_clicked() || button.triple_clicked()) && n.group.is_some() {
                            pick = Some((path.clone(), true));
                        } else if button.clicked() {
                            pick = Some((path.clone(), false));
                        }
                        if self.live.stale.contains(&path) {
                            badge(ui, "STALE", WARN);
                        } else if n.is_merged() {
                            badge(ui, "MERGED", BUFFER);
                        }
                    });
                }
            });
        });
        match pick {
            Some((path, true)) => self.go(path, None),
            Some((path, false)) => {
                let (id, above) = path.split_last().unwrap();
                if self.path != above {
                    self.go(above.to_vec(), None);
                }
                self.graph.select(Some(*id));
                let ctx = ui.ctx().clone();
                self.run_edits(&ctx, vec![Edit::View(*id)]);
            }
            None => {}
        }
        if let Some(p) = open {
            self.open(ui.ctx(), None, p);
        }
    }

    fn properties(&mut self, ui: &mut Ui) {
        header(ui, "PROPERTIES", |_| ());
        let (mut edits, mut ask, mut enter) = (vec![], None, None);
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let Some((id, node)) = self.graph.selected.and_then(|i| Some((i, self.level.nodes.get(&i)?))) else {
                ui.label(quiet("Select a node"));
                return;
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(&node.name).font(semibold(17.0)));
                let class = match node.kind.class() {
                    _ if node.is_merged() => "MERGED",
                    _ if node.group.is_some() => "SUBGRAPH",
                    Class::Buffer => "BUFFER / I/O",
                    Class::Live => "PIXEL OP",
                    Class::Analysis => "ANALYSIS",
                    Class::Mask => "MASK",
                };
                let more = self.graph.selection().len() - 1;
                ui.label(quiet(if more > 0 { format!("{class} · {more} MORE SELECTED") } else { class.into() }));
            });
            let path = join(&self.path, id);
            for (_, (e, _)) in self.errors.iter().filter(|(p, _)| p.starts_with(&path)) {
                ui.label(small(e).color(ERROR));
            }
            if self.live.stale.contains(&path) {
                ui.label(small("STALE: what is above it changed after it was made.").color(WARN));
            }
            ui.horizontal(|ui| {
                let flags = [
                    (self.level.viewed == Some(id), "VIEW", Edit::View(id), true),
                    (node.bypass, "BYPASS", Edit::Bypass(id), node.can_bypass()),
                    (node.frozen.is_some(), "FREEZE", Edit::Freeze(id), node.kind != Kind::Write),
                ];
                for (on, label, edit, possible) in flags {
                    if ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner.clicked() {
                        edits.push(edit);
                    }
                }
            });
            if let Some(g) = self.doc.group_at(&self.path).filter(|_| node.output().is_some()) {
                let tip = "This node's output is the subgraph's. Click again to follow the last node of the stack.";
                let text = if g.out == id && g.fixed { "SUBGRAPH OUTPUT · CHOSEN" } else { "SUBGRAPH OUTPUT" };
                if toggle(ui, g.out == id, text).on_hover_text(tip).clicked() {
                    edits.push(Edit::Output(id));
                }
            }
            if node.frozen.is_some() && node.group.is_none() {
                ui.label(quiet("Frozen: changes here and upstream wait until you unfreeze it."));
            }
            ask = props::params(ui, &self.level, id, self.behind.as_ref(), &mut edits);
            let key = (node.kind == Kind::Background).then(|| Keys::of(&self.live.seen, self.flat_id(id)));
            key.and_then(|k| self.engine.fit(k)).into_iter().for_each(|n| _ = ui.label(quiet(n)));
            if let Some(g) = &node.group {
                ui.label(quiet(format!("CONTENTS · {}", node.summary())));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut inner: Vec<_> = g.doc.nodes.values().collect();
                    inner.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
                    inner.iter().for_each(|n| _ = ui.label(small(&n.name)));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("OPEN").on_hover_text("Shows the graph inside (I). U goes back out.").clicked() {
                        enter = Some(id);
                    }
                    let buttons = if node.is_merged() {
                        vec![("RE-RUN", Edit::Rerun(id)), ("UNPACK AS SUBGRAPH", Edit::Thaw(id))]
                    } else {
                        vec![("MERGE", Edit::Freeze(id))]
                    };
                    for (label, edit) in buttons.into_iter().chain([("UNPACK INTO GRAPH", Edit::Unpack(id))]) {
                        if ui.button(label).clicked() {
                            edits.push(edit);
                        }
                    }
                });
            }
            if node.kind == Kind::StarNet {
                let waiting = self.status.queue.contains(&self.flat_id(id));
                ui.horizontal(|ui| {
                    let label = if node.result.is_some() { "RE-RUN" } else { "RUN" };
                    if ui.add_enabled(!waiting, egui::Button::new(label)).clicked() {
                        ask = Some(Ask::Run(id));
                    }
                    if waiting && ui.button("CANCEL").clicked() {
                        self.engine.cancel();
                    }
                    if ui.button("CHOOSE PROGRAM…").clicked() {
                        ask = Some(Ask::Program);
                    }
                });
                let path = self.settings.starnet.as_ref();
                let text = path.map_or("no StarNet program chosen".into(), |p| p.display().to_string());
                ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
                ui.label(small("16-BIT ROUND TRIP: 32F → 16 → 32F").color(WARN));
                ui.label(quiet(
                    "Runs your own StarNet command-line program. Mix, mask and output change without a new run. \
                     StarNet has its own license: astrophotography only.",
                ));
            }
            ui.separator();
            ui.label(quiet("SCOPE · HISTOGRAM OF THE VIEWED NODE (DATA, LOG)"));
            props::histogram(ui, self.summary.as_ref().map(|s| s.histogram.as_slice()));
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(10).show(ui, body));
        let ctx = ui.ctx().clone();
        self.run_edits(&ctx, edits);
        if let Some(id) = enter {
            self.enter(id);
        }
        match ask {
            Some(Ask::Open(id)) => self.pick_file(&ctx, Pick::Open(Some(join(&self.path, id)))),
            Some(Ask::Save(node)) => self.pick_file(&ctx, Pick::Save { node, export: false }),
            Some(Ask::Export(id)) => self.export(&ctx, id),
            Some(Ask::Run(id)) => self.run_starnet(&ctx, id),
            Some(Ask::Program) => self.pick_file(&ctx, Pick::StarNet(None)),
            None => {}
        }
    }

    fn viewer_bar(&mut self, ui: &mut Ui) {
        header(ui, "VIEWER", |ui| {
            let out = self.level.viewed.and_then(|i| self.level.nodes.get(&i)).map_or("none", |n| &n.name);
            // The buttons on the right come first when there is little room.
            let buttons = if matches!(self.layout.compare, Compare::Wipe | Compare::Halves) { 640.0 } else { 330.0 };
            let room = ui.available_width() - buttons;
            if room > 70.0 {
                let text = egui::Label::new(quiet(format!("OUT: {out}"))).truncate();
                ui.scope(|ui| (ui.set_max_width(room), ui.add(text)));
            }
            ui.with_layout(rtl(), |ui| {
                if let Some(img) = self.part.as_ref().map(|p| &p.img).or(self.shown.as_ref()) {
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
                let compare = self.layout.compare;
                let ab = matches!(compare, Compare::Wipe | Compare::Halves);
                let references = self.references();
                if ab && !references.is_empty() {
                    // Right to left, so listed in reverse.
                    for (label, cmd, tip) in [
                        (">", Cmd::StepForward, "Reference one node closer (Right)"),
                        ("<", Cmd::StepBack, "Reference one node back (Left)"),
                    ] {
                        if ui.button(label).on_hover_text(tip).clicked() {
                            self.run(&ctx, cmd);
                        }
                    }
                    let against = self.against.filter(|a| self.level.nodes.contains_key(a));
                    let name = against.map_or("SOURCE", |a| &self.level.nodes[&a].name);
                    ui.label(quiet(format!("REF: {name}")));
                    if self.reference.is_none() && self.shown.is_some() && self.waiting.is_none() {
                        let tip = "Only images of one size can lie on top of each other.";
                        ui.label(small("OTHER SIZE").color(WARN)).on_hover_text(tip);
                    }
                }
                let region = compare == Compare::Region;
                for (on, possible, label, cmd, tip) in [
                    (
                        region,
                        region || self.region_nodes().is_some(),
                        "AOI",
                        Compare::Region,
                        "Shows the selected node inside a region, over its input (Alt+Shift+A)",
                    ),
                    (
                        ab,
                        ab || !references.is_empty(),
                        "A/B",
                        Compare::Wipe,
                        "Compares with an earlier node (\\), or with the one T marks",
                    ),
                ] {
                    let button = ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner;
                    if button.on_hover_text(tip).clicked() {
                        self.run(&ctx, Cmd::Compare(if on { compare } else { cmd }));
                    }
                }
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
            let button = ui.add_enabled(self.shown.is_some(), egui::Button::new("APPLY AS NODE"));
            if button.on_hover_text("Adds an MTF Stretch node that does what the view does (Ctrl+Shift+A)").clicked() {
                let ctx = ui.ctx().clone();
                self.run(&ctx, Cmd::ApplyView);
            }
        });
    }

    fn graph_bar(&mut self, ui: &mut Ui) {
        let mut to = None;
        // The way to the open subgraph.
        let names: Vec<String> = (1..=self.path.len())
            .filter_map(|n| {
                let (id, above) = self.path[..n].split_last()?;
                Some(self.doc.level(above)?.nodes.get(id)?.name.clone())
            })
            .collect();
        header(ui, "IMAGE GRAPH", |ui| {
            if !names.is_empty() {
                let narrow = ui.available_width() < 250.0 + 130.0 * names.len() as f32;
                for (n, name) in std::iter::once("MAIN").chain(names.iter().map(|s| s.as_str())).enumerate() {
                    if narrow && n > 0 && n < names.len() {
                        continue; // the way up and where one is matter most
                    }
                    if n > 0 {
                        ui.label(quiet(">"));
                    }
                    if toggle(ui, n == names.len(), name).on_hover_text("U goes up one level").clicked() {
                        to = Some(n);
                    }
                }
            }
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
        if let Some(n) = to.filter(|n| *n < self.path.len()) {
            let inside = self.path[n];
            self.go(self.path[..n].to_vec(), Some(inside));
        }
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
