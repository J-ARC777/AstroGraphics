//! Window layout and application state.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::{egui_wgpu, wgpu};
use egui::{
    Color32, Frame, Key, Margin, Modifiers, Panel, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportId,
    pos2, vec2,
};

use crate::Args;
use crate::application::bench::Bench;
use crate::application::cli::{self, Line};
use crate::application::engine::starnet;
use crate::application::engine::stars::Stars;
use crate::application::engine::{Engine, Gate, Img, Look, Msg, Status, Summary, Tool, fair_budget};
use crate::application::graph::doc::{
    Channels, Depths, Doc, Edit, Frozen, History, Hook, Keys, Kind, NodeId, Ran, Value, is_linear, sources, target,
    written,
};
use crate::application::graph::expr::{self, Program};
use crate::application::graph::merge::Places;
use crate::application::graph::project::{self, is_project};
use crate::application::io::image_io::{self, is_image};
use crate::application::looks::Looks;
use crate::application::menus::{Cmd, MENUS, NODES, POPS, RECENT, RECIPES};
use crate::application::metrics::{FrameClock, Latency, Pace};
use crate::application::play::{Act, Play};
use crate::application::recipes::Shelf;
use crate::application::settings::{Settings, TINTS, USUAL_SCALE};
use crate::application::spec::{Behind, Class, Ty};
use crate::application::ui::graph_view::{Ghost, Graph, Node, Shape, State, Wire, kinds_menu};
use crate::application::ui::props::{self, Ask};
use crate::application::ui::scopes::Scopes;
use crate::application::ui::search::{Did, Item, Search};
use crate::application::ui::theme::{self, *};
use crate::application::ui::viewer::{self, Compare, Layout, Mode, Stretch, View};
use crate::application::win;

mod clipboard;
mod files;
mod keys_window;
mod panels;
mod prefs;
mod recipes;
mod reference;
mod script;
mod sequences;
mod sizes;
mod statistics;
mod strip;

use sequences::Sweep;
use sizes::*;
use strip::Strip;

pub struct App {
    gpu: egui_wgpu::RenderState,
    gpu_name: String,
    /// The main graph, with everything in it.
    doc: Doc,
    /// The subgraphs one is in: numbers from the main graph inwards.
    path: Vec<NodeId>,
    /// The graphs with a tab. The first one is the main graph.
    tabs: Vec<Tab>,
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
    /// The node that the user chose as reference, by its path. Without one it is the Read File that the
    /// viewed node comes from.
    against: Option<Vec<NodeId>>,
    /// The node that the viewer stays on, by its path, whatever is viewed in the graph.
    pin: Option<Vec<NodeId>>,
    /// The mask of a node lies over the image.
    overlay: bool,
    mask: Option<Arc<Img>>,
    scopes: Scopes,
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
    /// When a mouse button was last down, in the time of egui.
    pressed_at: f64,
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
    /// The same for exports of whole sequences.
    swept: HashMap<NodeId, u64>,
    /// The images of each sequence, in order.
    rolls: HashMap<crate::application::sequence::Roll, Vec<PathBuf>>,
    /// The last log line is an edit that the current gesture may still change.
    log_open: bool,
    /// The console scrolls down to a new line.
    log_grew: bool,
    /// The node that gets another name, and what is typed so far. None before the first frame.
    renaming: Option<(Vec<NodeId>, NodeId, Option<String>)>,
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
    /// Baked nodes whose files were not there yet when the project was saved, so it does not link to them.
    unlinked: usize,
    /// Baked nodes whose files are being made, or could not be made.
    baking: Vec<Frozen>,
    /// Waits for an answer about unsaved changes.
    asking: Option<Leave>,
    shelf: Shelf,
    looks: Looks,
    naming: Option<recipes::Naming>,
    /// Whether the preferences are open.
    prefs: bool,
    clip: clipboard::Clip,
    /// The keyboard shortcuts window.
    keys: keys_window::KeysWindow,
    node_help: reference::Reference,
    /// Goes on once the project is saved.
    after_save: Option<Leave>,
    quitting: bool,
    /// What the window is called now.
    title: String,
    search: Option<Search>,
    /// What the headers of the files in the graph say. `None` while one is being read, or when it cannot be.
    files: HashMap<PathBuf, Option<image_io::Info>>,
    /// What the files say about their images: names and values.
    said: HashMap<PathBuf, Vec<(String, String)>>,
    /// Channels of every node in the flat graph that is seen, where they are known.
    channels: HashMap<NodeId, u32>,
    /// The same for the bit depth of the files they come from.
    depths: HashMap<NodeId, &'static str>,
    /// The StarNet2 program, and whether somebody has looked for it.
    starnet: Option<starnet::Program>,
    starnet_sought: bool,
    /// What was viewed at each level. The last one is viewed now.
    views: HashMap<Vec<NodeId>, Vec<NodeId>>,
    /// The viewed node, when turning it on again was the last thing that changed the graph.
    back_on: Option<NodeId>,
    /// The selected node that Preview Selected has dealt with.
    followed: Option<NodeId>,
    /// How long the last StarNet run of a node took, in seconds.
    took: HashMap<NodeId, f32>,
    /// A node that was added before it had an image to show.
    fresh: Option<NodeId>,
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
    pace: Pace,
    memory: Option<(f32, f32)>,
    memory_at: Instant,
    log: Vec<(String, String, Color32)>,
    show: [bool; 5], // filmstrip, properties, console, scopes, statistics
    /// What each layout showed when the other one was chosen: around the image, then around the graph.
    layouts: [Option<[bool; 5]>; 2],
    /// Log lines up to here were there while the console showed.
    log_seen: usize,
    /// Only the graph shows. These panels come back after that.
    graph_only: Option<[bool; 5]>,
    /// The numbers of the STATISTICS panel, with the sample they come from.
    stats_of: Option<(usize, Arc<Vec<statistics::Channel>>)>,
    /// The edits that run now come from the mouse on the graph.
    by_mouse: bool,
    /// The image fills the window. The view that comes back after that.
    full: Option<View>,
    /// When F went down, in the time of egui. Held long enough, it fills the window with the image.
    /// The window in which Space is held.
    space_down: Option<ViewportId>,
    peek: bool,
    /// Which panels have a copy in a window of its own, see `POPS`. The image and the graph are moved and
    /// zoomed there on their own.
    pops: [bool; POPS.len()],
    pop_view: View,
    /// A script wants pictures of these windows too, next to this file.
    pop_shot: Option<PathBuf>,
    pop_graph: Graph,
    /// The window with the menu for new nodes.
    search_in: ViewportId,
    graph_rect: Rect,
    image_rect: Rect,
    strip: Strip,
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

/// A graph that is a click away, and how one last looked at it: its zoom, and where it was.
#[derive(Clone, Default)]
struct Tab {
    path: Vec<NodeId>,
    view: Option<(f32, Vec2)>,
}

fn join(path: &[NodeId], id: NodeId) -> Vec<NodeId> {
    path.iter().copied().chain([id]).collect()
}

/// What a file dialog was opened for.
#[derive(Clone)]
enum Pick {
    /// Into a Read File node, given by its path, or as a subgraph of its own.
    Open(Option<Vec<NodeId>>),
    /// Where the node at this path puts its files.
    Folder {
        node: Vec<NodeId>,
        then: Then,
    },
    /// The folder of a new sequence.
    Sequence,
    Project,
    SaveProject,
    /// A color lookup table for the node at this path.
    Lut(Vec<NodeId>),
    /// The StarNet program; then runs a node.
    StarNet(Option<Vec<NodeId>>),
}

/// What follows when a folder was chosen.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    Export,
    ExportAll,
}

