//! The image graph: node manifests, typed wires, and edits that can be undone.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use egui::{Pos2, Vec2, pos2, vec2};

use crate::application::graph::data::{Bind, MIX};
use crate::application::graph::expr::Program;
use crate::application::graph::merge::Group;
use crate::application::io::image_io::{Format, is_image};
pub use crate::application::params::{Param, ParamKind, Value};
pub use crate::application::spec::GROUPS;
use crate::application::spec::{Class, Ty, Work};
pub use crate::nodes::{KINDS, Kind};

pub type NodeId = u32;

pub const MAX_ROWS: usize = 4;

/// Names as commands write them: `GAUSS BLUR 1` is `gauss_blur_1`.
pub fn plain(name: &str) -> String {
    name.to_lowercase().replace(' ', "_")
}

/// The graph as it was when a node was frozen, always flat. The node's output is evaluated there.
#[derive(Clone, PartialEq, Debug)]
pub struct Frozen {
    pub doc: Arc<Doc>,
    /// The node's number in that graph.
    pub id: NodeId,
    /// Baked nodes only: a graph that does nothing but read the file with the finished pixels. It is there
    /// as soon as the file is written, for every copy at once, also for those that undo brings back.
    pixels: Arc<OnceLock<Doc>>,
}

impl Frozen {
    pub fn new(doc: Arc<Doc>, id: NodeId) -> Self {
        Self { doc, id, pixels: Default::default() }
    }

    /// From now on the pixels come from this file.
    pub fn store(&self, path: PathBuf) {
        let mut d = Doc::default();
        let id = d.add(Kind::Read, Pos2::ZERO);
        d.node_mut(id).expect("just added").params[0] = Value::Path(path);
        let _ = self.pixels.set(d); // the first file stays
    }

    /// The file with the finished pixels.
    pub fn file(&self) -> Option<&Path> {
        self.pixels.get()?.nodes.values().next().map(|n| n.path())
    }

    /// Whether both are the same freeze of the same node.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
    }
}

/// What a StarNet run left behind.
#[derive(Clone, PartialEq, Debug)]
pub struct Baked {
    pub path: PathBuf,
    /// The [`Doc::starnet_key`] it was made from.
    pub key: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Node {
    pub kind: Kind,
    pub name: String,
    pub pos: Pos2,
    pub params: Vec<Value>,
    pub mix: f32,
    /// The node that feeds each socket. Order: see [`Node::sockets`].
    pub inputs: Vec<Option<NodeId>>,
    /// Parameters that data nodes drive.
    pub binds: Vec<Bind>,
    pub bypass: bool,
    pub frozen: Option<Frozen>,
    /// Subgraphs only.
    pub group: Option<Arc<Group>>,
    /// StarNet only.
    pub result: Option<Baked>,
    /// In a flat graph only: its input was found for it and just gives the size. Then this many channels come out.
    pub lent: Option<u32>,
    /// Only the name and the sockets show.
    pub small: bool,
    /// Where the wires to its inputs turn, for those that were dragged. See [`Route`].
    pub routes: BTreeMap<usize, Route>,
    /// The inputs that are fed by another output than the first one of a node: that node, and which of its outputs.
    /// Counts only while the input still comes from that node. See [`Node::out_of`].
    pub outs: BTreeMap<usize, Source>,
}

/// A node, and which of its outputs.
pub type Source = (NodeId, usize);

/// The node a wire comes from, and where the wire turns: x, y, x and so on, from its start. The last x of several
/// is from the end of the wire.
pub type Route = (NodeId, Vec<f32>);

/// How much lower a node begins when it is small, so that its wires stay where they are.
pub const DOWN: f32 = 36.0;

impl Node {
    pub fn new(kind: Kind, name: String, pos: Pos2) -> Self {
        let params = kind.params().iter().map(Param::default).collect();
        let mut n = Self {
            kind,
            name,
            pos,
            params,
            mix: 1.0,
            inputs: vec![],
            binds: vec![],
            bypass: false,
            frozen: None,
            group: None,
            result: None,
            lent: None,
            small: false,
            routes: BTreeMap::new(),
            outs: BTreeMap::new(),
        };
        if kind == Kind::Group {
            n.group = Some(Arc::new(Group::empty()));
        }
        n.inputs = vec![None; n.sockets().len()];
        n
    }

    /// Leaves one open input after those with a wire, for a node that grows.
    pub fn grow(&mut self) {
        let used = self.inputs.iter().rposition(|i| i.is_some()).map_or(0, |i| i + 1);
        self.inputs.resize((used + 1).min(self.kind.spec().grows), None);
    }

    /// Which output of its source an input comes from.
    pub fn out_of(&self, input: usize) -> usize {
        let of = self.outs.get(&input).filter(|o| self.inputs.get(input) == Some(&Some(o.0)));
        of.map_or(0, |o| o.1)
    }

    /// The node that feeds an input, and which of its outputs does.
    pub fn source(&self, input: usize) -> Option<Source> {
        Some(((*self.inputs.get(input)?)?, self.out_of(input)))
    }

    /// Wires an existing input to an output, or to nothing.
    pub fn wire(&mut self, input: usize, from: Option<Source>) {
        self.inputs[input] = from.map(|f| f.0);
        self.outs.remove(&input);
        if let Some(from) = from.filter(|f| f.1 > 0) {
            self.outs.insert(input, from);
        }
    }

    /// The output that the choice in a node with several names, unless it is the first one or none of them.
    pub fn chosen_output(&self) -> Option<usize> {
        let (param, names) = self.kind.spec().outputs?;
        Some(self.choice(param)).filter(|o| (1..names.len()).contains(o))
    }

    /// The names of the outputs, for a node that has several.
    pub fn outputs(&self) -> &'static [&'static str] {
        self.kind.outputs()
    }

    pub fn param(&self, i: usize) -> &'static Param {
        let p = self.kind.params();
        &p[i % p.len()]
    }

    /// The name of a parameter in commands. In a node with rows it has the number of the row.
    pub fn param_name(&self, i: usize) -> String {
        let row = if self.rows() > 0 { format!("{}", i / 2 + 1) } else { String::new() };
        format!("{}{row}", self.param(i).name)
    }

    /// Holds finished pixels, which can be unpacked into operations again.
    pub fn is_merged(&self) -> bool {
        self.group.is_some() && self.frozen.is_some() || self.result.is_some()
    }
    pub fn is_live_group(&self) -> bool {
        self.group.is_some() && self.frozen.is_none() && !self.bypass
    }
    /// What to make a file of, if this is a baked node without one. Lists of stars stay as they are.
    pub fn unstored(&self) -> Option<&Frozen> {
        let image = self.group.is_some() && matches!(self.output(), Some(Ty::Image | Ty::Mask));
        self.frozen.as_ref().filter(|f| image && f.file().is_none())
    }
    /// Draws an image of its own from a list of stars, to put over another one. Bypassed, it draws nothing.
    pub fn is_layer(&self) -> bool {
        matches!(self.kind.spec().work, Work::Drawn(_)) && self.output() == Some(Ty::Image)
    }
    /// Bypass passes the first input on, so that must be what the node puts out, unless it is a layer.
    pub fn can_bypass(&self) -> bool {
        if self.is_layer() {
            return true;
        }
        let first = self.sockets().first().copied();
        !matches!(self.kind, Kind::Read | Kind::Sequence | Kind::Output | Kind::Dot)
            && !self.kind.writes()
            && first.is_some()
            && first == self.output()
    }

    /// How much room it takes in the graph.
    pub fn size(&self) -> Vec2 {
        match self.kind {
            Kind::Dot => vec2(54.0, 34.0),
            Kind::Frame => vec2(self.float(0), self.float(1)),
            _ if self.small => {
                // The name, which has 9 units per character, and the switches unless it is a data node.
                let rest = if self.is_data() { 48.0 } else { 102.0 };
                let wide = rest + 9.0 * self.name.chars().count() as f32;
                vec2(
                    (wide / 10.0).ceil().clamp(13.0, 27.0) * 10.0,
                    34.0 + 16.0 * self.inputs.len().max(self.outputs().len()).saturating_sub(1) as f32,
                )
            }
            // Taller only when the sockets need it.
            _ => vec2(300.0, 108.0f32.max(52.0 + 28.0 * self.inputs.len() as f32)),
        }
    }

    pub fn area(&self) -> egui::Rect {
        egui::Rect::from_min_size(self.pos, self.size())
    }

    /// Whether another node at this place would lie on it. A frame is there for that.
    pub fn crowds(&self, p: Pos2) -> bool {
        self.kind != Kind::Frame && (self.pos.x - p.x).abs() < 330.0 && (self.pos.y - p.y).abs() < 130.0
    }

    /// Has the name that the app gave it: its kind and a number.
    pub fn is_numbered(&self) -> bool {
        self.name.strip_prefix(self.kind.name()).is_some_and(|n| n.trim().parse::<u32>().is_ok())
    }

    /// Makes an Output node or a dot take what it is wired to.
    pub fn follow(&mut self, ty: Ty) {
        self.params[0] = Value::Choice(match ty {
            Ty::Mask => 1,
            Ty::Points => 2,
            _ => 0,
        });
    }

    /// Number of rows, for a node whose parameters repeat.
    pub fn rows(&self) -> usize {
        if self.kind.spec().rows { self.params.len() / 2 } else { 0 }
    }

    pub fn sockets(&self) -> Vec<Ty> {
        let spec = self.kind.spec();
        if let Some(g) = &self.group {
            return g.inputs();
        }
        if matches!(self.kind, Kind::Output | Kind::Dot) {
            return self.output().into_iter().collect();
        }
        if spec.grows > 0 {
            return vec![Ty::Image; self.inputs.len().clamp(1, spec.grows)];
        }
        let mut all = spec.inputs.to_vec();
        (0..self.rows()).for_each(|_| all.extend([Ty::Image, Ty::Mask]));
        all
    }

    pub fn output(&self) -> Option<Ty> {
        match self.kind.spec().work {
            Work::Input | Work::Output | Work::Dot => Some([Ty::Image, Ty::Mask, Ty::Points][self.choice(0)]),
            Work::Group => self.group.as_ref().and_then(|g| g.output()),
            _ => self.kind.spec().output,
        }
    }

    pub fn float(&self, i: usize) -> f32 {
        if let Value::Float(v) = self.params[i] { v } else { 0.0 }
    }
    /// Brings other parameters in line with those that got new values.
    fn settle(&mut self, changed: &[usize]) {
        if let Some(f) = self.kind.spec().settle {
            changed.iter().for_each(|i| f(self, *i));
        }
    }
    pub fn choice(&self, i: usize) -> usize {
        if let Some(Value::Choice(v)) = self.params.get(i) { *v } else { 0 }
    }
    pub fn expr(&self) -> &str {
        if let Some(Value::Expr(s)) = self.params.first() { s } else { "" }
    }
    /// The pattern of a raw sensor image that a Read File node turns into colors, as one of `BAYER`. 0 is none.
    pub fn bayer(&self) -> usize {
        if self.kind != Kind::Read {
            return 0;
        }
        match self.params.get(2) {
            Some(Value::Choice(c)) => *c,
            _ => 0,
        }
    }
    /// Whether a Read File node leaves the numbers of a file with a color profile as they are.
    pub fn raw_colors(&self) -> bool {
        self.kind == Kind::Read && self.choice(3) == 1
    }
    /// The kind of file that a Write node makes.
    pub fn format(&self) -> Format {
        Format::ALL[self.choice(2)]
    }
    pub fn path(&self) -> &Path {
        if let Some(Value::Path(p)) = self.params.first() { p } else { Path::new("") }
    }
    pub fn file_name(&self) -> String {
        self.path().file_name().map_or("no file chosen".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The canvas detail line: the file, the formula or the first slider, and the mix.
    pub fn summary(&self) -> String {
        if matches!(self.kind, Kind::Dot | Kind::Frame) {
            return String::new();
        }
        let first = |fits: fn(&Value) -> bool| self.params.iter().position(fits);
        let mut s = vec![];
        if let Some(g) = &self.group {
            let n = g.ops();
            s.push(format!("{n} op{}", if n == 1 { "" } else { "s" }));
        } else if matches!(self.kind, Kind::Color | Kind::Vector) {
            s.push((0..3).map(|i| format!("{:.3}", self.float(i))).collect::<Vec<_>>().join("  "));
        } else if first(|v| matches!(v, Value::Path(_))).is_some() {
            s.push(self.file_name());
        } else if first(|v| matches!(v, Value::Expr(_))).is_some() {
            s.push(self.expr().to_owned());
        } else if let Some(i) = (self.params.iter().take(1).position(|v| matches!(v, Value::Choice(_))))
            .or_else(|| first(|v| matches!(v, Value::Float(_))))
            .or_else(|| first(|v| matches!(v, Value::Choice(_))))
        {
            let value = match (&self.params[i], &self.param(i).kind) {
                (Value::Float(v), ParamKind::Float { decimals, .. }) => format!("{v:.decimals$}"),
                (v, _) => self.param(i).show(v),
            };
            s.push(format!("{} {value}", self.param(i).name));
        }
        if self.kind.has_strip() {
            s.push(format!("Mix: {:.0}%", self.mix * 100.0));
        }
        s.join(" · ")
    }
}

#[derive(Clone, Default, Debug)]
pub struct Doc {
    pub nodes: BTreeMap<NodeId, Arc<Node>>,
    pub viewed: Option<NodeId>,
    next_id: NodeId,
    /// Nodes that lost the view when they were bypassed. They get it back when they are turned on.
    lent: BTreeSet<NodeId>,
}

/// The next free number does not count: it says nothing about the picture.
impl PartialEq for Doc {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes && self.viewed == other.viewed
    }
}

/// Which wire a placed node comes with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hook {
    /// From a node. What that one fed now takes the new node's output, as with `Insert`.
    After(NodeId),
    /// From an output of a node whose other wires stay.
    From(NodeId, usize),
    /// Into this input of a node.
    Into(NodeId, usize),
}

/// A graph command. Every change to the graph is one of these.
#[derive(Clone, PartialEq, Debug)]
pub enum Edit {
    Add {
        kind: Kind,
        pos: Pos2,
    },
    /// Adds a node after another one. What that one fed now takes the new node's output.
    Insert {
        kind: Kind,
        after: NodeId,
    },
    /// Adds a node at a place and wires it up.
    Place {
        kind: Kind,
        pos: Pos2,
        hook: Hook,
    },
    /// Adds an MTF Stretch with these shadows, midtones and highlights after a node.
    Stretch {
        after: NodeId,
        mtf: [f32; 3],
    },
    Delete(NodeId),
    DeleteAll(Vec<NodeId>),
    Duplicate(NodeId),
    Move {
        id: NodeId,
        pos: Pos2,
    },
    /// Moves several nodes by the same distance.
    Shift {
        ids: Vec<NodeId>,
        by: egui::Vec2,
    },
    Set {
        id: NodeId,
        param: usize,
        value: Value,
    },
    /// Several numbers of one node at once, as one handle moves them.
    SetAll {
        id: NodeId,
        values: Vec<(usize, f32)>,
    },
    Mix {
        id: NodeId,
        value: f32,
    },
    /// Puts parameters back to what they are in a new node. An empty list means all of them.
    Reset {
        id: NodeId,
        params: Vec<usize>,
    },
    Connect {
        from: NodeId,
        to: NodeId,
        input: usize,
        /// Which output of `from`.
        out: usize,
    },
    /// Puts a node into the wire from one node to an input of another.
    Splice {
        id: NodeId,
        from: NodeId,
        to: NodeId,
        input: usize,
    },
    /// Adds a node at a place in the wire from one node to an input of another.
    PlaceOn {
        kind: Kind,
        pos: Pos2,
        from: NodeId,
        to: NodeId,
        input: usize,
    },
    Disconnect {
        to: NodeId,
        input: usize,
    },
    View(NodeId),
    Rename {
        id: NodeId,
        name: String,
    },
    Bypass(NodeId),
    Freeze(NodeId),
    /// Inside a subgraph: makes this node its output. Again: back to the last node of the stack.
    Output(NodeId),
    /// Puts an image into the main graph as a subgraph of its own. With a place, into the graph that is open.
    Import(PathBuf, Option<Pos2>),
    /// The same with a Read Sequence node, for the folder that this image is in.
    Sequence(PathBuf, Option<Pos2>),
    /// Lets a data node drive a parameter.
    Bind {
        from: NodeId,
        part: usize,
        to: NodeId,
        param: usize,
    },
    Unbind {
        to: NodeId,
        param: usize,
    },
    /// Puts copies of nodes from some graph into this one, the first of them at a place. With a hook they are
    /// wired up, as far as their open input and their output fit.
    Paste {
        from: Arc<Doc>,
        at: Pos2,
        hook: Option<Hook>,
    },
    /// Makes another kind of node out of one. Wires and parameters that fit stay.
    Swap {
        id: NodeId,
        kind: Kind,
    },
    /// A frame around nodes, or an empty one at a place.
    Frame {
        ids: Vec<NodeId>,
        pos: Pos2,
    },
    /// Shows only the names of nodes, or everything again.
    Small {
        ids: Vec<NodeId>,
        on: bool,
    },
    /// Says where the wire to an input turns, as in [`Route`]. Without turns the app chooses them.
    Route {
        to: NodeId,
        input: usize,
        turns: Vec<f32>,
    },
    AddRow(NodeId),
    RemoveRow {
        id: NodeId,
        row: usize,
    },
    /// Puts nodes into a subgraph. With `bake` it is merged: it keeps its current pixels.
    Merge {
        ids: Vec<NodeId>,
        bake: bool,
    },
    /// Puts the contents back into the graph.
    Unpack(NodeId),
    /// Makes a merged node a live subgraph.
    Thaw(NodeId),
    /// Merges the current state of what is inside and above.
    Rerun(NodeId),
    /// The file a StarNet run made. Without a key it counts as made from the current input.
    Result {
        id: NodeId,
        path: PathBuf,
        key: Option<u64>,
    },
}

