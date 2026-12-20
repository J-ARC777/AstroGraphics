//! Nodes that hold other nodes: subgraphs and merged runs.
//!
//! A subgraph is live. Before cooking, [`Doc::flat`] puts its inner nodes back into the graph, so the
//! engine never sees it. A merged node is a subgraph with a snapshot of the graph it was merged in: it
//! keeps its pixels when nodes above it change, and shows as stale until it is run again.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use egui::vec2;

use crate::doc::{Doc, Frozen, Keys, Kind, Node, NodeId, resolve};
use crate::graph::Ty;

/// An input socket of an inner node.
pub type Socket = (NodeId, usize);

/// The inside of a subgraph.
#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub doc: Arc<Doc>,
    /// The inner node whose output is the subgraph's.
    pub out: NodeId,
    /// The inner sockets that each input of the subgraph feeds.
    pub feeds: Vec<Vec<Socket>>,
}

impl Group {
    pub fn inputs(&self) -> Vec<Ty> {
        let ty = |s: &Socket| self.doc.nodes[&s.0].sockets()[s.1];
        // A mask socket is the stricter one only for what it shows, so any image socket wins.
        (self.feeds.iter()).map(|f| f.iter().map(ty).find(|t| *t != Ty::Mask).unwrap_or(Ty::Mask)).collect()
    }

    pub fn output(&self) -> Option<Ty> {
        self.doc.nodes[&self.out].output()
    }

    /// Number of operations, those in inner subgraphs included.
    pub fn ops(&self) -> usize {
        self.doc.nodes.values().map(|n| n.group.as_ref().map_or(1, |g| g.ops())).sum()
    }

    /// For groups read from a file.
    pub fn check(&self) -> Result<(), String> {
        let socket = |(id, i): &Socket| self.doc.nodes.get(id).and_then(|n| n.inputs.get(*i)) == Some(&None);
        let mut seen = HashSet::new();
        let good = self.doc.nodes.get(&self.out).is_some_and(|n| n.output().is_some())
            && self.feeds.iter().all(|f| !f.is_empty())
            && self.feeds.iter().flatten().all(|s| socket(s) && seen.insert(*s));
        if good { Ok(()) } else { Err("the inside of a subgraph does not fit together".into()) }
    }
}

/// First number for inner nodes in a flat graph. Out of reach of the numbers users create.
const INNER: NodeId = 1 << 30;

impl Doc {
    /// The graph with the contents of every live subgraph in its place. The inner output node takes
    /// the subgraph's number. Also tells which subgraph each inner node belongs to.
    pub fn flat(&self) -> (Doc, HashMap<NodeId, NodeId>) {
        let mut d = self.clone();
        let mut owner = HashMap::new();
        let mut todo: Vec<NodeId> = d.nodes.iter().filter(|(_, n)| n.is_live_group()).map(|(i, _)| *i).collect();
        let mut next = d.nodes.keys().next_back().map_or(INNER, |i| INNER.max(i + 1));
        while let Some(id) = todo.pop() {
            let shell = d.nodes[&id].clone();
            let Some(g) = &shell.group else { continue };
            let top = owner.get(&id).copied().unwrap_or(id);
            let mut number = || (next, next += 1).0;
            let new: HashMap<NodeId, NodeId> =
                g.doc.nodes.keys().map(|i| (*i, if *i == g.out { id } else { number() })).collect();
            for (i, n) in copies(g, &new, &shell.inputs) {
                if n.is_live_group() {
                    todo.push(i);
                }
                owner.insert(i, top);
                d.nodes.insert(i, Arc::new(n));
            }
        }
        (d, owner)
    }

