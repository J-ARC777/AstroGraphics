//! The image graph: node manifests, typed wires, and edits that can be undone.
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Pos2, pos2, vec2};

use crate::graph::{Class, Ty};

pub type NodeId = u32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Read,
    Exposure,
    Curves,
    Blur,
    Blend,
    Write,
}

pub const KINDS: [Kind; 6] = [Kind::Read, Kind::Exposure, Kind::Curves, Kind::Blur, Kind::Blend, Kind::Write];

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Float(f32),
    Choice(usize),
    Path(PathBuf),
    /// Control points, sorted by x.
    Curve(Vec<[f32; 2]>),
}

pub enum ParamKind {
    Float { min: f32, max: f32, default: f32, decimals: usize },
    Choice(&'static [&'static str]),
    Open,
    Save,
    Curve,
}

pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
}

impl Param {
    fn default(&self) -> Value {
        match self.kind {
            ParamKind::Float { default, .. } => Value::Float(default),
            ParamKind::Choice(_) => Value::Choice(0),
            ParamKind::Open | ParamKind::Save => Value::Path(PathBuf::new()),
            ParamKind::Curve => Value::Curve(vec![[0.0, 0.0], [1.0, 1.0]]),
        }
    }

    fn accepts(&self, v: &Value) -> bool {
        match (&self.kind, v) {
            (ParamKind::Float { min, max, .. }, Value::Float(v)) => (min..=max).contains(&v),
            (ParamKind::Choice(o), Value::Choice(i)) => *i < o.len(),
            (ParamKind::Open | ParamKind::Save, Value::Path(_)) => true,
            (ParamKind::Curve, Value::Curve(p)) => {
                (2..=MAX_POINTS).contains(&p.len())
                    && p.iter().flatten().all(|v| v.is_finite())
                    && p.windows(2).all(|q| q[1][0] > q[0][0])
            }
            _ => false,
        }
    }
}

pub const MAX_POINTS: usize = 16;
pub const MAX_ROWS: usize = 4;
pub const MODES: &[&str] =
    &["Normal", "Add", "Subtract", "Multiply", "Screen", "Overlay", "Lighten", "Darken", "Difference"];
pub const DEPTHS: &[&str] = &["32F", "16", "8"];

const fn float(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    Param { name, kind: ParamKind::Float { min, max, default, decimals } }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Read => "READ",
            Kind::Exposure => "EXPOSURE",
            Kind::Curves => "CURVES",
            Kind::Blur => "GAUSS BLUR",
            Kind::Blend => "LAYER BLEND",
            Kind::Write => "WRITE",
        }
    }

    pub fn class(self) -> Class {
        match self {
            Kind::Read | Kind::Write => Class::Buffer,
            _ => Class::Live,
        }
    }

    /// Pixel ops that get the host's mix and mask strip. Layer Blend has an opacity and a mask
    /// in each row, which do the same job.
    pub fn has_strip(self) -> bool {
        matches!(self, Kind::Exposure | Kind::Curves | Kind::Blur)
    }

    /// Parameters of the node. For Layer Blend, the parameters of one row.
    fn params(self) -> &'static [Param] {
        const READ: &[Param] = &[Param { name: "file", kind: ParamKind::Open }];
        const EXPOSURE: &[Param] = &[
            float("exposure", -10.0, 10.0, 0.0, 2),
            float("offset", -0.5, 0.5, 0.0, 4),
            float("gamma", 0.1, 5.0, 1.0, 2),
        ];
        const CURVES: &[Param] = &[
            Param { name: "channel", kind: ParamKind::Choice(&["RGB", "R", "G", "B"]) },
            Param { name: "curve", kind: ParamKind::Curve },
        ];
        const BLUR: &[Param] = &[float("radius", 0.0, 100.0, 3.0, 1)];
        const BLEND: &[Param] =
            &[Param { name: "mode", kind: ParamKind::Choice(MODES) }, float("opacity", 0.0, 1.0, 1.0, 2)];
        const WRITE: &[Param] =
            &[Param { name: "file", kind: ParamKind::Save }, Param { name: "depth", kind: ParamKind::Choice(DEPTHS) }];
        match self {
            Kind::Read => READ,
            Kind::Exposure => EXPOSURE,
            Kind::Curves => CURVES,
            Kind::Blur => BLUR,
            Kind::Blend => BLEND,
            Kind::Write => WRITE,
        }
    }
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
    pub bypass: bool,
    /// The graph as it was when the node was frozen. The output is evaluated there.
    pub frozen: Option<Arc<Doc>>,
}