impl Edit {
    /// Edits with the same key in one mouse gesture become one undo step.
    fn gesture_key(&self) -> Option<(u8, NodeId, usize)> {
        match self {
            Edit::Move { id, .. } => Some((0, *id, 0)),
            Edit::Set { id, param, .. } => Some((1, *id, *param)),
            // So that the clicks of a double-click, which may move the slider, go into the same step.
            Edit::Reset { id, params } => Some((if params.len() == 1 { 1 } else { 4 }, *id, *params.first()?)),
            // Handles of one node differ in the first number they move.
            Edit::SetAll { id, values } => Some((4, *id, values.first()?.0)),
            Edit::Mix { id, .. } => Some((2, *id, 0)),
            Edit::Shift { ids, .. } => Some((3, *ids.first()?, ids.len())),
            Edit::Route { to, input, turns } if !turns.is_empty() => Some((5, *to, *input)),
            _ => None,
        }
    }

    /// The command as the console shows it.
    pub fn text(&self, doc: &Doc) -> String {
        let name = |id: &NodeId| doc.nodes.get(id).map_or("?".into(), |n| plain(&n.name));
        let part = |id: &NodeId, out: &usize| match doc.nodes.get(id).and_then(|n| n.outputs().get(*out)) {
            Some(part) if *out > 0 => format!("{}.{part}", name(id)),
            _ => name(id),
        };
        let names = |ids: &[NodeId]| ids.iter().map(name).collect::<Vec<_>>().join(" ");
        match self {
            Edit::Add { kind, .. } => format!("add {}", kind.id()),
            Edit::Insert { kind, after } => format!("insert {} {}", kind.id(), name(after)),
            Edit::Place { kind, pos, hook } => {
                let hook = match hook {
                    Hook::After(id) => format!("after {}", name(id)),
                    Hook::From(id, out) => format!("from {}", part(id, out)),
                    Hook::Into(id, input) => format!("into {}:{}", name(id), input + 1),
                };
                format!("place {} {:.0} {:.0} {hook}", kind.id(), pos.x, pos.y)
            }
            Edit::Stretch { after, mtf: [a, b, c] } => format!("stretch {} {a} {b} {c}", name(after)),
            Edit::Delete(id) => format!("delete {}", name(id)),
            Edit::DeleteAll(ids) => format!("delete {}", names(ids)),
            Edit::Shift { ids, by } => format!("shift {} {:.0} {:.0}", names(ids), by.x, by.y),
            Edit::Merge { ids, bake } => format!("{} {}", if *bake { "merge" } else { "subgraph" }, names(ids)),
            Edit::Unpack(id) => format!("unpack {}", name(id)),
            Edit::Thaw(id) => format!("unpack_as_subgraph {}", name(id)),
            Edit::Rerun(id) => format!("rerun {}", name(id)),
            Edit::Result { id, path, .. } => format!("result {} \"{}\"", name(id), path.display()),
            Edit::Duplicate(id) => format!("duplicate {}", name(id)),
            Edit::Move { id, pos } => format!("move {} {:.0} {:.0}", name(id), pos.x, pos.y),
            Edit::Set { id, param, value } => {
                let Some(n) = doc.nodes.get(id) else { return "set ?".into() };
                let p = n.param(*param);
                let row = if n.rows() > 0 { format!("{}", param / 2 + 1) } else { String::new() };
                // Points dragged with the mouse have many digits that say nothing.
                let v = match value {
                    Value::Curve(c) => c.iter().map(|[x, y]| format!("{x:.3},{y:.3}")).collect::<Vec<_>>().join(" "),
                    v => p.show(v),
                };
                format!("set {}.{}{row} {v}", name(id), p.name)
            }
            Edit::SetAll { id, values } => {
                let of = |(i, v): &(usize, f32)| match doc.nodes.get(id) {
                    Some(n) if *i < n.params.len() => format!(" {} {v}", n.param(*i).name),
                    _ => String::new(),
                };
                format!("setall {}{}", name(id), values.iter().map(of).collect::<String>())
            }
            Edit::Reset { id, params } => {
                let of = |i: &usize| doc.nodes.get(id).map_or(String::new(), |n| format!(" {}", n.param_name(*i)));
                format!("reset {}{}", name(id), params.iter().map(of).collect::<String>())
            }
            Edit::Mix { id, value } => format!("set {}.mix {value:.2}", name(id)),
            Edit::Connect { from, to, input, out } => {
                format!("connect {} {}:{}", part(from, out), name(to), input + 1)
            }
            Edit::Disconnect { to, input } => format!("disconnect {}:{}", name(to), input + 1),
            Edit::Splice { id, from, to, input } => {
                format!("splice {} {} {}:{}", name(id), name(from), name(to), input + 1)
            }
            Edit::PlaceOn { kind, pos, from, to, input } => {
                format!("place_on {} {:.0} {:.0} {} {}:{}", kind.id(), pos.x, pos.y, name(from), name(to), input + 1)
            }
            Edit::View(id) => format!("view {}", name(id)),
            Edit::Rename { id, name: new } => format!("rename {} {}", name(id), new.trim()),
            // `doc` is the graph before, so this says which way the switch goes.
            Edit::Bypass(id) => {
                let on = doc.nodes.get(id).is_some_and(|n| n.bypass);
                format!("{} {}", if on { "unbypass" } else { "bypass" }, name(id))
            }
            Edit::Freeze(id) => {
                let on = doc.nodes.get(id).is_some_and(|n| n.frozen.is_some());
                format!("{} {}", if on { "unfreeze" } else { "freeze" }, name(id))
            }
            Edit::Output(id) => format!("output {}", name(id)),
            Edit::Sequence(path, None) => format!("sequence \"{}\"", path.display()),
            Edit::Sequence(path, Some(p)) => format!("sequence \"{}\" {:.0} {:.0}", path.display(), p.x, p.y),
            Edit::Import(path, None) => format!("import \"{}\"", path.display()),
            Edit::Import(path, Some(p)) => format!("import \"{}\" {:.0} {:.0}", path.display(), p.x, p.y),
            Edit::Bind { from, part, to, param } => {
                let part = match doc.nodes.get(from) {
                    Some(n) if n.params.len() > 1 => format!(".{}", n.param(*part).name),
                    _ => String::new(),
                };
                let slot = doc.nodes.get(to).map_or("?".into(), |n| n.slot_name(*param));
                format!("bind {}{part} {}.{slot}", name(from), name(to))
            }
            Edit::Unbind { to, param } => {
                let slot = doc.nodes.get(to).map_or("?".into(), |n| n.slot_name(*param));
                format!("unbind {}.{slot}", name(to))
            }
            Edit::Paste { from, .. } => {
                format!("paste ({} node{})", from.nodes.len(), if from.nodes.len() == 1 { "" } else { "s" })
            }
            Edit::Swap { id, kind } => format!("swap {} {}", name(id), kind.id()),
            Edit::Frame { ids, pos } if ids.is_empty() => format!("add frame {:.0} {:.0}", pos.x, pos.y),
            Edit::Frame { ids, .. } => format!("frame {}", names(ids)),
            Edit::Small { ids, on } => format!("{} {}", if *on { "shrink" } else { "expand" }, names(ids)),
            Edit::Route { to, input, turns } => {
                let turns: String = turns.iter().map(|v| format!(" {v}")).collect();
                format!("route {}:{}{turns}", name(to), input + 1)
            }
            Edit::AddRow(id) => format!("add_row {}", name(id)),
            Edit::RemoveRow { id, row } => format!("remove_row {} {}", name(id), row + 1),
        }
    }
}

/// Image and Mask convert to each other. An image used as a mask must be mono, which the cook checks.
pub fn accepts(output: Ty, socket: Ty) -> bool {
    let pixels = |t| matches!(t, Ty::Image | Ty::Mask);
    output == socket || pixels(output) && pixels(socket)
}

impl Kind {
    /// The input that would take a wire of this type: the first of the same type, or the first that fits.
    pub fn takes(self, output: Ty) -> Option<usize> {
        if self == Kind::Dot {
            return (output != Ty::Data).then_some(0); // it becomes what it gets
        }
        let sockets = Node::new(self, String::new(), Pos2::ZERO).sockets();
        let same = sockets.iter().position(|s| *s == output);
        same.or_else(|| sockets.iter().position(|s| accepts(output, *s)))
    }
}

impl Doc {
    /// An empty Read File node and a Write node. The first image takes the place of the Read File.
    #[cfg(test)]
    pub fn blank() -> Self {
        let mut d = Self::default();
        let read = d.add(Kind::Read, pos2(24.0, 80.0));
        let write = d.add(Kind::Write, pos2(384.0, 80.0));
        d.node_mut(write).unwrap().inputs[0] = Some(read);
        d.viewed = Some(read);
        d
    }

    /// The first node above another one that is not bypassed.
    pub fn behind(&self, id: NodeId) -> Option<NodeId> {
        let first = |id: NodeId| self.nodes.get(&id)?.inputs.first().copied().flatten();
        let mut at = first(id)?;
        while self.nodes.get(&at)?.bypass {
            at = first(at)?;
        }
        Some(at)
    }

    /// A name like this one that no node has yet.
    fn free_name(&self, base: &str) -> String {
        let taken = |s: &String| self.nodes.values().any(|n| plain(&n.name) == plain(s));
        let more = (2..).map(|i| format!("{base} {i}"));
        std::iter::once(base.to_owned()).chain(more).find(|s| !taken(s)).unwrap()
    }

    /// Paths to every node at every level that fits, outer ones first.
    pub fn find_all(&self, fits: &dyn Fn(&Node) -> bool) -> Vec<Vec<NodeId>> {
        let mut out = vec![];
        for (id, n) in &self.nodes {
            out.extend(fits(n).then(|| vec![*id]));
            let inner = n.group.as_ref().map_or(vec![], |g| g.doc.find_all(fits));
            out.extend(inner.into_iter().map(|p| [vec![*id], p].concat()));
        }
        out
    }

    /// One of each node, wired up. The view starts on Exposure. For the benchmark and the tests.
    pub fn starter() -> Self {
        let mut d = Self::default();
        for (kind, x, y) in [
            (Kind::Read, 0, 80),
            (Kind::Exposure, 1, 80),
            (Kind::Curves, 2, 80),
            (Kind::Blur, 3, 230),
            (Kind::Blend, 4, 80),
            (Kind::Write, 5, 80),
        ] {
            d.add(kind, pos2(24.0 + 360.0 * x as f32, y as f32));
        }
        for (from, to, input) in [(0, 1, 0), (1, 2, 0), (2, 3, 0), (2, 4, 0), (3, 4, 1), (4, 5, 0)] {
            d.node_mut(to).unwrap().inputs[input] = Some(from);
        }
        d.node_mut(4).unwrap().params = vec![Value::Choice(4), Value::Float(0.3)];
        d.viewed = Some(1);
        d
    }

    /// The starter graph plus branches of real nodes, 50 in all. Used to measure the canvas.
    pub fn fifty() -> Self {
        let mut d = Self::starter();
        let mut from = 0;
        for i in 0..44 {
            let (col, row) = (i % 11, i / 11);
            let kind = [Kind::Exposure, Kind::Curves, Kind::Blur][i % 3];
            let id = d.add(kind, pos2(384.0 + 360.0 * col as f32, 420.0 + 160.0 * row as f32));
            d.node_mut(id).unwrap().inputs[0] = Some(if col == 0 { 0 } else { from });
            from = id;
        }
        d
    }

    /// One long chain of working nodes, with a side branch and a blur in every ten. The last is viewed.
    pub fn long(count: usize) -> Self {
        let mut d = Self::default();
        let mut ids = vec![d.add(Kind::Read, pos2(24.0, 80.0))];
        for i in 0..count - 1 {
            let at = pos2(24.0 + 360.0 * ((i + 1) % 20) as f32, 80.0 + 160.0 * ((i + 1) / 20) as f32);
            let (kind, param, value) = match i % 10 {
                1 | 5 => (Kind::Curves, 0, Value::Curve(vec![[0.0, 0.0], [0.4, 0.41], [1.0, 1.0]])),
                2 => (Kind::Mtf, 1, Value::Float(0.49)),
                4 => (Kind::Blend, 1, Value::Float(0.3)),
                7 => (Kind::Blur, 0, Value::Float(2.0)),
                _ => (Kind::Exposure, 0, Value::Float(if i % 2 == 0 { 0.02 } else { -0.02 })),
            };
            let id = d.add(kind, at);
            let n = d.node_mut(id).unwrap();
            n.params[param] = value;
            n.mix = if i % 10 == 8 { 0.8 } else { 1.0 };
            n.inputs[0] = ids.last().copied();
            if kind == Kind::Blend {
                n.inputs[1] = Some(ids[i - 2]);
            }
            ids.push(id);
        }
        d.viewed = ids.last().copied();
        d
    }