/// What other threads report back.
enum Done {
    Picked(Pick, PathBuf),
    /// The first image of a new sequence, and its place in the graph.
    Sequence(PathBuf, Option<egui::Pos2>),
    /// The images of a sequence.
    Images(crate::application::sequence::Roll, Vec<PathBuf>),
    Lists(Sweep),
    Dismissed,
    Listed(Vec<PathBuf>),
    Info(PathBuf, Option<image_io::Info>, Vec<(String, String)>),
    StarNet(Option<starnet::Program>),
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
type Want = (NodeId, u64, [Option<(NodeId, u64)>; 2]);

/// The panels that are open at first: filmstrip and properties, not the scopes, and the console only around the
/// graph. Around the image ` opens it.
const fn usual(graph_first: bool) -> [bool; 5] {
    [true, true, graph_first, false, false]
}

/// The command prompt.
#[derive(Default)]
struct Cli {
    text: String,
    past: Vec<String>,
    /// How far back in `past` the prompt is.
    back: usize,
    focus: bool,
}

const DIGITS: [Key; 10] =
    [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];

const WELCOME: &str = "Drop an image here, or press Ctrl+O. It gets a subgraph of its own";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut args: Args) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut settings = Settings::load();
        // Scripts count on the usual places.
        settings.graph_first &= args.play.is_empty() && !args.bench;
        let graph_first = settings.graph_first;
        cc.egui_ctx.set_embed_viewports(!args.play.is_empty() && !args.windows); // scripts stay in one window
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
        let strip = Strip::new(settings.thumbs.clone(), wake.clone());
        let mut app = Self {
            engine: Engine::new(gpu.device.clone(), gpu.queue.clone(), budget, wake, gate.clone()),
            gate,
            size: [0; 2],
            doc: match args.nodes {
                _ if !args.bench => Doc::default(),
                Some(n) => Doc::long(n),
                None => Doc::fifty(),
            },
            path: vec![],
            tabs: vec![Tab::default()],
            level: Doc::default(),
            live: Live::default(),
            shelf: Shelf::new(settings.recipes.clone()),
            looks: Looks::new(settings.looks.clone()),
            settings,
            prefs: false,
            clip: Default::default(),
            keys: Default::default(),
            node_help: Default::default(),
            sizes: if graph_first { Sizes::graph_first() } else { Sizes::default() },
            history: History::default(),
            status: Status::default(),
            shown: None,
            part: None,
            reference: None,
            stars: None,
            layout: Layout { tight: graph_first, ..Default::default() },
            split: Compare::Wipe,
            against: None,
            pin: None,
            overlay: false,
            mask: None,
            scopes: Default::default(),
            summary: None,
            behind: None,
            plotted: None,
            plotting: false,
            ctx: cc.egui_ctx.clone(),
            hint: WELCOME.into(),
            asked: None,
            since: 0,
            pressed_at: 0.0,
            waiting: None,
            looked: None,
            subject: Default::default(),
            restretch: true,
            errors: HashMap::new(),
            written: HashMap::new(),
            swept: HashMap::new(),
            rolls: HashMap::new(),
            log_open: false,
            log_grew: false,
            renaming: None,
            folder: Default::default(),
            project: None,
            saved: Doc::default(),
            unlinked: 0,
            baking: vec![],
            asking: None,
            naming: None,
            after_save: None,
            quitting: false,
            title: String::new(),
            search: None,
            files: HashMap::new(),
            said: HashMap::new(),
            channels: HashMap::new(),
            depths: HashMap::new(),
            took: HashMap::new(),
            starnet: None,
            starnet_sought: false,
            views: HashMap::new(),
            back_on: None,
            followed: None,
            fresh: None,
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
            pace: Pace::default(),
            memory,
            memory_at: Instant::now(),
            log: vec![],
            show: usual(graph_first),
            layouts: [None; 2],
            log_seen: 0,
            graph_only: None,
            stats_of: None,
            by_mouse: false,
            full: None,
            space_down: None,
            peek: false,
            pops: [false; POPS.len()],
            pop_view: View { copy: true, ..View::start() },
            pop_graph: Graph::new(None),
            pop_shot: None,
            search_in: ViewportId::ROOT,
            image_rect: Rect::NOTHING,
            strip,
            graph_rect: Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 300.0)),
            bench: args.bench.then(Bench::new),
            play: (!args.play.is_empty()).then(|| Play::load(&args.play.remove(0))),
            args,
            frames_shown: 0,
        };
        app.log(format!("gpu   {} ({:?}, driver {})", info.name, info.backend, info.driver_info), TEXT);
        app.saved = app.doc.clone();
        app.refresh();
        if app.args.bench {
            app.stretch.mode = Mode::Autostretch; // as it always was measured
        } else {
            app.graph.select(app.doc.viewed);
            app.seek_starnet(&cc.egui_ctx);
        }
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
        self.log_grew = true;
        self.log.push((win::clock(), text, color));
        if self.log.len() > 2000 {
            self.log.drain(..500);
            self.log_seen = self.log_seen.saturating_sub(500);
        }
    }

    /// Call after the graph changed.
    fn refresh(&mut self) {
        // An undo can take away the subgraph that is open.
        while self.doc.level(&self.path).is_none() {
            self.path.pop();
        }
        self.tabs.retain(|t| t.path.is_empty() || self.doc.group_at(&t.path).is_some());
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
        let past = self.views.entry(self.path.clone()).or_default();
        if let Some(now) = self.level.viewed.filter(|v| past.last() != Some(v)) {
            past.push(now);
            if past.len() > 100 {
                past.remove(0);
            }
        }
        self.foretell();
        self.store_bakes();
    }

    /// Has the pixels of new baked nodes written to files.
    fn store_bakes(&mut self) {
        self.baking.retain(|f| f.file().is_none());
        let mut new: Vec<(NodeId, Frozen)> = vec![];
        for (path, flat) in &self.live.places.at {
            let (id, above) = path.split_last().unwrap();
            let node = self.doc.level(above).and_then(|d| d.nodes.get(id));
            let Some(f) = node.and_then(|n| n.unstored()) else { continue };
            if !self.baking.iter().chain(new.iter().map(|n| &n.1)).any(|b| b.same(f)) {
                new.push((*flat, f.clone()));
            }
        }
        new.sort_by_key(|n| n.0);
        for (flat, f) in new {
            self.engine.bake(self.live.seen.clone(), flat, f.clone(), self.settings.results.clone());
            self.baking.push(f);
            self.status = self.engine.status();
        }
    }

    /// Works out how many channels each node will have.
    fn foretell(&mut self) {
        let file = |p: &std::path::Path| Some(self.files.get(p).copied()??.channels);
        let (seen, mut all) = (&self.live.seen, Channels::new(&file));
        let file = |p: &std::path::Path| Some(self.files.get(p).copied()??.depth);
        let (mut each, mut out) = (Depths::new(&file), Depths::to_write(&file));
        let depth = |(i, n): (&NodeId, &Arc<crate::application::graph::doc::Node>)| {
            let depths = if n.kind == Kind::Write { &mut out } else { &mut each };
            Some((*i, depths.of(seen, *i)?))
        };
        self.depths = seen.nodes.iter().filter_map(depth).collect();
        self.channels = seen.nodes.keys().filter_map(|i| Some((*i, all.of(seen, *i)?))).collect();
    }

    /// Reads the headers of files that are new in the graph, on another thread.
    fn look_at_files(&mut self, ctx: &egui::Context) {
        let reads = self.live.seen.nodes.values().filter(|n| n.kind.reads()).map(|n| n.path().to_path_buf());
        let results = self.live.seen.nodes.values().filter_map(|n| Some(n.result.as_ref()?.path.clone()));
        let new = |p: &PathBuf| !p.as_os_str().is_empty() && !self.files.contains_key(p);
        for path in reads.chain(results).filter(new).collect::<std::collections::HashSet<_>>() {
            self.files.insert(path.clone(), None);
            self.background(ctx, move || {
                let info = image_io::info(&path).ok();
                let said = crate::application::io::meta::read(&path).list();
                Done::Info(path, info, said)
            });
        }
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
        self.switch(path);
        self.graph.select(select.or(self.level.viewed));
        self.close_menu();
    }

    /// Puts another level on the canvas, the way it was left. It gets a tab if it has none.
    fn switch(&mut self, path: Vec<NodeId>) {
        let g = &self.graph;
        let view = (!g.fit).then_some((g.zoom, g.pan));
        self.tabs.iter_mut().filter(|t| t.path == self.path).for_each(|t| t.view = view);
        self.add_tab(path.clone());
        self.path = path;
        self.refresh();
        let view = self.tabs.iter().find(|t| t.path == self.path).and_then(|t| t.view);
        self.graph.fit = view.is_none();
        if let Some(view) = view {
            (self.graph.zoom, self.graph.pan) = view;
        }
    }

    fn add_tab(&mut self, path: Vec<NodeId>) {
        if !self.tabs.iter().any(|t| t.path == path) {
            self.tabs.push(Tab { path, view: None });
        }
    }

    /// The graph itself stays.
    fn close_tab(&mut self, at: usize) {
        if at > 0 && at < self.tabs.len() {
            if self.tabs[at].path == self.path {
                let to = self.tabs[at - 1].path.clone();
                self.go(to, None);
            }
            self.tabs.remove(at);
        }
    }

    /// Closes the Tab menu and forgets the node or wire that waits for its place.
    fn close_menu(&mut self) {
        (self.search, self.graph.ghost, self.graph.loose, self.fresh) = (None, None, None, None);
    }

    /// Opens a subgraph on the canvas.
    fn enter(&mut self, id: NodeId) {
        if self.is_baked(id) {
            self.log("error a baked image has no graph to open; unpack it first".into(), ERROR);
        } else if self.level.nodes.get(&id).is_some_and(|n| n.group.is_some()) {
            let path = join(&self.path, id);
            // What the subgraph makes shows first, whatever was viewed in it before.
            if let Some(end) = self.doc.group_at(&path).map(|g| g.out) {
                self.history.look(&mut self.doc, &path, end);
            }
            self.go(path, None);
        } else {
            self.log("error select a subgraph to open it".into(), ERROR);
        }
    }

    fn is_baked(&self, id: NodeId) -> bool {
        self.level.nodes.get(&id).is_some_and(|n| n.group.is_some() && n.is_merged())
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
        let path = if matches!(edit, Import(_, None) | Sequence(_, None)) { vec![] } else { path };
        let here = path == self.path;
        if matches!(edit, View(_)) {
            self.pin = None; // whoever asks for a node wants to see it
        }
        let edit = match edit {
            // Where several outputs leave the nodes, the last one named counts: what one sees, or else the
            // node that was selected last. Write nodes stay outside.
            Merge { ids, bake: true } if here && matches!(ids[..], [id] if self.is_baked(id)) => {
                self.log("error this node is a baked image already".into(), ERROR);
                return false;
            }
            Merge { mut ids, bake } if here => {
                let write = |i: &NodeId| self.level.nodes.get(i).is_some_and(|n| n.kind == Kind::Write);
                if !ids.iter().all(write) {
                    ids.retain(|i| !write(i));
                }
                let seen = [self.graph.selected, self.level.viewed];
                for id in seen.into_iter().flatten() {
                    if let Some(at) = ids.iter().position(|i| *i == id) {
                        let id = ids.remove(at);
                        ids.push(id);
                    }
                }
                Merge { ids, bake }
            }
            e => e,
        };
        if here && self.colors_a_mask(&edit) {
            self.log(format!("error {}", crate::application::ui::graph_view::NO_MASK), ERROR);
            return false;
        }
        let folds =
            matches!(edit, Merge { bake: false, .. } | Add { kind: Kind::Group, .. } | Import(..) | Sequence(..));
        let added = here
            && matches!(
                edit,
                Add { .. }
                    | Insert { .. }
                    | Place { .. }
                    | Stretch { .. }
                    | Duplicate(_)
                    | Merge { .. }
                    | Import(..)
                    | Sequence(..)
                    | Frame { .. }
            );
        // A new node is shown as soon as it has an image.
        let new = here && matches!(edit, Add { .. } | Insert { .. } | Place { .. });
        let fed = if let Connect { to, .. } = edit { self.fresh.filter(|f| here && *f == to) } else { None };
        // The contents of a subgraph are selected when they come out, and so is what was pasted.
        let unpack = here && matches!(edit, Unpack(_) | Paste { .. });
        let before: Option<Vec<NodeId>> = unpack.then(|| self.level.nodes.keys().copied().collect());
        let turned = if let Bypass(id) = edit { here.then_some(id) } else { None };
        // Nobody wants to read about each node that was moved around.
        let quiet = self.by_mouse && matches!(edit, Move { .. } | Shift { .. } | Route { .. });
        match self.history.run_at(&mut self.doc, &path, edit) {
            Ok(Ran::New(_) | Ran::Joined(_)) if quiet => self.log_open = false,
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
        let on = |id: &NodeId| self.level.viewed == Some(*id) && self.level.nodes.get(id).is_some_and(|n| !n.bypass);
        self.back_on = turned.filter(on);
        if let Some(id) = if new { self.level.last_added() } else { fed } {
            let shows = self.level.nodes[&id].output().is_some() && self.level.has_image(id);
            self.fresh = (!shows).then_some(id);
            if shows && self.level.viewed != Some(id) {
                self.history.view_too(&mut self.doc, &path, id);
                self.refresh();
            }
        }
        if added {
            self.graph.select(self.level.last_added());
        }
        // A new subgraph gets a tab.
        if folds && let Some(id) = self.doc.level(&path).and_then(|d| d.last_added()) {
            let path = join(&path, id);
            if self.doc.group_at(&path).is_some() {
                self.add_tab(path);
            }
        }
        if let Some(before) = before {
            let new: Vec<_> = self.level.nodes.keys().copied().filter(|i| !before.contains(i)).collect();
            if !new.is_empty() {
                self.graph.select_all(new);
            }
        }
        true
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        self.history.end_gesture();
        let selected = self.graph.selected;
        match cmd {
            Cmd::New => self.leave(ctx, Leave::New),
            Cmd::OpenProject => self.leave(ctx, Leave::Open(None)),
            Cmd::Save => self.save(ctx, self.project.clone()),
            Cmd::SaveAs => self.save(ctx, None),
            Cmd::CommandLine => {
                // Nothing else may cover the console or keep the keyboard.
                self.fill_window(false);
                self.close_menu();
                self.renaming = None;
                egui::Popup::close_all(ctx);
                (self.show[2], self.cli.focus) = (true, true);
            }
            Cmd::AddNode => {
                if self.search.is_some() {
                    return self.close_menu();
                }
                self.close_menu();
                let pointer = ctx.pointer_latest_pos().filter(|p| self.graph_rect.contains(*p));
                let at = pointer.map_or(self.middle(), |p| self.graph.under(self.graph_rect, p));
                let inside = !self.path.is_empty();
                let recipes = self.offered(None);
                self.search = Some(Search::new(at, pointer.is_none(), |k| belongs(k, inside)).with(recipes));
            }
            Cmd::Compare(to) => self.compare(to),
            Cmd::StepBack => self.step(true),
            Cmd::StepForward => self.step(false),
            Cmd::Help => cli::help().into_iter().for_each(|l| self.log(l, QUIET)),
            Cmd::Syntax => expr::syntax().into_iter().for_each(|l| self.log(l, QUIET)),
            Cmd::Keys => self.keys.open ^= true,
            Cmd::NodeReference => match self.graph.selected.and_then(|i| self.level.nodes.get(&i)) {
                Some(n) if !self.node_help.open && n.kind != Kind::Group => self.node_help.show(n.kind),
                _ => self.node_help.open ^= true,
            },
            Cmd::About => {
                let about = format!("{} {} · MIT license · open source", crate::NAME, env!("CARGO_PKG_VERSION"));
                self.log(about, TEXT);
                self.log("The licenses of the font and the libraries it is built from: Help > Licenses.".into(), QUIET);
                self.show[2] = true;
            }
            Cmd::Docs(page) => self.open_docs(&crate::application::docs::folder().join(page)),
            Cmd::Open => self.pick_file(ctx, Pick::Open(None)),
            Cmd::ImportSequence => self.pick_file(ctx, Pick::Sequence),
            Cmd::Image(by) => self.step_image(ctx, by as i64),
            Cmd::Export | Cmd::ExportAll => {
                let first = |kind| self.doc.nodes.iter().find(|(_, n)| n.kind == kind).map(|(i, _)| *i);
                let writes = |id: &NodeId| self.level.nodes.get(id).is_some_and(|n| n.kind.writes());
                if cmd == Cmd::ExportAll {
                    let write = |id: &NodeId| self.path.is_empty() && self.level.nodes[id].kind == Kind::Write;
                    match selected.filter(writes).filter(write).or_else(|| first(Kind::Write)) {
                        Some(id) => self.export_all(ctx, id),
                        None => self.log("error the graph has no Write node".into(), ERROR),
                    }
                } else {
                    let here = selected.filter(writes).map(|id| join(&self.path, id));
                    match here.or_else(|| first(Kind::Write).or_else(|| first(Kind::Reel)).map(|id| vec![id])) {
                        Some(node) => self.export(ctx, node),
                        None => self.log("error the graph has no Write node".into(), ERROR),
                    }
                }
            }
            Cmd::Undo => {
                if let Some((text, path)) = self.history.undo(&mut self.doc) {
                    self.show_step(path);
                    self.log(format!("> undo ({})", brief(&text)), TEXT);
                }
            }
            Cmd::Redo => {
                if let Some((text, path)) = self.history.redo(&mut self.doc) {
                    self.show_step(path);
                    self.log(format!("> redo ({})", brief(&text)), TEXT);
                }
            }
            Cmd::Copy => _ = self.copy(ctx),
            Cmd::Cut => {
                if self.copy(ctx) {
                    self.run(ctx, Cmd::Delete);
                }
            }
            Cmd::Paste => self.paste(ctx),
            Cmd::Swap => selected.into_iter().for_each(|id| self.swap_dialog(id)),
            Cmd::Dot => {
                self.close_menu();
                let at = self.graph_pointer(ctx);
                match at.and_then(|p| self.graph.wire_at(p)) {
                    Some((from, to, input, pos)) => {
                        self.edit(Edit::PlaceOn { kind: Kind::Dot, pos, from, to, input });
                    }
                    None => self.graph.ghost = Some(ghost(Kind::Dot, at.unwrap_or(self.middle()), None, vec![])),
                }
            }
            Cmd::Frame => {
                self.close_menu();
                let pos = Graph::on_grid(self.graph_pointer(ctx).unwrap_or(self.middle()));
                if self.edit(Edit::Frame { ids: self.graph.selection(), pos }) {
                    // Its title is what one wants to write next.
                    self.renaming = self.level.last_added().map(|id| (self.path.clone(), id, None));
                }
            }
            Cmd::SaveRecipe => self.name_recipe(),
            Cmd::Recipes => self.list_recipes(),
            Cmd::RecipeFolder => self.open_recipe_folder(),
            Cmd::Preferences => self.prefs ^= true,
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
                if let Some(after) = self.shown_here().filter(|_| self.shown.is_some())
                    && self.edit(Edit::Stretch { after, mtf: self.stretch.as_node() })
                {
                    // Or the image would be stretched twice. The new node can take the place of the viewed one, as
                    // the output of a subgraph does, and then nothing else sets the sliders again.
                    self.restretch = true;
                    // Where the image is known to be linear, the view finds out by itself that it no longer is.
                    if self.linear(after) != Some(true) {
                        self.stretch.mode = Mode::Linear;
                    }
                }
            }
            Cmd::Add(kind) => {
                self.edit(Edit::Add { kind, pos: self.middle() });
            }
            Cmd::View | Cmd::Bypass | Cmd::Freeze => {
                if let Some(id) = selected {
                    match cmd {
                        Cmd::View => self.toggle_view(id),
                        Cmd::Bypass => _ = self.edit(Edit::Bypass(id)),
                        _ => _ = self.edit(Edit::Freeze(id)),
                    }
                }
            }
            Cmd::Template => selected.into_iter().for_each(|id| self.template(id)),
            Cmd::Into => selected.into_iter().for_each(|id| self.enter(id)),
            Cmd::Up => self.leave_level(),
            Cmd::Arrow(dx, 0) if matches!(self.layout.compare, Compare::Wipe | Compare::Halves) => self.step(dx < 0),
            Cmd::Arrow(dx, dy) => self.graph.walk(dx, dy),
            Cmd::Clear => self.log.clear(),
            Cmd::Reload => {
                self.files.clear();
                self.look_again(ctx);
                self.strip.thumbs.forget();
                self.asked = None; // also notices files that changed on disk
                self.refresh();
            }
            Cmd::Channel(by) => {
                self.layout.channel = (self.layout.channel as i8 + by).rem_euclid(4) as usize;
            }
            Cmd::NewGraph => {
                if self.edit_at(vec![], Edit::Add { kind: Kind::Group, pos: self.free_place() })
                    && let Some(id) = self.doc.last_added()
                {
                    self.go(vec![id], None);
                }
            }
            Cmd::Layout(graph_first) => {
                let was = self.graph_only.take().unwrap_or(self.show);
                self.layouts[self.settings.graph_first as usize] = Some(was);
                self.settings.graph_first = graph_first;
                if let Err(e) = self.settings.save() {
                    self.log(format!("error {e}"), ERROR);
                }
                self.reset_layout(ctx);
                if let Some(show) = self.layouts[graph_first as usize] {
                    self.show = show;
                }
                (self.view.fit, self.graph.fit) = (true, true);
            }
            Cmd::FitGraph => self.graph.fit = true,
            Cmd::Rename => self.renaming = selected.map(|id| (self.path.clone(), id, None)),
            Cmd::Pop(i) => self.pops[i] ^= true,
            Cmd::FullImage => self.fill_window(self.full.is_none()),
            Cmd::FullGraph => match self.graph_only.take() {
                Some(show) => self.show = show,
                None => self.graph_only = Some(std::mem::take(&mut self.show)),
            },
            Cmd::Cancel if self.full.is_some() => self.fill_window(false),
            Cmd::Cancel => self.engine.cancel(),
            Cmd::Exit => self.leave(ctx, Leave::Exit),
            Cmd::PreviewSelected => {
                self.settings.preview_selected ^= true;
                if let Err(e) = self.settings.save() {
                    self.log(format!("error {e}"), ERROR);
                }
                self.followed = None;
            }
            Cmd::ZoomIn => self.view.set_zoom(self.view.zoom * 1.25, Vec2::ZERO),
            Cmd::ZoomOut => self.view.set_zoom(self.view.zoom / 1.25, Vec2::ZERO),
            Cmd::Fit => self.view.fit = true,
            Cmd::Actual => self.view.set_zoom(1.0, Vec2::ZERO),
            Cmd::Filmstrip => self.show[0] ^= true,
            Cmd::Properties => self.show[1] ^= true,
            Cmd::Console => self.show[2] ^= true,
            Cmd::Scopes => {
                self.show[3] ^= true;
                self.sizes.set = 2; // it opens in its usual size
            }
            Cmd::Statistics => {
                self.show[4] ^= true;
                self.sizes.set = 2;
            }
            Cmd::PrintStatistics => match self.statistics() {
                Some((numbers, about)) => {
                    statistics::text(&numbers, &about).lines().for_each(|l| self.log(l.into(), TEXT))
                }
                None => self.log("warning nothing is viewed".into(), WARN),
            },
            Cmd::Pin => {
                self.pin = if self.pin.is_some() { None } else { self.subject_path() };
            }
            Cmd::MaskOverlay => self.overlay ^= true,
            Cmd::ResetLayout => self.reset_layout(ctx),
            Cmd::Scale(by) => {
                let now = ctx.zoom_factor();
                let to = if by == 0 { USUAL_SCALE } else { now + by as f32 * 0.05 };
                match self.settings.set_scale(to) {
                    Ok(scale) => {
                        ctx.set_zoom_factor(scale);
                        self.log(format!("zoom {:.0}%", scale * 100.0), TEXT);
                    }
                    Err(e) => self.log(format!("error {e}"), ERROR),
                }
            }
        }
        ctx.request_repaint();
    }

    /// Where the mouse is in the graph.
    fn graph_pointer(&self, ctx: &egui::Context) -> Option<egui::Pos2> {
        let p = ctx.pointer_latest_pos().filter(|p| self.graph_rect.contains(*p))?;
        Some(self.graph.under(self.graph_rect, p))
    }

    /// Asks what kind a node is to become.
    fn swap_dialog(&mut self, id: NodeId) {
        self.close_menu();
        let Some(n) = self.level.nodes.get(&id) else { return };
        let (name, at, inside) = (n.name.clone(), self.middle(), !self.path.is_empty());
        let fits = |k: Kind| belongs(k, inside) && self.level.can_swap(id, k);
        if !crate::application::graph::doc::KINDS.into_iter().any(fits) {
            return self.log(format!("error {name} cannot become another node"), ERROR);
        }
        let mut search = Search::new(at, false, fits);
        search.swap = Some((id, name));
        self.search = Some(search);
    }

    /// The panels of the chosen layout, in their usual sizes.
    fn reset_layout(&mut self, ctx: &egui::Context) {
        let sizes = if self.settings.graph_first { Sizes::graph_first() } else { Sizes::default() };
        (self.show, self.sizes, self.graph_only) = (usual(self.settings.graph_first), sizes, None);
        ctx.data_mut(|d| d.remove_by_type::<egui::containers::panel::PanelState>());
        self.layout.tight = self.settings.graph_first;
    }

    /// Below everything in the main graph.
    fn free_place(&self) -> egui::Pos2 {
        let low = self.doc.nodes.values().map(|n| n.pos.y).fold(-70.0, f32::max);
        pos2(24.0, low + 150.0)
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
        self.switch(path);
        if moved {
            self.graph.select(self.level.viewed);
        }
    }

    /// V shows a node, and on the viewed node it goes back to the one before.
    fn toggle_view(&mut self, id: NodeId) {
        self.followed = self.graph.selected; // the flag counts more than the selection
        let pinned = self.pin.take().map(|p| p == join(&self.path, id));
        let (viewed, on) = (self.level.viewed == Some(id), self.level.nodes.get(&id).is_some_and(|n| !n.bypass));
        // Taking the pin off shows this node already, or hides it.
        if on && pinned.is_some_and(|p| p != viewed) {
            return;
        }
        if self.back_on.take() == Some(id) && viewed && on {
            // Bypass, bypass, V: whoever does that wants to see the node, and it took the view back already.
            self.log("this node is viewed already; V again goes back to the one before".into(), QUIET);
            return;
        }
        if !viewed || !on {
            self.edit(Edit::View(id));
            return;
        }
        let past = self.views.entry(self.path.clone()).or_default();
        past.pop();
        let mut before = None;
        while let Some(last) = past.pop() {
            if last != id && self.level.nodes.get(&last).is_some_and(|n| n.output().is_some() && !n.bypass) {
                before = Some(last);
                break;
            }
        }
        // With no view before it, V goes to what feeds the node, so that it always turns the view off.
        let feeds = || {
            let n = self.level.nodes.get(&id)?;
            let shows = |i: &NodeId| self.level.nodes.get(i).is_some_and(|f| f.output().is_some() && !f.bypass);
            self.level.behind(id).filter(shows).or_else(|| n.inputs.iter().flatten().copied().find(shows))
        };
        match before.or_else(feeds) {
            Some(other) => _ = self.edit(Edit::View(other)),
            None => {
                self.views.entry(self.path.clone()).or_default().push(id);
                self.log("nothing feeds this node, so there is nothing else to view".into(), QUIET);
            }
        }
    }

    /// With Preview Selected, views a node that was just selected. That is no step to undo.
    fn follow_selection(&mut self) {
        let picked = std::mem::take(&mut self.graph.picked);
        if self.pin.is_some() {
            return;
        }
        if !picked && self.graph.selected == self.followed {
            return;
        }
        self.followed = self.graph.selected;
        let shows = |id: &NodeId| {
            let image = matches!(self.level.nodes.get(id).and_then(|n| n.output()), Some(Ty::Image | Ty::Mask));
            // Viewing a bypassed node would turn it on again, and a click must not do that.
            let on = self.level.nodes.get(id).is_some_and(|n| !n.bypass);
            image && on && self.level.has_image(*id) && self.level.viewed != Some(*id)
        };
        if let Some(id) = self.followed.filter(|_| self.settings.preview_selected).filter(shows) {
            self.history.look(&mut self.doc, &self.path, id);
            self.refresh();
            self.ctx.request_repaint();
        }
    }

    /// Puts the REF flag on a node, or back to its usual place. A/B stays on or off.
    fn template(&mut self, id: NodeId) {
        let path = join(&self.path, id);
        if self.against.as_ref() == Some(&path) {
            self.against = None;
            return;
        }
        if !matches!(self.level.nodes.get(&id).and_then(|n| n.output()), Some(Ty::Image | Ty::Mask)) {
            return self.log("error the reference must be an image or a mask".into(), ERROR);
        }
        self.against = Some(path).filter(|p| self.usual_reference().as_ref() != Some(p));
    }

    /// The Read File that the viewed node comes from, else the first one there is.
    fn usual_reference(&self) -> Option<Vec<NodeId>> {
        let (seen, place) = (&self.live.seen, &self.live.places.place);
        let source = self.subject_id().and_then(|v| seen.chain(v).pop());
        let read = |i: &NodeId| seen.nodes[i].kind.reads();
        // Something merged can hold its own file. It is as far back as one can look then.
        let ends = source.filter(|i| read(i) || seen.nodes[i].is_merged());
        let first = || place.iter().filter(|(i, _)| seen.nodes.get(i).is_some_and(|_| read(i))).map(|(_, p)| p).min();
        ends.and_then(|i| place.get(&i)).or_else(first).cloned()
    }

    /// The node with the REF flag, by its path. There is always one as long as there is a Read File.
    fn reference_path(&self) -> Option<Vec<NodeId>> {
        self.against.clone().filter(|p| self.live.places.at.contains_key(p)).or_else(|| self.usual_reference())
    }

    /// The nodes that the arrow keys choose from as reference, nearest first.
    fn references(&self) -> Vec<Vec<NodeId>> {
        let Some(path) = self.subject_path() else { return vec![] };
        let (id, above) = path.split_last().unwrap();
        let Some(level) = self.doc.level(above) else { return vec![] };
        let mut all: Vec<_> = level.chain(*id).into_iter().skip(1).map(|i| join(above, i)).collect();
        let usual = self.usual_reference().filter(|p| !all.contains(p) && *p != path);
        all.extend(usual);
        all
    }

    /// Moves the reference one node up or down the graph, and around at the ends.
    fn step(&mut self, back: bool) {
        let nodes = self.references();
        if nodes.is_empty() || !matches!(self.layout.compare, Compare::Wipe | Compare::Halves) {
            return;
        }
        let last = nodes.len() - 1;
        let now = self.reference_path();
        let at = nodes.iter().position(|n| Some(n) == now.as_ref()).unwrap_or(last);
        let to = if back { (at + 1) % nodes.len() } else { at.checked_sub(1).unwrap_or(last) };
        self.against = Some(nodes[to].clone()).filter(|p| self.usual_reference().as_ref() != Some(p));
    }

    /// The viewed node and its input, if it can show a region.
    fn region_nodes(&self) -> Option<[Vec<NodeId>; 2]> {
        let path = self.subject_path()?;
        let (id, above) = path.split_last().unwrap();
        let level = self.doc.level(above)?;
        level.nodes.get(id).filter(|n| n.kind.previews())?;
        let before = join(above, level.before(*id)?);
        Some([path, before])
    }

    /// The node that the viewer is on: the pinned one, or else the viewed one.
    fn subject_path(&self) -> Option<Vec<NodeId>> {
        let viewed = self.level.viewed.filter(|id| self.level.nodes.contains_key(id));
        let pin = self.pin.clone().filter(|p| self.live.places.at.contains_key(p));
        pin.or_else(|| viewed.map(|v| join(&self.path, v)))
    }

    /// The same in the flat graph.
    fn subject_id(&self) -> Option<NodeId> {
        let path = self.subject_path()?;
        Some(self.live.places.at.get(&path).copied().unwrap_or(*path.last()?))
    }

    /// The same if it is in the graph that is open.
    fn shown_here(&self) -> Option<NodeId> {
        let path = self.subject_path()?;
        path.split_last().filter(|(_, above)| *above == self.path).map(|(id, _)| *id)
    }

    fn name_of(&self, path: &[NodeId]) -> Option<&str> {
        let (id, above) = path.split_last()?;
        Some(&self.doc.level(above)?.nodes.get(id)?.name)
    }

    /// The image that a mask is to lie over, and the mask: that of the selected node, or else of the shown one.
    /// A mask that is viewed itself lies over the image that it was made from.
    fn covered(&self) -> Option<(NodeId, NodeId)> {
        let (flat, shown) = (&self.live.seen, self.subject_id()?);
        let is = |i: NodeId, ty: Ty| flat.nodes.get(&i).is_some_and(|n| n.output() == Some(ty));
        let of = |i: NodeId| {
            if is(i, Ty::Mask) {
                return Some(i);
            }
            let n = flat.nodes.get(&i)?;
            n.sockets().iter().zip(&n.inputs).find(|(ty, _)| **ty == Ty::Mask).and_then(|(_, from)| *from)
        };
        let good = |i: &NodeId| flat.has_image(*i) && !flat.nodes[i].bypass;
        let selected = self.graph.selected.map(|s| self.flat_id(s)).and_then(of).filter(good);
        let mask = selected.or_else(|| of(shown).filter(good))?;
        let image =
            if is(shown, Ty::Mask) { flat.chain(shown).into_iter().find(|i| is(*i, Ty::Image))? } else { shown };
        Some((image, mask))
    }

    /// The node to show, and the one to show it against, by their numbers in the flat graph.
    fn target(&self) -> Option<(NodeId, Option<NodeId>)> {
        let (id, reference) = self.compared()?;
        let over = if self.overlay { self.covered() } else { None };
        Some((over.map_or(id, |o| o.0), reference))
    }

    fn compared(&self) -> Option<(NodeId, Option<NodeId>)> {
        let viewed = self.subject_id();
        match self.layout.compare {
            Compare::Off => viewed.map(|v| (v, None)),
            Compare::Region => {
                let before = self.region_nodes().and_then(|[_, b]| self.live.places.at.get(&b).copied());
                viewed.map(|v| (v, before))
            }
            Compare::Wipe | Compare::Halves => {
                let chosen = self.reference_path().and_then(|p| self.live.places.at.get(&p).copied());
                // An empty Read File can have the flag, but there is nothing to compare with yet.
                let full = |i: &NodeId| !sources(&self.live.seen, *i).iter().any(|f| f.as_os_str().is_empty());
                viewed.map(|v| (v, chosen.filter(|c| *c != v).filter(full)))
            }
        }
    }

    /// Runs a typed command.
    fn run_line(&mut self, ctx: &egui::Context, text: &str) {
        self.history.end_gesture();
        let line = cli::parse(&self.level, text, self.middle());
        // Graph commands write their own line.
        if !matches!(
            line,
            Ok(Line::Edit(_) | Line::Cmd(Cmd::Undo | Cmd::Redo) | Line::Export(_) | Line::ExportAll(_) | Line::Run(_))
        ) {
            self.log(format!("> {text}"), TEXT);
        }
        match line {
            Ok(Line::Edit(Edit::Sequence(path, at))) => self.import_sequence(ctx, path, at),
            Ok(Line::Edit(e)) => self.run_edits(ctx, vec![e]),
            Ok(Line::Cmd(c)) => self.run(ctx, c),
            Ok(Line::Open(p)) => self.open_any(ctx, p),
            Ok(Line::SaveAs(p)) => self.save(ctx, Some(p)),
            Ok(Line::Export(id)) => self.export_node(ctx, id),
            Ok(Line::ExportAll(id)) => self.export_all(ctx, id),
            Ok(Line::Image(n)) => self.go_to_image(ctx, n),
            Ok(Line::Run(id)) => self.run_starnet(ctx, id),
            Ok(Line::Recipe(name, after)) => self.recipe_line(ctx, &name, after),
            Ok(Line::SaveRecipe(name)) => self.save_recipe(&name),
            Ok(Line::Look(id, name)) => self.set_look(ctx, id, &name),
            Ok(Line::SaveLook(id, name)) => self.save_look(id, &name),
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
        // Maybe it was installed in the meantime.
        let back = ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)));
        if back && !self.args.bench {
            self.look_again(ctx);
        }
        if back && self.starnet.is_none() && self.starnet_sought && !self.args.bench {
            self.seek_starnet(ctx);
        }
        while let Some(m) = self.engine.poll() {
            self.receive(m);
        }
        self.status = self.engine.status();
        self.strip.thumbs.poll(ctx);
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
            Msg::Image { id, .. } | Msg::Summary { id, .. } | Msg::Scope { id, .. }
                if self.asked.is_none() || id < self.since => {}
            Msg::Image { id, img, reference, mask, part, stars, at, summary } => {
                self.stars = stars;
                if let Some(v) = self.gpu.renderer.write().callback_resources.get_mut::<viewer::Gpu>() {
                    let first = if part.is_some() { 2 } else { 0 };
                    v.set_image(&self.gpu.device, first, &img.view);
                    if let Some(r) = &reference {
                        v.set_image(&self.gpu.device, first + 1, &r.view);
                    }
                    if let Some(m) = &mask {
                        v.set_image(&self.gpu.device, viewer::MASK_SLOT + part.is_some() as usize, &m.view);
                    }
                }
                if let Some([l, t, r, b]) = part {
                    let rect = Rect::from_min_max(pos2(l, t), pos2(r, b));
                    self.part = Some(viewer::Part { img, reference, mask, rect });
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
                (self.shown, self.reference, self.mask) = (Some(img), reference, mask);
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
            Msg::Scope { histogram, small, .. } => {
                if let Some(s) = &mut self.summary {
                    (s.histogram, s.small) = (histogram, small);
                }
            }
            Msg::Failed { node, text, export } => {
                let path = self.live.places.place.get(&node).cloned().unwrap_or(vec![node]);
                let (id, above) = path.split_last().unwrap();
                let found = self.doc.level(above).and_then(|d| d.nodes.get(id));
                let name = found.map_or("baked node", |n| &n.name).to_owned();
                self.log(format!("error {name}: {text}"), ERROR);
                if !export {
                    (self.shown, self.part, self.reference, self.summary) = (None, None, None, None);
                    self.hint = format!("{name}: {text}");
                }
                self.errors.insert(path, (text, export));
            }
            Msg::Ran { node, path, key, made, seconds } => {
                self.history.end_gesture();
                let Some(at) = self.live.places.place.get(&node).cloned() else { return };
                let (id, above) = at.split_last().unwrap();
                if self.edit_at(above.to_vec(), Edit::Result { id: *id, path, key: Some(key) }) {
                    self.errors.remove(&at);
                    self.log(format!("starnet done · {seconds:.1} s"), TEXT);
                    self.took.insert(node, seconds);
                    if let Some(why) = made.coarse {
                        self.log(format!("warn  the image went through StarNet at 16 bits: {why}"), WARN);
                    }
                    let cut = made.cut;
                    if cut > 0 {
                        let text = format!("warn  {cut} values outside 0 to 1 were cut off; stretch the input less");
                        self.log(text, WARN);
                    }
                }
            }
            Msg::Plot { key, plot } if self.plotted == Some(key) => {
                let picture = self.ctx.load_texture("input", plot.picture, Default::default());
                self.behind = Some(Behind { tones: plot.tones, some: plot.some, picture, size: plot.size });
                self.plotting = false;
            }
            Msg::Plot { .. } => {}
            Msg::Thumb { key, picture } => self.got_thumb(key, picture),
            Msg::Cancelled(what) => self.log(format!("{what} cancelled"), WARN),
            Msg::Baked { node, frozen, path, seconds } => {
                let at = self.live.places.place.get(&node);
                let name = at.and_then(|p| self.doc.level(&p[..p.len() - 1])?.nodes.get(p.last()?));
                let name = name.map_or("node".into(), |n| n.name.to_lowercase());
                self.log(format!("bake {name} · 32F · {} · {seconds:.2} s", path.display()), TEXT);
                frozen.store(path);
                self.baking.retain(|f| f.file().is_none());
            }
            Msg::Skipped { file, text } => {
                let file = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.log(format!("error {file}: {text}"), ERROR);
            }
            Msg::Swept { node, key, folder, written, count, stopped, seconds } => {
                let done = format!("{written} of {count} images to {} · {}", folder.display(), duration(seconds));
                if stopped {
                    self.log(format!("export stopped after {done}"), WARN);
                } else if written < count {
                    self.log(format!("warn  wrote {done}"), WARN);
                } else {
                    self.swept.insert(node, key);
                    let time = duration(seconds);
                    self.log(format!("write {count} images to {} · {time}", folder.display()), TEXT);
                }
            }
            Msg::Reeled { node, key, folder, count, seconds } => {
                self.written.insert(node, key);
                self.log(format!("write {count} images to {} · {seconds:.2} s", folder.display()), TEXT);
            }
            Msg::Exported { node, key, path, seconds } => {
                self.written.insert(node, key);
                self.log(format!("write {} · {seconds:.2} s", path.display()), TEXT);
            }
        }
    }

    /// Asks for what the properties of the selected node show about its input.
    fn request_plot(&mut self) {
        let node = self.graph.selected.and_then(|id| Some((id, self.level.nodes.get(&id)?)));
        let input = node.filter(|(_, n)| n.kind.shows_input()).and_then(|(id, n)| match n.inputs[0] {
            // One that works without a wire has an image in the flat graph.
            None if n.kind.spec().free => self.live.seen.nodes.get(&self.flat_id(id))?.inputs[0],
            from => from.map(|i| self.flat_id(i)),
        });
        let input = input.filter(|i| self.live.seen.nodes.contains_key(i));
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

    /// An image that was stretched already needs no stretch in the view. Waits until that image is there.
    fn follow_data(&mut self) {
        let Some((id, _)) = self.target().filter(|_| self.shown.is_some() && self.waiting.is_none()) else { return };
        let done = is_linear(&self.live.seen, id, &|n| self.file_linear(n)) == Some(false);
        if std::mem::replace(&mut self.stretch.normalized, done) != done && self.stretch.mode == Mode::Autostretch {
            if let Some(s) = &self.summary {
                self.stretch.reset(&s.stats);
            }
            self.changed_at = Some(self.frame_start);
        }
    }

    /// Asks the engine for the viewed node when its pixels can have changed.
    fn request(&mut self) {
        self.request_plot();
        let Some((id, reference)) = self.target() else {
            (self.shown, self.part, self.summary, self.asked) = (None, None, None, None);
            let empty = self.doc.nodes.values().all(|n| n.kind.writes());
            self.hint = if empty { WELCOME } else { "Click V on a node to view it" }.into();
            return;
        };
        let flat = &self.live.seen;
        let is_mask = |id| flat.nodes.get(&id).and_then(|n| n.output()) == Some(Ty::Mask);
        self.stretch.masks = [is_mask(id), reference.is_some_and(is_mask)];
        let key = |id| Keys::of(flat, id);
        let mask = if self.overlay { self.covered().map(|o| o.1) } else { None };
        let want = (id, key(id), [reference, mask].map(|n| n.map(|n| (n, key(n)))));
        let look = self.look();
        self.engine.look(look);
        if self.asked == Some(want) {
            // Somebody moved on to pixels that the first cook left out, and the whole image did not come yet.
            if let Some(p) = &self.part
                && self.looked != Some(look)
                && (!p.rect.contains_rect(self.view.seen) || look.level() < p.img.reduced)
            {
                self.looked = Some(look);
                self.waiting = Some(self.engine.view(flat.clone(), id, reference, mask, None, false));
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
        // Nothing comes into this subgraph yet. That is no mistake.
        if flat
            .chain(id)
            .last()
            .is_some_and(|i| flat.nodes[i].kind == Kind::Input && flat.nodes[i].inputs.iter().all(|i| i.is_none()))
        {
            (self.shown, self.part, self.summary, self.asked) = (None, None, None, None);
            self.hint = "Nothing comes in yet. Press Tab to add a Read File, or connect the subgraph".into();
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
        let number = self.engine.view(flat.clone(), id, reference, mask, at, fresh);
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
            if n.kind == Kind::Write {
                detail = match target(&self.live.flat, id) {
                    Some(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    None => "no folder chosen".into(),
                };
            }
            let steps = if n.kind == Kind::Reel { self.steps(&path) } else { vec![] };
            if n.kind == Kind::Reel {
                let count = steps.len();
                detail = match n.path().file_name() {
                    _ if n.path().as_os_str().is_empty() => "no folder chosen".into(),
                    name => name.unwrap_or(n.path().as_os_str()).to_string_lossy().into_owned(),
                };
                detail = format!("{count} step{} · {detail}", if count == 1 { "" } else { "s" });
            }
            if n.is_merged() {
                detail = format!("BAKED · {detail}");
            }
            if (n.kind == Kind::Sequence || n.is_live_group())
                && let Some(turn) = self.turn_label(&path)
            {
                detail = format!("{turn} · {detail}");
            }
            let quiet = matches!(n.kind, Kind::Dot | Kind::Frame);
            let mut tip = if quiet { String::new() } else { format!("{}\n{detail}", n.name) };
            // Only what makes one wait is worth a place on the node.
            let took = self.took.get(&flat).copied().filter(|_| n.result.is_some());
            let slow = took.or(cooked.filter(|_| !n.kind.reads()).map(|c| c.ms / 1e3).filter(|s| *s >= 1.0));
            if let Some(s) = slow {
                detail += &format!(" · {}", duration(s));
            }
            let mut state = State::Idle;
            if n.kind == Kind::Write && !n.path().as_os_str().is_empty() {
                let current = self.written.get(&id) == Some(&Keys::of(&self.live.flat, id))
                    || self.swept.get(&id).is_some_and(|k| *k == sequences::without_images(&self.live.flat, id));
                state = if current { State::Idle } else { State::Stale };
            }
            if n.kind == Kind::Reel && !steps.is_empty() && !n.path().as_os_str().is_empty() {
                let current = self.written.get(&flat) == Some(&self.reel_key(n, &steps));
                state = if current { State::Idle } else { State::Stale };
            }
            if n.kind == Kind::StarNet && n.result.is_none() && self.starnet.as_ref().is_some_and(|p| !p.float) {
                state = State::DepthWarn;
            }
            let no_tool = n.kind == Kind::StarNet && self.starnet_sought && self.starnet.is_none();
            if n.is_merged() {
                state = State::Merged;
            }
            if self.live.stale.contains(&path) {
                state = State::Stale;
            }
            let empty = n.kind.reads() && n.path().as_os_str().is_empty(); // it waits for a file
            if no_tool {
                state = State::NoTool;
                if n.result.is_none() {
                    detail = "the StarNet2 program was not found".into();
                }
                tip += "\nStarNet2 was not found. The properties say how to get it.";
            }
            if let Some(e) = error(&path).filter(|_| !empty && !no_tool) {
                tip = format!("{}\n{e}", n.name);
                (state, detail) = (State::Error, e.clone());
            }
            if let Some(place) = self.status.queue.iter().position(|q| *q == flat).filter(|p| *p > 0) {
                (state, detail) = (State::Queued, format!("QUEUED #{place}"));
            }
            if let Some(j) = job(id) {
                state = State::Running(j.progress);
                detail =
                    format!("RUNNING {:.0}% · {}", j.progress * 100.0, duration(j.started.elapsed().as_secs_f32()));
            }
            Node {
                id,
                pos: n.pos,
                size: n.size(),
                shape: Shape::of(n),
                name: n.name.clone(),
                detail,
                depth: match n.kind {
                    Kind::Write if n.inputs[0].is_some() => match target(&self.live.flat, id) {
                        Some(p) => image_io::holds(&p, written(self.depths.get(&flat).copied())),
                        None => written(self.depths.get(&flat).copied()),
                    },
                    Kind::Dot => "", // it would be there twice
                    _ if n.output() == Some(Ty::Image) => self.depths.get(&flat).copied().unwrap_or(""),
                    _ => "",
                },
                class: if n.is_merged() { Class::Buffer } else { n.kind.class() },
                state,
                inputs: n.sockets(),
                output: n.output().or(n.is_data().then_some(Ty::Data)),
                channels: self.channels.get(&flat).copied(),
                tip,
                bypass: n.bypass,
                freeze: n.frozen.is_some(),
                holds: n.group.is_some() || n.result.is_some(),
                group: n.group.is_some(),
                bound: n.binds.len(),
                colors: n.kind.spec().only_color,
                small: n.small,
                outs: n.outputs(),
                letters: n.kind == Kind::Blend,
                grows: n.kind.spec().grows > 0,
            }
        };
        let nodes = self.level.nodes.iter().map(node).collect();
        let wires = self.level.nodes.iter().flat_map(|(id, n)| {
            let to = index[id];
            let from = n.inputs.iter().enumerate().filter_map(|(k, f)| Some((k, *index.get(&(*f)?)?)));
            from.map(move |(input, from)| {
                let turns = n.routes.get(&input).filter(|r| n.inputs[input] == Some(r.0));
                Wire { from, to, input, out: n.out_of(input), turns: turns.map_or(vec![], |r| r.1.clone()) }
            })
        });
        let binds = self.level.nodes.iter().flat_map(|(id, n)| n.binds.iter().map(|b| (b.from, *id)));
        let mut links: Vec<(usize, usize)> = binds.filter_map(|(a, b)| Some((*index.get(&a)?, index[&b]))).collect();
        links.sort();
        links.dedup();
        self.graph.links = links;
        self.graph.wires = wires.collect();
        self.graph.nodes = nodes;
        self.graph.level.clone_from(&self.path);
        self.graph.viewed = self.shown_here();
        let pin = self.pin.as_ref().and_then(|p| p.strip_prefix(self.path.as_slice()));
        self.graph.pinned = pin.and_then(|p| p.first().copied());
        self.graph.grid = self.settings.grid / 100.0;
        self.graph.out = self.doc.group_at(&self.path).map(|g| g.out);
        let reference = self.reference_path();
        // Outside a subgraph that has it, the subgraph carries the flag.
        self.graph.template = reference.and_then(|p| p.strip_prefix(self.path.as_slice())?.first().copied());
        self.graph.keep(|id| self.level.nodes.contains_key(id));
        if self
            .graph
            .bind
            .is_some_and(|(a, b, _)| !self.level.nodes.contains_key(&a) || !self.level.nodes.contains_key(&b))
        {
            self.graph.bind = None;
        }
    }

    /// Fills the window with the image, or shows everything again.
    fn fill_window(&mut self, on: bool) {
        if on && self.full.is_none() {
            self.full = Some(std::mem::replace(&mut self.view, View::start()));
        } else if !on && let Some(view) = self.full.take() {
            self.view = view;
        }
    }

    /// While Space is held, the image fills the window.
    fn hold_space(&mut self, ctx: &egui::Context) {
        let pressed = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space));
        if pressed && self.space_down.is_none() {
            self.space_down = Some(ctx.viewport_id());
            self.peek = self.full.is_none();
            self.fill_window(true);
        }
        if self.space_down == Some(ctx.viewport_id()) && !ctx.input(|i| i.key_down(Key::Space)) {
            self.space_down = None;
            if std::mem::take(&mut self.peek) {
                self.fill_window(false);
            }
        }
    }

    /// The field for a node's new name, over the node. Enter takes it, and Esc or a click elsewhere does not.
    fn rename_field(&mut self, ctx: &egui::Context) {
        let Some((path, id, typed)) = self.renaming.take() else { return };
        let Some(node) = self.level.nodes.get(&id).filter(|_| path == self.path) else { return };
        let (first, mut text) = (typed.is_none(), typed.unwrap_or_else(|| node.name.clone()));
        let at = self.graph_rect.min + self.graph.pan + node.pos.to_vec2() * self.graph.zoom;
        let at = self.graph_rect.shrink(20.0).clamp(at);
        let field = egui::Id::unique("rename node");
        let frame = Frame::NONE.fill(theme::CHIP).stroke(egui::Stroke::new(1.0, theme::FOCUS)).inner_margin(6);
        let area = egui::Area::new(field.with("area")).order(egui::Order::Foreground).fixed_pos(at);
        let done = area.show(ctx, |ui| {
            let edit = |ui: &mut Ui| ui.add(egui::TextEdit::singleline(&mut text).id(field).desired_width(260.0));
            let r = frame.show(ui, edit).inner;
            if first {
                r.request_focus();
                let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
                let [from, to] = [0, text.chars().count()].map(egui::text::CCursor::new);
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(from, to)));
                state.store(ctx, field);
            }
            !first && !r.has_focus()
        });
        if !done.inner {
            self.renaming = Some((path, id, Some(text)));
        } else if ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.history.end_gesture();
            self.edit(Edit::Rename { id, name: text });
        }
    }

    /// The key of the command line closes it again while one types there. Whether it is being typed in.
    fn typing_commands(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.memory(|m| m.has_focus(prompt_id())) {
            return false;
        }
        for (m, k, cmd) in self.settings.keys.ordered() {
            // A key that commands need stays a letter.
            let types = k.name().len() == 1 && !(m.ctrl || m.alt || m.command);
            if cmd == Cmd::CommandLine && !types && strike(ctx, m, k) == Some(true) {
                if ctx.viewport_id() == egui::ViewportId::ROOT {
                    self.show[2] = false;
                } else {
                    self.pops[4] = false;
                }
                ctx.memory_mut(|m| m.surrender_focus(prompt_id()));
                ctx.request_repaint();
            }
        }
        true
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.typing_commands(ctx) {
            return self.tab = false;
        }
        if std::mem::take(&mut self.tab) {
            self.run(ctx, Cmd::AddNode);
        }
        if self.search.is_some()
            || self.asking.is_some()
            || self.naming.is_some()
            || self.keys.listening()
            || ctx.egui_wants_keyboard_input()
        {
            return;
        }
        if self.clip.arrived() {
            self.run(ctx, Cmd::Paste);
        }
        if let Some(ghost) = &mut self.graph.ghost {
            ghost.now = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.graph.ghost = None;
            }
        }
        if self.keys.asks() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.keys.keep();
        }
        if self.graph.carried && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.graph.let_go();
        }
        if self.strip.carry.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.strip.carry = None;
        }
        if egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            egui::Popup::close_all(ctx);
        }
        let keys = self.settings.keys.ordered();
        // First of all, because everything typed after it is for the command line.
        for (m, k, cmd) in &keys {
            if *cmd == Cmd::CommandLine && strike(ctx, *m, *k) == Some(true) {
                return self.run(ctx, *cmd);
            }
        }
        self.hold_space(ctx);
        for (m, k, cmd) in keys {
            // A key that is held down strikes again and again, which would turn a switch on and off.
            if strike(ctx, m, k).is_some_and(|first| first || cmd.repeats()) {
                self.run(ctx, cmd);
                // The key must not also be typed into a field that just got the keyboard.
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            }
        }
    }
}

