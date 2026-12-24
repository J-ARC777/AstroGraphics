//! Node editor canvas. The app fills it from the graph each frame; gestures come back as commands.
use egui::{Align2, Color32, PointerButton, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::application::ui::canvas::{Canvas, outline, round_corners};
use std::collections::{BTreeSet, HashMap};

use crate::application::graph::doc::{Edit, GROUPS, Hook, KINDS, Kind, NodeId, accepts, bits};
use crate::application::spec::{Class, Ty};
use crate::application::ui::theme::{
    self,
    Glyph::{self, *},
    *,
};

const W: f32 = 300.0;
const H: f32 = 108.0;
const FLAG_H: f32 = 22.0;
/// Names of layers, from the lowest up.
pub const LETTERS: [&str; 12] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
const GRID: f32 = 36.0; // from dot to dot
/// How close to the edge of the canvas, on the screen, something held moves the graph.
const EDGE: f32 = 40.0;
const GRAB: f32 = 14.0; // how close to a socket counts as on it

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "Computing is for work without progress, from M4 on"))]
pub enum State {
    Idle,
    Merged,
    Queued,
    Running(f32),
    Computing,
    Stale,
    DepthWarn,
    /// The program that does the work was not found.
    NoTool,
    Error,
}

impl Ty {
    /// The shape says what it is, and the color how many channels it has.
    pub fn socket(self, channels: Option<u32>) -> (Glyph, Color32) {
        match (self, channels) {
            (Ty::Image, Some(1)) => (Square, MONO),
            (Ty::Image, Some(_)) => (Square, RGB),
            (Ty::Image, None) => (Square, UNKNOWN),
            (Ty::Mask, _) => (Circle, theme::MASK),
            (Ty::Data, _) => (Diamond, ANALYSIS),
            (Ty::Points, _) => (Triangle, TEXT),
        }
    }
    /// Dash and gap length of a wire that is not solid.
    fn dash(self) -> Option<(f32, f32)> {
        match self {
            Ty::Image | Ty::Mask => None,
            Ty::Data => Some((3.0, 3.0)),
            Ty::Points => Some((1.0, 3.0)),
        }
    }
    /// What goes through, in words.
    pub fn says(self, channels: Option<u32>, depth: &str) -> String {
        let image = match (self, channels) {
            (Ty::Mask, _) => "Mask, 1 channel",
            (Ty::Data, _) => return "Number".into(),
            (Ty::Points, _) => return "List of stars".into(),
            (_, Some(1)) => "Mono, 1 channel",
            (_, Some(_)) => "RGB, 3 channels",
            (_, None) => "Image",
        };
        if depth.is_empty() { image.into() } else { format!("{image}, {depth}") }
    }
    /// How far right of the source the wire turns. Types turn in separate lanes.
    fn lane(self) -> f32 {
        match self {
            Ty::Image => 50.0,
            Ty::Mask => 36.0,
            Ty::Data => 22.0,
            Ty::Points => 14.0,
        }
    }
}

/// How a node is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Node,
    /// A point on a wire.
    Dot,
    /// Around other nodes, with a title that holds it.
    Frame(Color32),
}

impl Shape {
    pub fn of(n: &crate::application::graph::doc::Node) -> Self {
        match n.kind {
            Kind::Dot => Shape::Dot,
            Kind::Frame => Shape::Frame(FRAMES[n.choice(2) % FRAMES.len()]),
            _ => Shape::Node,
        }
    }
}

/// Grey, blue, green, amber, red, purple.
const FRAMES: [Color32; 6] = [hex(0x8a8f98), hex(0x4f8fd0), hex(0x5aa86a), hex(0xc89a3c), hex(0xc8605a), hex(0x9a78c8)];
/// The title of a frame, which holds it.
const TITLE: f32 = 36.0;
/// The corner of a frame that changes its size.
const CORNER: f32 = 24.0;

pub struct Node {
    pub id: NodeId,
    pub pos: Pos2,
    pub size: Vec2,
    pub shape: Shape,
    pub name: String,
    pub detail: String,
    pub depth: &'static str,
    pub class: Class,
    pub state: State,
    pub inputs: Vec<Ty>,
    pub output: Option<Ty>,
    /// The names of the outputs, when there are several.
    pub outs: &'static [&'static str],
    /// How many the output has, when that is known.
    pub channels: Option<u32>,
    /// Says more when the mouse rests on it.
    pub tip: String,
    pub bypass: bool,
    pub freeze: bool,
    /// Has contents to unpack: other nodes, or a StarNet result.
    pub holds: bool,
    /// Holds other nodes, so it can be opened.
    pub group: bool,
    /// How many parameters data nodes drive.
    pub bound: usize,
    /// Works on colors, so it leaves a mono image alone.
    pub colors: bool,
    /// Only its name and sockets show.
    pub small: bool,
    /// Its images lie on top of each other, so they have letters: A below, B above it, and so on.
    pub letters: bool,
    /// It gets a new input for every wire, so one that is dropped on it goes to an open one.
    pub grows: bool,
}

impl Node {
    fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }
    fn is_frame(&self) -> bool {
        matches!(self.shape, Shape::Frame(_))
    }
    /// The place that changes the size of a frame.
    fn corner(&self) -> Rect {
        Rect::from_min_max(self.rect().max - Vec2::splat(CORNER), self.rect().max)
    }
    /// Whether the mouse takes hold of it here. Through a frame one reaches the canvas.
    fn hit(&self, p: Pos2) -> bool {
        let title = Rect::from_min_size(self.pos, vec2(self.size.x, TITLE));
        if self.is_frame() { title.contains(p) || self.corner().contains(p) } else { self.rect().contains(p) }
    }
    /// The letter of an image input, when the images are layers.
    fn letter(&self, input: usize) -> Option<&'static str> {
        let nth = self.inputs[..input].iter().filter(|t| **t == Ty::Image).count();
        let layer = self.letters && self.inputs[input] == Ty::Image;
        LETTERS.get(nth).copied().filter(|_| layer)
    }
    fn input(&self, i: usize) -> Pos2 {
        self.pos
            + match self.shape {
                Shape::Dot => vec2(0.0, 17.0),
                _ if self.small => vec2(0.0, 17.0 + 16.0 * i as f32),
                _ => vec2(0.0, 53.0 + 28.0 * i as f32),
            }
    }
    /// Where a wire to an input ends, and where one from the output begins. They go through the middle of a dot, so
    /// that a dot does not change the way of a wire.
    fn end(&self, i: usize) -> Pos2 {
        if self.shape == Shape::Dot { self.rect().center() } else { self.input(i) }
    }
    fn start(&self, out: usize) -> Pos2 {
        if self.shape == Shape::Dot { self.rect().center() } else { self.out(out) }
    }
    /// Where the wires of data nodes end.
    fn slot(&self) -> Pos2 {
        self.pos + if self.small { vec2(24.0, 0.0) } else { vec2(0.0, 34.0) }
    }
    /// The switches for view (0) and bypass (1): across the top, or at the right end of a small node.
    fn flag(&self, k: usize) -> Rect {
        if self.small {
            let at = pos2(self.rect().right() - 62.0 + 25.0 * k as f32, self.rect().center().y - 9.0);
            Rect::from_min_size(at, vec2(23.0, 18.0))
        } else {
            Rect::from_min_size(self.pos + vec2(W / 2.0 * k as f32, 0.0), vec2(W / 2.0, FLAG_H))
        }
    }
    fn flag_at(&self, p: Pos2) -> Option<usize> {
        (0..2).find(|k| self.shape == Shape::Node && !self.is_data() && self.flag(*k).contains(p))
    }
    /// The part without switches.
    fn body(&self, p: Pos2) -> bool {
        if self.small { self.flag_at(p).is_none() } else { p.y >= self.pos.y + FLAG_H }
    }
    fn is_data(&self) -> bool {
        self.class == Class::Data
    }
    /// The outputs are below each other, at the heights of the inputs.
    fn out(&self, k: usize) -> Pos2 {
        let y = if self.shape == Shape::Dot || self.small { 17.0 + 16.0 * k as f32 } else { 53.0 + 28.0 * k as f32 };
        self.pos + vec2(self.size.x, y)
    }
    fn count(&self) -> usize {
        self.output.map_or(0, |_| self.outs.len().max(1))
    }
    pub fn glyph(&self) -> (Glyph, Color32) {
        match (self.class, self.state) {
            (Class::Buffer, State::Merged) => (Merged, BUFFER),
            (Class::Buffer, _) => (Square, BUFFER),
            (Class::Analysis | Class::Data, _) => (Diamond, ANALYSIS),
            (Class::Mask, _) => (HalfCircle, theme::MASK),
            (Class::Live, _) => (Open, QUIET),
        }
    }
}

pub struct Wire {
    pub from: usize,
    pub to: usize,
    pub input: usize,
    /// Which output of `from`.
    pub out: usize,
    /// Where the user made it turn. See `doc::Route`.
    pub turns: Vec<f32>,
}

/// A chosen node that follows the mouse until it is placed.
pub struct Ghost {
    pub kind: Kind,
    /// How it will look, at its current place.
    pub node: Node,
    /// The node it will come after, and the inputs it will feed then.
    pub after: Option<NodeId>,
    pub feeds: Vec<(NodeId, usize)>,
    /// Enter was pressed.
    pub now: bool,
}

pub struct Graph {
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
    /// From data nodes to nodes that they drive.
    pub links: Vec<(usize, usize)>,
    /// The wire of a data node was let go on a node, here on the screen. The app asks for the parameter.
    pub bind: Option<(NodeId, NodeId, Pos2)>,
    /// The node whose properties show. Set through `select`.
    pub selected: Option<NodeId>,
    /// More selected nodes.
    others: BTreeSet<NodeId>,
    pub viewed: Option<NodeId>,
    /// The node whose output is the subgraph's. None in the main graph.
    pub out: Option<NodeId>,
    /// The node chosen as the A/B reference.
    pub template: Option<NodeId>,
    /// The node that the viewer stays on, or the subgraph that has it.
    pub pinned: Option<NodeId>,
    /// A subgraph the user wants to open. The app takes it.
    pub open: Option<NodeId>,
    /// A node whose V flag was clicked. The app takes it.
    pub flagged: Option<NodeId>,
    /// A node was clicked, maybe the one that was selected already.
    pub picked: bool,
    /// A node to give another name. The app takes it.
    pub rename: Option<NodeId>,
    /// A node to make another kind of. The app takes it.
    pub swap: Option<NodeId>,
    /// The selected nodes are to be saved as a recipe. The app takes it.
    pub recipe: bool,
    /// The nodes that are being dragged together.
    moving: Vec<NodeId>,
    /// The subgraph that is open. The app says which.
    pub level: Vec<NodeId>,
    /// Where the wires that lead back run, in each subgraph. They stay there when a node moves.
    runs: HashMap<Vec<NodeId>, HashMap<Ends, Run>>,
    /// Where the wire turns whose part is being dragged, in the graph.
    turns: Vec<f32>,
    pub ghost: Option<Ghost>,
    /// A wire that was let go over an empty place: where it comes from or goes to, and where its end is.
    /// It stays until the app takes it away.
    pub loose: Option<(Hook, Pos2)>,
    pub zoom: f32,
    pub pan: Vec2, // screen offset of the graph origin from the canvas corner
    pub fit: bool,
    /// How strong the lines behind the nodes are, from 0 to 1.
    pub grid: f32,
    /// The node that takes what is dragged over it.
    pub mark: Option<NodeId>,
    /// The wire that a node held over it goes into when it is let go.
    splice: Option<usize>,
    drag: Option<Drag>,
    /// The wire in `drag` was picked up with a click and follows the mouse until the next one.
    pub carried: bool,
    /// Where the context menu was opened, and on which node.
    menu: (Pos2, Option<NodeId>),
    /// Where the pointer was when it took hold of something, and whether the graph may move sideways and up or
    /// down when it comes to an edge.
    edge: Option<(Pos2, [bool; 2])>,
    /// The box adds to what is selected.
    more: bool,
    /// The box is drawn with the right button, and its menu comes when that is let go.
    ask: bool,
    /// Why letting go of a wire did nothing. The app takes it.
    pub note: Option<String>,
}

/// The output and the input of a wire.
type Ends = (NodeId, usize, NodeId, usize);

/// The level part of a wire that leads back to a node behind, and where its ends were when it was last seen.
#[derive(Clone, Copy)]
struct Run {
    y: f32,
    a: Pos2,
    b: Pos2,
}

/// How a socket is drawn while a wire is dragged.
#[derive(Clone, Copy, PartialEq)]
enum Lit {
    Plain,
    Fits,
    Dim,
}

#[derive(Clone, Copy)]
enum Drag {
    /// The node, and where in it the pointer holds.
    Node(NodeId, Vec2),
    /// Several nodes, and where the pointer was last.
    Many(Pos2),
    /// The corner of a frame, and where in it the pointer holds.
    Size(NodeId, Vec2),
    /// A part of the wire to this input: which of its `turns` moves.
    Run { to: NodeId, input: usize, at: usize },
    /// Selects what is inside. The corner where it began.
    Box(Pos2),
    /// From an output. `was` is the input the wire was pulled off.
    Wire { from: NodeId, out: usize, was: Option<(NodeId, usize)> },
    /// From an open input, looking for an output.
    Back { to: NodeId, input: usize },
}

/// Name, detail, depth, class, state, inputs and output of a placeholder node.
#[cfg(test)]
type Row = (&'static str, &'static str, &'static str, Class, State, &'static [Ty], Ty);

impl Graph {
    pub fn new(selected: Option<NodeId>) -> Self {
        Self {
            nodes: vec![],
            wires: vec![],
            links: vec![],
            bind: None,
            selected,
            others: BTreeSet::new(),
            viewed: None,
            out: None,
            template: None,
            pinned: None,
            open: None,
            flagged: None,
            picked: false,
            rename: None,
            swap: None,
            recipe: false,
            moving: vec![],
            level: vec![],
            runs: HashMap::new(),
            turns: vec![],
            carried: false,
            ghost: None,
            loose: None,
            zoom: 0.8,
            pan: vec2(14.0, 10.0),
            fit: true,
            grid: 0.0,
            mark: None,
            splice: None,
            drag: None,
            menu: (Pos2::ZERO, None),
            edge: None,
            more: false,
            ask: false,
            note: None,
        }
    }