    pub fn add(&mut self, kind: Kind, pos: Pos2) -> NodeId {
        let taken = |s: &str| self.nodes.values().any(|n| n.name == s);
        let name = (1..).map(|i| format!("{} {i}", kind.name())).find(|s| !taken(s)).unwrap();
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id, Arc::new(Node::new(kind, name, pos)));
        id
    }

    pub fn node_mut(&mut self, id: NodeId) -> Result<&mut Node, String> {
        self.nodes.get_mut(&id).map(Arc::make_mut).ok_or_else(|| "that node no longer exists".into())
    }

    /// A graph read from a file. Checks everything the commands would have checked.
    pub fn build(nodes: BTreeMap<NodeId, Arc<Node>>, viewed: Option<NodeId>) -> Result<Self, String> {
        let next_id =
            nodes.keys().next_back().map_or(Some(0), |i| i.checked_add(1)).ok_or("a node number is too large")?;
        let d = Self { nodes, viewed, next_id, lent: BTreeSet::new() };
        if d.viewed.is_some_and(|v| !d.nodes.contains_key(&v)) {
            return Err("the viewed node does not exist".into());
        }
        for (id, n) in &d.nodes {
            let wrong = |what: &str| format!("{}: {what}", n.name);
            if (n.kind == Kind::Group) != n.group.is_some() || n.kind != Kind::StarNet && n.result.is_some() {
                return Err(wrong("its contents are missing or do not belong there"));
            }
            n.group.as_ref().map_or(Ok(()), |g| g.check()).map_err(|e| wrong(&e))?;
            if n.frozen.as_ref().is_some_and(|f| !f.doc.nodes.contains_key(&f.id)) {
                return Err(wrong("its snapshot does not contain it"));
            }
            for b in &n.binds {
                if !d.nodes.get(&b.from).is_some_and(|f| f.is_data()) || n.slot(b.param).is_none() {
                    return Err(wrong("a parameter is bound to something that is not there"));
                }
            }
            let per = n.kind.params().len();
            let most = if n.kind.spec().rows { MAX_ROWS } else { 1 };
            let rows = (1..=most).any(|r| n.params.len() == r * per);
            // In a snapshot, an Input node is wired to what it passes on.
            let inputs = if n.kind == Kind::Input { n.inputs.len().min(1) } else { n.sockets().len() };
            if !rows || n.inputs.len() != inputs {
                return Err(wrong("wrong number of rows or inputs"));
            }
            for (i, v) in n.params.iter().enumerate() {
                n.param(i).check_loaded(v).map_err(|e| wrong(&e))?;
            }
            if !(0.0..=1.0).contains(&n.mix) || !n.pos.is_finite() {
                return Err(wrong("the mix or position is not valid"));
            }
            let sockets = if n.kind == Kind::Input { n.output().into_iter().collect() } else { n.sockets() };
            for (input, (from, socket)) in n.inputs.iter().zip(sockets).enumerate() {
                let Some(from) = from else { continue };
                if !d.nodes.get(from).and_then(|f| f.output()).is_some_and(|o| accepts(o, socket)) {
                    return Err(wrong("an input comes from a node that cannot feed it"));
                }
                if n.out_of(input) >= d.nodes[from].outputs().len().max(1) {
                    return Err(wrong("an input comes from an output that is not there"));
                }
                if d.is_upstream(*id, *from) {
                    return Err(wrong("the wires make a loop"));
                }
            }
        }
        Ok(d)
    }

    /// Whether both hold the very same nodes. Undo brings back the same ones. What is viewed does not count,
    /// nor does it in the subgraphs.
    pub fn same_nodes(&self, other: &Self) -> bool {
        let same = |a: &Arc<Node>, b: &Arc<Node>| {
            Arc::ptr_eq(a, b)
                || matches!((&a.group, &b.group), (Some(g), Some(h)) if (g.out, g.fixed) == (h.out, h.fixed)
                    && g.doc.same_nodes(&h.doc)
                    && Node { group: None, ..Node::clone(a) } == Node { group: None, ..Node::clone(b) })
        };
        let mut pairs = self.nodes.iter().zip(&other.nodes);
        self.nodes.len() == other.nodes.len() && pairs.all(|(a, b)| a.0 == b.0 && same(a.1, b.1))
    }

    /// Finds a node by its name in commands.
    pub fn find(&self, name: &str) -> Result<NodeId, String> {
        let name = plain(name);
        let found = self.nodes.iter().find(|(_, n)| plain(&n.name) == name);
        found.map(|(id, _)| *id).ok_or_else(|| format!("there is no node \"{name}\""))
    }

    /// The node and everything above it, following the first input up to the source.
    pub fn chain(&self, id: NodeId) -> Vec<NodeId> {
        std::iter::successors(Some(id), |i| self.nodes.get(i)?.inputs.first().copied().flatten())
            .filter(|i| self.nodes.contains_key(i))
            .collect()
    }

    /// What feeds a node's first input. A merged node that holds its own Read has no inputs at all.
    pub fn before(&self, id: NodeId) -> Option<NodeId> {
        self.chain(id).get(1).copied()
    }

    pub fn last_added(&self) -> Option<NodeId> {
        self.nodes.keys().next_back().copied()
    }

    /// Whether `id` is `of` or feeds it, through any path.
    pub fn is_upstream(&self, id: NodeId, of: NodeId) -> bool {
        let (mut seen, mut todo) = (std::collections::HashSet::new(), vec![of]);
        while let Some(n) = todo.pop() {
            if n == id {
                return true;
            }
            if seen.insert(n)
                && let Some(n) = self.nodes.get(&n)
            {
                todo.extend(n.inputs.iter().flatten());
            }
        }
        false
    }

    /// The same graph on other files.
    pub fn with_files(&self, files: &[(NodeId, PathBuf)]) -> Doc {
        let mut d = self.clone();
        for (id, file) in files {
            if let Ok(n) = d.node_mut(*id) {
                n.params[0] = Value::Path(file.clone());
            }
        }
        d
    }

    /// Whether a node has what it needs to show an image: a chain of first inputs up to a file.
    pub fn has_image(&self, id: NodeId) -> bool {
        let last = self.chain(id).last().copied();
        let free = last.filter(|i| self.nodes[i].kind.spec().free);
        self.ends_in_image(id) || free.is_some_and(|i| self.size_for(i).is_some())
    }
    /// The same, but a node that finds its size by itself does not count.
    pub(super) fn ends_in_image(&self, id: NodeId) -> bool {
        self.chain(id).last().and_then(|i| self.nodes.get(i)).is_some_and(|n| match n.kind {
            k if k.reads() => !n.path().as_os_str().is_empty(),
            Kind::Input => true,
            _ if n.is_data() => false,
            _ => n.inputs.is_empty(),
        })
    }

    /// The inputs that a new node after this one would feed in its place.
    pub fn handed(&self, kind: Kind, after: NodeId) -> Result<Vec<(NodeId, usize)>, String> {
        let from = self.nodes.get(&after).ok_or("that node no longer exists")?;
        let first = Node::new(kind, String::new(), from.pos).sockets().first().copied();
        let first = if kind == Kind::Dot { from.output() } else { first };
        if !from.output().zip(first).is_some_and(|(o, i)| accepts(o, i)) {
            return Err(format!("{} cannot follow {}", kind.name(), from.name));
        }
        if !stands_in(kind, from) {
            return Ok(vec![]);
        }
        // A step that somebody wants to show stays the one it is.
        let all = self.nodes.iter().filter(|(_, n)| n.kind != Kind::Reel);
        let all = all.flat_map(|(i, n)| (0..n.inputs.len()).map(move |k| (*i, k, n.source(k))));
        Ok(all.filter(|f| f.2 == Some((after, 0))).map(|(i, k, _)| (i, k)).collect())
    }

    /// Refuses to change by hand what a data node drives.
    fn unbound(&self, id: NodeId, param: usize) -> Result<(), String> {
        let Some((n, b)) = self.nodes.get(&id).and_then(|n| Some((n, n.bound(param)?))) else { return Ok(()) };
        let from = self.nodes.get(&b.from).map_or("a data node", |f| &f.name);
        Err(format!("{from} drives {} of {}; unbind it first", n.slot_name(param), n.name))
    }

    fn apply(&mut self, edit: &Edit) -> Result<(), String> {
        match edit {
            Edit::Add { kind, pos } => {
                self.add(*kind, *pos);
            }
            Edit::Insert { kind, after } => {
                let from = self.nodes.get(after).ok_or("that node no longer exists")?.clone();
                let mut pos = from.pos + vec2(360.0, 0.0);
                let takes_over = !self.handed(*kind, *after)?.is_empty() || stands_in(*kind, &from);
                // Make room if the place is taken.
                let taken = |d: &Self, pos| d.nodes.iter().any(|(i, n)| i != after && n.crowds(pos));
                if takes_over && taken(self, pos) {
                    let below: Vec<_> =
                        self.nodes.keys().copied().filter(|i| i != after && self.is_upstream(*after, *i)).collect();
                    for i in below {
                        self.node_mut(i)?.pos.x += 360.0;
                    }
                }
                while taken(self, pos) {
                    pos.y += 150.0;
                }
                self.apply(&Edit::Place { kind: *kind, pos, hook: Hook::After(*after) })?;
            }
            Edit::Place { kind, pos, hook: Hook::After(after) } => {
                let fed = self.handed(*kind, *after)?;
                let takes_over = stands_in(*kind, &self.nodes[after]);
                let new = self.add(*kind, *pos);
                self.node_mut(new)?.inputs[0] = Some(*after);
                for (i, k) in fed {
                    self.node_mut(i)?.inputs[k] = Some(new);
                }
                if takes_over && self.viewed == Some(*after) {
                    self.viewed = Some(new);
                }
            }
            Edit::Place { kind, pos, hook: Hook::From(from, out) } => {
                let n = self.nodes.get(from).ok_or("that node no longer exists")?;
                let input = n.output().and_then(|o| kind.takes(o));
                let input = input.ok_or_else(|| format!("{} cannot follow {}", kind.name(), n.name))?;
                let to = self.add(*kind, *pos);
                self.apply(&Edit::Connect { from: *from, to, input, out: *out })?;
            }
            Edit::Place { kind, pos, hook: Hook::Into(to, input) } => {
                let from = self.add(*kind, *pos);
                if let Some(ty) = self.nodes.get(to).and_then(|n| n.sockets().get(*input).copied())
                    && *kind == Kind::Dot
                {
                    self.node_mut(from)?.follow(ty);
                }
                self.apply(&Edit::Connect { from, to: *to, input: *input, out: 0 })?;
            }
            Edit::Stretch { after, mtf } => {
                self.apply(&Edit::Insert { kind: Kind::Mtf, after: *after })?;
                let id = self.last_added().unwrap();
                for (param, v) in mtf.iter().enumerate() {
                    self.apply(&Edit::Set { id, param, value: Value::Float(*v) })?;
                }
                // The view shows each channel by itself.
                self.apply(&Edit::Set { id, param: 3, value: Value::Choice(1) })?;
            }
            Edit::Delete(id) => self.delete(&[*id])?,
            Edit::DeleteAll(ids) => self.delete(ids)?,
            Edit::Shift { ids, by } => self.shift(ids, *by)?,
            Edit::Merge { ids, bake } => {
                let id = self.group(ids)?;
                if *bake {
                    self.freeze(id)?;
                }
            }
            Edit::Unpack(id) => self.unpack(*id)?,
            Edit::Thaw(id) | Edit::Rerun(id) => {
                let n = self.node_mut(*id)?;
                if n.group.is_none() || !n.is_merged() {
                    return Err(format!("{} is not baked", n.name));
                }
                n.frozen = None;
                if matches!(edit, Edit::Rerun(_)) {
                    self.freeze(*id)?;
                }
            }
            Edit::Result { id, path, key } => {
                let key = key.unwrap_or_else(|| self.flat().0.starnet_key(*id));
                let n = self.node_mut(*id)?;
                if n.kind != Kind::StarNet {
                    return Err(format!("{} is not a StarNet node", n.name));
                }
                n.result = Some(Baked { path: path.clone(), key });
            }
            Edit::Duplicate(id) => {
                let mut n = Node::clone(self.nodes.get(id).ok_or("that node no longer exists")?);
                let new = self.add(n.kind, n.pos + vec2(40.0, 140.0));
                let named = n.group.is_some() && !n.name.starts_with(Kind::Group.name());
                let fresh = &self.nodes[&new];
                (n.name, n.pos) = (if named { self.free_name(&n.name) } else { fresh.name.clone() }, fresh.pos);
                self.nodes.insert(new, Arc::new(n));
            }
            Edit::Move { id, pos } => {
                let by = *pos - self.node_mut(*id)?.pos;
                self.shift(&[*id], by)?;
                self.node_mut(*id)?.pos = *pos;
            }
            Edit::Set { id, param, value } => {
                self.unbound(*id, *param)?;
                let n = self.node_mut(*id)?;
                if *param >= n.params.len() {
                    return Err(format!("{} has no such parameter", n.name));
                }
                n.param(*param).check(value).map_err(|e| format!("{}: {e}", n.name))?;
                if let (Value::Float(v), Some([lo, hi]), false) = (value, n.limits(), n.is_limit(*param))
                    && !(lo..=hi).contains(v)
                {
                    return Err(format!("{}: {} goes from {lo} to {hi}", n.name, n.param_name(*param)));
                }
                n.params[*param] = value.clone();
                n.keep_limits();
                n.settle(&[*param]);
                if n.kind == Kind::Input {
                    self.drop_misfits();
                }
            }
            Edit::Output(id) => {
                let n = self.nodes.get(id).ok_or("that node no longer exists")?;
                if n.output().is_none() {
                    return Err(format!("{} puts nothing out", n.name));
                }
            }
            Edit::Import(path, at) | Edit::Sequence(path, at) => {
                let one = matches!(edit, Edit::Import(..));
                let named = if one { path.file_stem() } else { path.parent().and_then(|p| p.file_name()) };
                let stem = named.unwrap_or_default().to_string_lossy().to_uppercase();
                // Only what commands can name.
                let clean: String =
                    stem.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { ' ' }).collect();
                let name: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
                let name = self.free_name(if name.trim().is_empty() {
                    ["SEQUENCE", "IMAGE"][one as usize]
                } else {
                    name.trim()
                });
                let mut inner = Doc::default();
                let out = inner.add(if one { Kind::Read } else { Kind::Sequence }, pos2(24.0, 80.0));
                inner.node_mut(out)?.params[0] = Value::Path(path.clone());
                // One that nobody touched waits for an image.
                let fresh = |n: &Node| n.kind == Kind::Read && *n == Node::new(n.kind, n.name.clone(), n.pos);
                let empty = self.nodes.iter().find(|(_, n)| at.is_none() && fresh(n)).map(|(i, n)| (*i, n.pos));
                // Images go below each other at the left.
                let near = |p: Pos2| self.nodes.values().any(|n| n.crowds(p));
                let free = (0..).map(|k| pos2(24.0, 80.0 + 150.0 * k as f32)).find(|p| !near(*p)).unwrap();
                let pos = at.unwrap_or(empty.map_or(free, |e| e.1));
                let id = self.add(Kind::Group, pos);
                let n = self.node_mut(id)?;
                n.inputs.clear();
                (n.name, n.group) = (name, Some(Arc::new(Group { doc: Arc::new(inner), out, fixed: false })));
                let write =
                    self.nodes.iter().find(|(_, n)| at.is_none() && n.kind == Kind::Write && n.inputs[0].is_none());
                if let Some((read, _)) = empty {
                    let fed: Vec<_> =
                        self.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(read))).map(|(i, _)| *i).collect();
                    for i in fed {
                        let inputs = &mut self.node_mut(i)?.inputs;
                        inputs.iter_mut().filter(|s| **s == Some(read)).for_each(|s| *s = Some(id));
                    }
                    self.nodes.remove(&read);
                } else if let Some(w) = write.map(|(i, _)| *i) {
                    self.node_mut(w)?.inputs[0] = Some(id);
                }
                self.viewed = Some(id);
            }
            Edit::SetAll { id, values } => {
                for (param, v) in values {
                    self.apply(&Edit::Set { id: *id, param: *param, value: Value::Float(*v) })?;
                }
                // Together they must not depend on the order in which they are named.
                let n = self.node_mut(*id)?;
                values.iter().for_each(|(i, v)| n.params[*i] = Value::Float(*v));
                n.keep_limits();
                let mut changed: Vec<usize> = values.iter().map(|v| v.0).collect();
                changed.sort();
                n.settle(&changed);
            }
            Edit::Reset { id, params } => {
                let n = self.node_mut(*id)?;
                let all: Vec<usize> = (0..n.params.len()).collect();
                for i in if params.is_empty() { &all } else { params } {
                    if n.bound(*i).is_some() {
                        continue;
                    }
                    if *i >= n.params.len() {
                        return Err(format!("{} has no such parameter", n.name));
                    }
                    n.params[*i] = n.param(*i).default();
                }
                n.keep_limits();
                n.settle(if params.is_empty() { &all } else { params });
                if n.kind == Kind::Input {
                    self.drop_misfits();
                }
            }
            Edit::Mix { id, value } => {
                self.unbound(*id, MIX)?;
                let n = self.node_mut(*id)?;
                if !n.kind.has_strip() {
                    return Err(format!("{} has no mix", n.name));
                }
                n.mix = value.clamp(0.0, 1.0);
            }
            Edit::Connect { from, to, input, out } => {
                let (a, b) = (self.nodes.get(from), self.nodes.get(to));
                let (a, b) = a.zip(b).ok_or("that node no longer exists")?;
                if a.kind == Kind::Output {
                    return Err("OUTPUT is the end of a subgraph".into());
                }
                let mut socket = *b.sockets().get(*input).ok_or("that input does not exist")?;
                if matches!(b.kind, Kind::Output | Kind::Dot)
                    && let Some(ty) = a.output()
                {
                    socket = ty;
                }
                if !a.output().is_some_and(|o| accepts(o, socket)) {
                    return Err(format!("{} cannot feed this input of {}", a.name, b.name));
                }
                if *out >= a.outputs().len().max(1) {
                    return Err(format!("{} has no such output", a.name));
                }
                if self.is_upstream(*to, *from) {
                    return Err("that wire would make a loop".into());
                }
                let n = self.node_mut(*to)?;
                n.wire(*input, Some((*from, *out)));
                if matches!(n.kind, Kind::Output | Kind::Dot) {
                    n.follow(socket);
                }
            }
            Edit::Splice { id, from, to, input } => {
                let wire = self.nodes.get(to).and_then(|n| n.source(*input)).filter(|w| w.0 == *from);
                let (_, out) = wire.ok_or("that wire no longer exists")?;
                let (n, f) = (self.nodes.get(id), self.nodes.get(from));
                let (n, f) = n.zip(f).ok_or("that node no longer exists")?;
                let k = f.output().and_then(|o| n.kind.takes(o));
                let k = k.ok_or_else(|| format!("{} cannot follow {}", n.name, f.name))?;
                self.apply(&Edit::Connect { from: *from, to: *id, input: k, out })?;
                self.apply(&Edit::Connect { from: *id, to: *to, input: *input, out: 0 })?;
            }
            Edit::PlaceOn { kind, pos, from, to, input } => {
                let id = self.add(*kind, *pos);
                self.apply(&Edit::Splice { id, from: *from, to: *to, input: *input })?;
            }
            Edit::Disconnect { to, input } => {
                *self.node_mut(*to)?.inputs.get_mut(*input).ok_or("that input does not exist")? = None;
            }
            Edit::View(id) => {
                let n = self.nodes.get(id).ok_or("that node no longer exists")?;
                if n.is_data() || n.kind == Kind::Frame {
                    return Err(format!("{} holds no image", n.name));
                }
                self.viewed = Some(*id);
                self.lent.clear();
                // What one views is on.
                if self.nodes[id].bypass {
                    self.node_mut(*id)?.bypass = false;
                }
            }
            Edit::Rename { id, name } => {
                let name = name.trim();
                if name.is_empty() || name.chars().any(|c| c.is_control() || ".:\"".contains(c)) {
                    return Err("a name needs letters, and has no . : or quotes".into());
                }
                if self.nodes.iter().any(|(i, n)| i != id && plain(&n.name) == plain(name)) {
                    return Err(format!("another node is called \"{name}\""));
                }
                self.node_mut(*id)?.name = name.into();
            }
            Edit::Bypass(id) => {
                let n = self.node_mut(*id)?;
                if !n.can_bypass() {
                    return Err(format!("{} has nothing to bypass", n.name));
                }
                n.bypass ^= true;
                // A bypassed node shows what feeds it, so the view goes there. The pixels are the same.
                // Turned on again, the node takes back a view that it had.
                let off = n.bypass;
                let from = self.behind(*id);
                if off {
                    self.lent.remove(id);
                }
                if off && self.viewed == Some(*id) && from.is_some() {
                    self.viewed = from;
                    self.lent.insert(*id);
                } else if !off && self.lent.contains(id) && from.is_some() && self.viewed == from {
                    self.viewed = Some(*id);
                }
            }
            Edit::Freeze(id) => {
                let n = self.node_mut(*id)?;
                if matches!(n.kind, Kind::Output | Kind::Frame) || n.kind.writes() || n.is_data() {
                    return Err(format!("{} has no output to freeze", n.name));
                }
                if n.frozen.take().is_none() {
                    self.freeze(*id)?;
                }
            }
            Edit::Bind { from, part, to, param } => {
                self.bind(*to, Bind { param: *param, from: *from, part: *part })?;
            }
            Edit::Unbind { to, param } => self.node_mut(*to)?.binds.retain(|b| b.param != *param),
            Edit::Paste { from, at, hook } => {
                let new = self.paste(from, *at)?;
                if let Some(hook) = hook {
                    self.join(&new, *hook)?;
                }
            }
            Edit::Swap { id, kind } => self.swap(*id, *kind)?,
            Edit::Frame { ids, pos } => {
                let mut area = egui::Rect::NOTHING;
                for id in ids {
                    let n = self.nodes.get(id).ok_or("that node no longer exists")?;
                    area = area.union(egui::Rect::from_min_size(n.pos, n.size()));
                }
                // Room for the title above the nodes.
                let area = match ids[..] {
                    [] => egui::Rect::from_min_size(*pos, vec2(720.0, 360.0)),
                    _ => egui::Rect::from_min_max(area.min - vec2(36.0, 72.0), area.max + vec2(36.0, 36.0)),
                };
                let id = self.add(Kind::Frame, area.min);
                for (param, v) in [area.width(), area.height()].into_iter().enumerate() {
                    self.apply(&Edit::Set { id, param, value: Value::Float(v) })?;
                }
            }
            Edit::Small { ids, on } => {
                let mut any = false;
                for id in ids {
                    let n = self.node_mut(*id)?;
                    let can = !matches!(n.kind, Kind::Dot | Kind::Frame);
                    any |= can;
                    if can && n.small != *on {
                        n.small = *on;
                        n.pos.y += if *on { DOWN } else { -DOWN };
                    }
                }
                if !any {
                    return Err("dots and frames have only one size".into());
                }
            }
            Edit::Route { to, input, turns } => {
                let n = self.node_mut(*to)?;
                let from = n.inputs.get(*input).copied().flatten().ok_or("there is no wire to that input")?;
                check_turns(turns)?;
                if turns.is_empty() {
                    n.routes.remove(input);
                } else {
                    n.routes.insert(*input, (from, turns.clone()));
                }
            }
            Edit::AddRow(id) => {
                let n = self.node_mut(*id)?;
                if !n.kind.spec().rows || n.rows() == MAX_ROWS {
                    return Err(format!("{} cannot take another row", n.name));
                }
                n.params.extend(n.kind.params().iter().map(Param::default));
                n.inputs.extend([None, None]);
            }
            Edit::RemoveRow { id, row } => {
                let n = self.node_mut(*id)?;
                if n.rows() < 2 || *row >= n.rows() {
                    return Err(format!("{} needs at least one row", n.name));
                }
                n.binds.retain(|b| b.param / 2 != *row);
                n.binds.iter_mut().filter(|b| b.param != MIX && b.param / 2 > *row).for_each(|b| b.param -= 2);
                n.params.drain(row * 2..row * 2 + 2);
                n.inputs.drain(row * 2 + 1..row * 2 + 3);
                let gone = row * 2 + 1..row * 2 + 3;
                let left = std::mem::take(&mut n.outs).into_iter().filter(|(i, _)| !gone.contains(i));
                n.outs = left.map(|(i, o)| (if i >= gone.end { i - 2 } else { i }, o)).collect();
                let left = std::mem::take(&mut n.routes).into_iter().filter(|(i, _)| !gone.contains(i));
                n.routes = left.map(|(i, r)| (if i >= gone.end { i - 2 } else { i }, r)).collect();
            }
        }
        Ok(())
    }
}