/// The field that commands are typed in.
fn prompt_id() -> egui::Id {
    egui::Id::unique("prompt")
}

/// Takes a key out of the input, with the text that it types. Whether it was pressed anew, or is only held down.
fn strike(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> Option<bool> {
    let (mut struck, mut typed) = (None, false);
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key { key: k, modifiers: m, pressed: true, repeat, .. }
                if *k == key && m.matches_logically(modifiers) =>
            {
                struck = Some(struck == Some(true) || !repeat);
                typed = true;
                false
            }
            egui::Event::Text(_) if typed => {
                typed = false;
                false
            }
            _ => true,
        })
    });
    struck
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.run_play(ctx, raw);
        // Take Tab before egui uses it to move between buttons.
        let is_tab = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Tab, modifiers: Modifiers::NONE, .. });
        // The shortcuts window has to see it, to say that it is taken.
        self.clip.translate(ctx.egui_wants_keyboard_input() || clipboard::text_selected(ctx), &mut raw.events);
        let mine = !self.keys.listening();
        if mine && (self.search.is_some() || self.asking.is_none() && !ctx.egui_wants_keyboard_input()) {
            let first = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, repeat: false, .. });
            self.tab |= raw.events.iter().any(|e| is_tab(e) && first(e));
            raw.events.retain(|e| !is_tab(e));
        }
        // In the command line it would move on to the next button.
        if mine && ctx.memory(|m| m.has_focus(prompt_id())) {
            raw.events.retain(|e| !is_tab(e));
        }
        // With Shift, a digit key arrives as the sign that it types, which differs from country to country.
        for e in &mut raw.events {
            if let egui::Event::Key { key, physical_key: Some(p), modifiers, .. } = e
                && modifiers.shift
                && DIGITS.contains(p)
            {
                *key = *p;
            }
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
        if self.changed_at.take().is_some() {
            self.pace.moved(self.frame_start);
        }
        // Scripts go as fast as they can, except where they count the frames.
        if !self.args.bench && self.play.as_ref().is_none_or(|p| p.counting()) {
            std::thread::sleep(self.pace.rest(Instant::now()));
        }
        self.pace.begun(Instant::now());
        let dt = self.clock.tick();
        // Typing in one field is one step too, as a drag is. So are the clicks of a double-click.
        let (down, time) = ctx.input(|i| (i.pointer.any_down(), i.time));
        if down {
            self.pressed_at = time;
        }
        if !down && time - self.pressed_at > 0.35 && !ctx.egui_wants_keyboard_input() && !self.args.bench {
            self.history.end_gesture();
        }
        let scripted = self.args.bench || self.args.screenshot.is_some() || self.play.is_some();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && !scripted && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking = Some(Leave::Exit);
        }
        let title = match &self.project {
            Some(_) => format!("{} - {}", self.project_name(), crate::NAME),
            None => crate::NAME.into(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        self.poll(&ctx);
        self.shortcuts(&ctx);
        self.run_bench(&ctx, dt, frame.info().cpu_usage.map(|s| s * 1e3));
        self.run_screenshot(&ctx);
        self.follow_selection();
        self.request();
        self.follow_data();
        self.look_at_files(&ctx);
        self.look_at_folders(&ctx);
        self.fill_canvas();
        if self.memory_at.elapsed().as_secs() >= 2 {
            self.memory = win::memory_gb();
            let shared = self.gpu.adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu;
            self.engine.set_budget(fair_budget(self.memory, self.engine.memory().0, shared));
            self.memory_at = Instant::now();
        }

        let bar = |fill| Frame::NONE.fill(fill).inner_margin(Margin::symmetric(10, 0));
        let plain = |fill| Frame::NONE.fill(fill);
        if self.full.is_some() {
            egui::CentralPanel::default().frame(plain(SURROUND)).show(ui, |ui| self.image_area(ui));
            return self.ask_about_changes(&ctx);
        }
        let window = ui.available_size();
        let right =
            self.show[1] || self.show[3] || self.show[4] || self.settings.graph_first && self.graph_only.is_none();
        let left = self.show[0] || self.show[2] && self.settings.graph_first;
        let sides = [left, right];
        self.sizes.follow(window);
        if sides != std::mem::replace(&mut self.sizes.sides, sides) {
            self.sizes.set = 2; // so that both fit
        }
        Panel::top("menu").exact_size(26.0).frame(bar(BG)).show(ui, |ui| self.menu_bar(ui));
        Panel::bottom("status").exact_size(24.0).frame(bar(PANEL)).show(ui, |ui| self.status_bar(ui));
        if self.settings.graph_first {
            self.around_graph(ui)
        } else {
            self.around_image(ui)
        }
        self.windows(&ctx);
        self.prefs_window(&ctx);
        self.keys_window(&ctx);
        self.reference_window(&ctx);
        self.rename_field(&ctx);
        self.carry(&ctx);
        if self.search_in == ViewportId::ROOT {
            self.add_dialog(&ctx);
        }
        self.naming_dialog(&ctx);
        self.ask_about_changes(&ctx);
    }
}