    /// Placeholder nodes in every state and type, for the drawing tests.
    #[cfg(test)]
    pub fn demo() -> Self {
        use Class::*;
        use State::*;
        const I: Ty = Ty::Image;
        const K: Ty = Ty::Mask;
        const D: Ty = Ty::Data;
        const P: Ty = Ty::Points;
        let mut g = Self { viewed: Some(8), fit: false, zoom: 0.55, ..Self::new(Some(8)) };
        let mut add = |col: usize, y: f32, name: &str, detail: &str, depth, class, state, inputs: &[Ty], output| {
            g.nodes.push(Node {
                size: vec2(W, H.max(52.0 + 28.0 * inputs.len() as f32)),
                shape: Shape::Node,
                id: g.nodes.len() as NodeId,
                pos: pos2(24.0 + 360.0 * col as f32, y),
                name: name.into(),
                detail: detail.into(),
                depth,
                class,
                state,
                inputs: inputs.to_vec(),
                output,
                channels: None,
                tip: String::new(),
                bypass: false,
                freeze: false,
                holds: false,
                group: false,
                bound: 0,
                colors: false,
                small: false,
                outs: &[],
                letters: false,
                grows: false,
            });
        };
        // The graph from the Main window artboard.
        let (t, m, b) = (24.0, 172.0, 320.0);
        add(0, m, "READ", "stack_m42.fits", "32F", Buffer, Idle, &[], Some(I));
        add(1, m, "BG EXTRACT", "MERGED · 3 ops", "32F", Buffer, Merged, &[I], Some(I));
        add(2, b, "SPCC SOLVE", "coeffs → data", "", Analysis, Idle, &[I], Some(D));
        add(3, m, "SPCC APPLY", "41.8 ms · mix 100%", "32F", Live, Idle, &[I, D], Some(I));
        add(4, m, "GHS STRETCH", "LIN → NORM", "32F", Live, Idle, &[I], Some(I));
        add(5, t, "LUM RANGE", "highlights · fz 0.20", "", Mask, Idle, &[I], Some(K));
        add(5, m, "STARNET", "RUNNING 62% · 0:48", "32F", Live, Running(0.62), &[I], Some(I));
        add(5, b, "FLOAT", "amount = 0.65", "", Analysis, Idle, &[], Some(D));
        add(6, t, "CURVES 1", "mix 80% · mask lum_range1", "32F", Live, Idle, &[I, K], Some(I));
        add(6, b, "STAR REDUCE", "min 3px · mix 65%", "32F", Live, Idle, &[I, D], Some(I));
        add(7, m, "LAYER MERGE", "2 rows · screen", "32F", Live, Stale, &[I, I], Some(I));
        add(8, m, "WRITE", "final.tif", "16", Buffer, Stale, &[I], None);
        // Four more branches, so the canvas holds 50 nodes and every state.
        let rows: [&[Row]; 4] = [
            &[
                ("READ", "ha_stack.tif", "32F", Buffer, Idle, &[], I),
                ("GRADIENT", "MERGED · 2 ops", "32F", Buffer, Merged, &[I], I),
                ("DECONVOLVE", "QUEUED #2", "32F", Live, Queued, &[I], I),
                ("WAVELETS", "computing", "32F", Live, Computing, &[I], I),
                ("MTF STRETCH", "m 0.012", "32F", Live, Idle, &[I], I),
                ("CURVES 2", "mix 100%", "32F", Live, Idle, &[I, K], I),
                ("CLAHE", "clip 2.0 · mix 40%", "32F", Live, Idle, &[I], I),
                ("UNSHARP", "radius 2.0", "32F", Live, Idle, &[I], I),
                ("LEVELS", "0.00 – 0.96", "32F", Live, Idle, &[I], I),
                ("CACHE", "ha_final.cache", "32F", Buffer, Idle, &[I], I),
            ],
            &[
                ("READ", "oiii_stack.tif", "32F", Buffer, Idle, &[], I),
                ("STAR DETECT", "2 418 pts", "", Analysis, Idle, &[I], P),
                ("STAR MASK", "grow 2 px", "", Mask, Idle, &[P], K),
                ("MASK REFINE", "feather 3.0", "", Mask, Idle, &[K], K),
                ("COMBINE MASK", "max", "", Mask, Idle, &[K], K),
                ("CHANNEL MIX", "o3 → g, b", "32F", Live, Idle, &[I, K], I),
                ("HSL", "sat +12%", "32F", Live, Idle, &[I], I),
                ("VIBRANCE", "+18%", "32F", Live, Idle, &[I], I),
                ("GLOW", "radius 24 · mix 20%", "32F", Live, Idle, &[I], I),
                ("WRITE", "oiii.tif", "16", Buffer, Idle, &[I], I),
            ],
            &[
                ("READ SEQ", "lights · 120", "16", Buffer, Idle, &[], I),
                ("CALIBRATE", "dark, flat, bias", "32F", Live, Idle, &[I], I),
                ("DEBAYER", "RGGB · VNG", "32F", Live, Idle, &[I], I),
                ("REGISTER", "homography", "32F", Live, Idle, &[I], I),
                ("STACK", "sigma clip 3.0", "32F", Live, Queued, &[I], I),
                ("CONVOLVE", "kernel not set", "32F", Live, Error, &[I], I),
                ("MEDIAN", "radius 1", "32F", Live, Idle, &[I], I),
                ("NOISE RED.", "luma 0.4", "32F", Live, Idle, &[I, K], I),
                ("CROP", "5120 × 3400", "32F", Live, Idle, &[I], I),
            ],
            &[
                ("STATISTICS", "median 0.0131", "", Analysis, Idle, &[], D),
                ("EXPRESSION", "med * 2.8", "", Analysis, Idle, &[D], D),
                ("EXPOSURE", "+1.20 EV", "32F", Live, Idle, &[I, D], I),
                ("GAUSS BLUR", "radius 3.0", "32F", Live, Idle, &[I], I),
                ("PIXEL MATH", "min(G, (R+B)/2)", "32F", Live, Idle, &[I], I),
                ("STARNET 2", "depth round trip", "32F", Live, DepthWarn, &[I], I),
                ("HIGH PASS", "radius 12", "32F", Live, Idle, &[I], I),
                ("BIT DEPTH", "32F → 8 dither", "8", Live, Idle, &[I], I),
                ("WRITE", "preview.tif", "8", Buffer, Idle, &[I], I),
            ],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, &(name, detail, depth, class, state, inputs, out)) in row.iter().enumerate() {
                let out = (name != "WRITE").then_some(out);
                add(c, 520.0 + 150.0 * r as f32, name, detail, depth, class, state, inputs, out);
            }
        }
        for (from, to, input) in [
            (0, 1, 0),
            (1, 2, 0),
            (1, 3, 0),
            (2, 3, 1),
            (3, 4, 0),
            (4, 5, 0),
            (4, 6, 0),
            (6, 9, 0),
            (6, 8, 0),
            (5, 8, 1),
            (7, 9, 1),
            (8, 10, 0),
            (9, 10, 1),
            (10, 11, 0),
            // Cross links between the extra branches.
            (26, 17, 1),
            (16, 27, 0),
            (26, 27, 1),
            (33, 43, 0),
            (42, 43, 1),
            (25, 39, 1),
        ] {
            g.wires.push(Wire { from, to, input, out: 0, turns: vec![] });
        }
        // Chains: each node feeds the next one unless a cross link already drives that input.
        for (start, len) in [(12usize, 10usize), (22, 10), (32, 9), (41, 9)] {
            for i in start..start + len - 1 {
                let free = !g.wires.iter().any(|w| w.to == i + 1 && w.input == 0);
                if free && g.nodes[i].output == g.nodes[i + 1].inputs.first().copied() {
                    g.wires.push(Wire { from: i, to: i + 1, input: 0, out: 0, turns: vec![] });
                }
            }
        }
        g.nodes[19].freeze = true;
        g.nodes[38].bypass = true;
        g
    }

    pub fn select(&mut self, id: Option<NodeId>) {
        self.selected = id;
        self.others.clear();
    }

    /// The last one becomes the node whose properties show.
    pub fn select_all(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        self.others = ids.into_iter().collect();
        if self.selected.is_none_or(|s| !self.others.contains(&s)) {
            self.selected = self.others.last().copied();
        }
        self.others.retain(|i| Some(*i) != self.selected);
    }

    /// Makes one of the selected nodes the one whose properties show: the closest to a point.
    fn lead(&mut self, p: Pos2) {
        let all = self.selection();
        let far = |n: &&Node| (n.rect().distance_to_pos(p), n.rect().center().distance(p));
        // A frame has the others in it, so it is close to everything.
        let some = |n: &&Node| all.contains(&n.id) && (!n.is_frame() || all.len() == 1);
        let near = self.nodes.iter().filter(some).min_by(|a, b| {
            let (a, b) = (far(a), far(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        if let Some(id) = near.map(|n| n.id) {
            self.others.extend(self.selected.replace(id));
            self.others.remove(&id);
        }
    }

    /// Selects the next node in a direction, for the arrow keys.
    pub fn walk(&mut self, dx: i8, dy: i8) {
        let Some(from) = self.selected.and_then(|i| self.index(i)) else {
            let first = self.nodes.iter().min_by(|a, b| a.pos.x.total_cmp(&b.pos.x)).map(|n| n.id);
            return self.select(self.viewed.or(first));
        };
        let dir = vec2(dx as f32, dy as f32);
        let here = self.nodes[from].pos;
        let cost = |n: &Node| {
            let d = n.pos - here;
            let ahead = d.dot(dir);
            (ahead > 1.0).then(|| ahead + 3.0 * d.dot(dir.rot90()).abs())
        };
        let next = self
            .nodes
            .iter()
            .filter(|n| !n.is_frame())
            .filter_map(|n| Some((cost(n)?, n.id)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = next {
            self.select(Some(id));
        }
    }

    fn toggle(&mut self, id: NodeId) {
        let mut all: BTreeSet<_> = self.selection().into_iter().collect();
        if all.remove(&id) {
            self.select_all(all);
        } else {
            self.others.extend(self.selected.replace(id));
        }
    }

    pub fn selection(&self) -> Vec<NodeId> {
        let mut all = self.others.clone();
        all.extend(self.selected);
        all.into_iter().collect()
    }

    /// Takes over what is selected on another canvas.
    pub fn share(&mut self, from: &Self) {
        (self.selected, self.others) = (from.selected, from.others.clone());
    }

    /// Drops nodes that are gone from the selection.
    pub fn keep(&mut self, exists: impl Fn(&NodeId) -> bool) {
        if !self.selected.iter().chain(&self.others).all(&exists) {
            let left = self.selection().into_iter().filter(exists);
            self.select_all(left.collect::<Vec<_>>());
        }
    }

    pub fn bounds(&self) -> Rect {
        self.nodes.iter().fold(Rect::NOTHING, |r, n| r.union(n.rect())).expand(24.0)
    }

    pub fn zoom_about(&mut self, zoom: f32, about: Vec2) {
        let z = zoom.clamp(0.1, 2.0);
        self.pan = about - (about - self.pan) * (z / self.zoom);
        self.zoom = z;
        self.fit = false;
    }

    fn index(&self, id: NodeId) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    fn node_at(&self, p: Pos2) -> Option<&Node> {
        // Frames lie below everything else.
        let top = |frame: bool| self.nodes.iter().rev().find(move |n| n.is_frame() == frame && n.hit(p));
        top(false).or_else(|| top(true))
    }

    fn output_at(&self, p: Pos2) -> Option<(NodeId, usize)> {
        self.closest_output(p, |n, far| n.output.is_some() && far < GRAB)
    }

    fn closest_output(&self, p: Pos2, takes: impl Fn(&Node, f32) -> bool) -> Option<(NodeId, usize)> {
        self.nodes.iter().rev().find_map(|n| {
            let all = (0..n.count()).map(|k| (n.out(k).distance(p), k));
            let (far, k) = all.min_by(|a, b| a.0.total_cmp(&b.0))?;
            takes(n, far).then_some((n.id, k))
        })
    }

    /// The input at a point. With `whole`, the closest input of a node counts anywhere on the node.
    fn input_at(&self, p: Pos2, whole: bool) -> Option<(NodeId, usize)> {
        let far = |n: &Node, i: usize| n.input(i).distance(p);
        let closest = |n: &Node| (0..n.inputs.len()).min_by(|a, b| far(n, *a).total_cmp(&far(n, *b)));
        let near = self.nodes.iter().rev().find_map(|n| Some((n.id, closest(n).filter(|i| far(n, *i) < GRAB)?)));
        near.or_else(|| self.node_at(p).filter(|_| whole).and_then(|n| Some((n.id, closest(n)?))))
    }

    /// The node whose violet socket is at a point. Half of that lies outside the node.
    fn slot_at(&self, p: Pos2) -> Option<&Node> {
        let takes = |n: &&Node| !n.is_data() && n.shape == Shape::Node && n.slot().distance(p) < GRAB;
        self.nodes.iter().rev().find(takes)
    }

    /// The node that the wire of a data node ends on.
    fn takes_data(&self, p: Pos2) -> Option<NodeId> {
        let node = self.slot_at(p).or_else(|| self.node_at(p));
        node.filter(|n| !n.is_data() && n.shape == Shape::Node).map(|n| n.id)
    }

    fn begin_drag(&self, p: Pos2) -> Option<Drag> {
        if let Some((to, input)) = self.input_at(p, false) {
            let wire = self.wires.iter().find(|w| self.nodes[w.to].id == to && w.input == input);
            return Some(match wire {
                Some(w) => Drag::Wire { from: self.nodes[w.from].id, out: w.out, was: Some((to, input)) },
                None => Drag::Back { to, input },
            });
        }
        if let Some((from, out)) = self.output_at(p) {
            return Some(Drag::Wire { from, out, was: None });
        }
        self.node_at(p).map(|n| match n.is_frame() && n.corner().contains(p) {
            true => Drag::Size(n.id, p - n.rect().max),
            false => Drag::Node(n.id, p - n.pos),
        })
    }

    /// Drops the wire that follows the mouse, without a change.
    pub fn let_go(&mut self) {
        (self.carried, self.drag) = (false, None);
    }

    /// The wire that a click picks up: from an output, or from an input that has none.
    fn wire_from(&self, p: Pos2) -> Option<Drag> {
        match self.begin_drag(p)? {
            w @ (Drag::Wire { was: None, .. } | Drag::Back { .. }) => Some(w),
            _ => None,
        }
    }

    /// Whether a wire can go from one node to an input of another.
    fn can_feed(&self, from: usize, to: usize, input: usize) -> bool {
        let (a, b) = (&self.nodes[from], &self.nodes[to]);
        if b.shape == Shape::Dot {
            return a.output.is_some_and(|o| o != Ty::Data) && !self.feeds(to, from);
        }
        let fits = a.output.is_some_and(|o| accepts(o, b.inputs[input]));
        let color = b.inputs[input] == Ty::Mask && a.channels.is_some_and(|c| c > 1);
        fits && !color && !self.feeds(to, from)
    }

    /// Whether a node is another one, or feeds it.
    fn feeds(&self, node: usize, of: usize) -> bool {
        let (mut seen, mut todo) = (BTreeSet::new(), vec![of]);
        while let Some(n) = todo.pop() {
            if seen.insert(n) {
                todo.extend(self.wires.iter().filter(|w| w.to == n).map(|w| w.from));
            }
        }
        seen.contains(&node)
    }

    fn lit(&self, node: usize, input: Option<usize>) -> Lit {
        let fits = match (self.drag, input) {
            (Some(Drag::Wire { from, .. }), Some(i)) => self.index(from).is_some_and(|f| self.can_feed(f, node, i)),
            (Some(Drag::Wire { from, .. }), None) => self.nodes[node].id == from,
            (Some(Drag::Back { to, input }), None) => {
                self.index(to).is_some_and(|t| self.nodes[node].output.is_some() && self.can_feed(node, t, input))
            }
            (Some(Drag::Back { to, input }), Some(i)) => self.nodes[node].id == to && i == input,
            _ => return Lit::Plain,
        };
        if fits { Lit::Fits } else { Lit::Dim }
    }

    /// What to say about the thing under the mouse.
    fn tip(&self, p: Pos2) -> Option<String> {
        if let Some((to, input)) = self.input_at(p, false) {
            let node = &self.nodes[self.index(to)?];
            let wire = self.wires.iter().find(|w| self.nodes[w.to].id == to && w.input == input);
            let Some(from) = wire.map(|w| &self.nodes[w.from]) else {
                let takes = if node.inputs[input] == Ty::Mask { "Mask: one channel" } else { "Not connected" };
                return Some(takes.into());
            };
            let mut says = from.output?.says(from.channels, from.depth);
            if node.inputs[input] == Ty::Mask && from.channels.is_some_and(|c| c > 1) {
                says = format!("{says}\n{NO_MASK}");
            }
            if self.lost(wire?) {
                says = format!("{says}\n{NO_COLORS}");
            }
            let part = from.outs.get(wire?.out).map_or(String::new(), |o| format!(" · {o}"));
            return Some(format!("{says}\nfrom {}{part}", from.name));
        }
        if let Some((n, k)) = self.output_at(p).and_then(|(i, k)| Some((&self.nodes[self.index(i)?], k))) {
            let says = n.output?.says(n.channels, n.depth);
            return Some(n.outs.get(k).map_or(says.clone(), |o| format!("{o}\n{says}")));
        }
        if let Some(n) = self.slot_at(p).filter(|n| n.bound > 0) {
            let from: Vec<&str> = (self.links.iter().filter(|l| self.nodes[l.1].id == n.id))
                .map(|l| self.nodes[l.0].name.as_str())
                .collect();
            return Some(format!("Driven by {}", from.join(", ")));
        }
        let n = self.node_at(p).filter(|n| n.body(p))?;
        Some(n.tip.clone()).filter(|t| !t.is_empty())
    }

    /// The command for letting go of a wire at a point.
    fn drop_wire(&self, drag: Drag, p: Pos2) -> Vec<Edit> {
        match drag {
            Drag::Node(..) | Drag::Many(_) | Drag::Size(..) | Drag::Box(_) => vec![],
            Drag::Run { to, input, .. } => self.turned(to, input, true).into_iter().collect(),
            Drag::Back { to, input } => {
                let on = self.node_at(p).map(|n| n.id);
                let from = self.output_at(p).or_else(|| self.closest_output(p, |n, _| Some(n.id) == on));
                let from = from.filter(|f| f.0 != to);
                from.map(|(from, out)| Edit::Connect { from, to, input, out }).into_iter().collect()
            }
            Drag::Wire { from, out, was } => {
                // On a node, the closest input that fits. Without one the command says what is wrong.
                let fitting = self.node_at(p).filter(|_| self.input_at(p, false).is_none()).and_then(|n| {
                    let (a, b) = (self.index(from)?, self.index(n.id)?);
                    let wired = |k: usize| self.wires.iter().any(|w| w.to == b && w.input == k);
                    let open = |k: &usize| !n.grows || !wired(*k);
                    let fits = (0..n.inputs.len()).filter(|k| open(k) && self.can_feed(a, b, *k));
                    let best = fits.min_by(|x, y| n.input(*x).distance(p).total_cmp(&n.input(*y).distance(p)))?;
                    Some((n.id, best))
                });
                let end = fitting.or_else(|| self.input_at(p, true));
                if end.is_some() && end == was {
                    return vec![];
                }
                // Connect first: if that is refused, the old wire stays.
                let off = was.map(|(to, input)| Edit::Disconnect { to, input });
                let on = end.filter(|(to, _)| *to != from).map(|(to, input)| Edit::Connect { from, to, input, out });
                on.into_iter().chain(off).collect()
            }
        }
    }

    /// The data node whose wire is being dragged.
    fn data_wire(&self, drag: Drag) -> Option<NodeId> {
        let Drag::Wire { from, was: None, .. } = drag else { return None };
        Some(from).filter(|f| self.nodes.iter().any(|n| n.id == *f && n.is_data()))
    }

    /// What a wire that ends in an empty place still needs. A wire pulled off an input is only taken away.
    fn loose_end(&self, drag: Drag, p: Pos2) -> Option<Hook> {
        let (hook, from) = match drag {
            Drag::Wire { from, out, was: None } => (Hook::From(from, out), self.nodes[self.index(from)?].out(out)),
            Drag::Back { to, input } => (Hook::Into(to, input), self.nodes[self.index(to)?].input(input)),
            _ => return None,
        };
        // A short pull is a slip of the hand.
        let empty = self.node_at(p).is_none() && self.input_at(p, false).is_none() && self.output_at(p).is_none();
        (empty && from.distance(p) > 40.0).then_some(hook)
    }

    /// Where a node must be for the socket that the loose wire needs to be at its end.
    pub fn at_end(kind: Kind, hook: Hook, output: Option<Ty>, end: Pos2) -> Pos2 {
        let input = output.and_then(|o| kind.takes(o)).unwrap_or(0) as f32;
        end - match (kind == Kind::Dot, matches!(hook, Hook::Into(..))) {
            (true, true) => vec2(54.0, 17.0),
            (true, false) => vec2(0.0, 17.0),
            (_, true) => vec2(W, 53.0),
            _ => vec2(0.0, 53.0 + 28.0 * input),
        }
    }

    /// The wire at a place: where it comes from, the input it goes to, and where a dot on it goes.
    pub fn wire_at(&self, p: Pos2) -> Option<(NodeId, NodeId, usize, Pos2)> {
        let runs = |w: &Wire| {
            let pts = self.path(w);
            pts.windows(2).map(|q| Rect::from_two_pos(q[0], q[1])).collect::<Vec<_>>()
        };
        let all = self.wires.iter().flat_map(|w| runs(w).into_iter().map(move |r| (r.distance_to_pos(p), r, w)));
        let (_, run, w) = all.filter(|r| r.0 < GRAB).min_by(|a, b| a.0.total_cmp(&b.0))?;
        // On the wire, so that it stays straight, and between the nodes where there is room.
        let mut at = run.clamp(p);
        if run.width() > 54.0 {
            at.x = at.x.clamp(run.left() + 27.0, run.right() - 27.0);
        }
        Some((self.nodes[w.from].id, self.nodes[w.to].id, w.input, at - vec2(27.0, 17.0)))
    }

    /// The part of a wire at a place outside of nodes: the wire, and which part.
    fn run_at(&self, p: Pos2) -> Option<(usize, usize)> {
        let slot = self.slot_at(p).is_some_and(|n| n.bound > 0);
        if slot || self.node_at(p).is_some() || self.input_at(p, false).is_some() || self.output_at(p).is_some() {
            return None;
        }
        let near = 7.0 / self.zoom.min(1.0);
        let runs = self.wires.iter().enumerate().flat_map(|(i, w)| {
            let (a, b, turns) = self.turns_of(w);
            let parts = way(a, b, &turns).windows(2).map(|q| Rect::from_two_pos(q[0], q[1])).collect::<Vec<_>>();
            parts.into_iter().enumerate().map(move |(k, r)| (r.distance_to_pos(p), (i, k)))
        });
        runs.filter(|r| r.0 < near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|r| r.1)
    }

    /// Takes hold of a part of a wire. At the ends of the wire that makes two new turns, as it stays on its sockets.
    fn grab_run(&mut self, p: Pos2) -> Option<Drag> {
        let (wire, part) = self.run_at(p)?;
        let w = &self.wires[wire];
        let (a, b, mut turns) = self.turns_of(w);
        let stub = |long: f32, most: f32| if long > 0.0 { most.min(long * 0.4) } else { most };
        let last = turns.len();
        let at = if last == 0 {
            turns = vec![a.x + stub(b.x - a.x, 50.0), a.y, b.x - stub(b.x - a.x, 24.0)];
            1
        } else if part == 0 {
            let x = a.x + stub(turns[0] - a.x, 50.0);
            turns.splice(0..0, [x, a.y]);
            1
        } else if part == last + 1 {
            let x = b.x - stub(b.x - turns[last - 1], 24.0);
            turns.extend([b.y, x]);
            last
        } else {
            part - 1
        };
        let drag = Drag::Run { to: self.nodes[w.to].id, input: w.input, at };
        self.turns = turns;
        Some(drag)
    }

    /// The command for the turns of the dragged wire. At the end of the drag, those that do nothing go.
    fn turned(&self, to: NodeId, input: usize, done: bool) -> Option<Edit> {
        let w = self.wires.iter().find(|w| self.nodes[w.to].id == to && w.input == input)?;
        let (a, b, _) = self.turns_of(w);
        let mut turns = self.turns.clone();
        if done {
            tidy(a, b, &mut turns);
            if turns == turns_in(&self.usual_path(w)) {
                turns.clear();
            }
        }
        let last = turns.len().saturating_sub(1);
        for (i, v) in turns.iter_mut().enumerate() {
            *v -= match i % 2 {
                1 => a.y,
                _ if i == last && i > 0 => b.x,
                _ => a.x,
            };
        }
        Some(Edit::Route { to, input, turns })
    }

    /// The ends of a wire, and where it turns between them, in the graph.
    fn turns_of(&self, w: &Wire) -> (Pos2, Pos2, Vec<f32>) {
        let (a, b) = (self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input));
        if w.turns.is_empty() {
            return (a, b, turns_in(&self.usual_path(w)));
        }
        if self.resolves(w) {
            return (a, b, vec![]);
        }
        let last = w.turns.len() - 1;
        let place = |(i, v): (usize, &f32)| match i % 2 {
            1 => a.y + v,
            _ if i == last && i > 0 => b.x + v,
            _ => a.x + v,
        };
        let turns = w.turns.iter().enumerate().map(place).collect();
        // The nodes may have moved since. A wire must not run behind the node that it goes to and come back.
        match between(a, b, turns) {
            Some(turns) => (a, b, turns),
            None => (a, b, turns_in(&self.usual_path(w))),
        }
    }

    /// Where a node goes that is held at `to`, with the pointer at `p`: onto the grid, but level with a socket that it
    /// is wired to when one is near, so that this wire is straight. One without wires goes level with the wire under
    /// it, or with the node it comes after.
    fn place(&self, n: &Node, to: Pos2, p: Pos2, after: Option<NodeId>) -> Pos2 {
        let at = snap(to, false);
        // The places where a wire from `out` to the input `i` of the node is straight, and the other way round. A wire
        // that leads back is never straight.
        let dot = n.shape == Shape::Dot;
        let into = |out: Pos2, i: usize| (dot || out.x < at.x).then(|| out.y - (n.input(i) - n.pos).y);
        let from = |end: Pos2, k: usize| {
            let start = n.out(k) - n.pos;
            (dot || at.x + start.x < end.x).then_some(end.y - start.y)
        };
        let mut all: Vec<f32> = vec![];
        for w in &self.wires {
            let (a, b) = (&self.nodes[w.from], &self.nodes[w.to]);
            if a.id == n.id {
                all.extend(from(b.input(w.input), w.out));
            } else if b.id == n.id {
                all.extend(into(a.out(w.out), w.input));
            }
        }
        if !self.wires.iter().any(|w| self.nodes[w.from].id == n.id || self.nodes[w.to].id == n.id) {
            // The input that a wire of this type goes into.
            let takes =
                |a: &Node| n.inputs.iter().position(|s| accepts(a.output.unwrap_or(Ty::Image), *s)).unwrap_or(0);
            if let Some(w) = self.wire_under(n, at - n.pos, p).map(|i| &self.wires[i]) {
                let (a, b) = (&self.nodes[w.from], &self.nodes[w.to]);
                all.extend(into(a.out(w.out), takes(a)));
                all.extend(from(b.input(w.input), 0));
            } else if let Some(a) = after.and_then(|id| self.index(id)).map(|i| &self.nodes[i]) {
                all.extend(into(a.out(0), takes(a)));
            }
        }
        let far = |y: f32| (y - to.y).abs();
        let near = all.into_iter().min_by(|a, b| far(*a).total_cmp(&far(*b)));
        // Never a little beside it, which would leave a small step in the wire.
        let near = near.filter(|y| far(*y).min((y - at.y).abs()) <= GRID * 0.5);
        pos2(at.x, near.unwrap_or(at.y))
    }

    /// Whether a wire with turns can be straight now that a node at one of its ends is held: its ends are level, and
    /// nothing is between them.
    fn resolves(&self, w: &Wire) -> bool {
        let (from, to) = (&self.nodes[w.from], &self.nodes[w.to]);
        let moves = |id: NodeId| match self.drag {
            Some(Drag::Node(held, _)) => held == id,
            Some(Drag::Many(_)) => self.moving.contains(&id),
            _ => false,
        };
        let (a, b) = (from.start(w.out), to.end(w.input));
        if w.turns.len() < 3 || moves(from.id) == moves(to.id) || (a.y - b.y).abs() >= 0.5 || b.x <= a.x {
            return false;
        }
        let line = Rect::from_two_pos(a, b).expand2(vec2(0.0, 4.0));
        let hit = |(i, n): (usize, &Node)| i != w.from && i != w.to && !n.is_frame() && n.rect().intersects(line);
        !self.nodes.iter().enumerate().any(hit)
    }

    /// The nearest place on the grid.
    pub fn on_grid(p: Pos2) -> Pos2 {
        snap(p, false)
    }

    /// The selected nodes, and what lies in the frames among them.
    fn with_contents(&self) -> Vec<NodeId> {
        let mut all: BTreeSet<NodeId> = self.selection().into_iter().collect();
        for f in self.nodes.iter().filter(|n| n.is_frame() && all.contains(&n.id)).map(|n| n.rect()).collect::<Vec<_>>()
        {
            let inside =
                |n: &&Node| if n.is_frame() { f.contains_rect(n.rect()) } else { f.contains(n.rect().center()) };
            all.extend(self.nodes.iter().filter(inside).map(|n| n.id));
        }
        all.into_iter().collect()
    }

    /// The graph position under a point on the screen.
    pub fn under(&self, canvas: Rect, p: Pos2) -> Pos2 {
        ((p - canvas.min - self.pan) / self.zoom).to_pos2()
    }

    pub fn node_under(&self, canvas: Rect, p: Pos2) -> Option<NodeId> {
        self.node_at(self.under(canvas, p)).map(|n| n.id)
    }

    /// Center of the canvas in graph units, for nodes added from a menu.
    pub fn center(&self, size: Vec2) -> Pos2 {
        ((size * 0.5 - self.pan) / self.zoom - vec2(W, H) * 0.5).to_pos2()
    }

    /// How far the graph moves in `dt` seconds for a pointer that holds something at an edge of the canvas.
    /// What is taken hold of near an edge does not start this, unless the pointer then goes on to that edge.
    fn push(&mut self, canvas: Rect, p: Pos2, dt: f32) -> Vec2 {
        let (from, mut free) = self.edge.unwrap_or((p, [false; 2]));
        let mut by = Vec2::ZERO;
        for axis in 0..2 {
            let (lo, hi) = (canvas.min[axis], canvas.max[axis]);
            let zone = EDGE.min((hi - lo) * 0.25);
            // Positive at the left and the top, where the graph moves right and down.
            let depth = (lo + zone - p[axis]).max(0.0) - (p[axis] - hi + zone).max(0.0);
            free[axis] |= depth == 0.0 || (from[axis] - p[axis]) * depth.signum() > 8.0;
            if free[axis] {
                by[axis] = depth.signum() * (600.0 * (depth / zone).powi(2)).min(900.0) * dt;
            }
        }
        self.edge = Some((from, free));
        by
    }

    /// The button that holds what is being dragged.
    fn button(&self) -> PointerButton {
        if self.ask { PointerButton::Secondary } else { PointerButton::Primary }
    }

    /// Moves the graph while something is held at an edge of the canvas.
    fn pan_at_edge(&mut self, ui: &Ui, rect: Rect, resp: &egui::Response) {
        let (at, busy, turning, dt) = ui.input(|i| {
            let p = &i.pointer;
            (p.latest_pos(), p.any_down() || p.any_released(), p.middle_down(), i.stable_dt.min(0.05))
        });
        let held = self.drag.is_some() && !self.carried;
        let at = if held {
            resp.interact_pointer_pos().filter(|_| resp.dragged_by(self.button()))
        } else if self.carried || self.ghost.is_some() {
            // Nothing is pressed: the pointer may go to a menu, or rest anywhere. So this ends with the canvas,
            // and where no node is in sight any more.
            let b = self.bounds();
            let seen = Rect::from_min_size(rect.min + self.pan + b.min.to_vec2() * self.zoom, b.size() * self.zoom);
            at.filter(|p| rect.contains(*p) && !self.nodes.is_empty() && seen.intersects(rect))
        } else {
            None
        };
        let Some(p) = at else {
            self.edge = None;
            return;
        };
        let by = self.push(rect, p, dt);
        if by != Vec2::ZERO && !turning && (held || !busy) {
            self.pan += by;
            self.fit = false;
            ui.ctx().request_repaint();
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) -> Vec<Edit> {
        let mut edits = vec![];
        self.settle_runs();
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if self.fit && !self.nodes.is_empty() {
            let b = self.bounds();
            self.zoom = (rect.width() / b.width()).min(rect.height() / b.height()).clamp(0.1, 1.0);
            self.pan = (rect.size() - b.size() * self.zoom) * 0.5 - b.min.to_vec2() * self.zoom;
        }
        // The middle button moves the graph, whatever is under the mouse, and the left one where nothing is.
        if resp.dragged_by(PointerButton::Middle)
            || resp.dragged_by(PointerButton::Primary) && self.drag.is_none() && !resp.drag_started()
        {
            self.pan += resp.drag_delta();
            self.fit = false;
        }
        if resp.contains_pointer() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 400.0);
            if wheel != 0.0
                && let Some(p) = resp.hover_pos()
            {
                self.zoom_about(self.zoom * (wheel / 400.0).exp(), p - rect.min);
            }
        }
        self.pan_at_edge(ui, rect, &resp);
        let (origin, zoom) = (rect.min + self.pan, self.zoom);
        let to_graph = |p: Pos2| ((p - origin) / zoom).to_pos2();
        let pointer = resp.interact_pointer_pos().map(to_graph);
        self.splice = None;
        if let Some(g) = &self.ghost {
            let at = ui.input(|i| i.pointer.latest_pos()).filter(|p| rect.contains(*p)).map(to_graph);
            if let Some(p) = at {
                let hold = vec2(g.node.size.x * 0.5, 41.0f32.min(g.node.size.y * 0.5));
                let free = ui.input(|i| i.modifiers.alt);
                let pos = if free { p - hold } else { self.place(&g.node, p - hold, p, g.after) };
                self.ghost.as_mut().unwrap().node.pos = pos;
            }
            let g = self.ghost.as_ref().unwrap();
            self.splice = at.and_then(|p| self.wire_under(&g.node, Vec2::ZERO, p));
            let g = self.ghost.as_mut().unwrap();
            if resp.secondary_clicked() {
                self.ghost = None;
                self.paint(ui, rect, pointer);
                return edits; // before the context menu
            }
            if resp.clicked() || g.now {
                self.fit = false; // keep the view still around the cursor
                let (kind, pos) = (g.kind, g.node.pos);
                let on = self.splice.map(|i| &self.wires[i]);
                edits.push(match (on, g.after) {
                    (Some(w), _) => {
                        let (from, to) = (self.nodes[w.from].id, self.nodes[w.to].id);
                        Edit::PlaceOn { kind, pos, from, to, input: w.input }
                    }
                    (None, Some(after)) => Edit::Place { kind, pos, hook: Hook::After(after) },
                    (None, None) => Edit::Add { kind, pos },
                });
                self.ghost = None;
                self.paint(ui, rect, pointer);
                return edits;
            }
        }
        // A wire picked up with a click follows the mouse, and the next click puts it down.
        let carried = self.carried;
        let pointer = if carried {
            ui.input(|i| i.pointer.latest_pos()).filter(|p| rect.contains(*p)).map(to_graph)
        } else {
            pointer
        };
        if carried {
            ui.ctx().request_repaint();
            if resp.secondary_clicked() {
                self.let_go();
                self.paint(ui, rect, pointer);
                return edits;
            }
        }
        self.ask =
            resp.drag_started_by(PointerButton::Secondary) || self.ask && (resp.dragged() || resp.drag_stopped());
        let button = self.button();
        if resp.drag_started_by(button) && self.ghost.is_none() && !carried {
            let press = ui.input(|i| i.pointer.press_origin());
            self.more = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            self.drag = press.map(to_graph).and_then(|p| match self.begin_drag(p) {
                _ if self.ask => Some(Drag::Box(p)),
                None if self.more => Some(Drag::Box(p)),
                None => self.grab_run(p),
                some => some,
            });
            if self.drag.is_none() {
                self.pan += resp.drag_delta();
                self.fit = false;
            }
            if let (Some(Drag::Node(id, _)), Some(p)) = (self.drag, press.map(to_graph)) {
                if !self.selection().contains(&id) {
                    self.select(Some(id));
                }
                self.moving = self.with_contents();
                if self.moving.len() > 1 {
                    self.drag = Some(Drag::Many(p));
                }
            }
        }
        let alt = ui.input(|i| i.modifiers.alt);
        if resp.clicked()
            && !carried
            && alt
            && let Some(p) = pointer.filter(|p| self.run_at(*p).is_some())
            && let Some((from, to, input, pos)) = self.wire_at(p)
        {
            self.fit = false;
            edits.push(Edit::PlaceOn { kind: Kind::Dot, pos, from, to, input });
        } else if resp.clicked()
            && !carried
            && let Some(wire) = pointer.and_then(|p| self.wire_from(p))
        {
            (self.carried, self.drag) = (true, Some(wire));
        } else if resp.clicked()
            && !carried
            && let Some(p) = pointer
        {
            let hit = self.node_at(p).map(|n| n.id);
            let more = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            match hit {
                Some(id) if more => self.toggle(id),
                None if more => {}
                _ => self.select(hit),
            }
            self.picked = hit.is_some() && !more;
            if let Some(n) = self.node_at(p).filter(|_| !more)
                && let Some(k) = n.flag_at(p)
            {
                match k {
                    0 => self.flagged = Some(n.id),
                    _ => edits.push(Edit::Bypass(n.id)),
                }
            }
        }
        if resp.double_clicked()
            && let Some(p) = pointer
            && let Some(n) = self.node_at(p).filter(|n| n.group && n.class != Class::Buffer && n.body(p))
        {
            self.open = Some(n.id);
        } else if resp.double_clicked()
            && let Some(n) = pointer.and_then(|p| self.node_at(p)).filter(|n| n.is_frame())
        {
            self.rename = Some(n.id);
        } else if resp.double_clicked()
            && let Some(p) = pointer
            && self.input_at(p, false).is_none()
            && self.output_at(p).is_none()
        {
            if let Some(n) = self.node_at(p).filter(|n| n.shape == Shape::Node && n.body(p)) {
                edits.push(Edit::Small { ids: vec![n.id], on: !n.small });
            } else if let Some(w) = self.run_at(p).map(|r| &self.wires[r.0]).filter(|w| !w.turns.is_empty()) {
                edits.push(Edit::Route { to: self.nodes[w.to].id, input: w.input, turns: vec![] });
            }
        }
        // Alt moves nodes freely, off the grid.
        let free = ui.input(|i| i.modifiers.alt);
        if resp.dragged_by(button) {
            match (self.drag, pointer) {
                (Some(Drag::Node(id, hold)), Some(p)) => {
                    self.fit = false; // or the canvas would move under the pointer
                    if let Some(n) = self.index(id).map(|i| &self.nodes[i]) {
                        let pos = if free { p - hold } else { self.place(n, p - hold, p, None) };
                        edits.push(Edit::Move { id, pos });
                    }
                }
                (Some(Drag::Many(last)), Some(p)) => {
                    self.fit = false;
                    // The pointer moves from dot to dot, so the nodes keep their places to each other.
                    let (now, before) = (snap(p, free), snap(last, free));
                    if now != before {
                        self.drag = Some(Drag::Many(p));
                        edits.push(Edit::Shift { ids: self.moving.clone(), by: now - before });
                    }
                }
                (Some(Drag::Size(id, hold)), Some(p)) => {
                    self.fit = false;
                    if let Some(n) = self.index(id).map(|i| &self.nodes[i]) {
                        let size = (snap(p - hold, free) - n.pos).max(vec2(180.0, H)).min(Vec2::splat(20000.0));
                        if size != n.size {
                            edits.push(Edit::SetAll { id, values: vec![(0, size.x), (1, size.y)] });
                        }
                    }
                }
                (Some(Drag::Run { to, input, at }), Some(p)) => {
                    self.fit = false;
                    let half = GRID * 0.5;
                    let mut v = if at % 2 == 0 { p.x } else { p.y };
                    if !free {
                        // Sockets lie 17 below the grid. The ends of the wire may be off it, and draw it to them.
                        let off = if at % 2 == 0 { 0.0 } else { 17.0 };
                        let ends = self.wires.iter().find(|w| self.nodes[w.to].id == to && w.input == input);
                        let ends = ends.map(|w| [self.nodes[w.from].out(w.out).y, self.nodes[w.to].input(input).y]);
                        let level = ends.into_iter().flatten().find(|y| at % 2 == 1 && (y - v).abs() < half * 0.5);
                        v = level.unwrap_or(((v - off) / half).round() * half + off);
                    }
                    if self.turns[at] != v {
                        self.turns[at] = v;
                        edits.extend(self.turned(to, input, false));
                    }
                }
                _ => {}
            }
        }
        // A node without wires, held over a wire, goes into it when it is let go.
        if let (Some(Drag::Node(id, hold)), Some(p)) = (self.drag, pointer)
            && let Some(i) = self.index(id).filter(|i| !self.wires.iter().any(|w| w.from == *i || w.to == *i))
        {
            let n = &self.nodes[i];
            self.splice = self.wire_under(n, p - hold - n.pos, p);
            if resp.drag_stopped_by(button)
                && let Some(w) = self.splice.map(|s| &self.wires[s])
            {
                let (from, to) = (self.nodes[w.from].id, self.nodes[w.to].id);
                edits.push(Edit::Splice { id, from, to, input: w.input });
            }
        }
        // A detour goes when its wire can be straight.
        if resp.drag_stopped_by(button) {
            let straight = self.wires.iter().filter(|w| self.resolves(w));
            edits.extend(straight.map(|w| Edit::Route { to: self.nodes[w.to].id, input: w.input, turns: vec![] }));
        }
        let mut boxed = false;
        let put_down = carried && resp.clicked();
        self.carried &= !(put_down || resp.drag_stopped_by(button));
        if (resp.drag_stopped_by(button) || put_down)
            && let (Some(drag), Some(p)) = (self.drag.take(), pointer)
        {
            if let Drag::Box(from) = drag {
                let area = Rect::from_two_pos(from, p);
                // A box among the nodes of a frame is not about the frame.
                let hit =
                    |n: &&Node| if n.is_frame() { area.contains_rect(n.rect()) } else { area.intersects(n.rect()) };
                let inside = self.nodes.iter().filter(hit).map(|n| n.id);
                let inside: Vec<_> = inside.collect();
                let some = !inside.is_empty();
                let keep = if self.more { self.selection() } else { vec![] };
                self.select_all(inside.into_iter().chain(keep));
                self.lead(p);
                if let Some(hit) = self.selected.filter(|_| self.ask && some) {
                    (self.menu, boxed) = ((p, Some(hit)), true);
                }
            }
            if let Some(from) = self.data_wire(drag) {
                let to = self.takes_data(p);
                let far = self.index(from).is_some_and(|i| self.nodes[i].out(0).distance(p) > 40.0);
                if to.is_none() && far {
                    self.note = Some("The wire of a data node goes onto a node that has parameters.".into());
                }
                self.bind = to.zip(resp.interact_pointer_pos()).map(|(to, at)| (from, to, at));
                self.paint(ui, rect, pointer);
                return edits;
            }
            edits.extend(self.drop_wire(drag, p));
            let there = resp.interact_pointer_pos().is_some_and(|p| rect.contains(p));
            self.loose = self.loose_end(drag, p).filter(|_| there).map(|hook| (hook, p));
        }
        if resp.secondary_clicked()
            && let Some(p) = pointer
        {
            let hit = self.node_at(p).map(|n| n.id);
            self.menu = (p, hit);
            if hit.is_some_and(|id| !self.selection().contains(&id)) {
                self.select(hit);
            }
        }
        let opens = (resp.secondary_clicked() || boxed).then_some(egui::SetOpenCommand::Bool(true));
        egui::Popup::menu(&resp).id(resp.id.with("menu")).open_memory(opens).at_pointer_fixed().show(|ui| {
            let (pos, node) = self.menu;
            let all = self.selection();
            let mut combine = |ui: &mut Ui| {
                for (label, bake, tip) in [
                    ("Combine into Subgraph", false, "Puts the nodes into a subgraph that stays live."),
                    ("Bake to Image", true, "Keeps the pixels of now as one image. Unpack brings the nodes back."),
                ] {
                    if ui.button(label).on_hover_text(tip).clicked() {
                        edits.push(Edit::Merge { ids: all.clone(), bake });
                    }
                }
                ui.separator();
            };
            // One baked image is neither baked again nor put into a subgraph.
            let baked = |id: &NodeId| self.nodes.iter().any(|n| n.id == *id && n.group && n.class == Class::Buffer);
            if (node.is_some() || !all.is_empty()) && !matches!(all[..], [id] if baked(&id)) {
                combine(ui);
            }
            if let Some(id) = node {
                let all = self.selection();
                let delete = if all.len() > 1 { Edit::DeleteAll(all.clone()) } else { Edit::Delete(id) };
                let baked = baked(&id);
                if ui.button("Rename…").clicked() {
                    self.rename = Some(id);
                }
                let here = self.nodes.iter().find(|n| n.id == id);
                if here.is_some_and(|n| !n.is_frame() && !n.is_data()) && ui.button("Swap for…").clicked() {
                    self.swap = Some(id);
                }
                let can = |n: &&Node| n.shape == Shape::Node && all.contains(&n.id);
                let nodes: Vec<&Node> = self.nodes.iter().filter(can).collect();
                let on = nodes.iter().any(|n| !n.small);
                let label = if on { "Show only the name" } else { "Show everything" };
                if !nodes.is_empty() && ui.button(label).clicked() {
                    edits.push(Edit::Small { ids: nodes.iter().map(|n| n.id).collect(), on });
                }
                if ui.button("Frame selection").on_hover_text("Puts a frame around the selected nodes.").clicked() {
                    edits.push(Edit::Frame { ids: all.clone(), pos });
                }
                if ui.button("Save as recipe…").on_hover_text("To add these nodes to any project.").clicked() {
                    self.recipe = true;
                }
                if !baked && self.nodes.iter().any(|n| n.id == id && n.group) && ui.button("Open").clicked() {
                    self.open = Some(id);
                }
                let mut items = vec![("Duplicate", Edit::Duplicate(id)), ("Delete", delete)];
                if self.out.is_some() {
                    items.push(("Set as output", Edit::Output(id)));
                }
                if let Some(n) = self.nodes.iter().find(|n| n.id == id && n.holds) {
                    if baked && n.state == State::Stale {
                        items.push(("Update", Edit::Rerun(id)));
                    }
                    items.push(("Unpack into graph", Edit::Unpack(id)));
                }
                for (label, edit) in items {
                    if ui.button(label).clicked() {
                        edits.push(edit);
                    }
                }
            } else {
                if self.selection().is_empty() && ui.button("Make Subgraph").clicked() {
                    self.fit = false;
                    edits.push(Edit::Add { kind: Kind::Group, pos });
                }
                if let Some(kind) = kinds_menu(ui) {
                    self.fit = false; // keep the view still around the cursor
                    edits.push(Edit::Add { kind, pos });
                }
            }
        });
        self.paint(ui, rect, pointer);
        // Which way the part of a wire under the mouse can go.
        let sideways = match self.drag {
            Some(Drag::Run { at, .. }) => Some(at % 2 == 0),
            None if self.ghost.is_none() => {
                resp.hover_pos().and_then(|p| self.run_at(to_graph(p))).map(|(_, part)| part % 2 == 1)
            }
            _ => None,
        };
        if let Some(sideways) = sideways {
            use egui::CursorIcon::{ResizeHorizontal, ResizeVertical};
            ui.ctx().set_cursor_icon(if sideways { ResizeHorizontal } else { ResizeVertical });
        }
        let over = resp.hover_pos().filter(|_| self.drag.is_none() && self.ghost.is_none());
        if let Some(text) = over.and_then(|p| self.tip(to_graph(p))) {
            resp.on_hover_text_at_pointer(text);
        }
        edits
    }

    fn paint(&self, ui: &Ui, rect: Rect, pointer: Option<Pos2>) {
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect_filled(rect, 0.0, BG);
        let mut origin = rect.min + self.pan;
        if (self.zoom - 1.0).abs() < 1e-3 {
            origin = origin.round(); // whole pixels at 1:1, so lines and text are crisp
        }
        if self.grid > 0.0 {
            // The dots stay at least this far apart on the screen, whatever the zoom.
            let mut step = GRID * self.zoom;
            while step < 24.0 {
                step *= 2.0;
            }
            let ink = Color32::WHITE.gamma_multiply(self.grid);
            let r = 1.1 / ui.pixels_per_point().max(1.0) + 0.4;
            let x0 = rect.left() + (origin.x - rect.left()).rem_euclid(step);
            let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
            while y < rect.bottom() {
                let mut x = x0;
                while x < rect.right() {
                    p.circle_filled(pos2(x, y), r, ink);
                    x += step;
                }
                y += step;
            }
        }
        if self.nodes.is_empty() && self.ghost.is_none() {
            let text = "Press Tab to add nodes, or drop an image here";
            p.text(rect.center(), Align2::CENTER_CENTER, text, regular(14.0), QUIET);
        }
        // From here on everything is in graph units. Nothing below may depend on the zoom,
        // except how much detail to show.
        let c = Canvas::new(p, origin, self.zoom);
        let readable = self.zoom >= 0.3;

        for n in self.nodes.iter().filter(|n| n.is_frame() && c.sees(n.rect().expand(12.0))) {
            self.paint_node(&c, n, readable);
        }
        self.paint_wires(&c);
        if readable {
            self.paint_depth_tags(&c);
        }
        for (i, n) in self.nodes.iter().enumerate() {
            if !n.is_frame() && c.sees(n.rect().expand(12.0)) {
                self.paint_node(&c, n, readable);
                // Those of a dot only come when they are of use.
                let near = pointer.is_some_and(|p| n.rect().expand(10.0).contains(p));
                let joined = self.wires.iter().any(|w| w.to == i) && self.wires.iter().any(|w| w.from == i);
                if n.shape != Shape::Dot
                    || near
                    || !joined
                    || matches!(self.drag, Some(Drag::Wire { .. } | Drag::Back { .. }))
                {
                    self.paint_sockets(&c, i);
                }
            }
        }
        if let Some(i) = self.mark.and_then(|id| self.index(id)) {
            c.frame(self.nodes[i].rect().expand(4.0), [9.0; 4], 3.0, FOCUS);
        }
        if let (Some(Drag::Box(from)), Some(to)) = (self.drag, pointer) {
            c.frame(Rect::from_two_pos(from, to), [0.0; 4], 1.0, FOCUS);
        }
        // The wire being dragged.
        let at = |id, f: &dyn Fn(&Node) -> Pos2| self.index(id).map(|i| f(&self.nodes[i]));
        let ends = match (self.drag, pointer) {
            (Some(Drag::Wire { from, out, .. }), Some(p)) => at(from, &|n| n.out(out)).map(|a| [a, p]),
            (Some(Drag::Back { to, input }), Some(p)) => at(to, &|n| n.input(input)).map(|a| [p, a]),
            _ => match self.loose {
                Some((Hook::Into(to, input), p)) => at(to, &|n| n.input(input)).map(|a| [p, a]),
                Some((Hook::From(from, out), p)) => at(from, &|n| n.out(out)).map(|a| [a, p]),
                Some((Hook::After(from), p)) => at(from, &|n| n.out(0)).map(|a| [a, p]),
                None => None,
            },
        };
        if let Some(ends) = ends {
            let from = match (self.drag, self.loose) {
                (Some(Drag::Wire { from, .. }), _) | (_, Some((Hook::From(from, _), _))) => self.index(from),
                _ => None,
            };
            let color = from.map_or(WIRE, |i| self.wire_color(i));
            c.line(&ends, 2.0, color);
        }
        if let Some(g) = &self.ghost {
            let mut faint = c.painter.clone();
            faint.multiply_opacity(0.5);
            let faint = Canvas::new(faint, origin, self.zoom);
            let color = g.after.and_then(|i| self.index(i)).map_or(WIRE, |i| self.wire_color(i));
            let wire = |a: Pos2, b: Pos2, ty: Ty| faint.line(&route(a, b, ty.lane()), 1.25, color);
            if let Some(n) = g.after.and_then(|i| self.index(i)).map(|i| &self.nodes[i]) {
                wire(n.out(0), g.node.input(0), n.output.unwrap_or(Ty::Image));
            }
            for (id, input) in &g.feeds {
                if let Some(i) = self.index(*id) {
                    wire(g.node.out(0), self.nodes[i].input(*input), g.node.output.unwrap_or(Ty::Image));
                }
            }
            self.paint_node(&faint, &g.node, readable);
            for (k, ty) in g.node.inputs.iter().enumerate() {
                paint_socket(&faint, ty.socket(None), g.node.input(k), Lit::Plain);
            }
            if let Some(ty) = g.node.output {
                (0..g.node.count()).for_each(|k| paint_socket(&faint, ty.socket(None), g.node.out(k), Lit::Plain));
            }
            let at = rect.left_bottom() + vec2(10.0, -8.0);
            let text = "CLICK OR ENTER: PLACE    ESC OR RIGHT-CLICK: CANCEL";
            let galley = c.painter.layout_no_wrap(text.into(), regular(13.0), TEXT);
            let back = Align2::LEFT_BOTTOM.anchor_size(at, galley.size());
            c.painter.rect_filled(back.expand(4.0), 2.0, CHIP);
            c.painter.galley(back.min, galley, TEXT);
        }
    }

    /// A depth tag at the source end of each image wire; amber when the next node needs another depth.
    fn paint_depth_tags(&self, c: &Canvas) {
        for (i, n) in self.nodes.iter().enumerate() {
            let tag = Rect::from_min_size(n.out(0) + vec2(7.0, -8.0), vec2(36.0, 16.0));
            if n.output != Some(Ty::Image) || n.depth.is_empty() || !c.sees(tag) {
                continue;
            }
            let mut to = self.wires.iter().filter(|w| w.from == i).peekable();
            if to.peek().is_none() {
                continue;
            }
            let mismatch = to.any(|w| {
                let t = &self.nodes[w.to];
                bits(t.depth) < bits(n.depth) || t.state == State::DepthWarn
            });
            c.fill(tag, [0.0; 4], CHIP);
            if mismatch {
                c.frame(tag.shrink(0.5), [0.0; 4], 1.0, WARN);
            }
            let ink = if mismatch { WARN } else { TEXT };
            c.text(tag.center(), Align2::CENTER_CENTER, n.depth, regular(13.0), ink);
        }
    }

    fn paint_frame(&self, c: &Canvas, n: &Node, color: Color32, readable: bool) {
        let r = n.rect();
        c.fill(r.shrink(0.5), [5.5; 4], color.gamma_multiply(0.10));
        let title = Rect::from_min_size(r.min, vec2(r.width(), TITLE)).shrink(1.0);
        c.fill(title, [5.0, 5.0, 0.0, 0.0], color.gamma_multiply(0.30));
        let size = if readable { 18.0 } else { 32.0 };
        c.within(title.shrink2(vec2(12.0, 0.0))).text(
            title.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            &n.name,
            semibold(size),
            TEXT,
        );
        c.frame(r.shrink(0.5), [5.5; 4], 1.0, color.gamma_multiply(0.8));
        for d in [8.0, 14.0] {
            let at = r.max - vec2(4.0, 4.0);
            c.line(&[at - vec2(d, 0.0), at - vec2(0.0, d)], 1.0, color);
        }
        self.paint_selection(c, n);
    }

    fn paint_dot(&self, c: &Canvas, n: &Node) {
        let bar = Rect::from_center_size(n.rect().center(), vec2(16.0, 16.0));
        c.fill(bar, [8.0; 4], if self.viewed == Some(n.id) { TEXT } else { RAISED });
        c.frame(bar, [8.0; 4], 1.5, if self.template == Some(n.id) { FOCUS } else { QUIET });
        self.paint_selection(c, n);
    }

    fn paint_selection(&self, c: &Canvas, n: &Node) {
        let r = n.rect();
        if self.selected == Some(n.id) {
            c.frame(r.expand(4.0), [10.0; 4], 2.0, TEXT);
        } else if self.others.contains(&n.id) {
            c.frame(r.expand(3.5), [9.5; 4], 1.0, TEXT);
        }
    }

    fn paint_node(&self, c: &Canvas, n: &Node, readable: bool) {
        match n.shape {
            Shape::Dot => return self.paint_dot(c, n),
            Shape::Frame(color) => return self.paint_frame(c, n, color, readable),
            Shape::Node => {}
        }
        let r = n.rect();
        // A node is either viewed or bypassed, and bypass is what counts.
        let viewed = self.viewed == Some(n.id) && !n.bypass;
        // A baked one is an image, not a subgraph.
        let subgraph = n.group && n.class != Class::Buffer;
        let (fill, border) = match (n.class, n.state) {
            (_, State::Error) => (RAISED, ERROR),
            (_, State::Running(_) | State::Queued) => (RAISED, FOCUS),
            _ if subgraph => (SUBGRAPH_FILL, SUBGRAPH),
            (Class::Buffer, _) => (BUFFER_FILL, BUFFER),
            (Class::Analysis | Class::Data, _) => (RAISED, ANALYSIS),
            (Class::Mask, _) => (RAISED, theme::MASK),
            _ => (RAISED, if n.freeze { QUIET } else { BORDER_STRONG }),
        };
        let (ink, sub) = if n.bypass { (WIRE, WIRE) } else { (TEXT, QUIET) };
        // The bar below the flags: light on the viewed node, orange on a bypassed one.
        let light = if n.bypass { Some(BUFFER) } else { viewed.then_some(TEXT) };

        c.fill(r.shrink(0.5), [5.5; 4], fill);
        if let State::Running(f) = n.state {
            let bar = Rect::from_min_size(pos2(r.left(), r.bottom() - 3.0), vec2(r.width() * f, 3.0));
            c.fill(bar, [0.0, 0.0, 0.0, 3.0], FOCUS);
        }

        if n.small {
            if let Some(color) = light {
                let edge = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(r.width() - 2.0, 4.0));
                c.fill(edge, [5.0, 5.0, 0.0, 0.0], color);
            }
            let (g, color) = n.glyph();
            let color = if subgraph { SUBGRAPH } else { color };
            let (size, y) = if readable { (15.0, r.center().y) } else { (26.0, r.center().y + 1.0) };
            let left = pos2(r.left() + 14.0, y);
            c.glyph(g, left + vec2(5.0, 0.0), if n.bypass { WIRE } else { color });
            let end = if n.is_data() { r.right() - 14.0 } else { n.flag(0).left() - 6.0 };
            // Roboto Mono is 0.6 of its size wide.
            let fits = ((end - left.x - 18.0) / (size * 0.6) + 0.05).floor().max(1.0) as usize;
            let mut name = n.name.clone();
            if name.chars().count() > fits {
                name = name.chars().take(fits - 1).collect::<String>().trim_end().to_owned() + "…";
            }
            c.text(left + vec2(18.0, 0.0), Align2::LEFT_CENTER, &name, semibold(size), ink);
            for (k, (label, on)) in [("V", viewed), ("B", n.bypass)].into_iter().enumerate().filter(|_| !n.is_data()) {
                let cell = n.flag(k);
                if on {
                    c.fill(cell, [2.0; 4], if k == 1 { BUFFER } else { TEXT });
                }
                c.frame(cell.shrink(0.5), [2.0; 4], 1.0, if on { fill } else { BORDER_STRONG });
                if readable {
                    let color = if on { BG } else { QUIET };
                    c.text(cell.center(), Align2::CENTER_CENTER, label, semibold(13.0), color);
                }
            }
        } else if readable {
            let bar = r.top() + FLAG_H;
            if n.is_data() {
                let at = pos2(r.left() + 14.0, r.top() + FLAG_H * 0.5);
                c.text(at, Align2::LEFT_CENTER, "DATA", semibold(13.0), QUIET);
            }
            // The flags look the same on every node: light is on, dark is off.
            let flags = [("V", viewed), ("B", n.bypass)];
            for (k, (label, on)) in flags.into_iter().enumerate().filter(|_| !n.is_data()) {
                let cell = n.flag(k);
                if on {
                    let radii = [if k == 0 { 5.0 } else { 0.0 }, if k == 1 { 5.0 } else { 0.0 }, 0.0, 0.0];
                    c.fill(cell.shrink(1.0), radii, if k == 1 { BUFFER } else { TEXT });
                }
                if k > 0 {
                    let x = cell.left() - 0.5;
                    c.line(&[pos2(x, r.top()), pos2(x, bar)], 1.0, BORDER_STRONG);
                }
                let color = if on { BG } else { QUIET };
                c.text(cell.center(), Align2::CENTER_CENTER, label, semibold(13.0), color);
            }
            c.line(&[pos2(r.left(), bar + 0.5), pos2(r.right(), bar + 0.5)], 1.0, BORDER_STRONG);
            if let Some(color) = light {
                c.fill(
                    Rect::from_min_max(pos2(r.left() + 1.0, bar), pos2(r.right() - 1.0, bar + 5.0)),
                    [0.0; 4],
                    color,
                );
            }

            let mut x = r.left() + 14.0;
            let y = r.top() + 41.0;
            let (g, color) = n.glyph();
            let color = if subgraph { SUBGRAPH } else { color };
            c.glyph(g, pos2(x + 5.0, y), if n.bypass { WIRE } else { color });
            x += 18.0;
            let mark = match n.state {
                State::Stale => Some(("STALE", WARN, true)),
                State::DepthWarn => Some(("32F→16", WARN, false)),
                State::NoTool => Some(("NO STARNET", WARN, true)),
                State::Error => Some(("ERR", ERROR, true)),
                _ => None,
            };
            let out = (self.out == Some(n.id)).then_some(("OUT", BUFFER, true));
            let reference = (self.template == Some(n.id)).then_some(("REF", FOCUS, true));
            // F, or the node's menu, freezes a node. A baked one says so in its own way.
            let frozen = (n.freeze && !n.group).then_some(("FREEZE", TEXT, false));
            let pinned = (self.pinned == Some(n.id)).then_some(("PIN", TEXT, true));
            let marks: Vec<_> = [mark, out, reference, pinned, frozen].into_iter().flatten().collect();
            // 13 px Roboto Mono is 7.8 units wide per character.
            let wide = |s: &str| (s.chars().count() as f32 * 7.8).round();
            let room = marks.iter().map(|m| wide(m.0) + 14.0).sum::<f32>() + wide(n.depth) + 8.0;
            // A long name is cut at the right, so that its start and the marks stay.
            let end = r.right() - 14.0 - room;
            let part = c.within(Rect::from_min_max(pos2(x, r.top()), pos2(end, r.bottom())));
            let name = part.text(pos2(x, y), Align2::LEFT_CENTER, &n.name, semibold(15.0), ink);
            let mut left = name.right().min(end).round() + 8.0;
            for (label, color, solid) in marks {
                let width = wide(label) + 10.0;
                let b = Rect::from_min_size(pos2(left, y - 9.0), vec2(width, 18.0));
                left += width + 4.0;
                if solid {
                    c.fill(b, [2.0; 4], color);
                } else {
                    c.frame(b.shrink(0.5), [2.0; 4], 1.0, color);
                }
                let ink = if solid { BG } else { color };
                c.text(b.center(), Align2::CENTER_CENTER, label, semibold(13.0), ink);
            }
            let line = c.within(r.shrink2(vec2(14.0, 0.0)));
            // Beside the letters of the inputs.
            let mut from = if n.letters { 30.0 } else { 14.0 };
            if subgraph {
                let tag = Rect::from_min_size(r.min + vec2(14.0, 63.0), vec2(72.0, 18.0));
                c.fill(tag, [2.0; 4], if n.bypass { WIRE } else { SUBGRAPH });
                c.text(tag.center(), Align2::CENTER_CENTER, "SUBGRAPH", semibold(13.0), BG);
                from = 94.0;
            }
            // Below the names of the outputs.
            let low = if n.outs.is_empty() { 72.0 } else { 95.0 };
            line.text(r.min + vec2(from, low), Align2::LEFT_CENTER, &n.detail, regular(13.0), sub);
            c.text(pos2(r.right() - 14.0, y), Align2::RIGHT_CENTER, n.depth, regular(13.0), sub);
        } else {
            if let Some(color) = light {
                let top = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(r.width() - 2.0, 12.0));
                c.fill(top, [5.0, 5.0, 0.0, 0.0], color);
            }
            // 36 px Roboto Mono is 21.6 units wide per character.
            let room = r.shrink2(vec2(14.0, 0.0));
            let long = n.name.chars().count() as f32 * 21.7 > room.width();
            let (at, align) = match long {
                true => (room.left_center(), Align2::LEFT_CENTER),
                false => (room.center(), Align2::CENTER_CENTER),
            };
            c.within(room).text(at, align, &n.name, semibold(36.0), ink);
            if self.template == Some(n.id) {
                let tag = Rect::from_min_size(pos2(r.right() - 62.0, r.top() + 6.0), vec2(56.0, 28.0));
                c.fill(tag, [3.0; 4], FOCUS);
                c.text(tag.center(), Align2::CENTER_CENTER, "REF", semibold(24.0), BG);
            }
        }

        // Borders go last, over the ends of the rules and the progress line.
        let edge = r.shrink(0.5);
        if n.bypass || n.state == State::Queued {
            c.dashed(&outline(edge, [5.5; 4]), 1.0, border, 5.0, 4.0);
        } else {
            c.frame(edge, [5.5; 4], 1.0, border);
        }
        if self.template == Some(n.id) {
            c.frame(r, [6.0; 4], 2.0, border.lerp_to_gamma(Color32::WHITE, 0.45));
        }
        if n.state == State::Merged {
            c.frame(r.shrink(2.5), [3.5; 4], 1.0, border);
        }
        self.paint_selection(c, n);
    }

    fn paint_sockets(&self, c: &Canvas, node: usize) {
        let n = &self.nodes[node];
        for (k, &ty) in n.inputs.iter().enumerate() {
            let wire = self.wires.iter().find(|w| w.to == node && w.input == k);
            let (g, mut color) = ty.socket(wire.and_then(|w| self.nodes[w.from].channels));
            if wire.is_some_and(|w| self.wrong(w)) {
                color = ERROR;
            }
            paint_socket(c, (g, color), n.input(k), self.lit(node, Some(k)));
            if let Some(letter) = n.letter(k).filter(|_| self.zoom >= 0.3 && !n.small) {
                let at = n.input(k) + vec2(10.0, 0.0);
                c.text(at, Align2::LEFT_CENTER, letter, semibold(13.0), TEXT);
            }
        }
        if let Some(ty) = n.output {
            for k in 0..n.count() {
                let lit = match self.drag {
                    // Only the output that the wire comes from.
                    Some(Drag::Wire { from, out, .. }) if from == n.id && out != k => Lit::Dim,
                    _ => self.lit(node, None),
                };
                paint_socket(c, ty.socket(n.channels), n.out(k), lit);
            }
            if self.zoom >= 0.3 && !n.small {
                for (k, name) in n.outs.iter().enumerate() {
                    // The first is a little lower, below the bit depth.
                    let at = n.out(k) + vec2(-12.0, if k == 0 { 6.0 } else { 0.0 });
                    c.text(at, Align2::RIGHT_CENTER, name, regular(13.0), QUIET);
                }
            }
        }
        let wanted = self.drag.and_then(|d| self.data_wire(d)).is_some() && !n.is_data() && n.shape == Shape::Node;
        if n.bound > 0 || wanted {
            paint_socket(c, (Diamond, ANALYSIS), n.slot(), if wanted { Lit::Fits } else { Lit::Plain });
        }
    }

    /// A color image where a mask must be. The node cannot cook with it.
    fn wrong(&self, w: &Wire) -> bool {
        self.nodes[w.to].inputs.get(w.input) == Some(&Ty::Mask) && self.nodes[w.from].channels.is_some_and(|c| c > 1)
    }

    /// A mono image into a node that works on colors. It goes through unchanged.
    fn lost(&self, w: &Wire) -> bool {
        self.nodes[w.to].colors && w.input == 0 && self.nodes[w.from].channels == Some(1)
    }

    /// The wire nearest to a place that runs under a node, moved by `by`, and can go through it.
    fn wire_under(&self, n: &Node, by: Vec2, p: Pos2) -> Option<usize> {
        if n.is_data() {
            return None;
        }
        let area = n.rect().translate(by).shrink(4.0);
        let fits = |w: &Wire| {
            let out = self.nodes[w.from].output.unwrap_or(Ty::Image);
            let takes = n.inputs.iter().any(|s| accepts(out, *s));
            let gives = n.output.zip(self.nodes[w.to].inputs.get(w.input)).is_some_and(|(o, s)| accepts(o, *s));
            (takes && gives || n.shape == Shape::Dot) && self.nodes[w.from].id != n.id && self.nodes[w.to].id != n.id
        };
        let mut best = None;
        for (i, w) in self.wires.iter().enumerate().filter(|(_, w)| fits(w)) {
            let pts = self.path(w);
            for q in pts.windows(2) {
                let seg = Rect::from_two_pos(q[0], q[1]);
                if !seg.intersects(area) {
                    continue;
                }
                let d = seg.distance_sq_to_pos(p);
                if best.is_none_or(|(_, b)| d < b) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|(i, _)| i)
    }

    fn wire_color(&self, from: usize) -> Color32 {
        let n = &self.nodes[from];
        // White lines next to white text would be too loud.
        match n.output.unwrap_or(Ty::Image).socket(n.channels).1 {
            theme::MASK => WIRE_MASK,
            c => c,
        }
    }

    /// The way of a wire.
    fn path(&self, w: &Wire) -> Vec<Pos2> {
        let (a, b, turns) = self.turns_of(w);
        let mut all = way(a, b, &turns);
        all.dedup();
        all
    }

    /// How far a wire runs straight at first. Those of a second output turn between those of the first.
    fn lane(&self, w: &Wire, ty: Ty) -> f32 {
        ty.lane() + 6.0 * w.out as f32
    }

    /// The way of a wire that nobody dragged. It runs straight for longer after the output where no node is in the
    /// way.
    fn usual_path(&self, w: &Wire) -> Vec<Pos2> {
        const MORE: f32 = 50.0;
        let ty = self.nodes[w.from].output.unwrap_or(Ty::Image);
        let (a, b, lane) = (self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input), self.lane(w, ty));
        let dot = |i: usize| self.nodes[i].shape == Shape::Dot;
        if (dot(w.from) || dot(w.to)) && b.x >= a.x && (a.y - b.y).abs() >= 0.5 {
            // Where the wire goes on up or down after a dot, it runs straight through. Dots can also be close
            // together, and it turns halfway then.
            let after =
                |o: &&Wire| dot(w.to) && o.from == w.to && (self.nodes[o.to].end(o.input).y - b.y) * (b.y - a.y) > 0.0;
            let before = |o: &&Wire| {
                dot(w.from) && o.to == w.from && (a.y - self.nodes[o.from].start(o.out).y) * (b.y - a.y) > 0.0
            };
            let x = match (self.wires.iter().any(|o| after(&o)), self.wires.iter().any(|o| before(&o))) {
                (true, _) => b.x,
                (_, true) => a.x,
                _ => a.x + lane.min((b.x - a.x) * 0.5),
            };
            return way(a, b, &[x]);
        }
        if let Some(x) = self.parting(w) {
            return self.around(w, x);
        }
        let turn = Rect::from_two_pos(a, pos2(a.x + lane + MORE, b.y)).expand(10.0);
        let blocked = |(i, n): (usize, &Node)| i != w.from && !n.is_frame() && turn.intersects(n.rect());
        let free = b.x > a.x + lane + MORE + 40.0 && !self.nodes.iter().enumerate().any(blocked);
        self.around(w, if free { lane + MORE } else { lane })
    }

    /// As [`route`], but a wire to a node behind runs where no node is.
    fn around(&self, w: &Wire, lane: f32) -> Vec<Pos2> {
        let mut r = route(self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input), lane);
        if r.len() == 6 {
            let known = self.runs.get(&self.level).and_then(|m| m.get(&self.ends(w)));
            let y = known.map_or_else(|| self.free_run(w, &[]), |k| k.y);
            (r[2].y, r[3].y) = (y, y);
        }
        r
    }

    fn ends(&self, w: &Wire) -> Ends {
        (self.nodes[w.from].id, w.out, self.nodes[w.to].id, w.input)
    }

    /// From where to where a wire that leads back runs level, or None for others. With some room, as wires of one
    /// output turn one after the other.
    fn back(&self, w: &Wire) -> Option<[f32; 2]> {
        let (a, b) = (self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input));
        let right = a.x + self.lane(w, self.nodes[w.from].output.unwrap_or(Ty::Image)) + 50.0;
        (b.x <= right).then_some([b.x - 20.0, right])
    }

    /// Another project is open, so all wires look for their places again.
    pub fn forget(&mut self) {
        self.runs.clear();
    }

    /// Finds a place for each wire that leads back and has none. The others keep theirs, whatever moves, until a
    /// node was put on it.
    fn settle_runs(&mut self) {
        const FAR: f32 = 4.0 * H;
        let mut old = self.runs.remove(&self.level).unwrap_or_default();
        let held = matches!(self.drag, Some(Drag::Node(..) | Drag::Many(_) | Drag::Size(..) | Drag::Run { .. }));
        let mut runs: HashMap<Ends, Run> = HashMap::new();
        // The level parts so far: from, to and y.
        let mut taken: Vec<[f32; 3]> = vec![];
        let mut open = vec![];
        for w in &self.wires {
            let Some([x0, x1]) = self.back(w).filter(|_| w.turns.is_empty() || held) else { continue };
            let (a, b) = (self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input));
            let mut run = old.remove(&self.ends(w));
            if let Some(r) = &mut run {
                // It goes along when both of its ends do.
                if (a - r.a - (b - r.b)).length() < 0.01 {
                    r.y += a.y - r.a.y;
                }
                (r.a, r.b) = (a, b);
            }
            let past = |y: f32| (a.y.min(b.y) - y).max(y - a.y.max(b.y));
            match run.filter(|r| held || self.clear_run([x0, x1], r.y) && past(r.y) < FAR) {
                Some(r) => {
                    taken.push([x0, x1, r.y]);
                    runs.insert(self.ends(w), r);
                }
                None if w.turns.is_empty() => open.push((w, [x0, x1], a, b)),
                None => {}
            }
        }
        for (w, [x0, x1], a, b) in open {
            let y = self.free_run(w, &taken);
            taken.push([x0, x1, y]);
            runs.insert(self.ends(w), Run { y, a, b });
        }
        self.runs.insert(self.level.clone(), runs);
    }

    /// Whether no node is where a wire runs level.
    fn clear_run(&self, [x0, x1]: [f32; 2], y: f32) -> bool {
        let line = Rect::from_min_max(pos2(x0, y - 9.0), pos2(x1, y + 9.0));
        !self.nodes.iter().any(|n| !n.is_frame() && line.intersects(n.rect()))
    }

    /// Where a wire to a node behind runs level: clear of all nodes and of the runs in `taken`, with a short way, and
    /// up and down beside nodes rather than behind them.
    fn free_run(&self, w: &Wire, taken: &[[f32; 3]]) -> f32 {
        const ROOM: f32 = 18.0;
        const STEP: f32 = 12.0;
        let (a, b) = (self.nodes[w.from].start(w.out), self.nodes[w.to].end(w.input));
        let usual = if (a.y - b.y).abs() > H { (a.y + b.y) * 0.5 } else { a.y.max(b.y) + H };
        let Some([x0, x1]) = self.back(w) else { return usual };
        let nodes: Vec<Rect> = self.nodes.iter().filter(|n| !n.is_frame()).map(|n| n.rect()).collect();
        let on: Vec<&Rect> = nodes.iter().filter(|r| r.left() <= x1 && r.right() >= x0).collect();
        let near: Vec<f32> = taken.iter().filter(|t| t[0] <= x1 && t[1] >= x0).map(|t| t[2]).collect();
        let clear = |y: &f32| {
            on.iter().all(|r| *y <= r.top() - 9.0 || *y >= r.bottom() + 9.0)
                && near.iter().all(|t| (t - y).abs() >= STEP - 0.5)
        };
        let beside = on.iter().flat_map(|r| [r.top() - ROOM, r.bottom() + ROOM]);
        let next = near.iter().flat_map(|t| [t - STEP, t + STEP]);
        let behind = |x: f32, from: f32, to: f32| {
            let line = Rect::from_two_pos(pos2(x, from), pos2(x, to));
            nodes.iter().any(|r| r.intersects(line))
        };
        let cost = |y: f32| {
            let up = [(x1 - 50.0, a.y), (x0, b.y)].into_iter().filter(|(x, from)| behind(*x, *from, y)).count();
            (y - a.y).abs() + (y - b.y).abs() + (y - usual).abs() * 0.1 + 1000.0 * up as f32
        };
        let all = std::iter::once(usual).chain(beside).chain(next).filter(clear).map(|y| (cost(y), y));
        all.min_by(|p, q| p.0.total_cmp(&q.0)).map_or(usual, |p| p.1)
    }

    /// Where a wire turns first when its output has more wires: all of them part right after the output. Those that
    /// go the same way turn one after the other, so that none runs along or across another: first those that go
    /// around to a node behind, nearest first, as they run back to the left, then the others, farthest first.
    fn parting(&self, w: &Wire) -> Option<f32> {
        const STEP: f32 = 12.0;
        let lane = self.lane(w, self.nodes[w.from].output.unwrap_or(Ty::Image));
        let dot = |i: usize| self.nodes[i].shape == Shape::Dot;
        let a = self.nodes[w.from].start(w.out);
        // Up or down and how far, and whether it goes around. A wire around to a node behind turns halfway.
        let way = |o: &Wire| {
            let r = self.around(o, lane);
            let y = r.get(2).map_or(r[r.len() - 1].y, |p| p.y);
            (y - a.y, r.len() > 4)
        };
        let (mine, _) = way(w);
        let mut others =
            self.wires.iter().filter(|o| (o.from, o.out) == (w.from, w.out) && !std::ptr::eq(*o, w)).peekable();
        others.peek()?;
        // Dragged wires keep their way, and those of dots have their own.
        let others: Vec<&Wire> = others.filter(|o| o.turns.is_empty() && !dot(o.to)).collect();
        if mine.abs() < 0.5 {
            return Some(lane);
        }
        let rank = |(d, back): (f32, bool)| (!back, if back { d.abs() } else { -d.abs() });
        let key = |o: &Wire| (rank(way(o)), o.to, o.input);
        let before =
            |o: &&&Wire| way(o).0 * mine > 0.0 && key(o).partial_cmp(&key(w)) == Some(std::cmp::Ordering::Less);
        Some(lane + STEP * others.iter().filter(before).count() as f32)
    }

    fn paint_wires(&self, c: &Canvas) {
        for (from, to) in &self.links {
            let (a, b) = (&self.nodes[*from], &self.nodes[*to]);
            let line = round_corners(&route(a.out(0), b.slot(), Ty::Data.lane()), 6.0);
            c.dashed(&line, 1.25, ANALYSIS, 3.0, 3.0);
        }
        let routes: Vec<(Ty, Vec<Pos2>)> = self
            .wires
            .iter()
            .map(|w| {
                let ty = self.nodes[w.from].output.unwrap_or(Ty::Image);
                (ty, self.path(w))
            })
            .collect();
        // Vertical runs, for the gap where another wire crosses.
        let verticals: Vec<(usize, f32, f32, f32)> = routes
            .iter()
            .zip(&self.wires)
            .flat_map(|((_, r), w)| {
                r.windows(2)
                    .filter(|q| q[0].x == q[1].x && q[0].y != q[1].y)
                    .map(|q| (w.from, q[0].x, q[0].y.min(q[1].y), q[0].y.max(q[1].y)))
            })
            .collect();
        for ((ty, pts), w) in routes.iter().zip(&self.wires) {
            if !c.sees(Rect::from_points(pts).expand(4.0)) {
                continue;
            }
            let color = if self.wrong(w) { ERROR } else { self.wire_color(w.from) };
            if self.splice.is_some_and(|s| std::ptr::eq(&self.wires[s], w)) {
                c.line(&round_corners(pts, 6.0), 4.0, color);
            }
            for run in split_at_crossings(pts, w.from, &verticals) {
                let line = round_corners(&run, 6.0);
                if self.lost(w) {
                    fade(c, &line, pts);
                    continue;
                }
                match ty.dash() {
                    Some((d, g)) => c.dashed(&line, 1.25, color, d, g),
                    None => c.line(&line, 1.25, color),
                }
            }
        }
    }
}