// Copies and other kinds of nodes.
impl Doc {
    /// Only some of the nodes, with the wires between them.
    pub fn part(&self, keep: impl Fn(NodeId, &Node) -> bool) -> Self {
        let mut d = Self { viewed: None, ..self.clone() };
        d.nodes.retain(|i, n| keep(*i, n));
        let left: std::collections::BTreeSet<NodeId> = d.nodes.keys().copied().collect();
        for n in d.nodes.values_mut() {
            let n = Arc::make_mut(n);
            n.inputs.iter_mut().for_each(|i| *i = i.filter(|i| left.contains(i)));
            n.binds.retain(|b| left.contains(&b.from));
        }
        d
    }

    /// Nodes to save for other projects. Where one node outside fed several of them, a dot takes its place, so
    /// that one wire is enough later. Results that belong to one image stay behind.
    pub fn recipe(&self, ids: &[NodeId]) -> Self {
        let mut d = self.part(|i, _| ids.contains(&i));
        let mut feeds: BTreeMap<Source, Vec<(NodeId, usize)>> = BTreeMap::new();
        for id in d.nodes.keys() {
            for k in 0..self.nodes[id].inputs.len() {
                if let Some(f) = self.nodes[id].source(k).filter(|f| !ids.contains(&f.0)) {
                    feeds.entry(f).or_default().push((*id, k));
                }
            }
        }
        for n in d.nodes.values_mut() {
            let n = Arc::make_mut(n);
            n.result = None;
            if n.group.is_none() {
                n.frozen = None;
            }
        }
        for ((from, _), sockets) in feeds.into_iter().filter(|(_, s)| s.len() > 1) {
            let Some(ty) = self.nodes.get(&from).and_then(|n| n.output()) else { continue };
            // Left of all of them, at the height of the first input of the topmost one.
            let at = sockets.iter().map(|s| d.nodes[&s.0].pos).fold(Pos2::new(f32::MAX, f32::MAX), |a, p| a.min(p));
            let dot = d.add(Kind::Dot, at + vec2(-108.0, 36.0));
            for (id, k) in sockets {
                if let Ok(n) = d.node_mut(id) {
                    n.inputs[k] = Some(dot);
                    n.routes.remove(&k);
                }
            }
            if let Ok(n) = d.node_mut(dot) {
                n.follow(ty);
            }
        }
        d
    }

    /// Whether an edit works here, without making it.
    pub fn allows(&self, edit: &Edit) -> bool {
        self.clone().apply(edit).is_ok()
    }

    /// Wires up nodes that were just pasted.
    fn join(&mut self, new: &[NodeId], hook: Hook) -> Result<(), String> {
        let feeds = |id: &NodeId| new.iter().any(|n| self.nodes[n].inputs.contains(&Some(*id)));
        let ends = new.iter().copied().filter(|i| self.nodes[i].output().is_some() && !feeds(i));
        let end = ends.max_by(|a, b| self.nodes[a].pos.x.total_cmp(&self.nodes[b].pos.x));
        let (from, out) = match hook {
            Hook::Into(to, input) => {
                let from = end.ok_or("these nodes make no image")?;
                return self.apply(&Edit::Connect { from, to, input, out: 0 });
            }
            Hook::After(from) => (from, 0),
            Hook::From(from, out) => (from, out),
        };
        let gives = self.nodes.get(&from).ok_or("that node no longer exists")?.output();
        let takes = |id: &NodeId| {
            let n = &self.nodes[id];
            let ty = if n.kind == Kind::Dot { gives } else { n.sockets().first().copied() };
            n.inputs.first() == Some(&None) && gives.zip(ty).is_some_and(|(o, i)| accepts(o, i))
        };
        // The start of the main chain, or else the first node that can take it.
        let main = end.and_then(|e| self.chain(e).last().copied());
        let mut rest: Vec<NodeId> = new.to_vec();
        rest.sort_by(|a, b| self.nodes[a].pos.x.total_cmp(&self.nodes[b].pos.x));
        let start = main.into_iter().chain(rest).find(takes);
        let name = &self.nodes[&from].name;
        let to = start.ok_or_else(|| format!("nothing in it can follow {name}"))?;
        let fed: Vec<(NodeId, usize)> = (self.nodes.iter())
            .filter(|(i, _)| !new.contains(i))
            .flat_map(|(i, n)| (0..n.inputs.len()).filter(|k| n.source(*k) == Some((from, out))).map(|k| (*i, k)))
            .collect();
        self.apply(&Edit::Connect { from, to, input: 0, out })?;
        // As a new node does, the last of them takes over what the one before fed.
        let Some(end) = end.filter(|e| {
            let types = (gives, self.nodes[e].output());
            matches!(hook, Hook::After(_))
                && self.is_upstream(to, *e)
                && matches!(types, (_, Some(Ty::Image)) | (Some(Ty::Mask), Some(Ty::Mask)))
        }) else {
            return if matches!(hook, Hook::After(_)) { self.sink(new) } else { Ok(()) };
        };
        for (to, input) in fed {
            self.apply(&Edit::Connect { from: end, to, input, out: 0 })?;
        }
        if self.viewed == Some(from) {
            self.viewed = Some(end);
        }
        // Make room for them.
        let area = |d: &Self| new.iter().fold(egui::Rect::NOTHING, |r, i| r.union(d.nodes[i].area()));
        let below: Vec<NodeId> =
            self.nodes.keys().copied().filter(|i| !new.contains(i) && self.is_upstream(end, *i)).collect();
        let first = below.iter().map(|i| self.nodes[i].pos.x).fold(f32::MAX, f32::min);
        let push = ((area(self).right() + 60.0 - first) / 18.0).ceil() * 18.0;
        if push > 0.0 && first < f32::MAX {
            for i in below {
                self.node_mut(i)?.pos.x += push;
            }
        }
        self.sink(new)
    }

    /// Moves new nodes down until they lie on no others.
    fn sink(&mut self, new: &[NodeId]) -> Result<(), String> {
        let lies = |d: &Self| {
            let others = || d.nodes.iter().filter(|(i, n)| !new.contains(i) && n.kind != Kind::Frame);
            new.iter().any(|i| others().any(|(_, n)| n.area().expand(12.0).intersects(d.nodes[i].area())))
        };
        while lies(self) {
            for i in new {
                self.node_mut(*i)?.pos.y += 144.0;
            }
        }
        Ok(())
    }

    /// Returns the new nodes.
    fn paste(&mut self, from: &Doc, at: Pos2) -> Result<Vec<NodeId>, String> {
        let corner = from.nodes.values().fold(Pos2::new(f32::MAX, f32::MAX), |c, n| c.min(n.pos));
        let mut new = HashMap::new();
        for (i, n) in &from.nodes {
            let taken = self.nodes.values().any(|o| plain(&o.name) == plain(&n.name));
            let name = if n.is_numbered() { None } else { Some(self.free_name(&n.name)) };
            let id = self.add(n.kind, at + (n.pos - corner));
            let own = self.nodes[&id].name.clone();
            let name = if taken { name.unwrap_or(own) } else { n.name.clone() };
            let pos = self.nodes[&id].pos;
            self.nodes.insert(id, Arc::new(Node { name, pos, ..Node::clone(n) }));
            new.insert(*i, id);
        }
        for id in new.values() {
            let n = self.node_mut(*id)?;
            n.inputs.iter_mut().for_each(|i| *i = i.and_then(|i| new.get(&i).copied()));
            n.binds.retain_mut(|b| new.get(&b.from).map(|f| b.from = *f).is_some());
            n.outs.retain(|_, o| new.get(&o.0).map(|f| o.0 = *f).is_some());
            n.routes.retain(|_, r| new.get(&r.0).map(|f| r.0 = *f).is_some());
        }
        let mut new: Vec<NodeId> = new.into_values().collect();
        new.sort();
        Ok(new)
    }

    /// Whether a node can become one of another kind: its image must go in, and something must come out.
    pub fn can_swap(&self, id: NodeId, kind: Kind) -> bool {
        let fixed =
            |k: Kind| matches!(k, Kind::Input | Kind::Output | Kind::Frame) || k.writes() || k.class() == Class::Data;
        let Some(n) = self.nodes.get(&id).filter(|n| !fixed(n.kind) && !fixed(kind) && n.kind != kind) else {
            return false;
        };
        let ty = n.inputs.first().copied().flatten().and_then(|_| n.sockets().first().copied());
        kind != Kind::Group && ty.is_none_or(|t| kind.takes(t).is_some())
    }

    fn swap(&mut self, id: NodeId, kind: Kind) -> Result<(), String> {
        let old = self.nodes.get(&id).ok_or("that node no longer exists")?.clone();
        if !self.can_swap(id, kind) {
            return Err(format!("{} cannot become {}", old.name, kind.name()));
        }
        let mut n = Node::new(kind, old.name.clone(), old.pos);
        if old.is_numbered() {
            let taken = |s: &String| self.nodes.values().any(|n| n.name == *s);
            n.name = (1..).map(|i| format!("{} {i}", kind.name())).find(|s| !taken(s)).unwrap();
        }
        let had: Vec<(Ty, Option<Source>)> =
            old.sockets().into_iter().enumerate().map(|(k, ty)| (ty, old.source(k))).collect();
        if kind == Kind::Dot
            && let Some((ty, _)) = had.first()
        {
            n.follow(*ty);
        }
        let sockets = n.sockets();
        // The image goes where the kind takes it. The others go to the first free input of the same type.
        for (k, (ty, from)) in had.into_iter().enumerate().filter(|h| h.1.1.is_some()) {
            let main = if k == 0 { kind.takes(ty) } else { None };
            let free = |i: &usize| sockets[*i] == ty && n.inputs[*i].is_none();
            if let Some(i) = main.or_else(|| (0..sockets.len()).find(free)) {
                n.wire(i, from);
            }
        }
        let mut same = vec![];
        for i in 0..n.params.len() {
            let Some(k) = (0..old.params.len()).find(|k| old.param_name(*k) == n.param_name(i)) else { continue };
            let value = match (&old.params[k], &old.param(k).kind, &n.param(i).kind) {
                (Value::Choice(c), ParamKind::Choice(a), ParamKind::Choice(b)) => {
                    b.iter().position(|o| *o == a[*c]).map(Value::Choice)
                }
                (v, _, _) => Some(v.clone()).filter(|v| n.param(i).check(v).is_ok()),
            };
            if let Some(v) = value {
                n.params[i] = v;
                same.push((k, i));
            }
        }
        if old.kind.has_strip() && kind.has_strip() {
            n.mix = old.mix;
            same.push((MIX, MIX));
        }
        n.bypass = old.bypass && n.can_bypass();
        (n.small, n.routes) = (old.small && kind != Kind::Dot, old.routes.clone());
        self.nodes.insert(id, Arc::new(n));
        for b in &old.binds {
            if let Some((_, param)) = same.iter().find(|s| s.0 == b.param) {
                let _ = self.bind(id, Bind { param: *param, ..*b }); // what does not fit is left out
            }
        }
        self.drop_misfits();
        Ok(())
    }

    /// Forgets the outputs and the turns of wires that are gone. A node that became another kind may have fewer
    /// outputs: its wires come from the first one then.
    fn settle_routes(&mut self) {
        let many: HashMap<NodeId, usize> = self.nodes.iter().map(|(i, n)| (*i, n.outputs().len())).collect();
        for n in self.nodes.values_mut().filter(|n| !n.outs.is_empty()) {
            let there = |n: &Node, i: &usize, o: &Source| {
                n.inputs.get(*i) == Some(&Some(o.0)) && many.get(&o.0).is_some_and(|c| o.1 < *c)
            };
            if !n.outs.iter().all(|(i, o)| there(n, i, o)) {
                let n = Arc::make_mut(n);
                let mut outs = std::mem::take(&mut n.outs);
                outs.retain(|i, o| there(n, i, o));
                n.outs = outs;
            }
        }
        for n in self.nodes.values_mut() {
            let there = |n: &Node, i: &usize, r: &Route| n.inputs.get(*i) == Some(&Some(r.0));
            if !n.routes.iter().all(|(i, r)| there(n, i, r)) {
                let n = Arc::make_mut(n);
                let mut routes = std::mem::take(&mut n.routes);
                routes.retain(|i, r| there(n, i, r));
                n.routes = routes;
            }
        }
    }

    /// Deletes nodes, and the dots that only served them.
    fn delete(&mut self, ids: &[NodeId]) -> Result<(), String> {
        let dots = self.their_dots(ids);
        ids.iter().chain(&dots).try_for_each(|id| self.take_out(*id))
    }

    /// The dots on the wires of nodes, as they are before these go: a dot that only leads to them, and one that
    /// only leads on from them to one place, with the dots before and after those. Deleting a dot takes no other.
    fn their_dots(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let mut gone: BTreeSet<NodeId> =
            ids.iter().copied().filter(|i| self.nodes.get(i).is_some_and(|n| n.kind != Kind::Dot)).collect();
        let mut dots = vec![];
        loop {
            let users = |id: NodeId| self.nodes.iter().filter(move |(_, n)| n.inputs.contains(&Some(id)));
            let serves = |(id, n): (&NodeId, &Arc<Node>)| {
                let (all, count) = (users(*id).all(|(u, _)| gone.contains(u)), users(*id).count());
                let after = n.inputs.first().copied().flatten().is_some_and(|i| gone.contains(&i));
                n.kind == Kind::Dot && !gone.contains(id) && (count > 0 && all || after && count <= 1)
            };
            let Some((id, _)) = self.nodes.iter().find(|n| serves(*n)) else { return dots };
            gone.insert(*id);
            dots.push(*id);
        }
    }