// The parts of the window.
impl App {
    /// The layout with the image in the middle and the graph below it.
    fn around_image(&mut self, ui: &mut Ui) {
        let plain = |fill| Frame::NONE.fill(fill);
        if self.show[2] {
            let range = self.sizes.range(CONSOLE);
            Panel::bottom("console").resizable(true).size_range(range).frame(plain(BG)).show(ui, |ui| {
                self.sizes.keep(ui, CONSOLE, ui.max_rect().height());
                self.console(ui);
            });
        }
        self.process_bar(ui);
        if self.show[0] {
            let range = self.sizes.range(FILMSTRIP);
            Panel::left("filmstrip").resizable(true).size_range(range).frame(plain(PANEL)).show(ui, |ui| {
                self.sizes.keep(ui, FILMSTRIP, ui.max_rect().width());
                self.filmstrip(ui);
            });
        }
        if self.show[1] || self.show[3] || self.show[4] {
            let range = self.sizes.range(PROPERTIES);
            Panel::right("properties").resizable(true).size_range(range).frame(plain(PANEL)).show(ui, |ui| {
                self.sizes.keep(ui, PROPERTIES, ui.max_rect().width());
                self.beside(ui);
            });
        }
        egui::CentralPanel::default().frame(plain(SURROUND)).show(ui, |ui| {
            if self.graph_only.is_some() {
                return self.graph_area(ui);
            }
            let range = self.sizes.range(GRAPH);
            Panel::bottom("graph").resizable(true).size_range(range).frame(plain(BG)).show(ui, |ui| {
                self.sizes.keep(ui, GRAPH, ui.max_rect().height());
                self.graph_area(ui);
            });
            self.viewer_area(ui);
        });
    }

