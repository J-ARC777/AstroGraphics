//! Nodes that hold other nodes: subgraphs and merged runs.
//!
//! A subgraph can be opened and worked in like the main graph: see [`Doc::level`] and [`Doc::put`]. It is
//! live. Before cooking, [`Doc::flat`] puts its inner nodes back into the graph, so the
//! engine never sees it. A merged node is a subgraph with a snapshot of the graph it was merged in, and
//! a file with the pixels that came out of it. It keeps them when nodes above it change, and shows as stale
//! until it is run again.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use egui::{pos2, vec2};

use crate::application::graph::doc::{DOWN, Doc, Frozen, Keys, Kind, Node, NodeId, Source, Value, accepts, origin};
use crate::application::spec::Ty;

/// An input socket of an inner node.
pub type Socket = (NodeId, usize);

/// The inside of a subgraph. Its Input nodes, in the order of their numbers, are the subgraph's inputs.
#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub doc: Arc<Doc>,
    /// The inner node whose output is the subgraph's.
    pub out: NodeId,
    /// The user chose the output. Otherwise it is the last node of the stack.
    pub fixed: bool,
}

impl Group {
    /// What a new subgraph holds: a way in and a way out.
    pub fn empty() -> Self {
        let mut d = Doc::default();
        let from = d.add(Kind::Input, pos2(24.0, 80.0));
        let out = d.add(Kind::Output, pos2(744.0, 80.0));
        d.node_mut(out).expect("just added").inputs[0] = Some(from);
        Self { doc: Arc::new(d), out, fixed: false }
    }

    /// The node that the output comes from. An Output node only says which one that is.
    pub fn end(&self) -> NodeId {
        let out = self.doc.nodes.get(&self.out).filter(|n| n.kind == Kind::Output);
        out.and_then(|n| n.inputs[0]).unwrap_or(self.out)
    }

    /// Which output of that node it is.
    fn end_out(&self) -> usize {
        let out = self.doc.nodes.get(&self.out).filter(|n| n.kind == Kind::Output);
        out.map_or(0, |n| n.out_of(0))
    }

    pub fn inputs(&self) -> Vec<Ty> {
        self.doc.doors().iter().filter_map(|i| self.doc.nodes[i].output()).collect()
    }

    pub fn output(&self) -> Option<Ty> {
        self.doc.nodes.get(&self.out)?.output()
    }

    /// Number of operations, those in inner subgraphs included.
    pub fn ops(&self) -> usize {
        let real = self
            .doc
            .nodes
            .values()
            .filter(|n| !matches!(n.kind, Kind::Input | Kind::Output | Kind::Dot | Kind::Frame | Kind::Reel));
        real.map(|n| n.group.as_ref().map_or(1, |g| g.ops())).sum()
    }

    /// For groups read from a file.
    pub fn check(&self) -> Result<(), String> {
        if self.output().is_none() || self.doc.nodes.values().any(|n| n.kind == Kind::Write) {
            return Err("the inside of a subgraph does not fit together".into());
        }
        Ok(())
    }

    /// Finds the output again after its inside changed from `old`. `pick` is a node the user chose for it;
    /// choosing the same one again leaves the choice to the app.
    fn settle(mut self, old: &Group, pick: Option<NodeId>) -> Result<Self, String> {
        // The user decides with an Output node.
        if let Some(out) = self.doc.nodes.iter().find(|(_, n)| n.kind == Kind::Output).map(|(i, _)| *i) {
            let ty = pick.filter(|p| *p != out).and_then(|p| Some((p, self.doc.nodes.get(&p)?.output()?)));
            if let Some((p, ty)) = ty {
                let n = Arc::make_mut(&mut self.doc).node_mut(out)?;
                n.wire(0, Some((p, 0)));
                n.follow(ty);
            }
            (self.out, self.fixed) = (out, false);
            return Ok(self);
        }
        if let Some(p) = pick {
            let again = self.fixed && self.out == p;
            (self.out, self.fixed) = (p, !again);
        }
        let gives = |id: &NodeId| self.doc.nodes.get(id).is_some_and(|n| n.output().is_some());
        if !gives(&self.out) {
            let last = || {
                let all = self.doc.nodes.iter().filter(|(i, _)| gives(i));
                all.max_by(|a, b| a.1.pos.x.total_cmp(&b.1.pos.x)).map(|(i, _)| *i)
            };
            let heir = old.doc.chain(self.out).into_iter().find(|i| gives(i)).or_else(last);
            self.out = heir.ok_or("a subgraph needs at least one node that puts something out")?;
            self.fixed = false;
        }
        if !self.fixed {
            self.out = self.doc.furthest(self.out);
        }
        Ok(self)
    }
}

/// First number for inner nodes in a flat graph. Out of reach of the numbers users create.
const INNER: NodeId = 1 << 30;

/// Where the nodes of a flat graph come from. A path is the subgraphs to go through, then the node.
#[derive(Clone, Default)]
pub struct Places {
    /// Number in the flat graph by path.
    pub at: HashMap<Vec<NodeId>, NodeId>,
    /// The deepest path to each flat node.
    pub place: HashMap<NodeId, Vec<NodeId>>,
}

fn join(path: &[NodeId], id: NodeId) -> Vec<NodeId> {
    path.iter().copied().chain([id]).collect()
}

impl Doc {
    /// The Input nodes: the way into a subgraph.
    pub fn doors(&self) -> Vec<NodeId> {
        self.nodes.iter().filter(|(_, n)| n.kind == Kind::Input).map(|(i, _)| *i).collect()
    }