    /// Nodes fed by a deleted one take its first input, so a chain stays connected.
    fn take_out(&mut self, id: NodeId) -> Result<(), String> {
        let gone = self.nodes.remove(&id).ok_or("that node no longer exists")?;
        let source = gone.source(0);
        let heir = source.map(|s| s.0);
        let fed: Vec<NodeId> =
            self.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(id))).map(|(i, _)| *i).collect();
        let gives = heir.and_then(|h| self.nodes.get(&h)).and_then(|n| n.output());
        for i in fed {
            let n = self.node_mut(i)?;
            let sockets = n.sockets();
            // The step before is another one, which may be there already.
            let source = source.filter(|_| n.kind != Kind::Reel || gone.kind == Kind::Dot);
            for (k, ty) in sockets.into_iter().enumerate().take(n.inputs.len()) {
                if n.inputs[k] == Some(id) {
                    n.wire(k, source.filter(|_| gives.is_some_and(|o| accepts(o, ty))));
                }
            }
        }
        if self.viewed == Some(id) {
            self.viewed = heir;
        }
        Ok(())
    }

    /// See [`Node::grow`].
    fn settle_ends(&mut self) {
        for n in self.nodes.values_mut().filter(|n| n.kind.spec().grows > 0) {
            let mut now = Node::clone(n);
            now.grow();
            if now.inputs.len() != n.inputs.len() {
                *n = Arc::new(now);
            }
        }
    }

    /// Dots carry whatever they are wired to.
    fn settle_dots(&mut self) {
        let mut any = false;
        loop {
            let wrong = self.nodes.iter().filter(|(_, n)| n.kind == Kind::Dot).find_map(|(i, n)| {
                let ty = self.nodes.get(&n.inputs[0]?)?.output()?;
                (n.output() != Some(ty)).then_some((*i, ty))
            });
            let Some((id, ty)) = wrong else { break };
            self.node_mut(id).expect("just found").follow(ty);
            any = true;
        }
        if any {
            self.drop_misfits();
        }
    }
}

/// Whether a new node can stand in for the one before it. A mask or a list of stars cannot stand in for an
/// image, so then the old wires stay.
fn stands_in(kind: Kind, from: &Node) -> bool {
    let out = Node::new(kind, String::new(), Pos2::ZERO).output();
    matches!((from.output(), out), (_, Some(Ty::Image)) | (Some(Ty::Mask), Some(Ty::Mask)))
}

/// Follows freeze, bypass and Write to the node whose pixels are really wanted. For a baked node that is
/// the one that reads its file. `None` when an input on the way is not connected.
pub fn resolve(doc: &Doc, id: NodeId) -> Option<(&Doc, NodeId, &Node)> {
    follow(doc, id, true)
}

/// The same, but goes on to the operations that a baked node was made with: for what an image is, not for
/// its pixels.
pub fn origin(doc: &Doc, id: NodeId) -> Option<(&Doc, NodeId, &Node)> {
    follow(doc, id, false)
}

fn follow(mut doc: &Doc, mut id: NodeId, stored: bool) -> Option<(&Doc, NodeId, &Node)> {
    loop {
        let n = doc.nodes.get(&id)?;
        // A merged node can be switched off; other frozen nodes wait until they are unfrozen.
        if let Some(then) = n.frozen.as_ref().filter(|_| n.group.is_none() || !n.bypass) {
            (doc, id) = match then.pixels.get().filter(|_| stored) {
                Some(d) => (d, *d.nodes.keys().next()?),
                None => (&*then.doc, then.id),
            };
        } else if n.kind == Kind::Switch && !n.bypass {
            id = (*n.inputs.get(n.choice(0))?)?;
        } else if n.bypass && !n.is_layer()
            || n.kind.writes()
            || matches!(n.kind, Kind::Input | Kind::Output | Kind::Dot)
        {
            id = (*n.inputs.first()?)?;
        } else {
            return Some((doc, id, n));
        }
    }
}

/// The file that a Write node makes, if there is no such file yet. `None` without a folder. The whole path
/// of a file does in place of the folder. Without a name the file is called after the image.
pub fn target(doc: &Doc, id: NodeId) -> Option<PathBuf> {
    let n = doc.nodes.get(&id)?;
    let folder = n.path();
    if folder.as_os_str().is_empty() || is_image(folder) {
        let fits = |f: PathBuf| match Format::of(&f) {
            Some(now) if now == n.format() => f,
            _ => f.with_extension(n.format().ending()),
        };
        return Some(folder.to_path_buf()).filter(|f| !f.as_os_str().is_empty()).map(fits);
    }
    let mut name = match &n.params[1] {
        Value::Expr(s) if !s.trim().is_empty() => s.trim().to_owned(),
        _ => default_name(doc, id),
    };
    let format = n.format();
    if Format::of(Path::new(&name)) != Some(format) {
        // Another ending of an image gives way, and anything else with a dot is part of the name.
        if is_image(Path::new(&name)) {
            name.truncate(name.rfind('.').unwrap_or(name.len()));
        }
        name = format!("{name}.{}", format.ending());
    }
    Some(folder.components().collect::<PathBuf>().join(name))
}

/// The file whose metadata an exported one gets, which is that nearest to the node, and whether something on
/// the way moves the pixels.
pub fn heritage(doc: &Doc, id: NodeId) -> (Option<PathBuf>, bool) {
    let from = sources(doc, id).into_iter().next();
    let (mut seen, mut todo, mut moved) = (std::collections::HashSet::new(), vec![(doc, id)], false);
    while let Some((doc, id)) = todo.pop() {
        let Some((doc, id, n)) = follow(doc, id, false) else { continue };
        if seen.insert((std::ptr::from_ref(doc), id)) {
            moved |= matches!(n.kind.spec().work, crate::application::spec::Work::Geometry(_));
            todo.extend(n.inputs.iter().flatten().map(|i| (doc, *i)));
        }
    }
    (from, moved)
}

/// What a file is called when nobody names it: `m42_edit` for a graph that reads `m42.fits`.
pub fn default_name(doc: &Doc, id: NodeId) -> String {
    let from = sources(doc, id).into_iter().find_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()));
    format!("{}_edit", from.unwrap_or("image".into()))
}

/// Whether the image of a node is linear, as it came from the camera, or was stretched to look right.
/// `file` says it for a Read File node. `None` when nobody knows.
pub fn is_linear(doc: &Doc, id: NodeId, file: &dyn Fn(&Node) -> Option<bool>) -> Option<bool> {
    let (mut doc, mut id) = (doc, id);
    loop {
        let (d, _, n) = origin(doc, id)?;
        match n.kind {
            k if k.reads() => return file(n),
            k if k.group() == "STRETCH" => return Some(false),
            _ => (doc, id) = (d, n.inputs.first().copied().flatten()?),
        }
    }
}

/// Files that the image of a node was made from.
pub fn sources(doc: &Doc, id: NodeId) -> Vec<PathBuf> {
    files(doc, id, false)
}

/// Files that must be read to show a node: for a baked one, the one with its pixels.
pub fn loads(doc: &Doc, id: NodeId) -> Vec<PathBuf> {
    files(doc, id, true)
}

fn files(doc: &Doc, id: NodeId, stored: bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for n in reads(doc, id, stored) {
        if !out.iter().any(|p| p == n.path()) {
            out.push(n.path().to_path_buf());
        }
    }
    out
}

/// The nodes that read the files a node's image is made from, the nearest first.
fn reads(doc: &Doc, id: NodeId, stored: bool) -> Vec<&Node> {
    let (mut out, mut seen, mut todo) = (vec![], std::collections::HashSet::new(), vec![(doc, id)]);
    while let Some((doc, id)) = todo.pop() {
        let Some((doc, id, n)) = follow(doc, id, stored) else { continue };
        if !seen.insert((std::ptr::from_ref(doc), id)) {
            continue;
        }
        if n.kind.reads() {
            out.push(n);
        }
        todo.extend(n.inputs.iter().flatten().map(|i| (doc, *i)));
    }
    out
}

/// The Read Sequence nodes of a flat graph that a node's image is made from. An error if a node on the way
/// holds finished pixels of one of the images, as those would be in the result of every other image, too.
pub fn sequences(doc: &Doc, id: NodeId) -> Result<Vec<NodeId>, String> {
    let (mut out, mut seen, mut todo) = (vec![], std::collections::HashSet::new(), vec![id]);
    while let Some(id) = todo.pop() {
        let Some(n) = doc.nodes.get(&id).filter(|_| seen.insert(id)) else { continue };
        let ways: Vec<NodeId> = if n.frozen.is_some() && (n.group.is_none() || !n.bypass) {
            if reads(doc, id, false).iter().any(|n| n.kind == Kind::Sequence) {
                return Err(format!("{} holds the result of one image, so it cannot be in the others", n.name));
            }
            vec![]
        } else if n.kind == Kind::Switch && !n.bypass {
            n.inputs.get(n.choice(0)).copied().flatten().into_iter().collect()
        } else if n.bypass || n.kind.writes() || matches!(n.kind, Kind::Input | Kind::Output | Kind::Dot) {
            n.inputs.first().copied().flatten().into_iter().collect()
        } else {
            n.inputs.iter().flatten().copied().collect()
        };
        if n.kind == Kind::Sequence {
            out.push(id);
        } else if n.kind == Kind::StarNet && !n.bypass && ways.iter().any(|i| sequences(doc, *i) != Ok(vec![])) {
            return Err(format!("{} runs for one image at a time", n.name));
        }
        todo.extend(ways);
    }
    out.sort();
    Ok(out)
}

/// How many channels each node's image will have, without cooking it. Where that is not known, nothing.
pub struct Channels<'a> {
    memo: HashMap<(*const Doc, NodeId), Option<u32>>,
    /// The channels of a file, when its header was read.
    file: &'a dyn Fn(&Path) -> Option<u32>,
}

impl<'a> Channels<'a> {
    pub fn new(file: &'a dyn Fn(&Path) -> Option<u32>) -> Self {
        Self { memo: HashMap::new(), file }
    }

    pub fn of(&mut self, doc: &Doc, id: NodeId) -> Option<u32> {
        let (doc, id, n) = origin(doc, id)?;
        let at = (std::ptr::from_ref(doc), id);
        if let Some(c) = self.memo.get(&at) {
            return *c;
        }
        let first = n.inputs.first().copied().flatten().and_then(|i| self.of(doc, i));
        // The most that image inputs have. A missing one does not count.
        let mut most = |used: &dyn Fn(usize) -> bool| {
            let images = n.sockets().into_iter().zip(&n.inputs).enumerate();
            let all = images.filter_map(|(k, (ty, i))| i.filter(|_| ty == Ty::Image && (k == 0 || used(k))));
            all.map(|i| self.of(doc, i)).try_fold(0, |a, c| Some(a.max(c?))).filter(|c| *c > 0)
        };
        let c = match (n.output(), n.kind.spec().work) {
            (Some(Ty::Mask), _) => Some(1),
            (Some(Ty::Image), Work::Read) => (self.file)(n.path()),
            (Some(Ty::Image), Work::Math) => {
                Program::parse(n.expr()).ok().and_then(|p| Some(p.channels(most(&|k| k > 1 && p.uses(k - 1))?)))
            }
            (Some(Ty::Image), _) => match n.kind.spec().channels {
                crate::application::spec::Channels::Same => first,
                crate::application::spec::Channels::One => Some(1),
                crate::application::spec::Channels::Three => Some(3),
                crate::application::spec::Channels::Count(f) => match [1, 3].map(|c| f(n, c)) {
                    [a, b] if a == b => Some(a),
                    _ => first.map(|c| f(n, c)),
                },
                crate::application::spec::Channels::Most => most(&|_| true),
            },
            _ => None,
        };
        self.memo.insert(at, c);
        c
    }
}

/// How many bits a depth has.
pub fn bits(depth: &str) -> u32 {
    match depth {
        "8" => 8,
        "16" | "16F" => 16,
        "" => u32::MAX,
        _ => 32, // 64-bit files are float32 from the start
    }
}

/// Bit depth of an exported file, before its format has a say, when the image came from files of this one.
pub fn written(source: Option<&'static str>) -> &'static str {
    source.filter(|d| matches!(*d, "8" | "16")).unwrap_or("32F")
}

/// The bit depth of the files that an image was made from. Nodes compute in 32-bit float whatever this is.
/// Only a node whose job it is changes it, and a StarNet result in a file with 16 bits, which older versions make.
/// Where depths meet, the highest counts.
pub struct Depths<'a> {
    /// For a file to write: what came through such a file still gets the depth of its source, as its values are no
    /// longer those of its 16 bits. In a linear image they would be too coarse at the dark end.
    write: bool,
    memo: HashMap<(*const Doc, NodeId), Option<&'static str>>,
    file: &'a dyn Fn(&Path) -> Option<&'static str>,
}

impl<'a> Depths<'a> {
    pub fn new(file: &'a dyn Fn(&Path) -> Option<&'static str>) -> Self {
        Self { write: false, memo: HashMap::new(), file }
    }

    pub fn to_write(file: &'a dyn Fn(&Path) -> Option<&'static str>) -> Self {
        Self { write: true, ..Self::new(file) }
    }

    pub fn of(&mut self, doc: &Doc, id: NodeId) -> Option<&'static str> {
        let (doc, id, n) = origin(doc, id)?;
        let at = (std::ptr::from_ref(doc), id);
        if let Some(d) = self.memo.get(&at) {
            return *d;
        }
        let d = if n.kind.reads() {
            (self.file)(n.path())
        } else {
            let images = n.sockets().into_iter().zip(&n.inputs).filter(|(ty, _)| *ty == Ty::Image);
            let images: Vec<_> = images.filter_map(|(_, i)| *i).collect();
            // A mask made from an image has no image input. Then its masks count.
            let from = if images.is_empty() { n.inputs.iter().flatten().copied().collect() } else { images };
            from.into_iter().filter_map(|i| self.of(doc, i)).max_by_key(|d| bits(d))
        };
        let d = match n.kind {
            Kind::BitDepth => Some(["8", "16", "32F"][n.choice(0)]),
            Kind::StarNet if !self.write => {
                let result = n.result.as_ref().and_then(|r| (self.file)(&r.path));
                d.into_iter().chain(result).min_by_key(|d| bits(d))
            }
            _ => d,
        };
        self.memo.insert(at, d);
        d
    }
}

/// Cache keys: a hash of everything that decides a node's pixels, and nothing else.
pub struct Keys<'a> {
    memo: HashMap<(*const Doc, NodeId), u64>,
    /// Identifies a file's current content, for example from its size and time.
    stat: &'a dyn Fn(&Path) -> u64,
    /// A baked node counts as its file, not as what it was made from.
    stored: bool,
}

impl<'a> Keys<'a> {
    pub fn new(stat: &'a dyn Fn(&Path) -> u64) -> Self {
        Self { memo: HashMap::new(), stat, stored: true }
    }

    /// Key that ignores file contents, so it never touches the disk. It also stays the same when the
    /// pixels of a baked node get their file.
    pub fn of(doc: &Doc, id: NodeId) -> u64 {
        Keys { stored: false, ..Keys::new(&|_| 0) }.key(doc, id)
    }

    pub fn key(&mut self, doc: &Doc, id: NodeId) -> u64 {
        let Some((doc, id, n)) = follow(doc, id, self.stored) else { return 0 };
        if let Some(k) = self.memo.get(&(std::ptr::from_ref(doc), id)) {
            return *k;
        }
        let mut h = DefaultHasher::new();
        // Only the file of a node that reads one makes a difference.
        let (kind, count) = if n.kind.reads() { (Kind::Read, 1) } else { (n.kind, n.params.len()) };
        kind.hash(&mut h);
        n.bayer().hash(&mut h);
        n.raw_colors().hash(&mut h);
        for p in &n.params[..count] {
            match p {
                Value::Float(v) => v.to_bits().hash(&mut h),
                Value::Choice(v) => v.hash(&mut h),
                Value::Path(p) => (p, (self.stat)(p)).hash(&mut h),
                Value::Expr(s) => s.hash(&mut h),
                Value::Curve(c) => c.iter().flatten().for_each(|v| v.to_bits().hash(&mut h)),
            }
        }
        n.mix.to_bits().hash(&mut h);
        if let Some(c) = n.lent.filter(|_| n.output() == Some(Ty::Image)) {
            ("lent", c).hash(&mut h);
        }
        if n.bypass {
            "empty".hash(&mut h);
        }
        if let Some(r) = &n.result {
            (&r.path, (self.stat)(&r.path)).hash(&mut h);
        }
        for (k, i) in n.inputs.iter().enumerate() {
            i.map(|i| self.key(doc, i)).hash(&mut h);
            // Never in a flat graph.
            Some(n.out_of(k)).filter(|o| *o > 0).iter().for_each(|o| o.hash(&mut h));
        }
        let k = h.finish();
        self.memo.insert((std::ptr::from_ref(doc), id), k);
        k
    }
}

/// A node before and after. `None` where it does not exist.
type Change = (NodeId, Option<Arc<Node>>, Option<Arc<Node>>);

/// What one command changed: each touched node before and after.
struct Patch {
    nodes: Vec<Change>,
    viewed: [Option<NodeId>; 2],
}

