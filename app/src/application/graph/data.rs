//! Data nodes: numbers, colors, names and curves that drive the parameters of other nodes.
//!
//! A node keeps a [`Bind`] for each driven parameter. After every edit [`Doc::drive`] writes the current
//! values into those parameters, so the engine, the cache keys and undo need to know nothing about it.
use std::sync::Arc;

use crate::application::graph::doc::{Doc, Kind, Node, NodeId, Param, ParamKind, Value};
use crate::application::io::image_io::is_image;
use crate::application::params::float;
use crate::application::spec::Class;

/// The number of the mix among a node's parameters.
pub const MIX: usize = usize::MAX;
static MIX_PARAM: Param = float("mix", 0.0, 1.0, 1.0, 2);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bind {
    /// The parameter that is driven, or [`MIX`].
    pub param: usize,
    /// The data node, and which of its numbers.
    pub from: NodeId,
    pub part: usize,
}

/// A parameter that a data node can drive, and by which of its parts.
#[derive(Clone, Copy)]
pub struct Slot {
    pub part: usize,
    pub param: usize,
}

/// How many values a data node has.
pub fn parts(kind: Kind) -> usize {
    if matches!(kind, Kind::Color | Kind::Vector) { 3 } else { 1 }
}

impl Node {
    pub fn is_data(&self) -> bool {
        self.kind.class() == Class::Data
    }
    /// The range that the user gave a number node, for all of its numbers. In either order.
    pub fn limits(&self) -> Option<[f32; 2]> {
        let k = parts(self.kind);
        let (a, b) = (self.float(self.limit(0)?), self.float(k + 1));
        Some([a.min(b), a.max(b)])
    }
    /// Which parameter is one of the two ends.
    fn limit(&self, end: usize) -> Option<usize> {
        matches!(self.kind, Kind::Float | Kind::Int | Kind::Vector).then(|| parts(self.kind) + end)
    }
    /// Whether a parameter is an end of the range, not a value.
    pub fn is_limit(&self, param: usize) -> bool {
        self.limit(0).is_some_and(|k| param >= k)
    }
    /// Makes the range cover these numbers.
    fn widen(&mut self, to: [f32; 2]) {
        let (Some([lo, hi]), Some(k)) = (self.limits(), self.limit(0)) else { return };
        if to[0] < lo || to[1] > hi {
            (self.params[k], self.params[k + 1]) = (Value::Float(lo.min(to[0])), Value::Float(hi.max(to[1])));
        }
    }
    /// Brings the numbers of a number node into its range.
    pub fn keep_limits(&mut self) {
        let Some([lo, hi]) = self.limits() else { return };
        for i in 0..parts(self.kind) {
            self.params[i] = Value::Float(self.float(i).clamp(lo, hi));
        }
    }
    /// A parameter and its value; the mix counts as one.
    pub fn slot(&self, param: usize) -> Option<(&'static Param, Value)> {
        if param == MIX {
            return self.kind.has_strip().then_some((&MIX_PARAM, Value::Float(self.mix)));
        }
        self.params.get(param).map(|v| (self.param(param), v.clone()))
    }
    pub fn slot_name(&self, param: usize) -> String {
        if param == MIX { "mix".into() } else { self.param_name(param) }
    }
    pub fn bound(&self, param: usize) -> Option<&Bind> {
        self.binds.iter().find(|b| b.param == param)
    }
    /// Those that data nodes may drive.
    fn slots(&self) -> Vec<usize> {
        // A subgraph's sockets hang on the type of these.
        if self.is_data() || matches!(self.kind, Kind::Input | Kind::Output | Kind::Dot | Kind::Frame) {
            return vec![];
        }
        (0..self.params.len()).chain(self.kind.has_strip().then_some(MIX)).collect()
    }
}

/// Whether this kind of data can drive the parameter.
fn fits(kind: Kind, p: &Param) -> bool {
    match (kind, &p.kind) {
        (Kind::Float | Kind::Int | Kind::Bool | Kind::Color | Kind::Vector, ParamKind::Float { .. }) => true,
        (Kind::Int | Kind::Enum, ParamKind::Choice(_)) => true,
        (Kind::Bool, ParamKind::Choice(o)) => o.len() == 2,
        (Kind::Curve, ParamKind::Curve) | (Kind::Path, ParamKind::Open | ParamKind::Folder) => true,
        _ => false,
    }
}