    /// The last node below this one that puts out the same type.
    fn furthest(&self, from: NodeId) -> NodeId {
        let ty = self.nodes[&from].output();
        let below = |id: NodeId| {
            let (mut seen, mut todo) = (BTreeSet::new(), vec![id]);
            while let Some(i) = todo.pop() {
                let fed = self.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(i))).map(|(k, _)| *k);
                todo.extend(fed.filter(|k| seen.insert(*k)).collect::<Vec<_>>());
            }
            seen.retain(|i| self.nodes[i].output() == ty);
            seen
        };
        let ends: Vec<_> = below(from).into_iter().filter(|i| below(*i).is_empty()).collect();
        // With several ends nobody can know which one is meant.
        if let [end] = ends[..] { end } else { from }
    }

    /// The graph inside the subgraphs on a path. `None` when there is no such place.
    pub fn level(&self, path: &[NodeId]) -> Option<&Doc> {
        path.iter().try_fold(self, |d, id| Some(&*d.nodes.get(id)?.group.as_ref()?.doc))
    }

    /// The subgraph a path leads to.
    pub fn group_at(&self, path: &[NodeId]) -> Option<&Group> {
        let (id, above) = path.split_last()?;
        self.level(above)?.nodes.get(id)?.group.as_deref()
    }

    /// Puts a changed graph back at its place. The subgraphs around it follow: their inputs, and their
    /// output. `pick` is a node the user chose as the output.
    pub fn put(&mut self, path: &[NodeId], level: Doc, pick: Option<NodeId>) -> Result<(), String> {
        let Some((id, rest)) = path.split_first() else {
            *self = level;
            return Ok(());
        };
        let mut n = Node::clone(self.nodes.get(id).ok_or("that subgraph no longer exists")?);
        let old = n.group.clone().ok_or("that node is no subgraph")?;
        let (doc, pick) = match rest {
            [] => (level, pick),
            _ => {
                let mut d = Doc::clone(&old.doc);
                d.put(rest, level, pick)?;
                (d, None)
            }
        };
        let shape = |d: &Doc| d.nodes.iter().map(|(i, n)| (*i, n.inputs.clone(), n.output())).collect::<Vec<_>>();
        let changed = pick.is_some() || shape(&doc) != shape(&old.doc);
        let mut g = Group { doc: Arc::new(doc), ..*old };
        if changed {
            g = g.settle(&old, pick)?;
            let was = old.doc.doors();
            let from = |d: &NodeId| was.iter().position(|w| w == d).and_then(|k| n.source(k));
            let from: Vec<_> = g.doc.doors().iter().map(from).collect();
            n.inputs = vec![None; from.len()];
            from.into_iter().enumerate().for_each(|(k, f)| n.wire(k, f));
        }
        n.group = Some(Arc::new(g));
        self.nodes.insert(*id, Arc::new(n));
        if changed {
            self.drop_misfits();
        }
        Ok(())
    }

    /// Takes off wires whose ends no longer have fitting types.
    pub fn drop_misfits(&mut self) {
        let out: HashMap<NodeId, Option<Ty>> = self.nodes.iter().map(|(i, n)| (*i, n.output())).collect();
        for n in self.nodes.values_mut() {
            let sockets = n.sockets();
            let fits = |i: &Option<NodeId>, ty: Ty| i.is_none_or(|i| out[&i].is_some_and(|o| accepts(o, ty)));
            if !n.inputs.iter().zip(&sockets).all(|(i, ty)| fits(i, *ty)) {
                let n = Arc::make_mut(n);
                n.inputs.iter_mut().zip(sockets).filter(|(i, ty)| !fits(i, *ty)).for_each(|(i, _)| *i = None);
            }
        }
    }

    /// With the subgraphs on a path live, so that the nodes in them can be shown even when they are merged.
    pub fn opened(&self, path: &[NodeId]) -> Doc {
        let mut d = self.clone();
        if let Some((id, rest)) = path.split_first()
            && let Some(n) = d.nodes.get_mut(id)
            && let Some(g) = n.group.clone()
        {
            let n = Arc::make_mut(n);
            (n.frozen, n.bypass) = (None, false);
            n.group = Some(Arc::new(Group { doc: Arc::new(g.doc.opened(rest)), ..*g }));
        }
        d
    }

    /// The graph with the contents of every live subgraph in its place. The inner output node takes
    /// the subgraph's number. The numbers of the others depend only on where they are.
    pub fn flat(&self) -> (Doc, Places) {
        let mut d = self.clone();
        let mut p = Places::default();
        for id in d.nodes.keys() {
            p.at.insert(vec![*id], *id);
            p.place.insert(*id, vec![*id]);
        }
        let mut todo: Vec<(NodeId, Vec<NodeId>)> =
            d.nodes.iter().filter(|(_, n)| n.is_live_group()).map(|(i, _)| (*i, vec![*i])).collect();
        while let Some((id, path)) = todo.pop() {
            let shell = d.nodes[&id].clone();
            let Some(g) = &shell.group else { continue };
            let mut new = HashMap::new();
            for i in g.doc.nodes.keys() {
                let inner = join(&path, *i);
                let number = if *i == g.out {
                    id
                } else {
                    let mut h = DefaultHasher::new();
                    inner.hash(&mut h);
                    let first = (h.finish() % INNER as u64) as NodeId;
                    (0..).map(|k| INNER + (first + k) % INNER).find(|n| !p.place.contains_key(n)).unwrap()
                };
                new.insert(*i, number);
                p.at.insert(inner.clone(), number);
                p.place.insert(number, inner);
            }
            let doors = g.doc.doors();
            for (i, n) in &g.doc.nodes {
                let mut n = Node::clone(n);
                n.binds.clear(); // the values are in the parameters
                n.inputs.iter_mut().flatten().for_each(|i| *i = new[i]);
                n.outs.retain(|_, o| new.get(&o.0).map(|f| o.0 = *f).is_some());
                if let Some(k) = doors.iter().position(|d| d == i) {
                    n.inputs = vec![None];
                    n.wire(0, shell.source(k)); // passes it on, see `resolve`
                }
                if n.is_live_group() {
                    todo.push((new[i], join(&path, *i)));
                }
                d.nodes.insert(new[i], Arc::new(n));
            }
        }
        d.part_outputs(&mut p);
        d.lend_sizes(&mut p);
        (d, p)
    }

    /// Connects every node that only needs a size, and has no wire for it, to an image that has one. So nothing
    /// that works on a flat graph has to know about it.
    fn lend_sizes(&mut self, p: &mut Places) {
        let alone = |(id, n): (&NodeId, &Arc<Node>)| (n.kind.spec().free && n.inputs[0].is_none()).then_some(*id);
        for id in self.nodes.iter().filter_map(alone).collect::<Vec<_>>() {
            let Some(mut from) = self.size_for(id) else { continue };
            let lent = Some(if self.masks_only(id) == Some(true) { 1 } else { 3 });
            let n = Node::clone(&self.nodes[&id]);
            if n.kind.has_strip() && (n.mix < 1.0 || n.inputs[1].is_some() || n.bypass) {
                // Mix, mask and bypass would bring in the image that only gives the size. They get a black one.
                let mut black = Node::new(n.kind, n.name.clone(), n.pos);
                (0..n.params.len()).for_each(|i| black.params[i] = Value::Float(0.0));
                (black.inputs[0], black.lent) = (Some(from), lent);
                let mut h = DefaultHasher::new();
                (&p.place[&id], "black").hash(&mut h);
                let first = (h.finish() % INNER as u64) as NodeId;
                from = (0..).map(|k| INNER + (first + k) % INNER).find(|n| !p.place.contains_key(n)).unwrap();
                p.place.insert(from, p.place[&id].clone());
                self.nodes.insert(from, Arc::new(black));
            }
            let n = Arc::make_mut(self.nodes.get_mut(&id).expect("just seen"));
            (n.inputs[0], n.lent) = (Some(from), lent);
        }
    }

    /// Whether every wire from a node goes to a mask input. Nothing if there is no wire.
    pub fn masks_only(&self, id: NodeId) -> Option<bool> {
        let mut only = None;
        // One that only shows it does not count.
        let fed = self.nodes.iter().filter(|(_, n)| n.kind != Kind::Reel && n.inputs.contains(&Some(id)));
        for (i, n) in fed {
            let on = if matches!(n.kind, Kind::Dot | Kind::Input | Kind::Output) {
                self.masks_only(*i)
            } else {
                let to = n.sockets().into_iter().zip(&n.inputs).filter(|(_, from)| **from == Some(id));
                Some(to.map(|(ty, _)| ty).all(|ty| ty == Ty::Mask))
            };
            only = on.map(|on| on && only != Some(false)).or(only);
        }
        only
    }

    /// The image whose size a node takes that has no input: the one that the nearest node after it works on, or
    /// else the first file.
    pub fn size_for(&self, id: NodeId) -> Option<NodeId> {
        let (mut seen, mut next) = (HashSet::from([id]), vec![id]);
        while !next.is_empty() {
            let mut after = vec![];
            for (i, n) in self.nodes.iter().filter(|(_, n)| n.inputs.iter().flatten().any(|f| next.contains(f))) {
                if n.kind == Kind::Reel || !seen.insert(*i) {
                    continue;
                }
                after.push(*i);
                let images = n.sockets().into_iter().zip(&n.inputs).filter(|(ty, _)| *ty == Ty::Image);
                let mut images = images.filter_map(|(_, from)| *from);
                if let Some(from) = images.find(|f| self.ends_in_image(*f) && !self.is_upstream(id, *f)) {
                    return Some(from);
                }
            }
            next = after;
        }
        self.nodes.iter().find(|(i, n)| n.kind.reads() && self.ends_in_image(**i)).map(|(i, _)| *i)
    }

    /// Makes every node put out one image. The choice in a node with several outputs says which one the view
    /// shows. For a wire from another output there is a twin of the node, which only differs in that choice. So
    /// nothing that works on a flat graph has to know about outputs.
    fn part_outputs(&mut self, p: &mut Places) {
        // A frozen node shows what it was, whatever its parameters say now.
        let shows = |n: &Node, param: usize| {
            let was = n.frozen.as_ref().and_then(|f| f.doc.nodes.get(&f.id)).filter(|w| w.kind == n.kind);
            was.map_or(n.choice(param), |w| w.choice(param))
        };
        let mut twins: BTreeMap<Source, NodeId> = BTreeMap::new();
        let mut turned: Vec<(NodeId, usize, NodeId)> = vec![];
        for (id, n) in &self.nodes {
            for (from, out, k) in (0..n.inputs.len()).filter_map(|k| n.source(k).map(|(f, o)| (f, o, k))) {
                let Some(source) = self.nodes.get(&from) else { continue };
                let Some((param, _)) = source.kind.spec().outputs else { continue };
                if shows(source, param) == out {
                    continue;
                }
                let twin = *twins.entry((from, out)).or_insert_with(|| {
                    let mut h = DefaultHasher::new();
                    (&p.place[&from], "output", out).hash(&mut h);
                    let first = (h.finish() % INNER as u64) as NodeId;
                    let number = (0..).map(|k| INNER + (first + k) % INNER).find(|n| !p.place.contains_key(n)).unwrap();
                    p.place.insert(number, p.place[&from].clone());
                    number
                });
                turned.push((*id, k, twin));
            }
        }
        for (id, k, twin) in turned {
            Arc::make_mut(self.nodes.get_mut(&id).expect("just seen")).inputs[k] = Some(twin);
        }
        for n in self.nodes.values_mut().filter(|n| !n.outs.is_empty()) {
            Arc::make_mut(n).outs.clear();
        }
        // Last, so that their own inputs are right.
        for ((from, out), twin) in twins {
            let mut n = Node::clone(&self.nodes[&from]);
            let Some((param, _)) = n.kind.spec().outputs else { continue };
            n.params[param] = Value::Choice(out);
            if let Some(f) = &mut n.frozen {
                let mut was = Doc::clone(&f.doc);
                if let Ok(w) = was.node_mut(f.id) {
                    w.params[param] = Value::Choice(out);
                }
                *f = Frozen::new(Arc::new(was), f.id);
            }
            self.nodes.insert(twin, Arc::new(n));
        }
    }

    /// What a node at some level puts out now, to keep.
    pub fn snapshot(&self, path: &[NodeId], id: NodeId) -> Result<Frozen, String> {
        let mut d = self.opened(path);
        let mut level = d.level(path).ok_or("that subgraph no longer exists")?.clone();
        let n = level.node_mut(id)?;
        n.frozen = None;
        n.bypass &= n.group.is_none(); // the snapshot has the contents, for when the bypass ends
        d.put(path, level, None)?;
        let (flat, places) = d.flat();
        Ok(Frozen::new(Arc::new(flat), places.at[&join(path, id)]))
    }

    /// Puts nodes into one subgraph. Returns its number. Where the nodes have several outputs, the last
    /// node in the list is the one that comes out.
    pub fn group(&mut self, ids: &[NodeId]) -> Result<NodeId, String> {
        let mut inside: BTreeSet<NodeId> = ids.iter().copied().collect();
        // Data that nothing else uses goes along.
        for (id, _) in self.nodes.iter().filter(|(_, n)| n.is_data()) {
            let users = self.users(*id);
            if !users.is_empty() && users.iter().all(|(u, _)| inside.contains(u)) {
                inside.insert(*id);
            }
        }
        if inside.is_empty() {
            return Err("select the nodes to merge first".into());
        }
        for id in &inside {
            let n = self.nodes.get(id).ok_or("that node no longer exists")?;
            if n.kind == Kind::Write {
                return Err(format!("{} cannot go into a subgraph", n.name));
            }
            if n.kind == Kind::StarNet && n.result.is_none() {
                return Err(format!("{} has no result yet; run it first", n.name));
            }
        }
        // Nodes outside that the selection feeds must not lead back in.
        let between = |id: &NodeId| {
            !inside.contains(id)
                && inside.iter().any(|i| self.is_upstream(*id, *i))
                && inside.iter().any(|i| self.is_upstream(*i, *id))
        };
        if let Some(id) = self.nodes.keys().find(|i| between(i)) {
            return Err(format!("{} lies between the selected nodes; select it too", self.nodes[id].name));
        }
        // Where the pixels leave the selection.
        let fed =
            |id: NodeId| self.nodes.iter().filter(move |(_, n)| n.kind != Kind::Reel && n.inputs.contains(&Some(id)));
        let ends: Vec<NodeId> = (inside.iter().copied())
            .filter(|id| self.nodes[id].output().is_some())
            .filter(|id| fed(*id).any(|(to, _)| !inside.contains(to)) || fed(*id).next().is_none())
            .collect();
        let chosen = ids.last().copied().filter(|i| self.nodes[i].output().is_some());
        let out = match ends[..] {
            [out] => out,
            _ => chosen.or(ends.first().copied()).ok_or("the selection has no output")?,
        };
        // A subgraph has one output, so one of that node's goes out: the first that is used outside.
        let used = fed(out).filter(|(to, _)| !inside.contains(to));
        let used = used.flat_map(|(_, n)| (0..n.inputs.len()).filter_map(|k| n.source(k)));
        let part = used.filter(|s| s.0 == out).map(|s| s.1).min().unwrap_or(0);
        // One input per outside node, or output of one. The main chain comes first, then left to right.
        let mut order: Vec<NodeId> = inside.iter().copied().collect();
        order.sort_by(|a, b| self.nodes[a].pos.x.total_cmp(&self.nodes[b].pos.x));
        let main = self.chain(out).into_iter().take_while(|i| inside.contains(i)).last().unwrap_or(out);
        order.retain(|i| *i != main);
        order.insert(0, main);
        let mut feeds: Vec<(Source, Vec<Socket>)> = vec![];
        let mut inner = BTreeMap::new();
        for id in order {
            let mut n = Node::clone(&self.nodes[&id]);
            n.binds.retain(|b| inside.contains(&b.from));
            n.routes.retain(|_, r| inside.contains(&r.0));
            for i in 0..n.inputs.len() {
                let Some(f) = n.source(i).filter(|f| !inside.contains(&f.0)) else { continue };
                n.wire(i, None);
                match feeds.iter_mut().find(|(o, _)| *o == f) {
                    Some((_, sockets)) => sockets.push((id, i)),
                    None => feeds.push((f, vec![(id, i)])),
                }
            }
            inner.insert(id, Arc::new(n));
        }
        let pos = self.nodes[&out].pos;
        let (from, feeds): (Vec<_>, Vec<_>) = feeds.into_iter().unzip();
        let mut inner = Doc::build(inner, None)?;
        inner.add_doors(&feeds)?;
        let end = inner.add_end((out, part))?;
        let group = Group { doc: Arc::new(inner), out: end, fixed: false };
        let center = middle(inside.iter().map(|i| &*self.nodes[i]));
        let new = self.add(Kind::Group, center.unwrap_or(pos));
        let n = self.node_mut(new)?;
        n.group = Some(Arc::new(group));
        n.inputs = vec![None; from.len()];
        from.into_iter().enumerate().for_each(|(k, f)| n.wire(k, Some(f)));
        self.nodes.retain(|i, _| !inside.contains(i));
        self.rewire(out, Some(part), Some((new, 0)));
        // Also the steps that a reel outside showed. The subgraph gives only its last one.
        inside.iter().for_each(|e| self.rewire(*e, None, None));
        self.drop_misfits();
        if self.viewed.is_some_and(|v| inside.contains(&v)) {
            self.viewed = Some(new);
        }
        Ok(new)
    }

    /// Adds an Output node behind an output.
    pub fn add_end(&mut self, from: Source) -> Result<NodeId, String> {
        let n = self.nodes.get(&from.0).ok_or("the selection has no output")?;
        let (pos, ty) = (n.pos, n.output().ok_or("the selection has no output")?);
        let end = self.add(Kind::Output, pos + vec2(360.0, 0.0));
        let n = self.node_mut(end)?;
        n.wire(0, Some(from));
        n.follow(ty);
        Ok(end)
    }

    /// Gives each group of open sockets an Input node.
    pub fn add_doors(&mut self, feeds: &[Vec<Socket>]) -> Result<(), String> {
        for (k, sockets) in feeds.iter().enumerate() {
            let wrong = "the inside of a subgraph does not fit together";
            let ty = |s: &Socket| self.nodes.get(&s.0).and_then(|n| n.sockets().get(s.1).copied());
            let types: Vec<Ty> = sockets.iter().map(ty).collect::<Option<_>>().ok_or(wrong)?;
            // A mask socket is the stricter one only for what it shows, so any image socket wins.
            let ty = types.iter().find(|t| **t != Ty::Mask).or(types.first()).ok_or(wrong)?;
            let first = self.nodes[&sockets[0].0].pos;
            let door = self.add(Kind::Input, first + vec2(-360.0, 150.0 * k as f32));
            let n = self.node_mut(door)?;
            n.params[0] = Value::Choice(match ty {
                Ty::Mask => 1,
                Ty::Points => 2,
                _ => 0,
            });
            for (id, i) in sockets {
                let socket = self.node_mut(*id)?.inputs.get_mut(*i).filter(|s| s.is_none()).ok_or(wrong)?;
                *socket = Some(door);
            }
        }
        Ok(())
    }

    /// Puts the contents of a subgraph or merged node back into the graph.
    pub fn unpack(&mut self, id: NodeId) -> Result<(), String> {
        let shell = self.nodes.get(&id).ok_or("that node no longer exists")?.clone();
        let Some(g) = &shell.group else {
            if shell.result.is_none() {
                return Err(format!("{} is not baked", shell.name));
            }
            self.node_mut(id)?.result = None;
            return Ok(());
        };
        let doors = g.doc.doors();
        let contents = || g.doc.nodes.iter().filter(|(i, n)| !doors.contains(i) && n.kind != Kind::Output);
        // Names used before come back, unless a node outside has taken one.
        let mut taken: HashSet<String> =
            self.nodes.iter().filter(|(i, _)| **i != id).map(|(_, n)| n.name.clone()).collect();
        let clash: HashSet<NodeId> =
            contents().filter(|(_, n)| !taken.insert(n.name.clone())).map(|(i, _)| *i).collect();
        // Back around the place of the subgraph, which was put in the middle of them.
        let up = if shell.small { vec2(0.0, DOWN) } else { vec2(0.0, 0.0) };
        let shift = middle(contents().map(|(_, n)| &**n)).map_or(up, |m| shell.pos - up - m);
        let new: HashMap<NodeId, NodeId> = contents().map(|(i, n)| (*i, self.add(n.kind, n.pos + shift))).collect();
        // What an Input node passed on now comes straight from outside.
        let source = |(i, out): Source| match doors.iter().position(|d| *d == i) {
            Some(k) => shell.source(k),
            None => new.get(&i).map(|i| (*i, out)), // an Output node with nothing on it
        };
        for (i, n) in contents() {
            let mut n = Node::clone(n);
            for k in 0..n.inputs.len() {
                n.wire(k, n.source(k).and_then(source));
            }
            n.binds.iter_mut().for_each(|b| b.from = new[&b.from]);
            n.routes.retain(|_, r| new.get(&r.0).map(|f| r.0 = *f).is_some());
            if clash.contains(i) {
                let free = (1..).map(|k| format!("{} {k}", n.kind.name())).find(|s| !taken.contains(s));
                n.name = free.unwrap();
                taken.insert(n.name.clone());
            }
            n.pos += shift;
            self.nodes.insert(new[i], Arc::new(n));
        }
        self.nodes.remove(&id);
        let end = source((g.end(), g.end_out()));
        self.rewire(id, None, end);
        if self.viewed == Some(id) {
            self.viewed = end.map(|e| e.0);
        }
        self.drop_misfits();
        Ok(())
    }

    /// Everything that took pixels from `from`, or only from one of its outputs, takes them from `to`.
    fn rewire(&mut self, from: NodeId, out: Option<usize>, to: Option<Source>) {
        for n in self.nodes.values_mut().filter(|n| n.inputs.contains(&Some(from))) {
            let n = Arc::make_mut(n);
            for k in 0..n.inputs.len() {
                if n.source(k).is_some_and(|s| s.0 == from && out.is_none_or(|o| o == s.1)) {
                    n.wire(k, to);
                }
            }
        }
    }

    /// Keeps the node's current result. For a subgraph this makes it merged.
    /// Inside a subgraph, `History` corrects the snapshot: it needs what is around.
    pub fn freeze(&mut self, id: NodeId) -> Result<(), String> {
        let now = self.snapshot(&[], id)?;
        self.node_mut(id)?.frozen = Some(now);
        Ok(())
    }

    /// Decides what a StarNet run works on. A result made from something else is stale.
    /// `self` must be flat.
    pub fn starnet_key(&self, id: NodeId) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some((doc, _, n)) = origin(self, id).filter(|r| r.2.kind == Kind::StarNet) else { return 0 };
        let mut h = DefaultHasher::new();
        (n.choice(0), n.choice(2)).hash(&mut h);
        n.inputs[0].map(|i| Keys::of(doc, i)).hash(&mut h);
        h.finish()
    }

    /// Paths of merged nodes whose result no longer matches what is above them. Looks at every level
    /// that is live.
    pub fn stale(&self) -> HashSet<Vec<NodeId>> {
        let (flat, places) = self.flat();
        let mut out = HashSet::new();
        for (path, flat_id) in &places.at {
            let (id, above) = path.split_last().unwrap();
            let n = &self.level(above).unwrap().nodes[id];
            let old = match &n.result {
                Some(r) => n.frozen.is_none() && flat.starnet_key(*flat_id) != r.key,
                None if n.group.is_some() && n.frozen.is_some() => {
                    let now = self.snapshot(above, *id).map(|s| Keys::of(&s.doc, s.id));
                    now.is_ok_and(|k| k != Keys::of(&flat, *flat_id))
                }
                None => false,
            };
            if old {
                out.insert(path.clone());
            }
        }
        out
    }
}