impl Patch {
    fn between(a: &Doc, b: &Doc) -> Self {
        let ids: std::collections::BTreeSet<_> = a.nodes.keys().chain(b.nodes.keys()).collect();
        let nodes = ids
            .into_iter()
            .map(|i| (*i, a.nodes.get(i).cloned(), b.nodes.get(i).cloned()))
            .filter(|(_, x, y)| match (x, y) {
                (Some(x), Some(y)) => !Arc::ptr_eq(x, y) && x != y,
                _ => true,
            })
            .collect();
        Self { nodes, viewed: [a.viewed, b.viewed] }
    }

    fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.viewed[0] == self.viewed[1]
    }

    /// Adds what happened next. Only the final states change. A node may also change for the first time now.
    fn extend(&mut self, next: Self) {
        for new in next.nodes {
            match self.nodes.iter_mut().find(|n| n.0 == new.0) {
                Some(old) => old.2 = new.2,
                None => self.nodes.push(new),
            }
        }
        self.viewed[1] = next.viewed[1];
    }

    fn apply(&self, doc: &mut Doc, forward: bool) {
        for (id, before, after) in &self.nodes {
            match if forward { after } else { before } {
                Some(n) => doc.nodes.insert(*id, n.clone()),
                None => doc.nodes.remove(id),
            };
        }
        // Looking around is no step, so it only goes back where a step changed it.
        let gone = doc.viewed.is_some_and(|v| !doc.nodes.contains_key(&v));
        if self.viewed[0] != self.viewed[1] || gone {
            doc.viewed = self.viewed[forward as usize];
        }
    }
}

struct Step {
    /// The level it happened at.
    path: Vec<NodeId>,
    edit: Edit,
    text: String,
    patch: Patch,
}

/// Runs graph commands and records how to undo them.
#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// A mouse gesture is in progress, so repeated edits of one value join into one step.
    joining: bool,
}

pub enum Ran {
    New(String),
    /// Continued the previous step; the text replaces it.
    Joined(String),
    Nothing,
}

impl History {
    /// Runs a command in the main graph.
    #[cfg(test)]
    pub fn run(&mut self, doc: &mut Doc, edit: Edit) -> Result<Ran, String> {
        self.run_at(doc, &[], edit)
    }

    /// Runs a command at some level of the graph. The node numbers in it are those of that level.
    pub fn run_at(&mut self, doc: &mut Doc, path: &[NodeId], mut edit: Edit) -> Result<Ran, String> {
        match (&edit, path) {
            (
                Edit::Add { kind: Kind::Write, .. }
                | Edit::Insert { kind: Kind::Write, .. }
                | Edit::Place { kind: Kind::Write, .. },
                [_, ..],
            ) => {
                return Err("WRITE belongs in the main graph; press U to go there".into());
            }
            (
                Edit::Add { kind: Kind::Input, .. }
                | Edit::Insert { kind: Kind::Input, .. }
                | Edit::Place { kind: Kind::Input, .. }
                | Edit::Add { kind: Kind::Output, .. }
                | Edit::Insert { kind: Kind::Output, .. }
                | Edit::Place { kind: Kind::Output, .. }
                | Edit::Output(_),
                [],
            ) => {
                return Err("only a subgraph has inputs and an output; open one with I".into());
            }
            (Edit::Paste { from, .. }, _) => {
                let level = doc.level(path);
                let ends = level.is_some_and(|d| d.nodes.values().any(|n| n.kind == Kind::Output));
                let fits = |n: &Node| match n.kind {
                    Kind::Write => path.is_empty(),
                    Kind::Input => !path.is_empty(),
                    Kind::Output => !path.is_empty() && !ends,
                    _ => true,
                };
                let some = from.part(|_, n| fits(n));
                if some.nodes.is_empty() {
                    return Err("nothing of that can go into this graph".into());
                }
                let Edit::Paste { from, .. } = &mut edit else { unreachable!() };
                *from = Arc::new(some);
            }
            (Edit::Import(_, None) | Edit::Sequence(_, None), [_, ..]) => {
                return Err("images are imported into the main graph".into());
            }
            _ => {}
        }
        let gone = || "that subgraph no longer exists".to_owned();
        if let Edit::Result { id, key: key @ None, .. } = &mut edit {
            let (flat, places) = doc.opened(path).flat();
            *key = places.at.get(&[path, &[*id]].concat()).map(|i| flat.starnet_key(*i));
        }
        let before = doc.level(path).ok_or_else(gone)?.clone();
        let mut level = before.clone();
        level.apply(&edit)?;
        level.drive();
        level.settle_dots();
        level.settle_ends();
        level.settle_routes();
        if level.nodes.values().filter(|n| n.kind == Kind::Output).count() > 1 {
            return Err("this subgraph has an OUTPUT already".into());
        }
        // Viewing the output means to follow it.
        if matches!(edit, Edit::View(v) if doc.group_at(path).is_some_and(|g| g.out == v)) {
            level.viewed = None;
        }
        let keep = match &edit {
            Edit::Merge { bake: true, .. } => level.last_added(),
            Edit::Freeze(id) | Edit::Rerun(id) => Some(*id).filter(|i| level.nodes[i].frozen.is_some()),
            _ => None,
        };
        let mut next = doc.clone();
        next.put(path, level, if let Edit::Output(id) = edit { Some(id) } else { None })?;
        // A snapshot needs what comes in from outside, too.
        if let Some(id) = keep.filter(|_| !path.is_empty()) {
            let now = next.snapshot(path, id)?;
            let mut level = next.level(path).ok_or_else(gone)?.clone();
            level.node_mut(id)?.frozen = Some(now);
            next.put(path, level, None)?;
        }
        let patch = Patch::between(doc, &next);
        if patch.is_empty() {
            return Ok(Ran::Nothing);
        }
        let text = edit.text(&before);
        *doc = next;
        self.redo.clear();
        let key = edit.gesture_key();
        // A wire that became straight as a node was moved is a part of that move.
        let straight = matches!(&edit, Edit::Route { turns, .. } if turns.is_empty());
        let moved = |e: &Edit| straight && matches!(e, Edit::Move { .. } | Edit::Shift { .. });
        let joins = |e: &Edit| key.is_some() && e.gesture_key() == key || moved(e);
        if self.joining
            && let Some(last) = self.undo.last_mut().filter(|s| s.path == path && joins(&s.edit))
        {
            last.patch.extend(patch);
            if moved(&last.edit) {
                return Ok(Ran::Joined(last.text.clone()));
            }
            let edit = match (&last.edit, edit) {
                (Edit::Shift { by: before, .. }, Edit::Shift { ids, by }) => Edit::Shift { ids, by: *before + by },
                (_, e) => e,
            };
            let text = edit.text(&before);
            (last.edit, last.text) = (edit, text.clone());
            let same = |c: &Change| c.1 == c.2;
            if last.patch.nodes.iter().all(same) && last.patch.viewed[0] == last.patch.viewed[1] {
                // Back where it started, so there is nothing to undo.
                self.undo.pop();
                self.joining = false;
            }
            return Ok(Ran::Joined(text));
        }
        self.undo.push(Step { path: path.to_vec(), edit, text: text.clone(), patch });
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.joining = true;
        Ok(Ran::New(text))
    }

    /// Puts another image of a sequence in sight without a step to undo.
    pub fn turn(&self, doc: &mut Doc, path: &[NodeId], id: NodeId, file: PathBuf) -> Result<(), String> {
        let mut level = doc.level(path).ok_or("that subgraph no longer exists")?.clone();
        level.apply(&Edit::Set { id, param: 0, value: Value::Path(file) })?;
        let mut next = doc.clone();
        next.put(path, level, None)?;
        *doc = next;
        Ok(())
    }

    /// Views a node without a step to undo.
    pub fn look(&self, doc: &mut Doc, path: &[NodeId], id: NodeId) {
        let Some(mut level) = doc.level(path).cloned() else { return };
        if level.apply(&Edit::View(id)).is_err() {
            return;
        }
        if doc.group_at(path).is_some_and(|g| g.out == id) {
            level.viewed = None;
        }
        let mut next = doc.clone();
        if next.put(path, level, None).is_ok() {
            *doc = next;
        }
    }

    /// Views a node as a part of the last step.
    pub fn view_too(&mut self, doc: &mut Doc, path: &[NodeId], id: NodeId) {
        self.joining = false;
        if let Ok(Ran::New(_)) = self.run_at(doc, path, Edit::View(id))
            && self.undo.len() > 1
            && let Some(view) = self.undo.pop()
            && let Some(last) = self.undo.last_mut()
        {
            last.patch.extend(view.patch);
        }
        self.joining = false;
    }

    /// Call when the mouse is up: the next edit starts a new undo step.
    pub fn end_gesture(&mut self) {
        self.joining = false;
    }

    /// Returns the text of the command that was undone, and the level it was made at.
    pub fn undo(&mut self, doc: &mut Doc) -> Option<(String, Vec<NodeId>)> {
        let s = self.undo.pop()?;
        s.patch.apply(doc, false);
        self.joining = false;
        let done = (s.text.clone(), s.path.clone());
        self.redo.push(s);
        Some(done)
    }

    pub fn redo(&mut self, doc: &mut Doc) -> Option<(String, Vec<NodeId>)> {
        let s = self.redo.pop()?;
        s.patch.apply(doc, true);
        self.joining = false;
        let done = (s.text.clone(), s.path.clone());
        self.undo.push(s);
        Some(done)
    }

    pub fn can(&self) -> [bool; 2] {
        [!self.undo.is_empty(), !self.redo.is_empty()]
    }
}