const WIRE_MASK: Color32 = hex(0xd8d8d8);

/// Why a node does nothing to a mono image.
pub const NO_COLORS: &str = "This node works on colors. A mono image goes through it unchanged.";

/// A wire that turns from mono to RGB on its way. `whole` is the wire, and `line` a part of it.
fn fade(c: &Canvas, line: &[Pos2], whole: &[Pos2]) {
    // Wires go from left to right, or around. How far a point is from both ends tells where it is.
    let (a, b) = (whole[0], whole[whole.len() - 1]);
    for q in line.windows(2) {
        let parts = (q[0].distance(q[1]) / 12.0).ceil().max(1.0) as usize;
        for k in 0..parts {
            let [from, to] = [k, k + 1].map(|k| q[0].lerp(q[1], k as f32 / parts as f32));
            let mid = from.lerp(to, 0.5);
            let t = mid.distance(a) / (mid.distance(a) + mid.distance(b)).max(1.0);
            c.line(&[from, to], 2.0, MONO.lerp_to_gamma(RGB, t));
        }
    }
}

/// Why a wire from a color image to a mask is refused.
pub const NO_MASK: &str = "A mask has one channel. Put CHANNEL EXTRACT or LUMINANCE MASK in between.";

fn paint_socket(c: &Canvas, (g, color): (Glyph, Color32), at: Pos2, lit: Lit) {
    let color = if lit == Lit::Dim { color.lerp_to_gamma(BG, 0.75) } else { color };
    c.glyph(g, at, color);
    if lit == Lit::Fits {
        c.frame(Rect::from_center_size(at, vec2(17.0, 17.0)), [3.0; 4], 1.5, FOCUS);
    }
}