    /// The layout with the graph in the middle: filmstrip and console at the left, properties and image at the
    /// right.
    fn around_graph(&mut self, ui: &mut Ui) {
        let plain = |fill| Frame::NONE.fill(fill);
        self.process_bar(ui);
        if self.show[0] || self.show[2] {
            let range = self.sizes.range(FILMSTRIP);
            Panel::left("left").resizable(true).size_range(range).frame(plain(PANEL)).show(ui, |ui| {
                self.sizes.keep(ui, FILMSTRIP, ui.max_rect().width());
                if !self.show[0] {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
                    return self.console(ui);
                }
                if self.show[2] {
                    let range = self.sizes.range(CONSOLE);
                    Panel::bottom("console").resizable(true).size_range(range).frame(plain(BG)).show(ui, |ui| {
                        self.sizes.keep(ui, CONSOLE, ui.max_rect().height());
                        self.console(ui);
                    });
                }
                self.filmstrip(ui);
            });
        }
        if self.graph_only.is_none() {
            let range = self.sizes.range(PROPERTIES);
            Panel::right("right").resizable(true).size_range(range).frame(plain(PANEL)).show(ui, |ui| {
                self.sizes.keep(ui, PROPERTIES, ui.max_rect().width());
                if !self.show[1] && !self.show[3] && !self.show[4] {
                    return self.viewer_area(ui);
                }
                let range = self.sizes.range(GRAPH);
                Panel::bottom("image").resizable(true).size_range(range).frame(plain(SURROUND)).show(ui, |ui| {
                    self.sizes.keep(ui, GRAPH, ui.max_rect().height());
                    self.viewer_area(ui);
                });
                self.beside(ui);
            });
        } else if self.show[1] || self.show[3] || self.show[4] {
            let range = self.sizes.range(PROPERTIES);
            Panel::right("right").resizable(true).size_range(range).frame(plain(PANEL)).show(ui, |ui| {
                self.beside(ui);
            });
        }
        egui::CentralPanel::default().frame(plain(BG)).show(ui, |ui| self.graph_area(ui));
    }