/// A wire leaves and arrives sideways, so it turns an odd number of times, or never.
pub fn check_turns(turns: &[f32]) -> Result<(), String> {
    let fits = turns.is_empty() || turns.len() % 2 == 1 && turns.len() < 64;
    let near = turns.iter().all(|v| v.abs() < 1e6);
    if fits && near { Ok(()) } else { Err("a wire turns at x, y, x and so on, ending with an x".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(d: &mut Doc, h: &mut History, e: Edit) {
        h.end_gesture();
        assert!(!matches!(h.run(d, e.clone()).unwrap(), Ran::Nothing), "{e:?} changed nothing");
    }

    #[test]
    fn a_node_dropped_on_a_wire_goes_into_it() {
        let (mut d, mut h) = (Doc::blank(), History::default());
        let (read, write) = (0, 1);
        run(
            &mut d,
            &mut h,
            Edit::PlaceOn { kind: Kind::Blur, pos: pos2(200.0, 80.0), from: read, to: write, input: 0 },
        );
        let blur = d.last_added().unwrap();
        assert_eq!((d.nodes[&blur].inputs[0], d.nodes[&write].inputs[0]), (Some(read), Some(blur)));
        run(&mut d, &mut h, Edit::Add { kind: Kind::Invert, pos: pos2(300.0, 80.0) });
        let inv = d.last_added().unwrap();
        run(&mut d, &mut h, Edit::Splice { id: inv, from: blur, to: write, input: 0 });
        assert_eq!((d.nodes[&inv].inputs[0], d.nodes[&write].inputs[0]), (Some(blur), Some(inv)));
        // One step each to undo.
        h.undo(&mut d);
        assert_eq!(d.nodes[&write].inputs[0], Some(blur));
        let gone = h.run(&mut d, Edit::Splice { id: inv, from: read, to: write, input: 0 });
        assert!(gone.err().unwrap().contains("no longer"));
        let stars = d.add(Kind::Stars, pos2(0.0, 0.0));
        assert!(
            h.run(&mut d, Edit::Splice { id: stars, from: blur, to: write, input: 0 }).is_err(),
            "stars are no image"
        );
        assert_eq!(d.nodes[&write].inputs[0], Some(blur), "nothing changed");
    }

    #[test]
    fn every_command_undoes_and_redoes_exactly() {
        let edits = [
            Edit::Add { kind: Kind::Blur, pos: pos2(5.0, 6.0) },
            Edit::Connect { from: 2, to: 6, input: 1, out: 0 },
            Edit::Move { id: 6, pos: pos2(50.0, 60.0) },
            Edit::Set { id: 1, param: 0, value: Value::Float(1.5) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [0.5, 0.7], [1.0, 1.0]]) },
            Edit::Mix { id: 3, value: 0.4 },
            Edit::SetAll { id: 1, values: vec![(1, 0.1), (2, 2.0)] },
            Edit::Bypass(2),
            Edit::Freeze(3),
            Edit::AddRow(4),
            Edit::Connect { from: 1, to: 4, input: 3, out: 0 },
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::Duplicate(1),
            Edit::Disconnect { to: 5, input: 0 },
            Edit::View(6),
            Edit::Delete(6),
            Edit::Insert { kind: Kind::Math, after: 1 },
            Edit::Insert { kind: Kind::Write, after: 0 },
            Edit::Delete(2),
            Edit::Shift { ids: vec![1, 3], by: vec2(30.0, -20.0) },
            Edit::Merge { ids: vec![1, 8], bake: true },
            Edit::Set { id: 0, param: 0, value: Value::Path("y.tif".into()) },
            Edit::Rerun(10),
            Edit::Thaw(10),
            Edit::Unpack(10),
            Edit::Insert { kind: Kind::StarNet, after: 11 },
            Edit::Result { id: 13, path: "x.tif".into(), key: Some(7) },
            Edit::Unpack(13),
            Edit::Insert { kind: Kind::Stars, after: 0 },
            Edit::Insert { kind: Kind::StarMask, after: 14 },
            Edit::DeleteAll(vec![14, 0]),
            Edit::Stretch { after: 11, mtf: [0.01, 0.2, 0.9] },
        ];
        let (mut d, mut h) = (Doc::starter(), History::default());
        let mut states = vec![d.clone()];
        for e in &edits {
            run(&mut d, &mut h, e.clone());
            states.push(d.clone());
        }
        let same = |a: &Doc, b: &Doc| a.nodes == b.nodes && a.viewed == b.viewed;
        for (s, e) in states.iter().zip(&edits).rev() {
            h.undo(&mut d).unwrap();
            assert!(same(&d, s), "undo of {e:?}");
        }
        assert!(h.undo(&mut d).is_none());
        for (s, e) in states[1..].iter().zip(&edits) {
            h.redo(&mut d).unwrap();
            assert!(same(&d, s), "redo of {e:?}");
        }
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for i in 1..50 {
            h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(i as f32 * 0.1) }).unwrap();
        }
        h.end_gesture();
        h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(-3.0) }).unwrap();
        h.undo(&mut d);
        assert_eq!(d.nodes[&1].float(0), 4.9);
        h.undo(&mut d);
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn a_node_is_viewed_or_bypassed_but_not_both() {
        let mut d = Doc::starter();
        let mut run = |e: Edit| (d.apply(&e), d.viewed, d.nodes[&1].bypass, d.nodes[&2].bypass);
        run(Edit::View(2)).0.unwrap();
        assert_eq!(run(Edit::Bypass(2)).1, Some(1), "the view goes to what shows now");
        assert_eq!(run(Edit::Bypass(2)).1, Some(2), "and comes back");
        run(Edit::Bypass(1)).0.unwrap();
        assert_eq!(run(Edit::Bypass(2)).1, Some(0), "past other bypassed nodes");
        let (_, viewed, first, second) = run(Edit::View(1));
        assert_eq!((viewed, first, second), (Some(1), false, true), "a viewed node is on");
    }

    #[test]
    fn a_bypass_gives_back_only_the_view_that_it_took() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let mut run = |e: Edit| {
            h.run(&mut d, e).unwrap();
            d.viewed
        };
        run(Edit::View(1));
        assert_eq!([run(Edit::Bypass(2)), run(Edit::Bypass(2))], [Some(1); 2], "it was not viewed before");
        run(Edit::View(2));
        assert_eq!([run(Edit::Bypass(2)), run(Edit::Bypass(2))], [Some(1), Some(2)]);
        // Somebody chose to look at the other one meanwhile.
        run(Edit::Bypass(2));
        run(Edit::View(0));
        assert_eq!([run(Edit::View(1)), run(Edit::Bypass(2))], [Some(1); 2]);
    }

    #[test]
    fn copies_keep_the_wires_between_them() {
        use crate::application::graph::project::{copy, read_copy};
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Rename { id: 2, name: "Contrast".into() }).unwrap();
        h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(1.5) }).unwrap();
        let float = h.run(&mut d, Edit::Add { kind: Kind::Float, pos: Pos2::ZERO }).map(|_| d.last_added().unwrap());
        h.run(&mut d, Edit::Bind { from: float.unwrap(), part: 0, to: 1, param: 0 }).unwrap();
        let text = copy(&d, &[1, 2, 3, 5]);
        let from = Arc::new(read_copy(&text).unwrap().unwrap());
        assert!(read_copy("hello").is_none() && read_copy("node-editor project 6\nnonsense").unwrap().is_err());
        let before = d.clone();
        h.run(&mut d, Edit::Paste { from: from.clone(), at: pos2(0.0, 900.0), hook: None }).unwrap();
        let new: Vec<_> = d.nodes.iter().filter(|(i, _)| !before.nodes.contains_key(i)).collect();
        let names: Vec<_> = new.iter().map(|(_, n)| n.name.as_str()).collect();
        assert_eq!(names, ["EXPOSURE 2", "Contrast 2", "GAUSS BLUR 2", "WRITE 2"]);
        let [a, b, c, w] = new[..] else { panic!() };
        // What came from nodes that were not copied is open.
        assert_eq!([a, b, c, w].map(|n| n.1.inputs[0]), [None, Some(*a.0), Some(*b.0), None]);
        assert!(a.1.float(0) == 1.5 && a.1.binds.is_empty());
        assert_eq!((a.1.pos, b.1.pos - a.1.pos), (pos2(0.0, 900.0), vec2(360.0, 0.0)));
        h.undo(&mut d);
        assert_eq!(d, before);
        // A subgraph has no Write node.
        h.run(&mut d, Edit::Merge { ids: vec![3], bake: false }).unwrap();
        let g = d.last_added().unwrap();
        h.run_at(&mut d, &[g], Edit::Paste { from: from.clone(), at: Pos2::ZERO, hook: None }).unwrap();
        assert!(d.level(&[g]).unwrap().nodes.values().all(|n| n.kind != Kind::Write));
        let write = Arc::new(from.part(|_, n| n.kind == Kind::Write));
        assert!(h.run_at(&mut d, &[g], Edit::Paste { from: write, at: Pos2::ZERO, hook: None }).is_err());
    }

    #[test]
    fn a_swapped_node_keeps_what_fits() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Set { id: 3, param: 0, value: Value::Float(7.0) }).unwrap();
        h.run(&mut d, Edit::Mix { id: 3, value: 0.4 }).unwrap();
        let before = d.clone();
        h.run(&mut d, Edit::Swap { id: 3, kind: Kind::BoxBlur }).unwrap();
        let n = &d.nodes[&3];
        assert_eq!((n.kind, n.name.as_str(), n.inputs[0], n.mix), (Kind::BoxBlur, "BOX BLUR 1", Some(2), 0.4));
        assert_eq!((n.param_name(0).as_str(), n.float(0)), ("radius", 7.0));
        assert_eq!(d.nodes[&4].inputs[1], Some(3));
        h.undo(&mut d);
        assert_eq!(d, before);
        // Two images become one, and what cannot follow is left out.
        h.run(&mut d, Edit::Rename { id: 4, name: "Mine".into() }).unwrap();
        h.run(&mut d, Edit::Swap { id: 4, kind: Kind::Luma }).unwrap();
        assert_eq!((d.nodes[&4].name.as_str(), &d.nodes[&4].inputs[..]), ("Mine", &[Some(2)][..]));
        for (id, kind) in
            [(5, Kind::Exposure), (1, Kind::Write), (1, Kind::StarMask), (1, Kind::Float), (1, Kind::Frame)]
        {
            assert!(h.run(&mut d, Edit::Swap { id, kind }).is_err(), "{kind:?}");
        }
    }

    #[test]
    fn dots_change_no_pixels_and_carry_anything() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let key = Keys::of(&d, 5);
        h.run(&mut d, Edit::PlaceOn { kind: Kind::Dot, pos: Pos2::ZERO, from: 2, to: 4, input: 0 }).unwrap();
        let dot = d.last_added().unwrap();
        assert_eq!((d.nodes[&4].inputs[0], Keys::of(&d, 5)), (Some(dot), key));
        // Stars and masks go through, too, and through a second dot.
        h.run(&mut d, Edit::Insert { kind: Kind::Stars, after: 1 }).unwrap();
        let stars = d.last_added().unwrap();
        h.run(&mut d, Edit::Insert { kind: Kind::StarMask, after: stars }).unwrap();
        let mask = d.last_added().unwrap();
        h.run(&mut d, Edit::PlaceOn { kind: Kind::Dot, pos: Pos2::ZERO, from: stars, to: mask, input: 0 }).unwrap();
        let first = d.last_added().unwrap();
        h.run(&mut d, Edit::Place { kind: Kind::Dot, pos: Pos2::ZERO, hook: Hook::After(first) }).unwrap();
        let second = d.last_added().unwrap();
        assert_eq!([first, second].map(|i| d.nodes[&i].output()), [Some(Ty::Points); 2]);
        assert_eq!((d.nodes[&second].inputs[0], d.nodes[&mask].inputs[0]), (Some(first), Some(second)));
        // With an image in it, the dot no longer fits where stars must go in.
        h.run(&mut d, Edit::Connect { from: 1, to: first, input: 0, out: 0 }).unwrap();
        assert_eq!((d.nodes[&second].output(), d.nodes[&mask].inputs[0]), (Some(Ty::Image), None));
        // A dot before an open input takes its type.
        h.run(&mut d, Edit::Place { kind: Kind::Dot, pos: Pos2::ZERO, hook: Hook::Into(mask, 0) }).unwrap();
        assert_eq!(d.nodes[&d.last_added().unwrap()].output(), Some(Ty::Points));
        // Deleted, it leaves the wire.
        h.run(&mut d, Edit::Delete(dot)).unwrap();
        assert_eq!(d.nodes[&4].inputs[0], Some(2));
    }

    #[test]
    fn a_deleted_node_takes_the_dots_on_its_wires() {
        let dot_on = |d: &mut Doc, h: &mut History, from: NodeId, to: NodeId, input: usize| {
            run(d, h, Edit::PlaceOn { kind: Kind::Dot, pos: Pos2::ZERO, from, to, input });
            d.last_added().unwrap()
        };
        let dots = |d: &Doc| d.nodes.values().filter(|n| n.kind == Kind::Dot).count();
        // READ > dot > BLUR > dot > WRITE becomes READ > WRITE, and undo brings all of it back.
        let (mut d, mut h) = (Doc::blank(), History::default());
        run(&mut d, &mut h, Edit::Insert { kind: Kind::Blur, after: 0 });
        let blur = d.last_added().unwrap();
        let (a, b) = (dot_on(&mut d, &mut h, 0, blur, 0), dot_on(&mut d, &mut h, blur, 1, 0));
        run(&mut d, &mut h, Edit::Route { to: 1, input: 0, turns: vec![30.0, 40.0, -20.0] });
        let loose = d.add(Kind::Dot, pos2(0.0, 600.0));
        let before = d.clone();
        run(&mut d, &mut h, Edit::Delete(blur));
        assert_eq!((d.nodes.len(), d.nodes[&1].inputs[0], d.viewed), (3, Some(0), Some(0)));
        assert!(d.nodes.contains_key(&loose), "a dot of no wire stays");
        h.undo(&mut d).unwrap();
        assert!(d.nodes == before.nodes && d.viewed == before.viewed, "one undo step");
        assert_eq!(d.nodes[&1].routes, before.nodes[&1].routes);
        // Deleting a dot takes only that one.
        run(&mut d, &mut h, Edit::Delete(a));
        assert!(d.nodes.contains_key(&b) && d.nodes[&blur].inputs[0] == Some(0));
        // The last node of a chain, and two dots in a row before it.
        let c = dot_on(&mut d, &mut h, b, 1, 0);
        run(&mut d, &mut h, Edit::Delete(1));
        assert_eq!((d.nodes.contains_key(&b), d.nodes.contains_key(&c)), (false, false));

        // A dot that also feeds another node stays, and so do the dots before it.
        let (mut d, mut h) = (Doc::starter(), History::default());
        let first = dot_on(&mut d, &mut h, 1, 2, 0);
        let shared = dot_on(&mut d, &mut h, first, 2, 0);
        run(&mut d, &mut h, Edit::Connect { from: shared, to: 3, input: 0, out: 0 });
        run(&mut d, &mut h, Edit::Delete(2));
        assert_eq!(
            (dots(&d), d.nodes[&3].inputs[0], &d.nodes[&4].inputs[..2]),
            (2, Some(shared), &[Some(shared), Some(3)][..])
        );
        // When all it feeds goes, they go too.
        run(&mut d, &mut h, Edit::DeleteAll(vec![3, 4]));
        assert_eq!((dots(&d), d.nodes[&5].inputs[0]), (0, Some(1)));

        // A mask behind a dot, and several nodes at once.
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::Place { kind: Kind::Luma, pos: pos2(400.0, 500.0), hook: Hook::From(0, 0) });
        let luma = d.last_added().unwrap();
        run(&mut d, &mut h, Edit::Connect { from: luma, to: 4, input: 2, out: 0 });
        dot_on(&mut d, &mut h, luma, 4, 2);
        dot_on(&mut d, &mut h, 2, 3, 0);
        run(&mut d, &mut h, Edit::DeleteAll(vec![3, 4]));
        assert_eq!((dots(&d), d.nodes.contains_key(&luma), d.nodes[&5].inputs[0]), (0, true, Some(2)));
    }

    #[test]
    fn a_frame_goes_around_its_nodes() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let key = Keys::of(&d, 5);
        h.run(&mut d, Edit::Frame { ids: vec![1, 3], pos: Pos2::ZERO }).unwrap();
        let id = d.last_added().unwrap();
        let area = |n: &Node| egui::Rect::from_min_size(n.pos, n.size());
        let frame = area(&d.nodes[&id]);
        assert!([1, 2, 3].iter().all(|i| frame.contains_rect(area(&d.nodes[i]))));
        assert!(!frame.intersects(area(&d.nodes[&0])) && Keys::of(&d, 5) == key);
        assert!(h.run(&mut d, Edit::View(id)).is_err() && h.run(&mut d, Edit::Freeze(id)).is_err());
        // It goes into a subgraph with its nodes, and comes out again.
        h.run(&mut d, Edit::Merge { ids: vec![1, 2, 3, id], bake: false }).unwrap();
        let g = d.last_added().unwrap();
        h.run(&mut d, Edit::Unpack(g)).unwrap();
        assert_eq!(d.nodes.values().filter(|n| n.kind == Kind::Frame).count(), 1);
    }

    #[test]
    fn a_node_gets_another_name() {
        let mut d = Doc::starter();
        let mut name =
            |name: &str| d.apply(&Edit::Rename { id: 1, name: name.into() }).map(|_| d.nodes[&1].name.clone());
        assert_eq!(name(" First Light ").unwrap(), "First Light");
        for bad in ["", "a.b", "a:b", "two\nlines"] {
            assert!(name(bad).is_err(), "{bad:?}");
        }
        let taken = d.nodes[&2].name.to_lowercase();
        assert!(d.apply(&Edit::Rename { id: 1, name: taken }).is_err());
        assert_eq!(d.find("first_light"), Ok(1));
    }

    #[test]
    fn another_image_is_no_step_and_shares_its_cache_with_read_file() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Sequence("D:/night/lights/l_1.tif".into(), None)).unwrap();
        let box_id = d.last_added().unwrap();
        assert_eq!(d.nodes[&box_id].name, "LIGHTS");
        let inner = d.group_at(&[box_id]).unwrap().out;
        let steps = h.undo.len();
        h.turn(&mut d, &[box_id], inner, "D:/night/lights/l_2.tif".into()).unwrap();
        assert_eq!(h.undo.len(), steps);
        let (flat, places) = d.flat();
        let flat_id = places.at[&vec![box_id, inner]];
        assert_eq!(sequences(&flat, 5), Ok(vec![flat_id]));
        assert_eq!(sources(&flat, 5), [Path::new("D:/night/lights/l_2.tif")]);
        let mut one = Doc::default();
        let read = one.add(Kind::Read, Pos2::ZERO);
        one.node_mut(read).unwrap().params[0] = Value::Path("D:/night/lights/l_2.tif".into());
        assert_eq!(Keys::of(&flat, flat_id), Keys::of(&one, read));
        h.undo(&mut d).unwrap();
        assert!(!d.nodes.contains_key(&box_id));
    }

    #[test]
    fn looking_around_is_no_step() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Bypass(2)).unwrap();
        h.run(&mut d, Edit::Add { kind: Kind::Math, pos: Pos2::ZERO }).unwrap();
        let new = d.last_added().unwrap();
        h.look(&mut d, &[], 1);
        assert_eq!(d.viewed, Some(1));
        h.undo(&mut d).unwrap();
        assert_eq!(d.viewed, Some(1), "the view stays where somebody looks");
        h.look(&mut d, &[], 2);
        h.redo(&mut d).unwrap();
        assert!(d.nodes.contains_key(&new) && d.viewed == Some(2), "and there is still something to redo");
        h.look(&mut d, &[], new);
        h.undo(&mut d).unwrap();
        assert!(d.viewed.is_none_or(|v| d.nodes.contains_key(&v)));
    }

    #[test]
    fn placed_nodes_come_with_their_wires() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let start = d.clone();
        let pos = pos2(5.0, 6.0);
        let place = |kind, hook| Edit::Place { kind, pos, hook };
        // After Exposure, which feeds Curves.
        run(&mut d, &mut h, place(Kind::Levels, Hook::After(1)));
        assert_eq!((d.nodes[&6].inputs[0], d.nodes[&2].inputs[0]), (Some(1), Some(6)));
        assert_eq!((d.viewed, d.nodes[&6].pos), (Some(6), pos));
        // A branch leaves the other wires alone; a mask goes into the socket for masks.
        run(&mut d, &mut h, place(Kind::Levels, Hook::From(1, 0)));
        assert_eq!((d.nodes[&7].inputs[0], d.nodes[&6].inputs[0]), (Some(1), Some(1)));
        run(&mut d, &mut h, place(Kind::Luma, Hook::From(0, 0)));
        run(&mut d, &mut h, place(Kind::Levels, Hook::From(8, 0)));
        assert_eq!(d.nodes[&9].inputs, [None, Some(8)]);
        run(&mut d, &mut h, place(Kind::Luma, Hook::Into(4, 2)));
        assert_eq!(d.nodes[&4].inputs[2], Some(10));
        assert!(h.run(&mut d, place(Kind::Read, Hook::From(1, 0))).is_err());
        assert!(h.run(&mut d, place(Kind::Write, Hook::Into(4, 2))).is_err());
        // The view goes along in the same step.
        assert!(!d.has_image(10) && !d.has_image(7), "the Read has no file");
        let file = Edit::Set { id: 0, param: 0, value: Value::Path("a.tif".into()) };
        run(&mut d, &mut h, file);
        assert!(!d.has_image(10) && !d.has_image(9) && d.has_image(7));
        run(&mut d, &mut h, place(Kind::Blur, Hook::From(7, 0)));
        h.view_too(&mut d, &[], 11);
        assert_eq!(d.viewed, Some(11));
        h.undo(&mut d);
        assert_eq!((d.viewed, d.nodes.len()), (Some(6), 11));
        h.redo(&mut d);
        assert_eq!((d.viewed, d.nodes.len()), (Some(11), 12));
        while h.undo(&mut d).is_some() {}
        assert_eq!(d, start);
    }

    /// The first click of a double-click can move the slider.
    #[test]
    fn a_double_click_is_one_step_or_none() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let set = |v| Edit::Set { id: 1, param: 0, value: Value::Float(v) };
        let reset = || Edit::Reset { id: 1, params: vec![0] };
        h.run(&mut d, set(2.0)).unwrap();
        h.end_gesture();
        let before = d.clone();
        h.run(&mut d, set(2.2)).unwrap();
        h.run(&mut d, reset()).unwrap();
        assert_eq!(d.nodes[&1].float(0), 0.0);
        h.undo(&mut d);
        assert_eq!(d, before);
        // From the default and back to it: nothing to undo but what was before.
        h.undo(&mut d);
        h.run(&mut d, set(1.0)).unwrap();
        h.run(&mut d, reset()).unwrap();
        assert!(h.undo(&mut d).is_none());
        assert!(matches!(h.run(&mut d, reset()), Ok(Ran::Nothing)));
    }

    #[test]
    fn the_depth_of_the_files_goes_along_the_graph() {
        let mut d = Doc::starter();
        d.node_mut(0).unwrap().params[0] = Value::Path("a".into());
        let other = d.add(Kind::Read, Pos2::ZERO);
        d.node_mut(other).unwrap().params[0] = Value::Path("b".into());
        let file = |p: &Path| Some(if p == Path::new("a") { "16" } else { "32F" });
        let of = |d: &Doc, id| Depths::new(&file).of(d, id);
        assert_eq!(of(&d, 5), Some("16"));
        assert_eq!(written(of(&d, 5)), "16", "as the source");
        // The highest counts where two meet: the blend's second image comes from the other file.
        d.node_mut(4).unwrap().inputs[1] = Some(other);
        assert_eq!((of(&d, 4), of(&d, 1)), (Some("32F"), Some("16")));
        let round = d.add(Kind::BitDepth, Pos2::ZERO);
        d.node_mut(round).unwrap().inputs[0] = Some(1);
        for (i, want) in ["8", "16", "32F"].into_iter().enumerate() {
            d.node_mut(round).unwrap().params[0] = Value::Choice(i);
            assert_eq!((of(&d, round), written(of(&d, round))), (Some(want), want));
        }
        assert_eq!(written(None), "32F");
        // StarNet keeps the depth. A result with 16 bits, from an older version, shows them, and so does what
        // follows. The file that is written has room for more.
        let net = d.add(Kind::StarNet, Pos2::ZERO);
        let after = d.add(Kind::Exposure, Pos2::ZERO);
        d.node_mut(after).unwrap().inputs[0] = Some(net);
        for (from, shown, wrote) in [(other, "16", "32F"), (0, "16", "16")] {
            d.node_mut(net).unwrap().inputs[0] = Some(from);
            for (result, shown) in [(None, wrote), (Some("b"), wrote), (Some("a"), shown)] {
                d.node_mut(net).unwrap().result = result.map(|p| Baked { path: p.into(), key: 0 });
                assert_eq!([net, after].map(|i| of(&d, i)), [Some(shown); 2]);
            }
            assert_eq!(Depths::to_write(&file).of(&d, after), Some(wrote));
        }
        (d.node_mut(round).unwrap().inputs[0], d.node_mut(round).unwrap().params[0]) = (Some(0), Value::Choice(0));
        d.node_mut(net).unwrap().inputs[0] = Some(round);
        assert_eq!(of(&d, net), Some("8"), "it adds nothing");
    }

    #[test]
    fn files_get_a_place_and_a_name() {
        let mut d = Doc::starter();
        assert_eq!(target(&d, 5), None);
        let mut set = |id, i, v| d.node_mut(id).unwrap().params[i] = v;
        set(0, 0, Value::Path("in/m42.fits".into()));
        set(5, 0, Value::Path("out".into()));
        let mut name = |s: &str| {
            History::default().run(&mut d, Edit::Set { id: 5, param: 1, value: Value::Expr(s.into()) }).unwrap();
            target(&d, 5).unwrap()
        };
        assert_eq!(name(""), Path::new("out").join("m42_edit.tif"));
        assert_eq!(name("a v1.2"), Path::new("out").join("a v1.2.tif"));
        assert_eq!(name("a.fits"), Path::new("out").join("a.fits"));
        let whole = Edit::Set { id: 5, param: 0, value: Value::Path("out/whole.tif".into()) };
        History::default().run(&mut d, whole).unwrap();
        assert_eq!(target(&d, 5), Some("out/whole.tif".into()));
        assert!(d.nodes[&5].param(1).check(&Value::Expr("a/b".into())).is_err());

        // The type goes along the graph until something stretches the image. It changes no key.
        let file = |n: &Node| [None, Some(true), Some(false)][n.choice(1)];
        let key = Keys::of(&d, 4);
        d.node_mut(0).unwrap().params[1] = Value::Choice(1);
        assert_eq!((is_linear(&d, 5, &file), Keys::of(&d, 4)), (Some(true), key));
        let mut h = History::default();
        h.run(&mut d, Edit::Insert { kind: Kind::Mtf, after: 1 }).unwrap();
        assert_eq!((is_linear(&d, 5, &file), is_linear(&d, 1, &file)), (Some(false), Some(true)));
    }

    #[test]
    fn channels_are_known_before_cooking() {
        let mut d = Doc::starter();
        let of = |d: &Doc, id, file: Option<u32>| Channels::new(&|_| file).of(d, id);
        for c in [None, Some(1), Some(3)] {
            assert!((0..6).all(|id| of(&d, id, c) == c), "{c:?}");
        }
        let extract = d.add(Kind::Extract, Pos2::ZERO);
        let mask = d.add(Kind::Luma, Pos2::ZERO);
        let combine = d.add(Kind::Combine, Pos2::ZERO);
        let math = d.add(Kind::Math, Pos2::ZERO);
        assert_eq!((of(&d, extract, None), of(&d, mask, None), of(&d, combine, None)), (Some(1), Some(1), Some(3)));
        // Curves now gets one channel, and Blend still has three from its second image.
        d.node_mut(extract).unwrap().inputs[0] = Some(0);
        d.node_mut(1).unwrap().inputs[0] = Some(extract);
        d.node_mut(3).unwrap().inputs[0] = Some(0);
        assert_eq!((of(&d, 2, Some(3)), of(&d, 4, Some(3)), of(&d, 5, Some(3))), (Some(1), Some(3), Some(3)));
        let n = d.node_mut(math).unwrap();
        (n.inputs[0], n.inputs[2]) = (Some(1), Some(0));
        for (text, want) in [("in1 * 2", 1), ("in1 + in2", 3), ("R = in1", 1), ("G = in1", 3)] {
            d.node_mut(math).unwrap().params[0] = Value::Expr(text.into());
            assert_eq!(of(&d, math, Some(3)), Some(want), "{text}");
        }
        // Through a subgraph, and through a merged one.
        let mut h = History::default();
        h.run(&mut d, Edit::Merge { ids: vec![1], bake: false }).unwrap();
        let flat = d.flat().0;
        let group = d.last_added().unwrap();
        assert_eq!((of(&flat, group, Some(3)), of(&flat, 4, Some(3))), (Some(1), Some(3)));
    }

    #[test]
    fn wires_of_other_types_are_kept_apart() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::Insert { kind: Kind::Stars, after: 0 });
        assert_eq!(d.nodes[&1].inputs[0], Some(0), "the image still goes to Exposure");
        run(&mut d, &mut h, Edit::Insert { kind: Kind::StarMask, after: 6 });
        for e in [
            Edit::Connect { from: 6, to: 1, input: 0, out: 0 }, // stars are no image
            Edit::Connect { from: 0, to: 7, input: 0, out: 0 }, // and the other way round
            Edit::Bypass(6),
            Edit::Bypass(7),
        ] {
            assert!(h.run(&mut d, e.clone()).is_err(), "{e:?} was accepted");
        }
        run(&mut d, &mut h, Edit::Connect { from: 7, to: 1, input: 1, out: 0 });
        run(&mut d, &mut h, Edit::Delete(6));
        assert_eq!(d.nodes[&7].inputs[0], None, "an image cannot replace the stars");
    }

    #[test]
    fn viewing_a_node_is_no_change_to_save() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::View(3));
        let saved = d.clone();
        run(&mut d, &mut h, Edit::View(2));
        assert!(d.same_nodes(&saved));
    }

    #[test]
    fn inserted_nodes_cover_no_other() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        for (kind, after) in [
            (Kind::Stars, 0),
            (Kind::StarMask, 6),
            (Kind::Luma, 1),
            (Kind::Mtf, 0),
            (Kind::MaskRefine, 8),
            (Kind::Write, 2),
            (Kind::Blur, 2),
        ] {
            run(&mut d, &mut h, Edit::Insert { kind, after });
            for (i, a) in &d.nodes {
                for (_, b) in d.nodes.iter().filter(|(j, _)| *j > i) {
                    let by = (a.pos - b.pos).abs();
                    assert!(by.x >= 300.0 || by.y >= 108.0, "{} covers {} after {kind:?}", b.name, a.name);
                }
            }
        }
    }

    #[test]
    fn dragging_several_nodes_is_one_step() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for _ in 0..10 {
            h.run(&mut d, Edit::Shift { ids: vec![1, 2], by: vec2(3.0, -1.0) }).unwrap();
        }
        assert_eq!(d.nodes[&2].pos, before.nodes[&2].pos + vec2(30.0, -10.0));
        assert_eq!(h.undo(&mut d).unwrap().0, "shift exposure_1 curves_1 30 -10");
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn bad_wires_and_values_are_refused() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for e in [
            Edit::Connect { from: 4, to: 1, input: 0, out: 0 }, // loop
            Edit::Connect { from: 1, to: 1, input: 1, out: 0 }, // onto itself
            Edit::Connect { from: 5, to: 1, input: 0, out: 0 }, // Write has no output
            Edit::Connect { from: 0, to: 1, input: 7, out: 0 },
            Edit::Set { id: 1, param: 0, value: Value::Float(f32::NAN) },
            Edit::Set { id: 1, param: 0, value: Value::Choice(0) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.5, 0.0], [0.5, 1.0]]) },
            Edit::Bypass(0),
            Edit::Freeze(5),
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::DeleteAll(vec![1, 99]),
            Edit::Delete(99),
            Edit::Insert { kind: Kind::Read, after: 1 },
            Edit::Insert { kind: Kind::Blur, after: 5 },
        ] {
            assert!(h.run(&mut d, e.clone()).is_err(), "{e:?} was accepted");
        }
        assert_eq!(d, before);
        assert!(h.undo(&mut d).is_none());
    }

    #[test]
    fn insert_goes_between_a_node_and_all_it_feeds() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::Insert { kind: Kind::Math, after: 2 });
        assert_eq!(d.nodes[&6].inputs[0], Some(2));
        assert_eq!((d.nodes[&3].inputs[0], d.nodes[&4].inputs[0]), (Some(6), Some(6)));
        assert_eq!(d.nodes[&4].inputs[1], Some(3), "other wires stay");
        let pos: Vec<_> = d.nodes.values().map(|n| n.pos).collect();
        for (i, a) in pos.iter().enumerate() {
            let apart = |b: &Pos2| (a.x - b.x).abs() >= 330.0 || (a.y - b.y).abs() >= 130.0;
            assert!(pos[i + 1..].iter().all(apart), "nodes overlap");
        }
        assert_eq!(d.chain(5), [5, 4, 6, 2, 1, 0]);
    }

    #[test]
    fn keys_change_only_when_pixels_can() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let key = |d: &Doc| Keys::of(d, 4);
        let first = key(&d);
        run(&mut d, &mut h, Edit::Move { id: 1, pos: pos2(0.0, 0.0) });
        run(&mut d, &mut h, Edit::View(5));
        assert_eq!(key(&d), first, "moving or viewing a node must not recook");
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(1.0) });
        assert_ne!(key(&d), first);
        h.undo(&mut d);
        assert_eq!(key(&d), first, "undo finds the cached result again");
        run(&mut d, &mut h, Edit::Freeze(2));
        let frozen = Keys::of(&d, 2);
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(2.0) });
        assert_eq!(Keys::of(&d, 2), frozen, "a frozen node ignores changes above it");
        assert_eq!(Keys::of(&d, 5), Keys::of(&d, 4), "Write passes its input through");
    }

    #[test]
    fn keys_of_a_deep_diamond_graph_are_fast() {
        let mut d = Doc::starter();
        let mut from = 0;
        for _ in 0..200 {
            let id = d.add(Kind::Exposure, Pos2::ZERO);
            d.node_mut(id).unwrap().inputs = vec![Some(from), Some(from)];
            from = id;
        }
        assert_ne!(Keys::of(&d, from), 0);
        assert_eq!(sources(&d, from).len(), 1);
    }

    #[test]
    fn a_small_node_keeps_its_wires_level() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        h.run(&mut d, Edit::Small { ids: vec![2, 4], on: true }).unwrap();
        assert!(d.nodes[&2].small && d.nodes[&2].size().y < 60.0);
        assert_eq!(d.nodes[&2].pos.y + 17.0, before.nodes[&2].pos.y + 53.0, "the sockets stay in place");
        h.end_gesture();
        h.run(&mut d, Edit::Small { ids: vec![2, 4], on: false }).unwrap();
        assert!(d.same_nodes(&before) || d.nodes[&2] == before.nodes[&2]);
        let dot = d.add(Kind::Dot, Pos2::ZERO);
        assert!(h.run(&mut d, Edit::Small { ids: vec![dot], on: true }).is_err());
    }

    #[test]
    fn turns_stay_where_they_are_when_a_node_moves() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Route { to: 4, input: 1, turns: vec![50.0, 90.0, 70.0, 20.0, -24.0] }).unwrap();
        let before = d.clone();
        let at = |d: &Doc| {
            let (r, p) = (&d.nodes[&4].routes[&1].1, d.nodes[&3].pos);
            [p.y + r[1], p.x + r[2], p.y + r[3]]
        };
        let to = d.nodes[&3].pos + vec2(36.0, 200.0);
        h.run(&mut d, Edit::Move { id: 3, pos: to }).unwrap();
        assert_eq!(at(&d), at(&before));
        assert_eq!(d.nodes[&4].routes[&1].1[0], 50.0, "the turn right after the node goes along");
        h.end_gesture();
        h.run(&mut d, Edit::Shift { ids: vec![4], by: vec2(0.0, 72.0) }).unwrap();
        assert_eq!(at(&d), at(&before));
        h.end_gesture();
        let turns = d.nodes[&4].routes.clone();
        h.run(&mut d, Edit::Shift { ids: vec![3, 4], by: vec2(36.0, 72.0) }).unwrap();
        assert_eq!(d.nodes[&4].routes, turns, "both ends take the wire along");
        (0..3).for_each(|_| _ = h.undo(&mut d));
        assert_eq!(d.nodes, before.nodes);
        // A wire that becomes straight in a move comes back with it.
        h.end_gesture();
        h.run(&mut d, Edit::Move { id: 3, pos: to }).unwrap();
        h.run(&mut d, Edit::Route { to: 4, input: 1, turns: vec![] }).unwrap();
        assert!(d.nodes[&4].routes.is_empty());
        h.undo(&mut d);
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn turns_stay_with_their_wire() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let turn = |turns: Vec<f32>| Edit::Route { to: 4, input: 1, turns };
        h.run(&mut d, turn(vec![50.0, 90.0, -24.0])).unwrap();
        assert_eq!(d.nodes[&4].routes[&1], (3, vec![50.0, 90.0, -24.0]));
        assert!(h.run(&mut d, turn(vec![50.0, 90.0])).is_err() && h.run(&mut d, turn(vec![f32::NAN])).is_err());
        h.end_gesture();
        let mut copy = d.clone();
        copy.apply(&Edit::Paste { from: Arc::new(d.clone()), at: pos2(0.0, 900.0), hook: None }).unwrap();
        let (id, n) = copy.nodes.iter().rfind(|(_, n)| n.kind == Kind::Blend).unwrap();
        assert!(*id != 4 && n.routes[&1].0 == n.inputs[1].unwrap(), "a copy has the turns too");
        h.run(&mut d, Edit::Connect { from: 1, to: 4, input: 1, out: 0 }).unwrap();
        assert!(d.nodes[&4].routes.is_empty(), "another wire takes its own way");
        h.undo(&mut d);
        assert_eq!(d.nodes[&4].routes.len(), 1);
        h.run(&mut d, turn(vec![])).unwrap();
        assert!(d.nodes[&4].routes.is_empty());
    }

    #[test]
    fn a_reel_has_an_open_input_and_keeps_its_steps() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Add { kind: Kind::Exposure, pos: pos2(0.0, 900.0) }).unwrap();
        let exposure = d.last_added().unwrap();
        let read = *d.nodes.iter().find(|(_, n)| n.kind == Kind::Read).unwrap().0;
        h.run(&mut d, Edit::Add { kind: Kind::Reel, pos: pos2(900.0, 900.0) }).unwrap();
        let id = d.last_added().unwrap();
        let wire = |from, input| Edit::Connect { from, to: id, input, out: 0 };
        let inputs = |d: &Doc| d.nodes[&id].inputs.clone();
        assert_eq!(inputs(&d), [None]);
        h.run(&mut d, Edit::Connect { from: read, to: exposure, input: 0, out: 0 }).unwrap();
        h.run(&mut d, wire(read, 0)).unwrap();
        h.run(&mut d, wire(exposure, 1)).unwrap();
        assert_eq!(inputs(&d), [Some(read), Some(exposure), None]);
        assert!(h.run(&mut d, wire(read, 3)).is_err());
        // A project keeps it.
        let there = crate::application::graph::project::copy(&d, &d.nodes.keys().copied().collect::<Vec<_>>());
        let back = crate::application::graph::project::read_copy(&there).unwrap().unwrap();
        assert_eq!(inputs(&back), inputs(&d));

        // A new node goes into the chain, and the reel still shows what it did.
        h.run(&mut d, Edit::Insert { kind: Kind::Invert, after: exposure }).unwrap();
        assert_eq!(inputs(&d), [Some(read), Some(exposure), None]);
        // A step that is gone leaves its place open, and does not become the one before.
        let mut e = d.clone();
        h.run(&mut e, Edit::Delete(exposure)).unwrap();
        assert_eq!(inputs(&e), [Some(read), None]);
        h.run(&mut d, Edit::Disconnect { to: id, input: 0 }).unwrap();
        assert_eq!(inputs(&d), [None, Some(exposure), None]);

        // No more than it takes.
        for k in 0..crate::nodes::io::reel::MOST {
            h.run(&mut d, wire(read, k)).unwrap();
        }
        assert_eq!(inputs(&d), vec![Some(read); 16]);
        assert!(h.run(&mut d, wire(read, 16)).is_err());

        // A subgraph takes it along, or takes the steps away from it.
        let g = d.clone().group(&[read, exposure]);
        assert!(g.is_ok());
        let mut e = d.clone();
        let g = e.group(&[read, exposure, id]).unwrap();
        assert!(e.nodes[&g].group.as_ref().unwrap().doc.nodes[&id].inputs[0] == Some(read));
    }

    #[test]
    fn a_reel_changes_no_pixels() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let exposure = d.add(Kind::Exposure, pos2(0.0, 900.0));
        let plate = d.add(Kind::Constant, pos2(0.0, 1200.0));
        d.node_mut(exposure).unwrap().inputs = vec![Some(0), Some(plate)];
        let read = *d.nodes.iter().find(|(_, n)| n.kind == Kind::Read).unwrap().0;
        d.node_mut(exposure).unwrap().inputs[0] = Some(read);
        let was = Keys::of(&d.flat().0, exposure);
        h.run(&mut d, Edit::Add { kind: Kind::Reel, pos: pos2(900.0, 900.0) }).unwrap();
        let id = d.last_added().unwrap();
        h.run(&mut d, Edit::Connect { from: plate, to: id, input: 0, out: 0 }).unwrap();
        assert_eq!(Keys::of(&d.flat().0, exposure), was);
    }
}