/// The value for a parameter. `None` where the data has nothing for it, such as an option it does not have.
fn feed(data: &Node, part: usize, p: &Param) -> Option<Value> {
    let number = if data.kind == Kind::Bool { data.choice(0) as f32 } else { data.float(part) };
    Some(match &p.kind {
        ParamKind::Float { min, max, decimals, .. } => {
            let v = number.clamp(*min, *max);
            Value::Float(if *decimals == 0 { v.round() } else { v })
        }
        ParamKind::Choice(o) if data.kind == Kind::Enum => {
            Value::Choice(o.iter().position(|o| o.eq_ignore_ascii_case(data.expr()))?)
        }
        ParamKind::Choice(o) => Value::Choice(number.round().clamp(0.0, o.len() as f32 - 1.0) as usize),
        ParamKind::Folder if is_image(data.path()) => Value::Path(data.path().parent()?.into()),
        ParamKind::Open | ParamKind::Folder => Value::Path(data.path().into()),
        ParamKind::Curve => data.params[0].clone(),
        _ => return None,
    })
}

/// Makes a data node hold what a parameter has, so that the parameter keeps its value.
fn take(data: &mut Node, part: usize, v: &Value, p: &Param) {
    let new = match (data.kind, v, &p.kind) {
        (Kind::Bool, Value::Choice(i), _) => Value::Choice(*i),
        (Kind::Bool, Value::Float(v), _) => Value::Choice((*v >= 0.5) as usize),
        (Kind::Enum, Value::Choice(i), ParamKind::Choice(o)) => Value::Expr(o[*i].into()),
        (_, Value::Choice(i), _) => Value::Float(*i as f32),
        (Kind::Int, Value::Float(v), _) => Value::Float(v.round()),
        (_, v, _) => v.clone(),
    };
    if data.param(part).check_loaded(&new).is_ok() {
        if let Value::Float(v) = new {
            data.widen([v, v]);
        }
        data.params[part] = new;
    }
}

impl Doc {
    /// The parameters of a node that a data node can drive.
    pub fn slots(&self, from: NodeId, to: NodeId) -> Vec<Slot> {
        let (Some(a), Some(b)) = (self.nodes.get(&from), self.nodes.get(&to)) else { return vec![] };
        if !a.is_data() {
            return vec![];
        }
        let open = b.slots().into_iter().filter(|i| b.slot(*i).is_some_and(|(p, _)| fits(a.kind, p)));
        open.flat_map(|param| (0..parts(a.kind)).map(move |part| Slot { part, param })).collect()
    }

    /// Everything that a data node drives.
    pub fn users(&self, from: NodeId) -> Vec<(NodeId, Bind)> {
        let all = self.nodes.iter().flat_map(|(i, n)| n.binds.iter().map(move |b| (*i, *b)));
        all.filter(|(_, b)| b.from == from).collect()
    }

    pub fn bind(&mut self, to: NodeId, b: Bind) -> Result<(), String> {
        let n = self.nodes.get(&to).ok_or("that node no longer exists")?;
        let data = self.nodes.get(&b.from).ok_or("that node no longer exists")?;
        if !data.is_data() || b.part >= parts(data.kind) {
            return Err(format!("{} holds no such data", data.name));
        }
        let (p, now) = n.slot(b.param).ok_or_else(|| format!("{} has no such parameter", n.name))?;
        if !n.slots().contains(&b.param) || !fits(data.kind, p) {
            return Err(format!("{} cannot drive {} of {}", data.name, p.name, n.name));
        }
        // A new data node starts with the value that is there, so that nothing jumps.
        let fresh = data.params[b.part] == data.param(b.part).default();
        let first = fresh && !self.users(b.from).iter().any(|u| u.1.part == b.part);
        let d = self.node_mut(b.from)?;
        // A range that nobody set makes room for all of the parameter's.
        let untouched = (0..2).filter_map(|end| d.limit(end)).all(|i| d.params[i] == d.param(i).default());
        if let ParamKind::Float { min, max, .. } = p.kind
            && untouched
        {
            d.widen([min, max]);
        }
        if first {
            take(d, b.part, &now, p);
        }
        let n = self.node_mut(to)?;
        n.binds.retain(|o| o.param != b.param);
        n.binds.push(b);
        n.binds.sort_by_key(|b| b.param);
        Ok(())
    }