/// Where a node must be to lie in the middle of others, on the grid. Frames only surround them.
fn middle<'a>(nodes: impl Iterator<Item = &'a Node>) -> Option<egui::Pos2> {
    let all: Vec<&Node> = nodes.collect();
    let some: Vec<&&Node> = all.iter().filter(|n| n.kind != Kind::Frame || all.len() == 1).collect();
    let sum = some.iter().fold(vec2(0.0, 0.0), |s, n| s + n.pos.to_vec2() + n.size() * 0.5);
    let at = sum / some.len() as f32 - vec2(150.0, 54.0);
    let grid = |v: f32| (v / 36.0).round() * 36.0;
    at.is_finite().then(|| egui::pos2(grid(at.x), grid(at.y)))
}

impl Doc {
    /// Places below or beside others may be taken after an unpack; nothing overlaps if it was not moved.
    pub fn shift(&mut self, ids: &[NodeId], by: egui::Vec2) -> Result<(), String> {
        if !by.is_finite() {
            return Err("that position is not valid".into());
        }
        ids.iter().try_for_each(|id| self.node_mut(*id).map(|n| n.pos += by))?;
        // Turns count from the start of their wire. When only that moves, those in the middle stay where they are.
        let bent = |id: &NodeId, n: &Node| !ids.contains(id) && n.routes.values().any(|r| ids.contains(&r.0));
        for (_, n) in self.nodes.iter_mut().filter(|(id, n)| bent(id, n)) {
            for (_, turns) in Arc::make_mut(n).routes.values_mut().filter(|r| ids.contains(&r.0)) {
                let last = turns.len().saturating_sub(1);
                turns[..last]
                    .iter_mut()
                    .enumerate()
                    .skip(1)
                    .for_each(|(i, v)| *v -= if i % 2 == 1 { by.y } else { by.x });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Edit, History, Hook, Ran, Value};

    fn run(d: &mut Doc, e: Edit) {
        let mut h = History::default();
        assert!(!matches!(h.run(d, e.clone()).unwrap(), Ran::Nothing), "{e:?} changed nothing");
    }
    fn refuse(d: &Doc, e: Edit) -> String {
        match History::default().run(&mut d.clone(), e.clone()) {
            Err(e) => e,
            Ok(_) => panic!("{e:?} was accepted"),
        }
    }
    fn key(d: &Doc, id: NodeId) -> u64 {
        Keys::of(&d.flat().0, id)
    }
    fn expose(v: f32) -> Edit {
        Edit::Set { id: 1, param: 0, value: Value::Float(v) }
    }

    #[test]
    fn merging_and_unpacking_keep_the_pixels() {
        let before = Doc::starter();
        for bake in [false, true] {
            let mut d = before.clone();
            run(&mut d, Edit::Merge { ids: vec![2, 3, 4], bake });
            let id = d.last_added().unwrap();
            assert_eq!(d.nodes.len(), 4);
            assert_eq!((d.nodes[&id].inputs.clone(), d.nodes[&5].inputs[0]), (vec![Some(1)], Some(id)));
            assert_eq!(d.nodes[&id].is_merged(), bake);
            assert_eq!(key(&d, 5), key(&before, 5), "bake {bake}");
            run(&mut d, Edit::Unpack(id));
            assert_eq!(key(&d, 5), key(&before, 5));
            let names = |d: &Doc| {
                let mut v: Vec<_> =
                    d.nodes.values().map(|n| (n.name.clone(), n.pos.x as i32, n.pos.y as i32)).collect();
                v.sort();
                v
            };
            assert_eq!(names(&d), names(&before), "names and places come back");
        }
    }

    #[test]
    fn a_merged_node_goes_stale_and_a_subgraph_follows() {
        let mut d = Doc::starter();
        assert!(d.stale().is_empty());
        run(&mut d, Edit::Merge { ids: vec![2, 3, 4], bake: true });
        let id = d.last_added().unwrap();
        let first = key(&d, 5);
        run(&mut d, expose(2.0));
        assert_eq!(key(&d, 5), first, "merged pixels stay");
        assert_eq!(d.stale(), [vec![id]].into());
        run(&mut d, Edit::Rerun(id));
        assert!(d.stale().is_empty() && key(&d, 5) != first);
        run(&mut d, Edit::Thaw(id));
        let live = key(&d, 5);
        run(&mut d, expose(3.0));
        assert!(d.stale().is_empty() && key(&d, 5) != live, "a live subgraph follows its input");
    }

    #[test]
    fn groups_nest_freeze_and_copy() {
        let mut d = Doc::starter();
        run(&mut d, expose(1.0));
        run(&mut d, Edit::Freeze(1));
        let want = key(&d, 5);
        run(&mut d, Edit::Merge { ids: vec![3, 4, 2], bake: false });
        let inner = d.last_added().unwrap();
        run(&mut d, Edit::Merge { ids: vec![1, inner], bake: false });
        let outer = d.last_added().unwrap();
        assert_eq!((d.nodes[&outer].group.as_ref().unwrap().ops(), key(&d, 5)), (4, want));
        let (flat, places) = d.flat();
        assert!(flat.nodes.values().all(|n| n.group.is_none()));
        assert!(flat.nodes.keys().all(|i| d.nodes.contains_key(i) || places.place[i][0] == outer));
        run(&mut d, Edit::Duplicate(outer));
        let copy = d.last_added().unwrap();
        assert_eq!(key(&d, copy), key(&d, outer));
        run(&mut d, Edit::Freeze(outer));
        run(&mut d, Edit::Duplicate(outer));
        let copy = d.last_added().unwrap();
        assert_eq!(key(&d, copy), want, "a copy of a merged node keeps its pixels");
        run(&mut d, Edit::Unpack(outer));
        let inner = d.find("subgraph_1").unwrap();
        run(&mut d, Edit::Unpack(inner));
        assert_eq!(key(&d, 5), want);
        // A copy of a plain frozen node too.
        let mut d = Doc::starter();
        run(&mut d, Edit::Freeze(1));
        run(&mut d, Edit::Duplicate(1));
        run(&mut d, expose(2.0));
        assert_eq!(key(&d, 6), key(&d, 1));
    }

    #[test]
    fn a_source_can_be_merged_too() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        assert_eq!(d.before(1), Some(0));
        h.run(&mut d, Edit::Merge { ids: vec![0, 1], bake: true }).unwrap();
        let id = d.last_added().unwrap();
        assert!(d.nodes[&id].inputs.is_empty());
        assert_eq!((d.before(id), d.before(2)), (None, Some(id)));
    }

    #[test]
    fn selections_that_cannot_merge_are_refused() {
        let d = Doc::starter();
        let merge = |ids: &[NodeId]| refuse(&d, Edit::Merge { ids: ids.to_vec(), bake: true });
        assert!(merge(&[]).contains("select"));
        assert!(merge(&[4, 5]).contains("WRITE 1"));
        assert!(merge(&[2, 4]).contains("GAUSS BLUR 1 lies between"));
        assert!(refuse(&d, Edit::Unpack(1)).contains("not baked"));
        assert!(refuse(&d, Edit::Thaw(1)).contains("not baked"));
    }

    #[test]
    fn several_outputs_give_the_last_one_named() {
        let before = Doc::starter();
        for (ids, out) in [(vec![2, 3], 3), (vec![3, 2], 2)] {
            let mut d = before.clone();
            run(&mut d, Edit::Merge { ids, bake: false });
            let id = d.last_added().unwrap();
            assert_eq!(d.nodes[&id].group.as_ref().unwrap().end(), out);
            assert_eq!(key(&d, id), key(&before, out));
            // Only what took the chosen one is still wired.
            let fed = d.nodes[&4].inputs.iter().flatten().count();
            assert_eq!((fed, d.nodes[&4].inputs.contains(&Some(id))), (1, true));
        }
    }

    #[test]
    fn a_new_subgraph_passes_its_input_on_until_something_is_in_it() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        at(&mut d, &mut h, &[], Edit::Insert { kind: Kind::Group, after: 1 });
        let id = d.last_added().unwrap();
        assert_eq!(key(&d, 5), key(&Doc::starter(), 5));
        at(&mut d, &mut h, &[id], Edit::Insert { kind: Kind::Invert, after: 0 });
        let g = d.group_at(&[id]).unwrap();
        assert_eq!((g.end(), g.output()), (2, Some(Ty::Image)));
        assert_ne!(key(&d, 5), key(&Doc::starter(), 5));
        // A mask on the Output node makes the subgraph a mask.
        at(&mut d, &mut h, &[id], Edit::Place { kind: Kind::Luma, pos: pos2(0.0, 0.0), hook: Hook::From(2, 0) });
        at(&mut d, &mut h, &[id], Edit::Output(3));
        assert_eq!(d.nodes[&id].output(), Some(Ty::Mask));
        assert!(h.run_at(&mut d, &[id], Edit::Add { kind: Kind::Output, pos: pos2(0.0, 0.0) }).is_err());
        at(&mut d, &mut h, &[], Edit::Unpack(id));
        assert!(d.nodes.values().all(|n| !matches!(n.kind, Kind::Input | Kind::Output)));
    }