/// The node kinds, one submenu per group. Returns the one that was picked.
pub fn kinds_menu(ui: &mut Ui) -> Option<Kind> {
    let mut pick = None;
    for group in GROUPS {
        let all = KINDS.into_iter().chain([Kind::Group]);
        // A frame goes around the selected nodes, with a key or the menu.
        let kinds: Vec<_> = all.filter(|k| k.group() == group && *k != Kind::Frame).collect();
        ui.add_enabled_ui(!kinds.is_empty(), |ui| {
            ui.menu_button(group, |ui| {
                for k in kinds {
                    if ui.button(k.name()).clicked() {
                        pick = Some(k);
                        ui.close();
                    }
                }
            });
        });
    }
    pick
}

/// The nearest dot of the grid, unless the node moves freely.
fn snap(p: Pos2, free: bool) -> Pos2 {
    if free { p } else { pos2((p.x / GRID).round() * GRID, (p.y / GRID).round() * GRID) }
}

/// The points of a wire that turns at these x, y, x and so on.
fn way(a: Pos2, b: Pos2, turns: &[f32]) -> Vec<Pos2> {
    let (mut all, mut at) = (vec![a], a);
    for (i, v) in turns.iter().enumerate() {
        if i % 2 == 0 {
            at.x = *v;
        } else {
            at.y = *v;
        }
        all.push(at);
    }
    if !turns.is_empty() {
        all.push(pos2(at.x, b.y));
    }
    all.push(b);
    all
}