    /// Writes the data into the parameters it drives, and drops what no longer fits.
    pub fn drive(&mut self) {
        for id in self.nodes.keys().copied().collect::<Vec<_>>() {
            let n = self.nodes[&id].clone();
            if n.binds.is_empty() {
                continue;
            }
            let valid = |b: &Bind| {
                let data = self.nodes.get(&b.from).filter(|d| d.is_data() && b.part < parts(d.kind));
                n.slots().contains(&b.param) && data.zip(n.slot(b.param)).is_some_and(|(d, (p, _))| fits(d.kind, p))
            };
            let mut new = Node::clone(&n);
            new.binds.retain(valid);
            for b in new.binds.clone() {
                let (p, _) = n.slot(b.param).expect("checked above");
                match feed(&self.nodes[&b.from], b.part, p) {
                    Some(Value::Float(v)) if b.param == MIX => new.mix = v,
                    Some(v) => new.params[b.param] = v,
                    None => {}
                }
            }
            if new != *n {
                self.nodes.insert(id, Arc::new(new));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Edit, History, Keys};
    use egui::pos2;

    fn run(d: &mut Doc, h: &mut History, e: Edit) {
        h.end_gesture();
        h.run(d, e).unwrap();
    }
    fn add(d: &mut Doc, h: &mut History, kind: Kind) -> NodeId {
        run(d, h, Edit::Add { kind, pos: pos2(0.0, 900.0) });
        d.last_added().unwrap()
    }

    #[test]
    fn data_drives_parameters() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let start = d.clone();
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(1.5) });
        let f = add(&mut d, &mut h, Kind::Float);
        let bind = |from, part, to, param| Edit::Bind { from, part, to, param };
        // A new data node takes over the value, so the picture stays.
        let key = Keys::of(&d, 5);
        run(&mut d, &mut h, bind(f, 0, 1, 0));
        assert_eq!((d.nodes[&f].float(0), Keys::of(&d, 5)), (1.5, key));
        run(&mut d, &mut h, Edit::Set { id: f, param: 0, value: Value::Float(2.0) });
        assert_eq!(d.nodes[&1].float(0), 2.0);
        assert_ne!(Keys::of(&d, 5), key);
        // Out of the range of the slider it stops at the end.
        run(&mut d, &mut h, Edit::Set { id: f, param: 0, value: Value::Float(90.0) });
        assert_eq!(d.nodes[&1].float(0), 5.0);
        let by_hand = h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(0.0) });
        assert!(by_hand.err().unwrap().contains("FLOAT 1"));
        h.undo(&mut d);
        assert_eq!(d.nodes[&1].float(0), 2.0);
        // One of three numbers, the mix, and an option by its name.
        let c = add(&mut d, &mut h, Kind::Color);
        run(&mut d, &mut h, Edit::Set { id: c, param: 1, value: Value::Float(0.25) });
        run(&mut d, &mut h, bind(c, 1, 3, MIX));
        assert_eq!(d.nodes[&3].mix, 0.25);
        assert!(h.run(&mut d, Edit::Mix { id: 3, value: 1.0 }).is_err());
        let e = add(&mut d, &mut h, Kind::Enum);
        run(&mut d, &mut h, bind(e, 0, 4, 0));
        assert_eq!(d.nodes[&e].expr().to_lowercase(), d.nodes[&4].param(0).show(&d.nodes[&4].params[0]));
        run(&mut d, &mut h, Edit::Set { id: e, param: 0, value: Value::Expr("Multiply".into()) });
        let multiply = d.nodes[&4].param(0).read("multiply", &|_| unreachable!()).unwrap();
        assert_eq!(d.nodes[&4].params[0], multiply);
        run(&mut d, &mut h, Edit::Set { id: e, param: 0, value: Value::Expr("no such".into()) });
        assert_eq!(d.nodes[&4].params[0], multiply);
        assert!(h.run(&mut d, bind(e, 0, 1, 0)).is_err(), "a name is no number");
        // Without its data node a parameter keeps the value and is free again.
        run(&mut d, &mut h, Edit::Delete(f));
        assert!(d.nodes[&1].binds.is_empty() && d.nodes[&1].float(0) == 2.0);
        run(&mut d, &mut h, Edit::Unbind { to: 3, param: MIX });
        assert!(d.nodes[&3].binds.is_empty());
        // Undo goes back over all of it.
        while h.undo(&mut d).is_some() {}
        assert!(d == start);
    }

    #[test]
    fn a_number_stays_in_its_range() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let f = add(&mut d, &mut h, Kind::Float);
        let set = |param, v| Edit::Set { id: f, param, value: Value::Float(v) };
        run(&mut d, &mut h, set(0, 50.0));
        assert!(h.run(&mut d, set(0, 150.0)).is_err());
        run(&mut d, &mut h, set(2, 20.0));
        assert_eq!(d.nodes[&f].float(0), 20.0, "the value goes along");
        h.undo(&mut d);
        assert_eq!((d.nodes[&f].float(0), d.nodes[&f].float(2)), (50.0, 100.0), "in one step");
        run(&mut d, &mut h, set(1, 300.0));
        assert_eq!((d.nodes[&f].limits(), d.nodes[&f].float(0)), (Some([100.0, 300.0]), 100.0), "either order");

        // Taking over a value outside of the range makes it wider, so that the picture stays.
        let g = add(&mut d, &mut h, Kind::Float);
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(3.0) });
        run(&mut d, &mut h, Edit::Set { id: g, param: 2, value: Value::Float(1.0) });
        let key = Keys::of(&d, 5);
        run(&mut d, &mut h, Edit::Bind { from: g, part: 0, to: 1, param: 0 });
        assert_eq!((d.nodes[&g].limits(), Keys::of(&d, 5)), (Some([-100.0, 3.0]), key));
        assert_eq!(d.slots(g, 1).iter().filter(|s| s.part > 0).count(), 0, "min and max drive nothing");
    }

    #[test]
    fn data_goes_into_subgraphs_and_out_again() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let f = add(&mut d, &mut h, Kind::Float);
        let shared = add(&mut d, &mut h, Kind::Float);
        run(&mut d, &mut h, Edit::Bind { from: f, part: 0, to: 1, param: 0 });
        run(&mut d, &mut h, Edit::Bind { from: shared, part: 0, to: 1, param: 1 });
        run(&mut d, &mut h, Edit::Bind { from: shared, part: 0, to: 3, param: MIX });
        let key = Keys::of(&d, 5);
        run(&mut d, &mut h, Edit::Merge { ids: vec![1], bake: false });
        let g = d.last_added().unwrap();
        // What only the inner node used goes along. What others use too stays, and its value is kept.
        assert!(!d.nodes.contains_key(&f) && d.nodes.contains_key(&shared));
        let inner = d.group_at(&[g]).unwrap().doc.clone();
        assert_eq!(inner.nodes[&1].binds, [Bind { param: 0, from: f, part: 0 }]);
        assert_eq!(Keys::of(&d.flat().0, 5), key);
        h.end_gesture();
        h.run_at(&mut d, &[g], Edit::Set { id: f, param: 0, value: Value::Float(3.0) }).unwrap();
        assert_ne!(Keys::of(&d.flat().0, 5), key);
        run(&mut d, &mut h, Edit::Unpack(g));
        let at = |name: &str| d.find(name).unwrap();
        assert_eq!(d.nodes[&at("exposure_1")].binds, [Bind { param: 0, from: at("float_1"), part: 0 }]);
        assert_eq!(d.nodes[&at("exposure_1")].float(0), 3.0);
    }
}