    #[test]
    fn starnet_results_go_stale() {
        let mut d = Doc::starter();
        run(&mut d, Edit::Insert { kind: Kind::StarNet, after: 1 });
        assert!(refuse(&d, Edit::Merge { ids: vec![6, 2], bake: true }).contains("run it first"));
        run(&mut d, Edit::Result { id: 6, path: "a.tif".into(), key: None });
        assert!(d.nodes[&6].is_merged() && d.stale().is_empty());
        run(&mut d, Edit::Mix { id: 6, value: 0.5 });
        run(&mut d, Edit::Set { id: 6, param: 1, value: Value::Choice(1) });
        assert!(d.stale().is_empty(), "mix and output need no new run");
        run(&mut d, expose(1.0));
        assert_eq!(d.stale(), [vec![6]].into());
        run(&mut d, Edit::Unpack(6));
        assert!(!d.nodes[&6].is_merged());
    }

    fn at(d: &mut Doc, h: &mut History, path: &[NodeId], e: Edit) {
        h.end_gesture();
        assert!(!matches!(h.run_at(d, path, e.clone()).unwrap(), Ran::Nothing), "{e:?} changed nothing");
    }

    #[test]
    fn an_imported_image_is_a_subgraph_that_shows_its_last_node() {
        let (mut d, mut h) = (Doc::blank(), History::default());
        let file = |s: &str| Edit::Import(s.into(), None);
        at(&mut d, &mut h, &[], file("D:/x/M 42 (final).tif"));
        let a = d.last_added().unwrap();
        assert_eq!((d.nodes[&a].name.as_str(), d.viewed), ("M 42 FINAL", Some(a)));
        assert_eq!(d.nodes[&1].inputs, [Some(a)], "the first one goes to Write");
        assert!(d.nodes.len() == 2 && d.nodes[&a].pos == Doc::blank().nodes[&0].pos, "in place of the empty Read");
        at(&mut d, &mut h, &[], file("D:/y/m 42 final.fits"));
        let b = d.last_added().unwrap();
        assert_eq!((d.nodes[&b].name.as_str(), d.nodes[&1].inputs[0]), ("M 42 FINAL 2", Some(a)));
        assert_ne!(d.nodes[&a].pos, d.nodes[&b].pos);

        let there = pos2(500.0, 300.0);
        let mut e = d.clone();
        at(&mut e, &mut History::default(), &[a], Edit::Import("D:/z/c.png".into(), Some(there)));
        let inner = e.level(&[a]).unwrap();
        let c = inner.last_added().unwrap();
        assert!(inner.nodes[&c].pos == there && inner.nodes[&c].name == "C" && e.nodes.len() == d.nodes.len());

        let out = |d: &Doc| d.group_at(&[a]).map(|g| (g.out, g.fixed)).unwrap();
        assert_eq!(out(&d), (0, false));
        at(&mut d, &mut h, &[a], Edit::Insert { kind: Kind::Exposure, after: 0 });
        at(&mut d, &mut h, &[a], Edit::Insert { kind: Kind::Curves, after: 1 });
        assert_eq!(out(&d), (2, false), "the output is the last node of the stack");
        at(&mut d, &mut h, &[a], Edit::View(0));
        assert_eq!((out(&d).0, d.viewed), (2, Some(b)), "looking at another node inside changes nothing outside");
        at(&mut d, &mut h, &[a], Edit::Output(1));
        at(&mut d, &mut h, &[a], Edit::Insert { kind: Kind::Blur, after: 2 });
        assert_eq!(out(&d), (1, true), "a chosen output stays");
        at(&mut d, &mut h, &[a], Edit::Output(1));
        assert_eq!(out(&d), (3, false));
        at(&mut d, &mut h, &[a], Edit::Delete(3));
        assert_eq!(out(&d), (2, false));
        at(&mut d, &mut h, &[a], Edit::Output(0));
        at(&mut d, &mut h, &[a], Edit::Delete(0));
        assert_eq!(out(&d), (2, false), "another node takes over from a deleted output");
        let before = d.clone();
        let none = h.run_at(&mut d, &[a], Edit::DeleteAll(vec![1, 2]));
        assert!(none.err().unwrap().contains("at least one node"));
        assert!(d.same_nodes(&before));
    }