/// The turns of a wire, moved to where it leaves its start to the right and comes to its end from the left. None if
/// they make no way like that.
fn between(a: Pos2, b: Pos2, mut turns: Vec<f32>) -> Option<Vec<f32>> {
    let last = turns.len() - 1;
    if b.x > a.x {
        let gap = ((b.x - a.x) * 0.4).min(4.0);
        let fits = |i: usize, x: f32| i % 2 == 1 || (a.x + gap..=b.x - gap).contains(&x);
        if !turns.iter().enumerate().all(|(i, x)| fits(i, *x)) {
            // Clear of the frame around a selected node.
            let gap = ((b.x - a.x) * 0.4).min(16.0);
            turns.iter_mut().step_by(2).for_each(|x| *x = x.clamp(a.x + gap, b.x - gap));
            // What is left of a detour behind the node.
            tidy(a, b, &mut turns);
        }
        Some(turns)
    } else {
        (last > 0 && turns[0] >= a.x && turns[last] <= b.x).then_some(turns)
    }
}

/// Where a path turns: the opposite of [`way`].
fn turns_in(path: &[Pos2]) -> Vec<f32> {
    let inner = 1..path.len().saturating_sub(2).max(1);
    inner.map(|i| if i % 2 == 1 { path[i].x } else { path[i].y }).collect()
}