    /// The properties with the scopes and the statistics below them, or those that are open.
    fn beside(&mut self, ui: &mut Ui) {
        if self.show[4] {
            if !self.show[1] && !self.show[3] {
                return self.statistics_area(ui);
            }
            let range = self.sizes.range(STATISTICS);
            let frame = Frame::NONE.fill(PANEL);
            Panel::bottom("statistics").resizable(true).size_range(range).frame(frame).show(ui, |ui| {
                self.sizes.keep(ui, STATISTICS, ui.max_rect().height());
                self.statistics_area(ui);
            });
        }
        if !self.show[1] && !self.show[3] {
            return;
        }
        if !self.show[1] {
            return self.scopes_area(ui);
        }
        if self.show[3] {
            let range = self.sizes.range(SCOPES);
            let frame = Frame::NONE.fill(PANEL);
            Panel::bottom("scopes").resizable(true).size_range(range).frame(frame).show(ui, |ui| {
                self.sizes.keep(ui, SCOPES, ui.max_rect().height());
                self.scopes_area(ui);
            });
        }
        self.properties(ui);
    }

    fn scopes_area(&mut self, ui: &mut Ui) {
        let small = self.summary.as_ref().map(|s| &s.small);
        theme::fixed(ui, |ui| self.scopes.ui(ui, small, &self.stretch));
    }