    /// Puts nodes into one subgraph. Returns its number.
    pub fn group(&mut self, ids: &[NodeId]) -> Result<NodeId, String> {
        let inside: BTreeSet<NodeId> = ids.iter().copied().collect();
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
        let fed = |id: NodeId| self.nodes.iter().filter(move |(_, n)| n.inputs.contains(&Some(id)));
        let ends: Vec<NodeId> = (inside.iter().copied())
            .filter(|id| fed(*id).any(|(to, _)| !inside.contains(to)) || fed(*id).next().is_none())
            .collect();
        let [out] = ends[..] else {
            let names: Vec<_> = ends.iter().map(|i| self.nodes[i].name.as_str()).collect();
            return Err(format!("the selection has more than one output: {}", names.join(", ")));
        };
        // One input per outside node. The main chain comes first, then left to right.
        let mut order: Vec<NodeId> = inside.iter().copied().collect();
        order.sort_by(|a, b| self.nodes[a].pos.x.total_cmp(&self.nodes[b].pos.x));
        let main = self.chain(out).into_iter().take_while(|i| inside.contains(i)).last().unwrap_or(out);
        order.retain(|i| *i != main);
        order.insert(0, main);
        let mut feeds: Vec<(NodeId, Vec<Socket>)> = vec![];
        let mut inner = BTreeMap::new();
        for id in order {
            let mut n = Node::clone(&self.nodes[&id]);
            for (i, from) in n.inputs.iter_mut().enumerate() {
                let Some(f) = from.filter(|f| !inside.contains(f)) else { continue };
                *from = None;
                match feeds.iter_mut().find(|(o, _)| *o == f) {
                    Some((_, sockets)) => sockets.push((id, i)),
                    None => feeds.push((f, vec![(id, i)])),
                }
            }
            inner.insert(id, Arc::new(n));
        }
        let pos = self.nodes[&out].pos;
        let (from, feeds): (Vec<_>, Vec<_>) = feeds.into_iter().unzip();
        let group = Group { doc: Arc::new(Doc::build(inner, None)?), out, feeds };
        let new = self.add(Kind::Group, pos);
        let n = self.node_mut(new)?;
        n.group = Some(Arc::new(group));
        n.inputs = from.into_iter().map(Some).collect();
        self.nodes.retain(|i, _| !inside.contains(i));
        self.rewire(out, new);
        if self.viewed.is_some_and(|v| inside.contains(&v)) {
            self.viewed = Some(new);
        }
        Ok(new)
    }

    /// Puts the contents of a subgraph or merged node back into the graph.
    pub fn unpack(&mut self, id: NodeId) -> Result<(), String> {
        let shell = self.nodes.get(&id).ok_or("that node no longer exists")?.clone();
        let Some(g) = &shell.group else {
            if shell.result.is_none() {
                return Err(format!("{} is not merged", shell.name));
            }
            self.node_mut(id)?.result = None;
            return Ok(());
        };
        // Names used before come back, unless a node outside has taken one.
        let mut taken: HashSet<String> =
            self.nodes.iter().filter(|(i, _)| **i != id).map(|(_, n)| n.name.clone()).collect();
        let clash: HashSet<NodeId> =
            g.doc.nodes.iter().filter(|(_, n)| !taken.insert(n.name.clone())).map(|(i, _)| *i).collect();
        let shift = shell.pos - g.doc.nodes[&g.out].pos;
        let new: HashMap<NodeId, NodeId> =
            g.doc.nodes.iter().map(|(i, n)| (*i, self.add(n.kind, n.pos + shift))).collect();
        let renamed: HashSet<NodeId> = clash.iter().map(|i| new[i]).collect();
        for (i, mut n) in copies(g, &new, &shell.inputs) {
            if renamed.contains(&i) {
                let free = (1..).map(|k| format!("{} {k}", n.kind.name())).find(|s| !taken.contains(s));
                n.name = free.unwrap();
                taken.insert(n.name.clone());
            }
            n.pos += shift;
            self.nodes.insert(i, Arc::new(n));
        }
        self.nodes.remove(&id);
        self.rewire(id, new[&g.out]);
        if self.viewed == Some(id) {
            self.viewed = Some(new[&g.out]);
        }
        Ok(())
    }

    /// Everything that took pixels from `from` takes them from `to`.
    fn rewire(&mut self, from: NodeId, to: NodeId) {
        for n in self.nodes.values_mut().filter(|n| n.inputs.contains(&Some(from))) {
            Arc::make_mut(n).inputs.iter_mut().filter(|i| **i == Some(from)).for_each(|i| *i = Some(to));
        }
    }