    #[test]
    fn work_at_every_level_undoes_where_it_was_done() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        at(&mut d, &mut h, &[], Edit::Merge { ids: vec![1, 2, 3, 4], bake: false });
        let a = d.last_added().unwrap();
        let inner = d.group_at(&[a]).unwrap().doc.nodes.keys().copied().next().unwrap();
        at(&mut d, &mut h, &[a], Edit::Merge { ids: vec![inner], bake: false });
        let b = d.level(&[a]).unwrap().last_added().unwrap();
        let path = [a, b];
        let deep = d.level(&path).unwrap().clone();
        let door = deep.doors()[0];
        let node = *deep.nodes.keys().find(|i| **i != door).unwrap();
        let (key1, places1) = (key(&d, 5), d.flat().1.at);
        let before = d.clone();
        let set = |v| Edit::Set { id: node, param: 0, value: Value::Float(v) };
        for v in [1.0, 2.0] {
            h.run_at(&mut d, &path, set(v)).unwrap();
        }
        assert_ne!(key(&d, 5), key1, "what happens inside shows outside");
        assert_eq!(d.flat().1.at, places1, "nodes keep their numbers");
        assert!(!d.same_nodes(&before));
        assert_eq!(h.undo(&mut d).unwrap().1, path, "a drag is one step, at its level");
        assert!(d.same_nodes(&before) && key(&d, 5) == key1);
        // Freezing inside keeps what comes in from outside.
        at(&mut d, &mut h, &path, Edit::Freeze(node));
        assert_eq!(key(&d, 5), key1);
        at(&mut d, &mut h, &[], Edit::Set { id: 0, param: 0, value: Value::Path("other.tif".into()) });
        assert!(d.flat().0.nodes[&d.flat().1.at[&vec![a, b, node]]].frozen.is_some());
        // Merged inside: goes stale from outside, and can run again.
        at(&mut d, &mut h, &[a], Edit::Freeze(b));
        assert!(d.stale().is_empty());
        at(&mut d, &mut h, &path, Edit::Freeze(node));
        assert_eq!(d.stale(), [vec![a, b]].into());
        at(&mut d, &mut h, &[a], Edit::Rerun(b));
        assert!(d.stale().is_empty());
        let open = d.opened(&path).flat().0;
        assert!(open.nodes.values().all(|n| n.group.is_none()), "inside a merged one, its nodes can be seen");
        while h.undo(&mut d).is_some() {}
        assert_eq!(d.nodes, Doc::starter().nodes);
    }

    #[test]
    fn inputs_come_and_go_with_their_nodes() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        at(&mut d, &mut h, &[], Edit::Merge { ids: vec![2], bake: false });
        let a = d.last_added().unwrap();
        assert_eq!(d.nodes[&a].inputs, [Some(1)]);
        at(&mut d, &mut h, &[a], Edit::Add { kind: Kind::Input, pos: pos2(0.0, 300.0) });
        assert_eq!(d.nodes[&a].inputs, [Some(1), None]);
        at(&mut d, &mut h, &[], Edit::Connect { from: 0, to: a, input: 1, out: 0 });
        let second = *d.level(&[a]).unwrap().doors().last().unwrap();
        at(&mut d, &mut h, &[a], Edit::Set { id: second, param: 0, value: Value::Choice(2) });
        assert_eq!(d.nodes[&a].inputs, [Some(1), None], "an image does not fit a star input");
        at(&mut d, &mut h, &[], Edit::Connect { from: 0, to: a, input: 0, out: 0 });
        let first = d.level(&[a]).unwrap().doors()[0];
        at(&mut d, &mut h, &[a], Edit::Delete(first));
        assert_eq!(d.nodes[&a].inputs, [None]);
        for (path, kind, why) in [(vec![a], Kind::Write, "main graph"), (vec![], Kind::Input, "only a subgraph")] {
            let e = Edit::Add { kind, pos: pos2(0.0, 0.0) };
            assert!(h.run_at(&mut d, &path, e).err().unwrap().contains(why));
        }
    }

    #[test]
    fn a_subgraph_lies_in_the_middle_of_its_nodes() {
        let before = Doc::starter();
        for (small, by) in [(false, 0.0), (true, 0.0), (false, 72.0)] {
            let mut d = before.clone();
            run(&mut d, Edit::Merge { ids: vec![2, 3], bake: false });
            let id = d.last_added().unwrap();
            let mid = (before.nodes[&2].pos + before.nodes[&3].pos.to_vec2()) * 0.5;
            assert!((d.nodes[&id].pos - mid).abs().max_elem() <= 18.0, "{:?} {mid:?}", d.nodes[&id].pos);
            if small {
                run(&mut d, Edit::Small { ids: vec![id], on: true });
            }
            if by != 0.0 {
                run(&mut d, Edit::Shift { ids: vec![id], by: vec2(by, by) });
            }
            run(&mut d, Edit::Unpack(id));
            for old in [2, 3] {
                let n = &before.nodes[&old];
                let new = d.nodes.values().find(|m| m.name == n.name).unwrap();
                assert_eq!(new.pos, n.pos + vec2(by, by), "small {small}");
            }
        }
    }

    /// Read File 0, Exposure 1, Background Extract 6, Blend 4 with the corrected image and the background, Write 5.
    fn two_outputs() -> Doc {
        let mut d = Doc::starter();
        run(&mut d, Edit::Insert { kind: Kind::Background, after: 1 });
        run(&mut d, Edit::Connect { from: 6, to: 4, input: 0, out: 0 });
        run(&mut d, Edit::Connect { from: 6, to: 4, input: 1, out: 1 });
        d
    }

    /// Which output a flat graph takes from the Background Extract nodes in front of an input.
    fn taken(d: &Doc, id: NodeId, input: usize) -> usize {
        let (flat, _) = d.flat();
        let from = flat.nodes[&id].inputs[input].unwrap();
        let (_, _, n) = origin(&flat, from).unwrap();
        assert_eq!(n.kind, Kind::Background);
        n.choice(6)
    }

    #[test]
    fn a_wire_carries_its_output_whatever_the_view_shows() {
        let d = two_outputs();
        let (flat, places) = d.flat();
        assert_eq!((taken(&d, 4, 0), taken(&d, 4, 1), flat.nodes.len()), (0, 1, d.nodes.len() + 1));
        assert!(flat.nodes.values().all(|n| n.outs.is_empty()));
        assert!(flat.nodes.keys().all(|i| places.place.contains_key(i)));
        let was = key(&d, 5);
        for show in [1, 2, 0] {
            let mut e = d.clone();
            let _ = History::default().run(&mut e, Edit::Set { id: 6, param: 6, value: Value::Choice(show) });
            assert_eq!((key(&e, 5), taken(&e, 4, 0), taken(&e, 4, 1)), (was, 0, 1), "shows {show}");
        }
        // Another output is another image.
        let mut e = d.clone();
        run(&mut e, Edit::Connect { from: 6, to: 4, input: 1, out: 0 });
        assert_ne!(key(&e, 5), was);
        // One node behind the other: the background of a background.
        let mut e = d.clone();
        run(&mut e, Edit::Add { kind: Kind::Background, pos: pos2(0.0, 900.0) });
        run(&mut e, Edit::Connect { from: 6, to: 7, input: 0, out: 1 });
        run(&mut e, Edit::Connect { from: 7, to: 4, input: 1, out: 1 });
        let (flat, _) = e.flat();
        let second = flat.nodes[&4].inputs[1].unwrap();
        let first = flat.nodes[&second].inputs[0].unwrap();
        assert_eq!([second, first].map(|i| flat.nodes[&i].choice(6)), [1, 1]);
        // Only some nodes have more than one.
        assert!(refuse(&d, Edit::Connect { from: 1, to: 4, input: 1, out: 1 }).contains("no such output"));
        assert!(refuse(&d, Edit::Connect { from: 6, to: 4, input: 1, out: 2 }).contains("no such output"));
    }

    #[test]
    fn one_starnet_run_is_enough_for_both_outputs() {
        let mut d = Doc::starter();
        run(&mut d, Edit::Insert { kind: Kind::StarNet, after: 1 });
        run(&mut d, Edit::Connect { from: 6, to: 4, input: 0, out: 0 });
        run(&mut d, Edit::Connect { from: 6, to: 4, input: 1, out: 1 });
        run(&mut d, Edit::Result { id: 6, path: "starless.tif".into(), key: None });
        let (flat, _) = d.flat();
        let [starless, stars] = [0, 1].map(|k| flat.nodes[&4].inputs[k].unwrap());
        assert_eq!([starless, stars].map(|i| flat.nodes[&i].choice(1)), [0, 1]);
        assert_eq!(flat.nodes[&starless].result, flat.nodes[&stars].result);
        let made = flat.nodes[&stars].result.as_ref().unwrap().key;
        assert_eq!([starless, stars].map(|i| flat.starnet_key(i)), [made; 2]);
        assert!(d.stale().is_empty());
        run(&mut d, expose(2.0));
        assert_eq!(d.stale().len(), 1, "another image needs another run");
    }

    #[test]
    fn a_second_output_survives_every_edit() {
        let d = two_outputs();
        let was = key(&d, 5);
        // Undo and redo.
        let (mut e, mut h) = (d.clone(), History::default());
        h.run(&mut e, Edit::Connect { from: 6, to: 4, input: 1, out: 0 }).unwrap();
        h.undo(&mut e);
        assert!(e.same_nodes(&d) && key(&e, 5) == was);
        h.redo(&mut e);
        assert_eq!(e.nodes[&4].source(1), Some((6, 0)));
        // A copy of the node it goes to.
        let mut e = d.clone();
        run(&mut e, Edit::Duplicate(4));
        assert_eq!(e.nodes[&e.last_added().unwrap()].source(1), Some((6, 1)));
        // Copies of both, through the text of the clipboard.
        let text = crate::application::graph::project::copy(&d, &[6, 4]);
        let from = Arc::new(crate::application::graph::project::read_copy(&text).unwrap().unwrap());
        let mut e = d.clone();
        run(&mut e, Edit::Paste { from, at: pos2(0.0, 900.0), hook: None });
        let new = e.nodes.iter().find(|(i, n)| **i > 6 && n.kind == Kind::Blend).unwrap().1;
        let (from, out) = new.source(1).unwrap();
        assert!(from > 6 && out == 1 && e.nodes[&from].kind == Kind::Background);
        // A dot in the wire, and away with it.
        let mut e = d.clone();
        run(&mut e, Edit::PlaceOn { kind: Kind::Dot, pos: pos2(0.0, 900.0), from: 6, to: 4, input: 1 });
        let dot = e.last_added().unwrap();
        assert_eq!((e.nodes[&dot].source(0), e.nodes[&4].source(1)), (Some((6, 1)), Some((dot, 0))));
        assert_eq!(taken(&e, 4, 1), 1);
        run(&mut e, Edit::Delete(dot));
        assert_eq!((e.nodes[&4].source(1), key(&e, 5)), (Some((6, 1)), was));
        // A new node takes over the first output only.
        let mut e = d.clone();
        run(&mut e, Edit::Insert { kind: Kind::Levels, after: 6 });
        let new = e.last_added().unwrap();
        assert_eq!((e.nodes[&4].source(0), e.nodes[&4].source(1)), (Some((new, 0)), Some((6, 1))));
        // Another kind of node has one output.
        let mut e = d.clone();
        run(&mut e, Edit::Swap { id: 6, kind: Kind::Levels });
        assert_eq!((e.nodes[&4].source(1), e.nodes[&4].outs.len()), (Some((6, 0)), 0));
        // Without the node, both take what it had.
        let mut e = d.clone();
        run(&mut e, Edit::Delete(6));
        assert_eq!((e.nodes[&4].source(0), e.nodes[&4].source(1)), (Some((1, 0)), Some((1, 0))));
        // Bypassed, both outputs pass the image on.
        let mut e = d.clone();
        run(&mut e, Edit::Bypass(6));
        let (flat, _) = e.flat();
        for k in 0..2 {
            assert_eq!(origin(&flat, flat.nodes[&4].inputs[k].unwrap()).unwrap().1, 1);
        }
    }

    #[test]
    fn a_second_output_goes_through_subgraphs() {
        let d = two_outputs();
        let was = key(&d, 5);
        // From outside into a subgraph: one input for each output. From inside, and all of it inside.
        for (ids, inputs) in [(vec![4], vec![(6, 0), (6, 1)]), (vec![6, 4], vec![(1, 0)])] {
            for bake in [false, true] {
                let mut e = d.clone();
                run(&mut e, Edit::Merge { ids: ids.clone(), bake });
                let id = e.last_added().unwrap();
                let shell = &e.nodes[&id];
                let got: Vec<_> = (0..shell.inputs.len()).filter_map(|k| shell.source(k)).collect();
                assert_eq!(got, inputs, "{ids:?}");
                if !bake {
                    assert_eq!(key(&e, 5), was, "{ids:?} in a subgraph");
                }
                if bake {
                    run(&mut e, Edit::Thaw(id));
                    assert_eq!(key(&e, 5), was, "{ids:?} live again");
                }
                run(&mut e, Edit::Unpack(id));
                assert_eq!(key(&e, 5), was, "{ids:?} unpacked");
            }
        }
        // Where only the second output is used outside, that is what the subgraph puts out.
        let mut e = d.clone();
        run(&mut e, Edit::Connect { from: 1, to: 4, input: 0, out: 0 });
        let was = key(&e, 5);
        run(&mut e, Edit::DeleteAll(vec![2, 3]));
        run(&mut e, Edit::Merge { ids: vec![6], bake: false });
        let id = e.last_added().unwrap();
        assert_eq!((key(&e, 5), e.nodes[&4].source(1)), (was, Some((id, 0))));
        run(&mut e, Edit::Unpack(id));
        assert_eq!(key(&e, 5), was);
        // A frozen node keeps both of its outputs.
        let mut e = d.clone();
        run(&mut e, Edit::Freeze(6));
        let frozen = key(&e, 5);
        run(&mut e, expose(3.0));
        assert_eq!((taken(&e, 4, 0), taken(&e, 4, 1), key(&e, 5)), (0, 1, frozen));
    }
}