/// Takes out the parts of a wire that have no length, and the turns at them.
fn tidy(a: Pos2, b: Pos2, turns: &mut Vec<f32>) {
    loop {
        let y = |i: usize| match i {
            0 => a.y,
            i if i > turns.len() => b.y,
            i => turns[i - 1],
        };
        // At an even place is an upright part, between the levels before and after it.
        let flat = (0..turns.len()).step_by(2).find(|i| (y(*i) - y(i + 2)).abs() < 0.5);
        let thin = (1..turns.len()).step_by(2).find(|i| (turns[i - 1] - turns[i + 1]).abs() < 0.5);
        let at = match (flat, thin) {
            (Some(_), _) if turns.len() == 1 => return turns.clear(),
            (Some(i), _) if i + 1 < turns.len() => i,
            (Some(i), _) => i - 1,
            (None, Some(i)) => i,
            _ => return,
        };
        turns.drain(at..at + 2);
    }
}

/// Right-angle path from an output to an input, turning `lane` units after the source.
fn route(a: Pos2, b: Pos2, lane: f32) -> Vec<Pos2> {
    if (a.y - b.y).abs() < 0.5 && b.x > a.x {
        vec![a, pos2(b.x, a.y)]
    } else if b.x > a.x + lane {
        vec![a, pos2(a.x + lane, a.y), pos2(a.x + lane, b.y), b]
    } else {
        // Target is behind the source: go around through the space between the two rows.
        let (x0, x1) = (a.x + lane, b.x - 20.0);
        let y = if (a.y - b.y).abs() > H { (a.y + b.y) * 0.5 } else { a.y.max(b.y) + H };
        vec![a, pos2(x0, a.y), pos2(x0, y), pos2(x1, y), pos2(x1, b.y), b]
    }
}