impl Node {
    fn new(kind: Kind, name: String, pos: Pos2) -> Self {
        let params = kind.params().iter().map(Param::default).collect();
        let mut n = Self { kind, name, pos, params, mix: 1.0, inputs: vec![], bypass: false, frozen: None };
        n.inputs = vec![None; n.sockets().len()];
        n
    }

    pub fn param(&self, i: usize) -> &'static Param {
        let p = self.kind.params();
        &p[i % p.len()]
    }

    /// Number of layer rows (Layer Blend only).
    pub fn rows(&self) -> usize {
        if self.kind == Kind::Blend { self.params.len() / 2 } else { 0 }
    }

    pub fn sockets(&self) -> Vec<Ty> {
        match self.kind {
            Kind::Read => vec![],
            Kind::Write => vec![Ty::Image],
            Kind::Blend => {
                let mut v = vec![Ty::Image];
                (0..self.rows()).for_each(|_| v.extend([Ty::Image, Ty::Mask]));
                v
            }
            _ => vec![Ty::Image, Ty::Mask],
        }
    }

    pub fn output(&self) -> Option<Ty> {
        (self.kind != Kind::Write).then_some(Ty::Image)
    }

    pub fn float(&self, i: usize) -> f32 {
        if let Value::Float(v) = self.params[i] { v } else { 0.0 }
    }
    pub fn choice(&self, i: usize) -> usize {
        if let Value::Choice(v) = self.params[i] { v } else { 0 }
    }
    pub fn path(&self) -> &Path {
        if let Some(Value::Path(p)) = self.params.first() { p } else { Path::new("") }
    }
    pub fn file_name(&self) -> String {
        self.path().file_name().map_or("no file".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The canvas detail line.
    pub fn summary(&self) -> String {
        let mut s = match self.kind {
            Kind::Read | Kind::Write => self.file_name(),
            Kind::Exposure => format!("{:+.2} EV", self.float(0)),
            Kind::Curves => {
                let Value::Curve(p) = &self.params[1] else { return String::new() };
                format!("{} points", p.len())
            }
            Kind::Blur => format!("radius {:.1}", self.float(0)),
            Kind::Blend => {
                let n = self.rows();
                format!("{n} row{} · {}", if n == 1 { "" } else { "s" }, MODES[self.choice(0)].to_lowercase())
            }
        };
        if self.kind.has_strip() && self.mix < 1.0 {
            s += &format!(" · mix {:.0}%", self.mix * 100.0);
        }
        s
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Doc {
    pub nodes: BTreeMap<NodeId, Arc<Node>>,
    pub viewed: Option<NodeId>,
    next_id: NodeId,
}

/// A graph command. Every change to the graph is one of these.
#[derive(Clone, PartialEq, Debug)]
pub enum Edit {
    Add { kind: Kind, pos: Pos2 },
    Delete(NodeId),
    Duplicate(NodeId),
    Move { id: NodeId, pos: Pos2 },
    Set { id: NodeId, param: usize, value: Value },
    Mix { id: NodeId, value: f32 },
    Connect { from: NodeId, to: NodeId, input: usize },
    Disconnect { to: NodeId, input: usize },
    View(NodeId),
    Bypass(NodeId),
    Freeze(NodeId),
    AddRow(NodeId),
    RemoveRow { id: NodeId, row: usize },
}

impl Edit {
    /// Edits with the same key in one mouse gesture become one undo step.
    fn gesture_key(&self) -> Option<(u8, NodeId, usize)> {
        match *self {
            Edit::Move { id, .. } => Some((0, id, 0)),
            Edit::Set { id, param, .. } => Some((1, id, param)),
            Edit::Mix { id, .. } => Some((2, id, 0)),
            _ => None,
        }
    }

    /// The command as the console shows it.
    pub fn text(&self, doc: &Doc) -> String {
        let name = |id: &NodeId| doc.nodes.get(id).map_or("?".into(), |n| n.name.to_lowercase().replace(' ', "_"));
        match self {
            Edit::Add { kind, .. } => format!("add {}", kind.name().to_lowercase().replace(' ', "_")),
            Edit::Delete(id) => format!("delete {}", name(id)),
            Edit::Duplicate(id) => format!("duplicate {}", name(id)),
            Edit::Move { id, pos } => format!("move {} {:.0} {:.0}", name(id), pos.x, pos.y),
            Edit::Set { id, param, value } => {
                let n = &doc.nodes.get(id);
                let p = n.map_or("?", |n| n.param(*param).name);
                let row = n.filter(|n| n.kind == Kind::Blend).map_or(String::new(), |_| format!("{}", param / 2 + 1));
                let v = match (value, n.map(|n| &n.param(*param).kind)) {
                    (Value::Float(v), _) => format!("{v}"),
                    (Value::Choice(i), Some(ParamKind::Choice(o))) => o[*i].to_lowercase(),
                    (Value::Choice(i), _) => format!("{i}"),
                    (Value::Path(p), _) => format!("\"{}\"", p.display()),
                    (Value::Curve(c), _) => {
                        c.iter().map(|[x, y]| format!("{x:.3},{y:.3}")).collect::<Vec<_>>().join(" ")
                    }
                };
                format!("set {}.{p}{row} {v}", name(id))
            }
            Edit::Mix { id, value } => format!("set {}.mix {value:.2}", name(id)),
            Edit::Connect { from, to, input } => format!("connect {} {}:{}", name(from), name(to), input + 1),
            Edit::Disconnect { to, input } => format!("disconnect {}:{}", name(to), input + 1),
            Edit::View(id) => format!("view {}", name(id)),
            Edit::Bypass(id) => format!("bypass {}", name(id)),
            Edit::Freeze(id) => format!("freeze {}", name(id)),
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

impl Doc {
    /// One of each node, wired up. The view starts on Exposure.
    pub fn starter() -> Self {
        let mut d = Self::default();
        let xs = [(0, 80), (1, 80), (2, 80), (3, 230), (4, 80), (5, 80)];
        for (kind, (x, y)) in KINDS.into_iter().zip(xs) {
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

    fn add(&mut self, kind: Kind, pos: Pos2) -> NodeId {
        let taken = |s: &str| self.nodes.values().any(|n| n.name == s);
        let name = (1..).map(|i| format!("{} {i}", kind.name())).find(|s| !taken(s)).unwrap();
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id, Arc::new(Node::new(kind, name, pos)));
        id
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut Node, String> {
        self.nodes.get_mut(&id).map(Arc::make_mut).ok_or_else(|| "that node no longer exists".into())
    }

    pub fn last_added(&self) -> Option<NodeId> {
        self.nodes.keys().next_back().copied()
    }

    /// Whether `id` is `of` or feeds it, through any path.
    fn is_upstream(&self, id: NodeId, of: NodeId) -> bool {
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

    /// The first Read found when walking upstream.
    pub fn read_of(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.iter().find(|(r, n)| n.kind == Kind::Read && self.is_upstream(**r, id)).map(|(r, _)| *r)
    }

    fn apply(&mut self, edit: &Edit) -> Result<(), String> {
        match edit {
            Edit::Add { kind, pos } => {
                self.add(*kind, *pos);
            }
            Edit::Delete(id) => {
                let gone = self.nodes.remove(id).ok_or("that node no longer exists")?;
                // Nodes fed by the deleted one take its first input, so a chain stays connected.
                let heir = gone.inputs.first().copied().flatten();
                let fed: Vec<NodeId> =
                    self.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(*id))).map(|(i, _)| *i).collect();
                for i in fed {
                    let n = self.node_mut(i)?;
                    n.inputs.iter_mut().filter(|s| **s == Some(*id)).for_each(|s| *s = heir);
                }
                if self.viewed == Some(*id) {
                    self.viewed = heir;
                }
            }
            Edit::Duplicate(id) => {
                let mut n = Node::clone(self.nodes.get(id).ok_or("that node no longer exists")?);
                let new = self.add(n.kind, n.pos + vec2(40.0, 140.0));
                let fresh = &self.nodes[&new];
                (n.name, n.pos) = (fresh.name.clone(), fresh.pos);
                self.nodes.insert(new, Arc::new(n));
            }
            Edit::Move { id, pos } => self.node_mut(*id)?.pos = *pos,
            Edit::Set { id, param, value } => {
                let n = self.node_mut(*id)?;
                if *param >= n.params.len() || !n.param(*param).accepts(value) {
                    return Err(format!("{}: that value is not valid here", n.name));
                }
                n.params[*param] = value.clone();
            }
            Edit::Mix { id, value } => self.node_mut(*id)?.mix = value.clamp(0.0, 1.0),
            Edit::Connect { from, to, input } => {
                let (a, b) = (self.nodes.get(from), self.nodes.get(to));
                let (a, b) = a.zip(b).ok_or("that node no longer exists")?;
                let socket = *b.sockets().get(*input).ok_or("that input does not exist")?;
                if !a.output().is_some_and(|o| accepts(o, socket)) {
                    return Err(format!("{} cannot feed this input of {}", a.name, b.name));
                }
                if self.is_upstream(*to, *from) {
                    return Err("that wire would make a loop".into());
                }
                self.node_mut(*to)?.inputs[*input] = Some(*from);
            }
            Edit::Disconnect { to, input } => {
                *self.node_mut(*to)?.inputs.get_mut(*input).ok_or("that input does not exist")? = None;
            }
            Edit::View(id) => {
                self.node_mut(*id)?;
                self.viewed = Some(*id);
            }
            Edit::Bypass(id) => {
                let n = self.node_mut(*id)?;
                if matches!(n.kind, Kind::Read | Kind::Write) {
                    return Err(format!("{} has nothing to bypass", n.name));
                }
                n.bypass ^= true;
            }
            Edit::Freeze(id) => {
                let now = Arc::new(self.clone());
                let n = self.node_mut(*id)?;
                if n.kind == Kind::Write {
                    return Err(format!("{} has no output to freeze", n.name));
                }
                n.frozen = if n.frozen.is_some() { None } else { Some(now) };
            }
            Edit::AddRow(id) => {
                let n = self.node_mut(*id)?;
                if n.kind != Kind::Blend || n.rows() == MAX_ROWS {
                    return Err(format!("{} cannot take another row", n.name));
                }
                n.params.extend(Kind::Blend.params().iter().map(Param::default));
                n.inputs.extend([None, None]);
            }
            Edit::RemoveRow { id, row } => {
                let n = self.node_mut(*id)?;
                if n.rows() < 2 || *row >= n.rows() {
                    return Err(format!("{} needs at least one row", n.name));
                }
                n.params.drain(row * 2..row * 2 + 2);
                n.inputs.drain(row * 2 + 1..row * 2 + 3);
            }
        }
        Ok(())
    }
}

/// Follows freeze, bypass and Write to the node whose pixels are really wanted.
/// `None` when an input on the way is not connected.
pub fn resolve(mut doc: &Doc, mut id: NodeId) -> Option<(&Doc, NodeId, &Node)> {
    loop {
        let n = doc.nodes.get(&id)?;
        if let Some(then) = &n.frozen {
            doc = then;
        } else if n.bypass || n.kind == Kind::Write {
            id = (*n.inputs.first()?)?;
        } else {
            return Some((doc, id, n));
        }
    }
}

/// Files read by everything upstream of a node.
pub fn sources(doc: &Doc, id: NodeId) -> Vec<PathBuf> {
    let (mut out, mut seen, mut todo) = (vec![], std::collections::HashSet::new(), vec![(doc, id)]);
    while let Some((doc, id)) = todo.pop() {
        let Some((doc, id, n)) = resolve(doc, id) else { continue };
        if !seen.insert((std::ptr::from_ref(doc), id)) {
            continue;
        }
        if n.kind == Kind::Read && !out.contains(&n.path().to_path_buf()) {
            out.push(n.path().to_path_buf());
        }
        todo.extend(n.inputs.iter().flatten().map(|i| (doc, *i)));
    }
    out
}

/// Cache keys: a hash of everything that decides a node's pixels, and nothing else.
pub struct Keys<'a> {
    memo: HashMap<(*const Doc, NodeId), u64>,
    /// Identifies a file's current content, for example from its size and time.
    stat: &'a dyn Fn(&Path) -> u64,
}

impl<'a> Keys<'a> {
    pub fn new(stat: &'a dyn Fn(&Path) -> u64) -> Self {
        Self { memo: HashMap::new(), stat }
    }

    /// Key that ignores file contents, so it never touches the disk.
    pub fn of(doc: &Doc, id: NodeId) -> u64 {
        Keys::new(&|_| 0).key(doc, id)
    }

    pub fn key(&mut self, doc: &Doc, id: NodeId) -> u64 {
        let Some((doc, id, n)) = resolve(doc, id) else { return 0 };
        if let Some(k) = self.memo.get(&(std::ptr::from_ref(doc), id)) {
            return *k;
        }
        let mut h = DefaultHasher::new();
        n.kind.hash(&mut h);
        for p in &n.params {
            match p {
                Value::Float(v) => v.to_bits().hash(&mut h),
                Value::Choice(v) => v.hash(&mut h),
                Value::Path(p) => (p, (self.stat)(p)).hash(&mut h),
                Value::Curve(c) => c.iter().flatten().for_each(|v| v.to_bits().hash(&mut h)),
            }
        }
        n.mix.to_bits().hash(&mut h);
        for i in &n.inputs {
            i.map(|i| self.key(doc, i)).hash(&mut h);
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

    fn apply(&self, doc: &mut Doc, forward: bool) {
        for (id, before, after) in &self.nodes {
            match if forward { after } else { before } {
                Some(n) => doc.nodes.insert(*id, n.clone()),
                None => doc.nodes.remove(id),
            };
        }
        doc.viewed = self.viewed[forward as usize];
    }
}

struct Step {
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
    pub fn run(&mut self, doc: &mut Doc, edit: Edit) -> Result<Ran, String> {
        let mut next = doc.clone();
        next.apply(&edit)?;
        let patch = Patch::between(doc, &next);
        if patch.is_empty() {
            return Ok(Ran::Nothing);
        }
        let text = edit.text(doc);
        *doc = next;
        self.redo.clear();
        let key = edit.gesture_key();
        if self.joining
            && key.is_some()
            && let Some(last) = self.undo.last_mut().filter(|s| s.edit.gesture_key() == key)
        {
            // Same single node, so only its final state changes.
            last.patch.nodes[0].2 = patch.nodes[0].2.clone();
            (last.edit, last.text) = (edit, text.clone());
            return Ok(Ran::Joined(text));
        }
        self.undo.push(Step { edit, text: text.clone(), patch });
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.joining = true;
        Ok(Ran::New(text))
    }

    /// Call when the mouse is up: the next edit starts a new undo step.
    pub fn end_gesture(&mut self) {
        self.joining = false;
    }

    /// Returns the text of the command that was undone.
    pub fn undo(&mut self, doc: &mut Doc) -> Option<String> {
        let s = self.undo.pop()?;
        s.patch.apply(doc, false);
        self.joining = false;
        let text = s.text.clone();
        self.redo.push(s);
        Some(text)
    }

    pub fn redo(&mut self, doc: &mut Doc) -> Option<String> {
        let s = self.redo.pop()?;
        s.patch.apply(doc, true);
        self.joining = false;
        let text = s.text.clone();
        self.undo.push(s);
        Some(text)
    }

    pub fn can(&self) -> [bool; 2] {
        [!self.undo.is_empty(), !self.redo.is_empty()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(d: &mut Doc, h: &mut History, e: Edit) {
        h.end_gesture();
        assert!(!matches!(h.run(d, e.clone()).unwrap(), Ran::Nothing), "{e:?} changed nothing");
    }

    #[test]
    fn every_command_undoes_and_redoes_exactly() {
        let edits = [
            Edit::Add { kind: Kind::Blur, pos: pos2(5.0, 6.0) },
            Edit::Connect { from: 2, to: 6, input: 1 },
            Edit::Move { id: 6, pos: pos2(50.0, 60.0) },
            Edit::Set { id: 1, param: 0, value: Value::Float(1.5) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [0.5, 0.7], [1.0, 1.0]]) },
            Edit::Mix { id: 3, value: 0.4 },
            Edit::Bypass(2),
            Edit::Freeze(3),
            Edit::AddRow(4),
            Edit::Connect { from: 1, to: 4, input: 3 },
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::Duplicate(1),
            Edit::Disconnect { to: 5, input: 0 },
            Edit::View(6),
            Edit::Delete(6),
            Edit::Delete(2),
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
        h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(9.0) }).unwrap();
        h.undo(&mut d);
        assert_eq!(d.nodes[&1].float(0), 4.9);
        h.undo(&mut d);
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn bad_wires_and_values_are_refused() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for e in [
            Edit::Connect { from: 4, to: 1, input: 0 }, // loop
            Edit::Connect { from: 1, to: 1, input: 1 }, // onto itself
            Edit::Connect { from: 5, to: 1, input: 0 }, // Write has no output
            Edit::Connect { from: 0, to: 1, input: 7 },
            Edit::Set { id: 1, param: 0, value: Value::Float(f32::NAN) },
            Edit::Set { id: 1, param: 0, value: Value::Choice(0) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.5, 0.0], [0.5, 1.0]]) },
            Edit::Bypass(0),
            Edit::Freeze(5),
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::Delete(99),
        ] {
            assert!(h.run(&mut d, e.clone()).is_err(), "{e:?} was accepted");
        }
        assert_eq!(d, before);
        assert!(h.undo(&mut d).is_none());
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
}