    /// Where running work shows while the console is closed, and the last error or warning that came since.
    fn process_bar(&mut self, ui: &mut Ui) {
        if self.show[2] || self.pops[4] {
            self.log_seen = self.log.len();
        }
        if !self.show[2] {
            let frame = Frame::NONE.fill(PANEL).inner_margin(Margin::symmetric(10, 0));
            let news = self.log[self.log_seen.min(self.log.len())..].iter().rev().find(|l| l.2 == ERROR || l.2 == WARN);
            let news = news.map(|(_, text, color)| (text.clone(), *color));
            let mut open = false;
            Panel::bottom("process").exact_size(28.0).frame(frame).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some((text, color)) = &news {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let line =
                                egui::Label::new(RichText::new(text).color(*color)).truncate().sense(Sense::click());
                            open = ui.add(line).on_hover_text("Click to open the console.").clicked();
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.process(ui));
                        });
                    } else {
                        self.process(ui);
                    }
                });
            });
            if open {
                self.show[2] = true;
            }
        }
    }

    /// Copies of panels in windows of their own, which stay in front.
    fn windows(&mut self, ctx: &egui::Context) {
        for (i, (name, size)) in POPS.into_iter().enumerate() {
            let id = ViewportId::from_hash_of(("pop", i));
            if !self.pops[i] {
                if self.search_in == id {
                    self.search_in = ViewportId::ROOT;
                    self.close_menu();
                }
                continue;
            }
            let level = if self.play.is_some() {
                egui::WindowLevel::AlwaysOnBottom // out of the way of whoever is working
            } else {
                egui::WindowLevel::AlwaysOnTop
            };
            let window = egui::ViewportBuilder::default()
                .with_title(format!("{name} - {}", crate::NAME))
                .with_icon(crate::icon())
                .with_inner_size(size)
                .with_min_inner_size([240.0, 200.0])
                .with_active(self.play.is_none())
                .with_window_level(level);
            ctx.show_viewport_immediate(id, window, |ui, class| {
                let ctx = ui.ctx().clone();
                let own = class != egui::ViewportClass::EmbeddedWindow;
                if own && ctx.input(|i| i.viewport().close_requested()) {
                    self.pops[i] = false;
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                if let Some(p) = self.pop_shot.as_ref().filter(|_| own) {
                    let file = format!("{}_{i}.tif", p.file_stem().unwrap_or_default().to_string_lossy());
                    script::save_screen(&ctx, p.with_file_name(file), false);
                }
                let searching = self.search.is_some();
                let place = self.graph_rect;
                if i == 1 {
                    std::mem::swap(&mut self.graph, &mut self.pop_graph);
                    self.graph.share(&self.pop_graph);
                    self.graph_rect = ui.max_rect();
                    self.fill_canvas();
                }
                if own {
                    self.tab |=
                        !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
                    let busy = ctx.egui_wants_keyboard_input() || clipboard::text_selected(&ctx);
                    ctx.input_mut(|i| self.clip.translate(busy, &mut i.events));
                    self.shortcuts(&ctx);
                }
                let fill = if i == 1 { BG } else { PANEL };
                egui::CentralPanel::default().frame(Frame::NONE.fill(fill)).show(ui, |ui| {
                    ui.push_id(("pop", i), |ui| match i {
                        0 => {
                            std::mem::swap(&mut self.view, &mut self.pop_view);
                            self.viewer_area(ui);
                            std::mem::swap(&mut self.view, &mut self.pop_view);
                        }
                        1 => self.graph_area(ui),
                        2 => self.properties(ui),
                        3 => self.filmstrip(ui),
                        5 => self.scopes_area(ui),
                        6 => self.statistics_area(ui),
                        _ => self.console(ui),
                    });
                });
                if !searching && self.search.is_some() {
                    self.search_in = id;
                }
                if self.search_in == id {
                    self.add_dialog(&ctx);
                }
                if i == 1 {
                    self.graph_rect = place;
                    self.pop_graph.share(&self.graph);
                    std::mem::swap(&mut self.graph, &mut self.pop_graph);
                }
            });
        }
        self.pop_shot = None;
        if self.search.is_none() {
            self.search_in = ViewportId::ROOT;
        }
    }

    fn graph_area(&mut self, ui: &mut Ui) {
        self.graph_bar(ui);
        self.graph_rect = ui.available_rect_before_wrap();
        let edits = self.graph.ui(ui);
        self.by_mouse = true;
        self.run_edits(ui.ctx(), edits);
        self.by_mouse = false;
        if let Some(note) = self.graph.note.take() {
            self.log(note, theme::QUIET);
        }
        if let Some(id) = self.graph.rename.take() {
            self.renaming = Some((self.path.clone(), id, None));
        }
        if let Some(id) = self.graph.swap.take() {
            self.swap_dialog(id);
        }
        if std::mem::take(&mut self.graph.recipe) {
            self.name_recipe();
        }
        if let Some(id) = self.graph.flagged.take() {
            self.toggle_view(id);
            ui.ctx().request_repaint();
        }
        self.follow_selection();
        if let Some((hook, at)) = self.graph.loose.filter(|_| self.search.is_none()) {
            let inside = !self.path.is_empty();
            let fits = |k: Kind| belongs(k, inside) && self.fits(k, hook);
            // A socket for masks takes images too, but a mask is what it is for.
            let masks = matches!(hook, Hook::Into(id, i)
                if self.level.nodes[&id].sockets().get(i) == Some(&Ty::Mask));
            let mask = |k: Kind| masks && k.spec().output == Some(Ty::Mask);
            let search = Search::new(at, false, fits).first(mask);
            self.search = Some(search.with(self.offered(Some(hook))));
        }
        if let Some(edit) = self.ask_slot(ui.ctx()) {
            self.run_edits(ui.ctx(), vec![edit]);
        }
        if let Some(id) = self.graph.open.take() {
            self.enter(id);
            ui.ctx().request_repaint();
        }
    }

    fn viewer_area(&mut self, ui: &mut Ui) {
        let plain = |fill| Frame::NONE.fill(fill);
        Panel::top(egui::Id::unique(("viewer_bar", self.view.copy)))
            .frame(plain(PANEL))
            .show(ui, |ui| self.viewer_bar(ui));
        Panel::bottom(egui::Id::unique(("stretch", self.view.copy)))
            .frame(plain(PANEL).inner_margin(Margin::symmetric(10, 3)))
            .show(ui, |ui| ui.add_enabled_ui(!self.stretch.masks[0], |ui| self.stretch_strip(ui)));
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| self.image_area(ui));
    }

    fn image_area(&mut self, ui: &mut Ui) {
        let (names, waiting) = self.names();
        // A reference that is no longer wanted must not stay on screen until the next image.
        let reference = self.reference.as_deref().filter(|_| !waiting);
        let image = self.shown.as_deref().map(|i| (i, reference)).ok_or(self.hint.as_str());
        let cover = self.overlay.then(|| {
            let found = self.covered();
            let mask = self.mask.clone().filter(|_| found.is_some());
            // Of a mask from inside a subgraph, the subgraph is what one sees.
            let place = found.and_then(|o| match self.here(o.1) {
                Some(id) => Some(join(&self.path, id)),
                None => self.live.places.place.get(&o.1).cloned(),
            });
            let name = place.and_then(|p| self.name_of(&p)).unwrap_or("MASK");
            let label = match (found, &mask) {
                (None, _) => "NO MASK: SELECT A MASK, OR A NODE WITH ONE".into(),
                (_, None) if self.waiting.is_none() => format!("{name} HAS ANOTHER SIZE"),
                _ => format!("OVERLAY: {name}"),
            };
            let [r, g, b] = TINTS[self.settings.tint].1.map(|v| v as f32 / 255.0);
            viewer::Cover { mask, tint: [r, g, b, 0.55], label }
        });
        let spots = self.spots();
        let (view, layout) = (&mut self.view, &mut self.layout);
        let stars = self.stars.as_deref();
        let part = self.part.as_ref();
        let room = ui.max_rect();
        if !view.copy {
            self.image_rect = room;
        }
        let changes = viewer::ui(
            ui,
            view,
            layout,
            image,
            part,
            cover.as_ref(),
            names,
            stars,
            &self.stretch,
            self.changed_at,
            &self.latency,
            spots.as_ref().map(|s| &s.1),
        );
        if let Some((id, _)) = spots {
            self.spot_edits(ui.ctx(), id, changes);
        }
        self.pager_in_viewer(ui, room);
        self.small_note(ui, room);
        self.viewer_help(ui, room);
    }
}