    /// Keeps the node's current result. For a subgraph this makes it merged.
    pub fn freeze(&mut self, id: NodeId) -> Result<(), String> {
        let n = self.node_mut(id)?;
        n.frozen = None;
        let bypass = n.bypass;
        n.bypass &= n.group.is_none(); // the snapshot has the contents, for when the bypass ends
        let doc = Arc::new(self.flat().0);
        self.node_mut(id)?.bypass = bypass;
        self.node_mut(id)?.frozen = Some(Frozen { doc, id });
        Ok(())
    }

    /// Decides what a StarNet run works on. A result made from something else is stale.
    /// `self` must be flat.
    pub fn starnet_key(&self, id: NodeId) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some((doc, _, n)) = resolve(self, id).filter(|r| r.2.kind == Kind::StarNet) else { return 0 };
        let mut h = DefaultHasher::new();
        (n.choice(0), n.choice(2)).hash(&mut h);
        n.inputs[0].map(|i| Keys::of(doc, i)).hash(&mut h);
        h.finish()
    }

    /// Merged nodes whose result no longer matches what is above them.
    pub fn stale(&self) -> HashSet<NodeId> {
        let baked = |n: &Node| n.group.is_some() && n.frozen.is_some();
        let some = self.nodes.values().any(|n| baked(n) || n.result.is_some());
        let mut out = HashSet::new();
        if !some {
            return out;
        }
        let flat = self.flat().0;
        for (id, n) in &self.nodes {
            if let Some(r) = &n.result {
                if n.frozen.is_none() && flat.starnet_key(*id) != r.key {
                    out.insert(*id);
                }
            } else if baked(n) {
                let mut live = self.clone();
                live.node_mut(*id).unwrap().frozen = None;
                if Keys::of(&live.flat().0, *id) != Keys::of(&flat, *id) {
                    out.insert(*id);
                }
            }
        }
        out
    }
}

/// The inner nodes with new numbers, wired to what feeds the subgraph.
fn copies(g: &Group, new: &HashMap<NodeId, NodeId>, outside: &[Option<NodeId>]) -> Vec<(NodeId, Node)> {
    let mut out: BTreeMap<NodeId, Node> = BTreeMap::new();
    for (id, n) in &g.doc.nodes {
        let mut n = Node::clone(n);
        n.inputs.iter_mut().flatten().for_each(|i| *i = new[i]);
        out.insert(*id, n);
    }
    for (sockets, from) in g.feeds.iter().zip(outside) {
        for (id, i) in sockets {
            out.get_mut(id).unwrap().inputs[*i] = *from;
        }
    }
    out.into_iter().map(|(id, n)| (new[&id], n)).collect()
}

impl Doc {
    /// Places below or beside others may be taken after an unpack; nothing overlaps if it was not moved.
    pub fn shift(&mut self, ids: &[NodeId], by: egui::Vec2) -> Result<(), String> {
        if !by.is_finite() {
            return Err("that position is not valid".into());
        }
        ids.iter().try_for_each(|id| self.node_mut(*id).map(|n| n.pos += vec2(by.x, by.y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Edit, History, Ran, Value};
    use egui::pos2;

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
        assert_eq!(d.stale(), [id].into());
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
        let (flat, owner) = d.flat();
        assert!(flat.nodes.values().all(|n| n.group.is_none()));
        assert!(flat.nodes.keys().all(|i| d.nodes.contains_key(i) || owner[i] == outer));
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
        assert!(merge(&[2, 3]).contains("more than one output"));
        assert!(refuse(&d, Edit::Unpack(1)).contains("not merged"));
        assert!(refuse(&d, Edit::Thaw(1)).contains("not merged"));
        assert!(refuse(&d, Edit::Add { kind: Kind::Group, pos: pos2(0.0, 0.0) }).contains("select"));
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
        assert_eq!(d.stale(), [6].into());
        run(&mut d, Edit::Unpack(6));
        assert!(!d.nodes[&6].is_merged());
    }
}