/// Breaks the horizontal parts of a path where a wire from another source crosses them.
fn split_at_crossings(pts: &[Pos2], from: usize, verticals: &[(usize, f32, f32, f32)]) -> Vec<Vec<Pos2>> {
    const GAP: f32 = 5.0;
    let mut runs = vec![vec![pts[0]]];
    for q in pts.windows(2) {
        let (a, b) = (q[0], q[1]);
        if a.y == b.y {
            let (x0, x1) = (a.x.min(b.x) + 2.0 * GAP, a.x.max(b.x) - 2.0 * GAP);
            let mut xs: Vec<f32> = verticals
                .iter()
                .filter(|v| v.0 != from && v.1 > x0 && v.1 < x1 && v.2 + 0.5 < a.y && a.y < v.3 - 0.5)
                .map(|v| v.1)
                .collect();
            xs.sort_by(f32::total_cmp);
            xs.dedup();
            let dir = (b.x - a.x).signum();
            if dir < 0.0 {
                xs.reverse();
            }
            for x in xs {
                runs.last_mut().unwrap().push(pos2(x - dir * GAP, a.y));
                runs.push(vec![pos2(x + dir * GAP, a.y)]);
            }
        }
        runs.last_mut().unwrap().push(b);
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wire_that_leads_back_stays_where_it_is_and_hides_behind_nothing() {
        let mut g = Graph::demo();
        g.nodes.truncate(4);
        // 0 leads back to 1, below it, with 2 and 3 between them.
        for (n, at) in g.nodes.iter_mut().zip([(800.0, 0.0), (300.0, 900.0), (500.0, 300.0), (400.0, 460.0)]) {
            (n.pos, n.size, n.small, n.shape) = (at.into(), vec2(W, H), false, Shape::Node);
        }
        g.links.clear();
        g.wires = vec![Wire { from: 0, to: 1, input: 0, out: 0, turns: vec![] }];
        let run = |g: &mut Graph| {
            g.settle_runs();
            let p = g.path(&g.wires[0]);
            assert_eq!(p.len(), 6, "{p:?}");
            (p[2].y, Rect::from_two_pos(p[2], p[3]))
        };
        let clear = |g: &Graph, r: Rect| !g.nodes.iter().any(|n| n.rect().intersects(r));
        let (y, line) = run(&mut g);
        assert!(clear(&g, line), "{line:?}");
        // Up and down with either end, held or not, it stays.
        for (i, by) in [(0, -200.0), (0, 90.0), (1, 200.0), (1, -30.0)] {
            g.nodes[i].pos.y += by;
            assert_eq!(run(&mut g).0, y, "node {i} by {by}");
        }
        // Both ends take it along.
        g.nodes.iter_mut().for_each(|n| n.pos += vec2(36.0, 72.0));
        assert_eq!(run(&mut g).0, y + 72.0);
        // A node that is held over it does not push it away, but one that is put there does.
        g.nodes[3].pos.y = y + 72.0 - 50.0;
        g.drag = Some(Drag::Node(g.nodes[3].id, Vec2::ZERO));
        assert_eq!(run(&mut g).0, y + 72.0);
        g.drag = None;
        let (moved, line) = run(&mut g);
        assert!(moved != y + 72.0 && clear(&g, line), "{line:?}");
        // Wires of several nodes do not lie on each other.
        g.wires.push(Wire { from: 2, to: 1, input: 0, out: 0, turns: vec![] });
        g.runs.clear();
        g.settle_runs();
        let ys: Vec<f32> = g.runs[&vec![]].values().map(|r| r.y).collect();
        assert!(ys.len() == 2 && (ys[0] - ys[1]).abs() > 10.0, "{ys:?}");
    }

    /// Three nodes that show everything, without wires: at 0, 720 and 1440, 0.
    fn row() -> Graph {
        let mut g = Graph::demo();
        g.nodes.truncate(3);
        (g.wires, g.links) = (vec![], vec![]);
        for (k, n) in g.nodes.iter_mut().enumerate() {
            (n.pos, n.small, n.shape, n.output) = (pos2(720.0 * k as f32, 0.0), false, Shape::Node, Some(Ty::Image));
            (n.inputs, n.size, n.outs) = (vec![Ty::Image; 3], vec2(W, 136.0), &[]);
        }
        g
    }

    #[test]
    fn a_node_goes_level_with_what_it_is_wired_to() {
        let mut g = row();
        g.wires = (0..3).map(|input| Wire { from: 0, to: 1, input, out: 0, turns: vec![] }).collect();
        // Wherever the node is held, it is on the grid or one of its wires is straight, and none has a small step.
        let mut straight = BTreeSet::new();
        for y in -120..120 {
            let to = pos2(700.0, y as f32);
            let at = g.place(&g.nodes[1], to, to, None);
            assert!(at.x == 684.0 && (at.y - to.y).abs() <= GRID, "{to} to {at}");
            let steps = (0..3).map(|i| (at.y + (g.nodes[1].input(i) - g.nodes[1].pos).y - g.nodes[0].out(0).y).abs());
            let steps: Vec<f32> = steps.collect();
            straight.extend(steps.iter().position(|s| *s < 0.01));
            let least = steps.iter().copied().fold(f32::MAX, f32::min);
            assert!(least < 0.01 || least > GRID * 0.5, "a step of {least} at {y}");
        }
        assert_eq!(straight.len(), 3, "each of the three can be the straight one");
        // A wire that leads back does not matter.
        let to = pos2(-900.0, 30.0);
        assert_eq!(g.place(&g.nodes[1], to, to, None), pos2(-900.0, 36.0));
        // A node that is held over a wire goes level with it, and one that comes after another with that.
        g.nodes[1].pos.y = 28.0;
        g.nodes[0].pos.y = 28.0;
        g.wires.truncate(1);
        let to = pos2(330.0, 20.0);
        assert_eq!(g.place(&g.nodes[2], to, to + vec2(150.0, 61.0), None).y, 28.0);
        let to = pos2(330.0, 400.0);
        assert_eq!(g.place(&g.nodes[2], to, to, None).y, 396.0);
        g.wires.clear();
        let to = pos2(330.0, 20.0);
        assert_eq!(g.place(&g.nodes[2], to, to, Some(g.nodes[0].id)).y, 28.0);
    }

    #[test]
    fn a_detour_goes_when_the_ends_are_level() {
        let mut g = row();
        g.nodes[1].pos.y = 600.0;
        g.wires = vec![Wire { from: 0, to: 2, input: 0, out: 0, turns: vec![50.0, 120.0, -24.0] }];
        let id = g.nodes[2].id;
        let len = |g: &Graph| g.path(&g.wires[0]).len();
        assert_eq!(len(&g), 6, "nothing moves");
        g.drag = Some(Drag::Node(id, Vec2::ZERO));
        assert_eq!(len(&g), 2);
        g.nodes[2].pos.y = 36.0;
        assert_eq!(len(&g), 6, "not level");
        g.nodes[2].pos.y = 0.0;
        g.nodes[1].pos.y = 0.0;
        assert_eq!(len(&g), 6, "around a node");
        g.nodes[1].pos.y = 600.0;
        (g.drag, g.moving) = (Some(Drag::Many(Pos2::ZERO)), vec![g.nodes[0].id, id]);
        assert_eq!(len(&g), 6, "both ends move");
    }

    #[test]
    fn a_dot_goes_onto_its_wire() {
        let g = Graph::demo();
        let (w, p) = g.wires.iter().map(|w| (w, g.path(w))).find(|(_, p)| p.len() == 2).unwrap();
        let mid = p[0].lerp(p[1], 0.5) + vec2(0.0, 5.0);
        let (from, to, input, at) = g.wire_at(mid).unwrap();
        assert_eq!((from, to, input), (g.nodes[w.from].id, g.nodes[w.to].id, w.input));
        assert_eq!(at.y + 17.0, p[0].y, "it does not bend the wire");
        assert!(g.wire_at(pos2(-900.0, -900.0)).is_none());
    }

    #[test]
    fn a_dot_does_not_change_the_way_of_a_wire() {
        // One wire up, one straight and one down, each with a dot in the middle of its longest part.
        for to in [pos2(200.0, -300.0), pos2(400.0, 100.0), pos2(200.0, 400.0)] {
            let mut g = Graph::demo();
            g.nodes.truncate(3);
            g.wires = vec![Wire { from: 0, to: 1, input: 0, out: 0, turns: vec![] }];
            (g.nodes[0].pos, g.nodes[1].pos) = (pos2(0.0, 100.0), to + vec2(W, 0.0));
            let before = g.path(&g.wires[0]);
            let part = before.windows(2).max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1]))).unwrap();
            let (_, _, _, at) = g.wire_at(part[0].lerp(part[1], 0.5)).unwrap();
            (g.nodes[2].shape, g.nodes[2].size, g.nodes[2].pos) = (Shape::Dot, vec2(54.0, 34.0), at);
            g.wires = vec![
                Wire { from: 0, to: 2, input: 0, out: 0, turns: vec![] },
                Wire { from: 2, to: 1, input: 0, out: 0, turns: vec![] },
            ];
            let mut both = [g.path(&g.wires[0]), g.path(&g.wires[1])].concat();
            both.retain(|p| *p != at + vec2(27.0, 17.0));
            both.dedup();
            assert_eq!(both, before);
        }
    }

    #[test]
    fn a_bent_wire_never_runs_behind_the_node_it_goes_to() {
        let mut g = Graph::demo();
        g.nodes.truncate(2);
        g.nodes[0].pos = pos2(0.0, 100.0);
        // One bend, and a detour, both made while the node was far away.
        for turns in [vec![300.0], vec![300.0, 90.0, -40.0], vec![60.0, 90.0, 280.0, 30.0, -40.0]] {
            g.wires = vec![Wire { from: 0, to: 1, input: 0, out: 0, turns }];
            g.nodes[1].pos = pos2(W + 700.0, 400.0);
            let far = g.path(&g.wires[0]);
            for gap in [6.0, 60.0, 120.0, 250.0] {
                g.nodes[1].pos.x = W + gap;
                let path = g.path(&g.wires[0]);
                let (a, b) = (path[0].x, path.last().unwrap().x);
                assert!(path.iter().all(|p| (a..=b).contains(&p.x)), "gap {gap}: {path:?}");
                assert!(path.windows(2).all(|q| q[0].x == q[1].x || q[0].y == q[1].y), "right angles");
            }
            // With the node behind, the wire leaves to the right and arrives from the left.
            g.nodes[1].pos.x = -900.0;
            let path = g.path(&g.wires[0]);
            assert!(path[1].x >= path[0].x && path[path.len() - 2].x <= path[path.len() - 1].x, "{path:?}");
            g.nodes[1].pos.x = W + 700.0;
            assert_eq!(g.path(&g.wires[0]), far, "the bend is still there");
        }
    }

    #[test]
    fn wires_turn_where_they_are_dragged() {
        let (a, b) = (pos2(0.0, 0.0), pos2(300.0, 100.0));
        for path in [route(a, b, 50.0), route(b, a, 50.0), route(a, pos2(300.0, 0.0), 50.0)] {
            assert_eq!(way(path[0], *path.last().unwrap(), &turns_in(&path)), path);
        }
        let tidied = |turns: &[f32]| {
            let mut t = turns.to_vec();
            tidy(a, b, &mut t);
            t
        };
        assert_eq!(tidied(&[50.0, 40.0, 200.0]), [50.0, 40.0, 200.0]);
        assert_eq!(tidied(&[50.0, 0.0, 200.0]), [200.0], "level with the start");
        assert_eq!(tidied(&[50.0, 100.0, 200.0]), [50.0], "level with the end");
        assert_eq!(tidied(&[50.0, 40.0, 50.0]), [50.0], "both turns at one place");

        // Each part of each wire can be taken, and lies where the pointer brings it.
        let mut g = Graph::demo();
        g.zoom = 1.0;
        for (i, w) in (0..g.wires.len()).map(|i| (i, g.path(&g.wires[i]))).collect::<Vec<_>>() {
            for (k, q) in w.windows(2).enumerate() {
                let mid = q[0].lerp(q[1], 0.5);
                if g.run_at(mid) != Some((i, k)) {
                    continue; // under a node or another wire
                }
                let Some(Drag::Run { to, input, at }) = g.grab_run(mid) else { panic!("nothing to hold") };
                assert_eq!(at % 2 == 0, q[0].x == q[1].x, "wire {i} part {k}");
                // An upright part stays between the sockets.
                let (a, b, _) = g.turns_of(&g.wires[i]);
                let past = at % 2 == 0 && b.x > a.x && g.turns[at] + 30.0 > b.x - 4.0;
                g.turns[at] += if past { -30.0 } else { 30.0 };
                let want = g.turns[at];
                let Some(Edit::Route { turns, .. }) = g.turned(to, input, false) else { panic!() };
                g.wires[i].turns = turns;
                assert_eq!(g.turns_of(&g.wires[i]).2, g.turns);
                let path = g.path(&g.wires[i]);
                assert!(path.windows(2).all(|q| q[0].x == q[1].x || q[0].y == q[1].y), "right angles");
                assert!(path.iter().any(|p| if at % 2 == 0 { p.x == want } else { p.y == want }));
                g.wires[i].turns.clear();
            }
        }
    }

    #[test]
    fn a_small_node_has_its_switches_at_the_right_end() {
        let mut n = Graph::demo().nodes.swap_remove(3);
        assert_eq!(n.flag_at(n.pos + vec2(10.0, 10.0)), Some(0));
        assert_eq!(n.flag_at(n.pos + vec2(W - 10.0, 10.0)), Some(1));
        (n.small, n.size) = (true, vec2(160.0, 34.0));
        let [v, b] = [0, 1].map(|k| n.flag(k));
        assert!(n.rect().contains_rect(v) && n.rect().contains_rect(b) && !v.intersects(b));
        assert!(b.right() <= n.out(0).x - 10.0, "the output stays free");
        assert_eq!((n.flag_at(v.center()), n.flag_at(b.center())), (Some(0), Some(1)));
        assert!(!n.body(b.center()) && n.body(n.pos + vec2(40.0, 17.0)));
        n.class = Class::Data;
        assert!(n.body(b.center()), "data nodes have none");
    }

    #[test]
    fn a_data_wire_lands_on_either_half_of_its_socket() {
        let mut g = Graph::demo();
        let (to, data) = (g.nodes[3].id, g.nodes[7].id);
        assert!(
            g.nodes[7].is_data() || {
                g.nodes[7].class = Class::Data;
                true
            }
        );
        for small in [false, true] {
            g.nodes[3].small = small;
            let slot = g.nodes[3].slot();
            for off in [vec2(-8.0, 0.0), vec2(8.0, 0.0), vec2(0.0, -8.0)] {
                assert_eq!(g.takes_data(slot + off), Some(to), "small {small}, {off:?}");
            }
        }
        assert_eq!(g.takes_data(g.nodes[7].rect().center()), None, "node {data} holds data itself");
    }

    #[test]
    fn the_graph_moves_when_something_is_held_at_an_edge() {
        let canvas = Rect::from_min_size(pos2(100.0, 100.0), vec2(800.0, 400.0));
        let run = |points: &[Pos2]| {
            let mut g = Graph::demo();
            points.iter().map(|p| g.push(canvas, *p, 0.01)).last().unwrap()
        };
        let middle = canvas.center();
        assert_eq!(run(&[middle, pos2(300.0, 200.0)]), Vec2::ZERO);
        // Toward the side that the pointer is at, and faster farther out, up to a limit.
        let [near, far, out, off] = [870.0, 895.0, 950.0, 3000.0].map(|x| run(&[middle, pos2(x, 300.0)]));
        assert!(near.x < 0.0 && far.x < near.x && out.x < far.x && near.y == 0.0);
        assert_eq!(off.x, -9.0);
        let corner = run(&[middle, pos2(90.0, 90.0)]);
        assert!(corner.x > 0.0 && corner.y > 0.0);
        // Held near an edge from the start: only when it goes on to that edge, or comes back to it.
        let start = pos2(120.0, 300.0);
        assert_eq!(run(&[start, pos2(122.0, 350.0)]), Vec2::ZERO);
        assert!(run(&[start, pos2(108.0, 300.0)]).x > 0.0);
        assert!(run(&[start, middle, start]).x > 0.0);
        assert!(run(&[start, pos2(120.0, 495.0)]).y < 0.0, "the other direction is free");
    }

    #[test]
    fn the_left_button_moves_the_graph_and_the_right_one_draws_a_box() {
        use PointerButton::*;
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        // One node at 300 to 500 across, and a drag from one place to another.
        let drag = |button, [from, to]: [Pos2; 2], shift: bool| {
            let mut g = Graph::demo();
            g.nodes.truncate(1);
            (g.wires, g.links) = (vec![], vec![]);
            (g.fit, g.zoom, g.pan, g.nodes[0].pos) = (false, 1.0, Vec2::ZERO, pos2(300.0, 300.0));
            g.select(None);
            let ctx = egui::Context::default();
            crate::application::ui::theme::apply(&ctx);
            let modifiers = egui::Modifiers { shift, ..Default::default() };
            let press = |pos, pressed| egui::Event::PointerButton { pos, button, pressed, modifiers };
            let steps = [0.0, 0.1, 0.5, 1.0, 1.0].map(|t| egui::Event::PointerMoved(from.lerp(to, t)));
            let steps = [steps[0].clone(), press(from, true)].into_iter().chain(steps[1..].to_vec());
            let mut edits = vec![];
            for event in steps.chain([press(to, false)]) {
                let events = vec![egui::Event::ModifiersChanged(modifiers), event];
                let input = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
                let _ = ctx.run_ui(input, |ui| edits.extend(g.ui(ui)));
            }
            let menu = egui::Popup::is_any_open(&ctx);
            (g.pan, g.selection().len(), menu, edits.len())
        };
        let (empty, node) = (pos2(150.0, 200.0), pos2(400.0, 340.0));
        let (over, far) = (pos2(420.0, 420.0), pos2(200.0, 260.0));
        let by = |[a, b]: [Pos2; 2]| b - a;
        assert_eq!(drag(Primary, [empty, over], false), (by([empty, over]), 0, false, 0), "left moves the graph");
        assert_eq!(drag(Primary, [empty, pos2(998.0, 200.0)], false).0.x, 848.0, "and has no edge that pushes");
        assert_eq!(drag(Primary, [empty, over], true), (Vec2::ZERO, 1, false, 0), "with Shift it selects");
        assert_eq!(drag(Secondary, [empty, over], false), (Vec2::ZERO, 1, true, 0), "right selects and asks");
        assert_eq!(drag(Secondary, [empty, far], false), (Vec2::ZERO, 0, false, 0), "nothing in the box, no menu");
        let (pan, _, _, moves) = drag(Primary, [node, over], false);
        assert!(pan == Vec2::ZERO && moves > 0, "left moves a node");
        assert_eq!(drag(Middle, [node, over], false), (by([node, over]), 0, false, 0), "middle moves the graph");
    }

    #[test]
    fn wires_of_one_output_part_right_after_it() {
        // How long two paths run along each other, and whether one crosses the other.
        fn shared(p: &[Pos2], q: &[Pos2]) -> (f32, f32, bool) {
            let (mut along, mut flat, mut cross) = (0.0f32, 0.0f32, false);
            for s in p.windows(2) {
                for t in q.windows(2) {
                    let level = |s: &[Pos2]| s[0].y == s[1].y;
                    let span = |s: &[Pos2], k: usize| (s[0][k].min(s[1][k]), s[0][k].max(s[1][k]));
                    match (level(s), level(t)) {
                        (true, true) if s[0].y == t[0].y => {
                            let ((a, b), (c, d)) = (span(s, 0), span(t, 0));
                            let l = (b.min(d) - a.max(c)).max(0.0);
                            along += l;
                            flat += l;
                        }
                        (false, false) if s[0].x == t[0].x => {
                            let ((a, b), (c, d)) = (span(s, 1), span(t, 1));
                            along += (b.min(d) - a.max(c)).max(0.0);
                        }
                        (true, false) | (false, true) => {
                            let (h, v) = if level(s) { (s, t) } else { (t, s) };
                            let ((x0, x1), (y0, y1)) = (span(h, 0), span(v, 1));
                            let (x, y) = (v[0].x, h[0].y);
                            cross |= x0 < x - 0.5 && x < x1 - 0.5 && y0 < y - 0.5 && y < y1 - 0.5;
                        }
                        _ => {}
                    }
                }
            }
            (along, flat, cross)
        }
        let targets = [
            ("straight", pos2(700.0, 300.0)),
            ("up", pos2(700.0, 0.0)),
            ("down", pos2(700.0, 600.0)),
            ("far down", pos2(900.0, 900.0)),
            ("behind", pos2(-200.0, 700.0)),
        ];
        let pick: &[&[usize]] = &[&[0, 1], &[0, 2], &[1, 2], &[0, 1, 2], &[2, 3], &[0, 2, 3], &[1, 4], &[0, 2, 4]];
        for (dragged, set) in [false, true].into_iter().flat_map(|d| pick.iter().map(move |s| (d, *s))) {
            let mut g = Graph::demo();
            g.nodes.truncate(1 + set.len());
            g.nodes[0].pos = pos2(0.0, 300.0 - 53.0);
            (g.wires, g.links) = (vec![], vec![]);
            for (k, i) in set.iter().enumerate() {
                g.nodes[k + 1].pos = targets[*i].1 - vec2(0.0, 53.0);
                g.wires.push(Wire { from: 0, to: k + 1, input: 0, out: 0, turns: vec![] });
            }
            if dragged {
                g.wires[0].turns = vec![160.0];
            }
            let a = g.nodes[0].start(0);
            let names: Vec<&str> = set.iter().map(|i| targets[*i].0).collect();
            let paths: Vec<Vec<Pos2>> = g.wires.iter().map(|w| g.path(w)).collect();
            let stub = Ty::Image.lane() + 12.0 * set.len() as f32;
            for i in 0..paths.len() {
                for k in i + 1..paths.len() {
                    let (along, flat, cross) = shared(&paths[i], &paths[k]);
                    let what = format!("{names:?} {} and {}, dragged {dragged}", names[i], names[k]);
                    assert!(!cross, "{what} cross");
                    assert!(along == flat && flat <= stub, "{what} share {along} and {flat}");
                    // Only right after the output.
                    let first = |p: &[Pos2]| p[1].x - a.x;
                    assert!(flat <= first(&paths[i]).min(first(&paths[k])) + 0.5, "{what} part late");
                }
            }
        }
    }

    #[test]
    fn wires_begin_at_the_output_they_come_from() {
        let mut g = Graph::demo();
        g.nodes.truncate(3);
        (g.wires, g.links) = (vec![], vec![]);
        for (k, n) in g.nodes.iter_mut().enumerate() {
            (n.pos, n.small, n.output) =
                (pos2(600.0 * k.min(1) as f32, 400.0 * (k / 2) as f32), false, Some(Ty::Image));
            n.inputs = if k == 0 { vec![] } else { vec![Ty::Image] };
        }
        g.nodes[0].outs = &["starless", "stars"];
        let [a, b, c] = [0, 1, 2].map(|i| g.nodes[i].id);
        let second = g.nodes[0].out(1);
        assert!(second.y < g.nodes[0].rect().bottom());
        let Some(Drag::Wire { from, out: 1, was: None }) = g.begin_drag(second) else { panic!("nothing to pull") };
        assert_eq!(from, a);
        let drag = g.begin_drag(second).unwrap();
        assert_eq!(g.drop_wire(drag, g.nodes[1].input(0)), [Edit::Connect { from: a, to: b, input: 0, out: 1 }]);
        assert_eq!(g.loose_end(drag, pos2(450.0, 900.0)), Some(Hook::From(a, 1)));
        let back = Drag::Back { to: b, input: 0 };
        assert_eq!(g.drop_wire(back, second), [Edit::Connect { from: a, to: b, input: 0, out: 1 }]);
        // Wires of both go apart, and one that is picked up again keeps its output.
        g.wires.push(Wire { from: 0, to: 1, input: 0, out: 1, turns: vec![] });
        g.wires.push(Wire { from: 0, to: 2, input: 0, out: 0, turns: vec![] });
        let paths: Vec<_> = g.wires.iter().map(|w| g.path(w)).collect();
        assert_eq!((paths[0][0], paths[1][0]), (second, g.nodes[0].out(0)));
        assert!((paths[0][1].x - paths[1][1].x).abs() > 3.0, "one lies on the other: {paths:?}");
        let Some(Drag::Wire { out: 1, was: Some(at), .. }) = g.begin_drag(g.nodes[1].input(0)) else { panic!() };
        assert!(at == (b, 0) && c != b);
    }

    #[test]
    fn demo_graph_is_valid() {
        let g = Graph::demo();
        assert_eq!(g.nodes.len(), 50);
        let mut driven = std::collections::HashSet::new();
        for w in &g.wires {
            let (a, b) = (&g.nodes[w.from], &g.nodes[w.to]);
            let (o, i) = (a.output.unwrap(), b.inputs[w.input]);
            assert!(o == i, "{} -> {}: {o:?} into {i:?}", a.name, b.name);
            assert!(driven.insert((w.to, w.input)), "{} input {} has two wires", b.name, w.input);
            assert!(a.pos.x < b.pos.x, "{} -> {} runs backwards", a.name, b.name);
        }
        for (i, n) in g.nodes.iter().enumerate() {
            for k in 0..n.inputs.len() {
                assert!(driven.contains(&(i, k)), "{} #{i} input {k} is open", n.name);
            }
        }
    }

    #[test]
    fn dropping_a_wire_gives_the_right_command() {
        let g = Graph::demo();
        let input = |id: usize, k| g.nodes[id].input(k);
        let Some(Drag::Wire { from: 5, out: 0, was: Some((8, 1)) }) = g.begin_drag(input(8, 1)) else { panic!() };
        let pulled = Drag::Wire { from: 5, out: 0, was: Some((8, 1)) };
        assert_eq!(g.drop_wire(pulled, input(8, 1)), []);
        assert_eq!(g.drop_wire(pulled, pos2(-900.0, -900.0)), [Edit::Disconnect { to: 8, input: 1 }]);
        assert_eq!(
            g.drop_wire(pulled, input(9, 0)),
            [Edit::Connect { from: 5, to: 9, input: 0, out: 0 }, Edit::Disconnect { to: 8, input: 1 }]
        );
        let new = g.begin_drag(g.nodes[0].out(0)).unwrap();
        let body = g.nodes[10].pos + vec2(150.0, 100.0); // anywhere on a node
        assert_eq!(g.drop_wire(new, body), [Edit::Connect { from: 0, to: 10, input: 1, out: 0 }]);
        assert_eq!(g.drop_wire(Drag::Back { to: 10, input: 0 }, g.nodes[0].out(0)).len(), 1);
        assert!(matches!(g.begin_drag(g.nodes[3].pos + vec2(150.0, 60.0)), Some(Drag::Node(3, _))));
        // Over an empty place a new wire looks for a node. One that was pulled off does not.
        let empty = pos2(-900.0, -900.0);
        assert_eq!(g.loose_end(new, empty), Some(Hook::From(0, 0)));
        assert_eq!(g.loose_end(Drag::Back { to: 10, input: 0 }, empty), Some(Hook::Into(10, 0)));
        assert_eq!(g.loose_end(pulled, empty), None);
        assert_eq!(g.loose_end(new, body), None);
        assert_eq!(g.loose_end(new, g.nodes[0].out(0) + vec2(20.0, 0.0)), None);
    }

    #[test]
    fn a_color_image_does_not_go_into_a_mask() {
        let mut g = Graph::demo();
        // LUM RANGE feeds the mask of CURVES 1; GHS STRETCH is an image above both.
        assert!(g.can_feed(5, 8, 1) && g.can_feed(4, 8, 1));
        assert!(!g.can_feed(10, 8, 1), "that would be a loop");
        g.nodes[4].channels = Some(3);
        assert!(!g.can_feed(4, 8, 1) && g.can_feed(4, 8, 0));
        g.drag = Some(Drag::Wire { from: 4, out: 0, was: None });
        assert!(g.lit(8, Some(0)) == Lit::Fits && g.lit(8, Some(1)) == Lit::Dim && g.lit(3, Some(0)) == Lit::Dim);
        // Next to the mask input, but on the node: the image input is what fits.
        let near = g.nodes[8].input(1) + vec2(40.0, 0.0);
        assert_eq!(g.drop_wire(g.drag.unwrap(), near), [Edit::Connect { from: 4, to: 8, input: 0, out: 0 }]);
    }

    #[test]
    fn selection_adds_and_drops_nodes() {
        let mut g = Graph::demo();
        g.select(Some(3));
        g.toggle(5);
        assert_eq!((g.selected, g.selection()), (Some(5), vec![3, 5]));
        g.toggle(5);
        assert_eq!((g.selected, g.selection()), (Some(3), vec![3]));
        g.select_all([1, 2, 3]);
        assert_eq!((g.selected, g.selection()), (Some(3), vec![1, 2, 3]));
        g.keep(|i| *i != 3);
        assert_eq!((g.selected, g.selection()), (Some(2), vec![1, 2]));
        g.keep(|_| false);
        assert_eq!((g.selected, g.selection()), (None, vec![]));
        g.toggle(4);
        g.select(None);
        assert!(g.selection().is_empty());
    }

    #[test]
    fn the_closest_node_leads_the_selection() {
        let mut g = Graph::demo();
        let all: Vec<_> = g.nodes.iter().map(|n| n.id).collect();
        for k in [4, 0, 7] {
            let (id, p) = (g.nodes[k].id, g.nodes[k].rect().center());
            g.select_all(all.clone());
            g.lead(p);
            assert_eq!((g.selected, g.selection().len()), (Some(id), all.len()));
            assert!(!g.others.contains(&id));
        }
    }

    #[test]
    fn crossing_leaves_a_gap_but_not_for_the_same_source() {
        let pts = [pos2(0.0, 10.0), pos2(100.0, 10.0)];
        assert_eq!(
            split_at_crossings(&pts, 1, &[(2, 50.0, 0.0, 20.0)]),
            vec![vec![pts[0], pos2(45.0, 10.0)], vec![pos2(55.0, 10.0), pts[1]]]
        );
        assert_eq!(split_at_crossings(&pts, 2, &[(2, 50.0, 0.0, 20.0)]).len(), 1);
    }

    #[test]
    fn fit_shows_every_node() {
        let mut g = Graph::demo();
        g.fit = true;
        let ctx = egui::Context::default();
        crate::application::ui::theme::apply(&ctx);
        let size = vec2(1320.0, 290.0);
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, size));
        let mut canvas = Rect::NOTHING;
        let mut frames = 0;
        while frames < 3 {
            let _ = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| {
                canvas = ui.available_rect_before_wrap();
                let _ = g.ui(ui);
            });
            frames += 1;
        }
        let b = g.bounds();
        let shown = Rect::from_min_max(
            canvas.min + g.pan + b.min.to_vec2() * g.zoom,
            canvas.min + g.pan + b.max.to_vec2() * g.zoom,
        );
        assert!(canvas.expand(1.0).contains_rect(shown), "{shown:?} outside {canvas:?}");
        assert!((shown.center() - canvas.center()).length() < 1.0);
    }

    #[test]
    fn nothing_moves_relative_to_its_node_while_zooming() {
        // Draws the graph at many zoom levels, maps every path back to graph units and compares.
        let ctx = egui::Context::default();
        crate::application::ui::theme::apply(&ctx);
        let mut g = Graph::demo();
        let mut draw = |zoom: f32| {
            (g.zoom, g.pan) = (zoom, vec2(3.3, 7.7));
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(6000.0, 3000.0))),
                ..Default::default()
            };
            let mut origin = Pos2::ZERO;
            let out = ctx.run_ui(input, |ui| {
                origin = ui.available_rect_before_wrap().min + g.pan;
                let _ = g.ui(ui);
            });
            let back = |p: Pos2| ((p - origin) / zoom).to_pos2();
            let (mut lines, mut text) = (vec![], vec![]);
            for s in out.shapes {
                match s.shape {
                    egui::Shape::Path(p) => lines.push(p.points.into_iter().map(back).collect::<Vec<_>>()),
                    egui::Shape::Text(t) => {
                        let at = t.pos + t.galley.rows[0].pos.to_vec2();
                        text.push((back(at), t.galley.rect.width() / zoom));
                    }
                    egui::Shape::LineSegment { .. } => panic!("segments are snapped to pixels"),
                    _ => {}
                }
            }
            (lines, text)
        };
        draw(0.5); // the first pass only loads fonts
        let (lines, text) = draw(0.5);
        assert!(lines.len() > 500 && text.len() > 250, "{} lines, {} texts", lines.len(), text.len());
        for step in 0..=60 {
            let zoom = 0.305 + 0.02 * step as f32;
            if (zoom - 1.0).abs() < 1e-3 {
                continue; // the whole canvas moves to a whole pixel there
            }
            let (l, t) = draw(zoom);
            assert_eq!((l.len(), t.len()), (lines.len(), text.len()), "shape count at {zoom}");
            for (a, b) in lines.iter().flatten().zip(l.iter().flatten()) {
                assert!(a.distance(*b) < 0.02, "line point moved {a:?} -> {b:?} at {zoom}");
            }
            for (a, b) in text.iter().zip(&t) {
                assert!(a.0.distance(b.0) < 0.6 && (a.1 - b.1).abs() < 0.02, "text moved {a:?} -> {b:?} at {zoom}");
            }
        }
    }

    /// `cargo test --release -- --ignored --nocapture draw_cost`
    #[test]
    #[ignore = "measurement, not a check"]
    fn draw_cost() {
        let ctx = egui::Context::default();
        crate::application::ui::theme::apply(&ctx);
        let mut g = Graph::demo();
        let (mut draw, mut mesh) = (vec![], vec![]);
        for i in 0..1000 {
            g.zoom = 0.42 + 0.14 * (i as f32 * 0.013).sin();
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1960.0, 360.0)));
            let t = std::time::Instant::now();
            let out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| _ = g.ui(ui));
            draw.push(t.elapsed().as_secs_f32() * 1e3);
            let t = std::time::Instant::now();
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
            mesh.push(t.elapsed().as_secs_f32() * 1e3);
        }
        use crate::application::metrics::percentile;
        for (name, v) in [("draw", &draw), ("tessellate", &mesh)] {
            println!("{name}: p50 {:.2} ms, p95 {:.2} ms", percentile(v, 0.5), percentile(v, 0.95));
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut g = Graph::demo();
        let at = vec2(300.0, 120.0);
        let before = (at - g.pan) / g.zoom;
        g.zoom_about(1.1, at);
        assert!(((at - g.pan) / g.zoom - before).length() < 1e-3);
    }
}