impl App {
    /// The spots of the selected Retouch node, when the image shows that node or its input.
    fn spots(&self) -> Option<(NodeId, viewer::Spots)> {
        use crate::nodes::adjust::retouch;
        let id = self.graph.selected?;
        let n = self.level.nodes.get(&id).filter(|n| n.kind == Kind::Retouch && !n.bypass)?;
        let shown = self.subject_id()?;
        let input = n.inputs.first().copied().flatten().map(|i| self.flat_id(i));
        if shown != self.flat_id(id) && Some(shown) != input || self.layout.compare != Compare::Off {
            return None;
        }
        let list = (0..retouch::count(n)).map(|k| {
            let [at, from] = retouch::spot(n, k);
            (at, from, retouch::radius(n, k))
        });
        Some((id, viewer::Spots { list: list.collect(), brush: retouch::brush(n) }))
    }

    /// Turns what the tool did on the image into edits of the Retouch node.
    fn spot_edits(&mut self, ctx: &egui::Context, id: NodeId, changes: Vec<crate::nodes::adjust::retouch::Change>) {
        let mut edits = vec![];
        for c in changes {
            // Each change sees the ones before it.
            let Some(n) = self.level.nodes.get(&id) else { return };
            let mut n = (**n).clone();
            for e in &edits {
                if let Edit::SetAll { values, .. } = e {
                    for (i, v) in values {
                        n.params[*i] = Value::Float(*v);
                    }
                }
            }
            let values = crate::nodes::adjust::retouch::change(&n, c);
            if !values.is_empty() {
                edits.push(Edit::SetAll { id, values });
            }
        }
        if !edits.is_empty() {
            self.run_edits(ctx, edits);
        }
    }

    /// Labels for the image and its reference, and whether there should be no reference.
    fn names(&self) -> ([String; 2], bool) {
        let name = |path: &[NodeId]| self.name_of(path).unwrap_or("?").to_owned();
        match self.target() {
            Some((_, Some(_))) if self.layout.compare == Compare::Region => {
                let [a, b] = self.region_nodes().unwrap_or_default();
                ([format!("{} / input", crate::application::graph::doc::plain(&name(&a))), name(&b)], false)
            }
            Some((_, Some(_))) => {
                let viewed = self.subject_path().map_or(String::new(), |p| name(&p));
                ([viewed, self.reference_name().unwrap_or_default()], false)
            }
            _ => (Default::default(), true),
        }
    }

    /// What the node with the REF flag is called.
    fn reference_name(&self) -> Option<String> {
        let path = self.reference_path()?;
        let (id, above) = path.split_last()?;
        Some(self.doc.level(above)?.nodes.get(id)?.name.clone())
    }

    fn add_dialog(&mut self, ctx: &egui::Context) {
        let Some(search) = &mut self.search else { return };
        let selected = self.graph.selected.and_then(|i| self.level.nodes.get(&i)).filter(|n| n.output().is_some());
        let loose = self.graph.loose;
        match search.ui(ctx, self.graph_rect, selected.map(|n| n.name.as_str()), loose.is_some()) {
            Did::Nothing => {}
            Did::Close => self.close_menu(),
            Did::Add(Item::Recipe(r), after) => {
                let at = loose.map_or(search.at, |l| l.1);
                let after = self.graph.selected.filter(|_| after).map(Hook::After);
                let hook = loose.map(|l| l.0).or(after).filter(|h| {
                    // What cannot follow the selected node is placed without a wire.
                    let edit = Edit::Paste { from: r.doc.clone(), at, hook: Some(*h) };
                    self.level.allows(&edit)
                });
                self.add_recipe(ctx, &r, at, hook);
            }
            Did::Add(Item::Node(kind), after) => {
                let at = search.at;
                let after = self.graph.selected.filter(|_| after);
                let swap = search.swap.take();
                self.close_menu();
                self.history.end_gesture();
                if let Some((id, _)) = swap {
                    return self.run_edits(ctx, vec![Edit::Swap { id, kind }]);
                }
                if let Some((hook, end)) = loose {
                    self.graph.fit = false; // keep the view still around the cursor
                    let output = match hook {
                        Hook::From(id, _) | Hook::After(id) => self.level.nodes.get(&id).and_then(|n| n.output()),
                        Hook::Into(..) => None,
                    };
                    let pos = Graph::at_end(kind, hook, output, end);
                    return self.run_edits(ctx, vec![Edit::Place { kind, pos, hook }]);
                }
                // What cannot follow the selected node is placed without a wire.
                let after = after.and_then(|a| Some((a, self.level.handed(kind, a).ok()?)));
                let (after, feeds) = after.map_or((None, vec![]), |(a, feeds)| (Some(a), feeds));
                self.graph.ghost = Some(ghost(kind, at, after, feeds));
                ctx.request_repaint();
            }
        }
    }

    /// Whether an edit would put an image with colors into an input for masks.
    fn colors_a_mask(&self, edit: &Edit) -> bool {
        let (from, socket) = match edit {
            Edit::Connect { from, to, input, .. } => {
                (from, self.level.nodes.get(to).and_then(|n| n.sockets().get(*input).copied()))
            }
            Edit::Insert { kind, after } | Edit::Place { kind, hook: Hook::After(after), .. } => {
                (after, kind.spec().inputs.first().copied())
            }
            Edit::Place { kind, hook: Hook::From(from, _), .. } => {
                let out = self.level.nodes.get(from).and_then(|n| n.output());
                (from, out.and_then(|o| kind.takes(o)).and_then(|i| kind.spec().inputs.get(i).copied()))
            }
            _ => return false,
        };
        let dot = matches!(edit, Edit::Connect { to, .. }
            if self.level.nodes.get(to).is_some_and(|n| n.kind == Kind::Dot));
        // One that found its size by itself turns mono when it feeds masks only.
        let turns = |n: &crate::application::graph::doc::Node| n.lent.is_some();
        let (seen, from) = (&self.live.seen, self.flat_id(*from));
        let mono = seen.nodes.get(&from).is_some_and(|n| turns(n)) && seen.masks_only(from) != Some(false);
        !dot && !mono && socket == Some(Ty::Mask) && self.channels.get(&from).is_some_and(|c| *c > 1)
    }

    /// Asks which parameter a data node is to drive, after its wire was let go on a node.
    fn ask_slot(&mut self, ctx: &egui::Context) -> Option<Edit> {
        let (from, to, at) = self.graph.bind?;
        if self.level.slots(from, to).is_empty() {
            self.graph.bind = None;
            if let (Some(a), Some(b)) = (self.level.nodes.get(&from), self.level.nodes.get(&to)) {
                self.log(format!("error {} has nothing that {} can drive", b.name, a.name), ERROR);
            }
            return None;
        }
        let mut pick = None;
        let area =
            egui::Area::new(egui::Id::unique("bind")).order(egui::Order::Foreground).fixed_pos(at).constrain(true);
        let shown = area.show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(260.0);
                ui.label(quiet(format!("{} drives", self.level.nodes[&from].name)));
                pick = crate::application::ui::props::slots_menu(ui, &self.level, from, to);
            });
        });
        let outside = ctx.input(|i| {
            let p = i.pointer.interact_pos().filter(|_| i.pointer.any_pressed());
            p.is_some_and(|p| !shown.response.rect.contains(p)) || i.key_pressed(Key::Escape)
        });
        if pick.is_some() || outside {
            self.graph.bind = None;
        }
        pick
    }

    /// Whether a new node of a kind can take a loose wire.
    fn fits(&self, kind: Kind, hook: Hook) -> bool {
        let node = |id: &NodeId| self.level.nodes.get(id);
        match hook {
            Hook::From(id, _) | Hook::After(id) => {
                let fits = node(&id).and_then(|n| n.output()).and_then(|o| kind.takes(o)).is_some();
                fits && !self.colors_a_mask(&Edit::Place { kind, pos: egui::Pos2::ZERO, hook })
            }
            Hook::Into(id, input) => {
                let socket = node(&id).and_then(|n| n.sockets().get(input).copied());
                let new = crate::application::graph::doc::Node::new(kind, String::new(), egui::Pos2::ZERO);
                let fits = new.output().zip(socket).is_some_and(|(o, s)| crate::application::graph::doc::accepts(o, s));
                // Of the nodes that make images, only those whose result can do as a mask.
                if kind == Kind::Dot {
                    return socket.is_some_and(|s| s != Ty::Data);
                }
                let one = (kind.reads() || kind == Kind::Input) || kind.spec().channels.of_new(kind) == Some(1);
                fits && (socket != Some(Ty::Mask) || one)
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

/// Whole seconds, or minutes.
fn duration(seconds: f32) -> String {
    let s = seconds.round() as u32;
    if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) }
}

/// Whether a kind of node can be in a subgraph, or in the main graph.
fn belongs(kind: Kind, inside: bool) -> bool {
    !matches!((kind, inside), (Kind::Write, true) | (Kind::Input | Kind::Output, false))
}

/// What undo says about a step: of nodes that were moved, not where to.
fn brief(text: &str) -> &str {
    match text.split(' ').next() {
        Some("move") if !text.starts_with("move wire to ") => "move",
        Some("shift") => "move",
        _ => text,
    }
}

/// How a node looks before it is placed.
fn ghost(kind: Kind, pos: egui::Pos2, after: Option<NodeId>, feeds: Vec<(NodeId, usize)>) -> Ghost {
    let n = crate::application::graph::doc::Node::new(kind, kind.name().into(), pos);
    let node = Node {
        id: NodeId::MAX,
        pos,
        size: n.size(),
        shape: Shape::of(&n),
        detail: n.summary(),
        depth: "",
        class: kind.class(),
        state: State::Idle,
        inputs: n.sockets(),
        output: n.output(),
        channels: None,
        tip: String::new(),
        bypass: false,
        freeze: false,
        holds: false,
        group: false,
        bound: 0,
        colors: false,
        small: false,
        outs: n.outputs(),
        letters: kind == Kind::Blend,
        grows: kind.spec().grows > 0,
        name: n.name,
    };
    Ghost { kind, node, after, feeds, now: false }
}
