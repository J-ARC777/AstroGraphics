//! Project files: the graph as plain text.
//!
//! The file is a list of graphs. The last one is the project; those before it are the snapshots that
//! frozen nodes keep and the insides of subgraphs. Images stay where they are: paths below the project's folder are stored relative
//! to it, so the folder can move.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::pos2;

use crate::application::graph::data::{Bind, MIX};
use crate::application::graph::doc::{Baked, Doc, Frozen, Kind, Node, NodeId, Param, Value, check_turns};
use crate::application::graph::merge::{Group, Socket};

const HEAD: &str = "node-editor project";
/// In older ones some nodes had other parameters. See `Spec::old`.
/// Until version 12, every node had one output, and a choice in some of them said which one that was.
const VERSION: u32 = 15;
pub const EXTENSION: &str = "nodegraph";

pub fn is_project(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Writes a graph that another one refers to, once, and gives its number.
fn refer(doc: &Arc<Doc>, dir: &Path, done: &mut Vec<*const Doc>, out: &mut String) -> usize {
    done.iter().position(|d| *d == Arc::as_ptr(doc)).unwrap_or_else(|| {
        write_graph(doc, dir, done, out);
        done.push(Arc::as_ptr(doc));
        done.len() - 1
    })
}

fn write_graph(doc: &Doc, dir: &Path, done: &mut Vec<*const Doc>, out: &mut String) {
    let mut own = String::new();
    for (id, n) in &doc.nodes {
        own += &format!("node {id} {} {} {} {}\n", n.kind.id(), n.pos.x, n.pos.y, n.name);
        for (i, v) in n.params.iter().enumerate() {
            let near = match v {
                Value::Path(p) => p.strip_prefix(dir).ok().filter(|_| !dir.as_os_str().is_empty()),
                _ => None,
            };
            let near = near.map(|p| Value::Path(if p.as_os_str().is_empty() { ".".into() } else { p.into() }));
            own += &format!("  set {}\n", n.param(i).show(near.as_ref().unwrap_or(v)));
        }
        if n.mix != 1.0 {
            own += &format!("  mix {}\n", n.mix);
        }
        for (i, from) in n.inputs.iter().enumerate() {
            if let Some(from) = from {
                let out = Some(n.out_of(i)).filter(|o| *o > 0).map_or(String::new(), |o| format!(" {o}"));
                own += &format!("  in {i} {from}{out}\n");
            }
        }
        for b in &n.binds {
            let param = if b.param == MIX { "mix".into() } else { b.param.to_string() };
            own += &format!("  bind {param} {} {}\n", b.from, b.part);
        }
        if n.bypass {
            own += "  bypass\n";
        }
        if n.small {
            own += "  small\n";
        }
        if let Some(c) = n.lent {
            own += &format!("  lent {c}\n"); // in what a baked node was made from
        }
        for (i, (_, turns)) in n.routes.iter().filter(|(i, r)| n.inputs.get(**i) == Some(&Some(r.0))) {
            own += &format!("  route {i}{}\n", turns.iter().map(|v| format!(" {v}")).collect::<String>());
        }
        if let Some(f) = &n.frozen {
            let file = f.file().map_or(String::new(), |p| format!(" {}", p.display()));
            own += &format!("  frozen {} {}{file}\n", refer(&f.doc, dir, done, out), f.id);
        }
        if let Some(g) = &n.group {
            own += &format!("  group {} {}", refer(&g.doc, dir, done, out), g.out);
            own += if g.fixed { " fixed\n" } else { "\n" };
        }
        if let Some(r) = &n.result {
            own += &format!("  result {:016x} {}\n", r.key, r.path.display());
        }
    }
    if let Some(v) = doc.viewed {
        own += &format!("view {v}\n");
    }
    *out += "graph\n";
    *out += &own;
}

fn to_text(doc: &Doc, dir: &Path) -> String {
    let mut out = format!("{HEAD} {VERSION}\n");
    write_graph(doc, dir, &mut vec![], &mut out);
    out
}

/// Nodes of a graph being read, and the viewed one.
type Parts = (BTreeMap<NodeId, Arc<Node>>, Option<NodeId>);

fn from_text(text: &str, dir: &Path) -> Result<Doc, String> {
    let mut lines = text.lines().enumerate();
    let first = lines.next().and_then(|(_, l)| l.strip_prefix(HEAD)).ok_or("this is not a project file")?;
    let version: u32 = first.trim().parse().unwrap_or(u32::MAX);
    if !(1..=VERSION).contains(&version) {
        return Err("this project was made by a newer version".into());
    }
    let older = |n: &Node| n.kind.spec().old.filter(|o| version <= o.0).map(|o| o.1);
    let number = |s: &str| s.parse::<f32>().map_err(|_| format!("\"{s}\" is not a number"));
    let set = |n: &mut Node, text: &str| -> Result<(), String> {
        let mut v = n.param(n.params.len()).read(text, &number)?;
        if let Value::Path(p) = &mut v
            && !p.as_os_str().is_empty()
        {
            // An absolute path stays as it is.
            *p = if p == Path::new(".") { dir.into() } else { dir.join(&p) };
        }
        n.params.push(v);
        Ok(())
    };
    let mut graphs: Vec<Arc<Doc>> = vec![];
    let mut open: Option<Parts> = None;
    let mut last: Option<(NodeId, Node)> = None;
    // Parameters that wait until all of them are there, to be turned into those of today.
    let mut before: Vec<String> = vec![];
    // An extra "graph" at the end closes the last one.
    for (i, line) in lines.chain([(usize::MAX, "graph")]) {
        let mut step = || -> Result<(), String> {
            let line = line.trim();
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            if matches!(word, "node" | "view" | "graph")
                && let (Some((id, mut n)), Some((nodes, _))) = (last.take(), &mut open)
            {
                // Until version 4, Channel Extract made these too.
                if version <= 4 && n.kind == Kind::Extract {
                    match before.first().map_or("", |s| s.as_str()) {
                        "luminance" | "maximum" => n.kind = Kind::ToLuminance,
                        "saturation" => {
                            return Err(format!("{}: the app can no longer extract the saturation", n.name));
                        }
                        _ => {}
                    }
                }
                if let Some(f) = older(&n) {
                    f(std::mem::take(&mut before)).iter().try_for_each(|t| set(&mut n, t))?;
                }
                if version < VERSION && !n.kind.spec().rows {
                    // What was added since comes as it does in a new node.
                    n.params.extend(n.kind.params().iter().skip(n.params.len()).map(Param::default));
                }
                // Open inputs are not written.
                if n.kind.spec().grows > 0 {
                    n.grow();
                }
                let want = n.sockets().len(); // none for an Input node, which may have one in a snapshot
                if n.inputs.len() < want {
                    n.inputs.resize(want, None);
                }
                if nodes.insert(id, Arc::new(n)).is_some() {
                    return Err("two nodes have the same number".into());
                }
            }
            let id = |s: &str| s.parse::<NodeId>().map_err(|_| format!("\"{s}\" is not a node number"));
            match word {
                "" => return Ok(()),
                "graph" => {
                    if let Some((mut nodes, viewed)) = open.replace(Default::default()) {
                        if version <= 12 {
                            let chosen: BTreeMap<NodeId, usize> =
                                nodes.iter().filter_map(|(i, n)| Some((*i, n.chosen_output()?))).collect();
                            for n in nodes.values_mut() {
                                let n = Arc::make_mut(n);
                                for k in 0..n.inputs.len() {
                                    let from = n.inputs[k].and_then(|f| Some((f, *chosen.get(&f)?)));
                                    from.into_iter().for_each(|f| n.wire(k, Some(f)));
                                }
                            }
                        }
                        graphs.push(Arc::new(Doc::build(nodes, viewed)?));
                    }
                    return Ok(());
                }
                "view" => {
                    open.as_mut().ok_or("a line is out of place")?.1 = Some(id(rest)?);
                    return Ok(());
                }
                "node" => {
                    let w: Vec<&str> = rest.splitn(5, ' ').collect();
                    let [n, kind, x, y, name] = w[..] else { return Err("a node line is incomplete".into()) };
                    // Statistics and Noise Estimate were nodes for a day; the STATISTICS panel does their work now.
                    let kind = if matches!(kind, "statistics" | "noise_estimate") { "dot" } else { kind };
                    let kind = Kind::from_id(kind).ok_or_else(|| format!("unknown kind of node \"{kind}\""))?;
                    // What Bit Depth did until version 4 is the job of Threshold now.
                    let kind = if version <= 4 && kind == Kind::BitDepth { Kind::Threshold } else { kind };
                    let mut node = Node::new(kind, name.into(), pos2(number(x)?, number(y)?));
                    node.inputs.clear();
                    node.params.clear();
                    node.group = None;
                    last = Some((id(n)?, node));
                    return Ok(());
                }
                _ => {}
            }
            let (own_id, n) = last.as_mut().ok_or("a line is out of place")?;
            let graph = |s: &str| s.parse().ok().and_then(|i: usize| graphs.get(i)).ok_or("a graph is missing");
            match word {
                "set" if n.kind == Kind::Group => return Err("a subgraph has no parameters".into()),
                "set" if older(n).is_some() => before.push(rest.into()),
                "set" => set(n, rest)?,
                "mix" => n.mix = number(rest)?,
                "bypass" => n.bypass = true,
                "small" => n.small = true,
                "lent" => n.lent = Some(if rest == "1" { 1 } else { 3 }),
                "route" => {
                    let (socket, turns) = rest.split_once(' ').ok_or("a route line is incomplete")?;
                    let socket: usize = socket.parse().map_err(|_| "an input number is wrong")?;
                    let from = n.inputs.get(socket).copied().flatten().ok_or("a route has no wire")?;
                    let turns = turns.split(' ').map(number).collect::<Result<Vec<_>, _>>()?;
                    check_turns(&turns)?;
                    n.routes.insert(socket, (from, turns));
                }
                "bind" => {
                    let wrong = "a bind line is wrong";
                    let w: Vec<&str> = rest.split(' ').collect();
                    let [param, from, part] = w[..] else { return Err(wrong.into()) };
                    let param = if param == "mix" { MIX } else { param.parse().map_err(|_| wrong)? };
                    n.binds.push(Bind { param, from: id(from)?, part: part.parse().map_err(|_| wrong)? });
                }
                "in" => {
                    let (socket, from) = rest.split_once(' ').ok_or("an input line is incomplete")?;
                    let socket: usize = socket.parse().ok().filter(|s| *s < 64).ok_or("an input number is wrong")?;
                    if n.inputs.len() <= socket {
                        n.inputs.resize(socket + 1, None);
                    }
                    let (from, out) = from.split_once(' ').unwrap_or((from, "0"));
                    let out = out.parse().map_err(|_| "an output number is wrong")?;
                    n.wire(socket, Some((id(from)?, out)));
                }
                "frozen" => {
                    // Files from before M3 leave the number out when it is the node's own.
                    let (at, inner) = rest.split_once(' ').unwrap_or((rest, ""));
                    let (inner, file) = inner.split_once(' ').unwrap_or((inner, ""));
                    let inner = if inner.is_empty() { *own_id } else { id(inner)? };
                    let f = Frozen::new(graph(at)?.clone(), inner);
                    // Without its file, a baked node is made again from its operations.
                    Some(PathBuf::from(file)).filter(|p| p.is_file()).into_iter().for_each(|p| f.store(p));
                    n.frozen = Some(f);
                }
                "group" => {
                    let mut words = rest.split(' ');
                    let mut doc = graph(words.next().unwrap_or(""))?.clone();
                    let out = id(words.next().unwrap_or(""))?;
                    let socket = |s: &str| -> Result<Socket, String> {
                        let (n, i) = s.split_once(':').ok_or("a subgraph input is wrong")?;
                        Ok((id(n)?, i.parse().map_err(|_| "a subgraph input is wrong")?))
                    };
                    // Before M5, subgraphs had no Input nodes, but a list of sockets for each input.
                    let words: Vec<&str> = words.collect();
                    let fixed = words == ["fixed"];
                    if !fixed && !words.is_empty() {
                        let feeds = words.iter().map(|w| w.split('+').map(socket).collect());
                        Arc::make_mut(&mut doc).add_doors(&feeds.collect::<Result<Vec<_>, String>>()?)?;
                    }
                    let chosen = doc.nodes.get(&out).filter(|_| version <= 12).and_then(|n| n.chosen_output());
                    let (out, fixed) = match chosen {
                        Some(o) => (Arc::make_mut(&mut doc).add_end((out, o))?, false),
                        None => (out, fixed),
                    };
                    let g = Group { doc, out, fixed };
                    g.check()?;
                    n.group = Some(Arc::new(g));
                }
                "result" => {
                    let (key, path) = rest.split_once(' ').ok_or("a result line is incomplete")?;
                    let key = u64::from_str_radix(key, 16).map_err(|_| "a result line is wrong")?;
                    n.result = Some(Baked { path: path.into(), key });
                }
                _ => return Err(format!("unknown word \"{word}\"")),
            }
            Ok(())
        };
        step().map_err(|e| if i == usize::MAX { e } else { format!("line {}: {e}", i + 1) })?;
    }
    let doc = graphs.pop().ok_or("the project is empty")?;
    Ok(Arc::unwrap_or_clone(doc))
}

/// Some nodes as text, for the clipboard. Files have their whole paths.
pub fn copy(doc: &Doc, ids: &[NodeId]) -> String {
    to_text(&doc.part(|i, _| ids.contains(&i)), Path::new(""))
}

/// The nodes in such a text. `None` when it is something else.
pub fn read_copy(text: &str) -> Option<Result<Doc, String>> {
    text.trim_start().starts_with(HEAD).then(|| from_text(text.trim_start(), Path::new("")))
}

pub fn save(doc: &Doc, path: &Path) -> Result<(), String> {
    write(to_text(doc, path.parent().unwrap_or(Path::new(""))), path)
}

/// Saves nodes with whole paths to their files, as they have nothing to do with the folder.
pub fn save_copy(doc: &Doc, path: &Path) -> Result<(), String> {
    write(to_text(doc, Path::new("")), path)
}

/// Writes beside the old file first, so a failure cannot destroy it.
fn write(text: String, path: &Path) -> Result<(), String> {
    let part = PathBuf::from(format!("{}.part", path.display()));
    let done = std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, path));
    done.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", path.display())
    })
}

pub fn load(path: &Path) -> Result<Doc, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    from_text(&text, path.parent().unwrap_or(Path::new(""))).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Edit, History, KINDS, Keys, target};
    use crate::application::spec::Ty;

    fn dir() -> PathBuf {
        std::env::temp_dir().join("project folder")
    }

    /// Every kind, value, flag and a snapshot inside a snapshot.
    fn rich() -> Doc {
        let (mut d, mut h) = (Doc::starter(), History::default());
        for e in [
            Edit::Set { id: 0, param: 0, value: Value::Path(dir().join("lights").join("m 42.tif")) },
            Edit::Set { id: 5, param: 0, value: Value::Path(std::env::temp_dir().join("out.tif")) },
            Edit::Set { id: 5, param: 2, value: Value::Choice(2) },
            Edit::Set { id: 1, param: 0, value: Value::Float(0.1 + 0.2) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [1.0 / 3.0, 0.7], [1.0, 1.0]]) },
            Edit::Mix { id: 1, value: 1.0 / 3.0 },
            Edit::Freeze(1),
            Edit::Freeze(2),
            Edit::Freeze(3),
            Edit::Bypass(3),
            Edit::Small { ids: vec![2], on: true },
            Edit::Route { to: 4, input: 1, turns: vec![50.0, 90.5, -24.0] },
            Edit::AddRow(4),
            Edit::Insert { kind: Kind::Math, after: 2 },
            Edit::Set { id: 6, param: 0, value: Value::Expr("R = in2; G = R * \"1".replace('"', "")) },
            Edit::Connect { from: 0, to: 6, input: 3, out: 0 },
            Edit::Duplicate(4),
            Edit::View(4),
            Edit::Insert { kind: Kind::StarNet, after: 1 },
            Edit::Result { id: 8, path: std::env::temp_dir().join("star less.tif"), key: None },
            Edit::Merge { ids: vec![1, 8], bake: false },
            Edit::Merge { ids: vec![9, 2], bake: true },
        ] {
            h.run(&mut d, e).unwrap();
        }
        for k in KINDS.into_iter().filter(|k| !matches!(k, Kind::Input | Kind::Output)) {
            h.run(&mut d, Edit::Add { kind: k, pos: pos2(0.0, 900.0) }).unwrap();
        }
        assert!(KINDS.iter().all(|k| !d.find_all(&|n| n.kind == *k).is_empty()));
        d
    }

    #[test]
    fn projects_come_back_exactly() {
        let d = rich();
        let text = to_text(&d, &dir());
        let back = from_text(&text, &dir()).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!((&back.nodes, back.viewed), (&d.nodes, d.viewed));
        assert_eq!(to_text(&back, &dir()), text);
        let frozen = |d: &Doc| d.nodes.values().filter(|n| n.frozen.is_some()).count();
        assert!(text.lines().filter(|l| *l == "graph").count() <= 4 + frozen(&d) + 2, "snapshots are stored once");
        // M2 wrote no number after a snapshot.
        let mut older = Doc::starter();
        History::default().run(&mut older, Edit::Freeze(1)).unwrap();
        let older = to_text(&older, Path::new(""));
        assert!(older.contains("  frozen 0 1\n"));
        let older = from_text(&older.replace("  frozen 0 1\n", "  frozen 0\n"), Path::new(""));
        assert_eq!(older.unwrap().nodes[&1].frozen.as_ref().unwrap().id, 1, "files from M2 still open");
        let empty = from_text(&to_text(&Doc::default(), &dir()), &dir()).unwrap();
        assert!(empty.nodes.is_empty());
    }

    #[test]
    fn version_2_had_one_path_for_folder_and_name() {
        let open = |file: &str| {
            let text = format!(
                "{HEAD} 2\ngraph\nnode 0 read_file 0 0 A\n  set \"a.tif\"\nnode 1 write 0 0 B\n  in 0 0\n  set \"{file}\"\n  set 16\nview 1\n"
            );
            from_text(&text, &dir()).unwrap_or_else(|e| panic!("{e}\n{text}"))
        };
        let far = std::env::temp_dir().join("far").join("x y.fits");
        for (file, to) in
            [(far.to_str().unwrap(), Some(far.clone())), ("out.tif", Some(dir().join("out.tif"))), ("", None)]
        {
            let d = open(file);
            assert_eq!(target(&d, 1), to, "{file}");
            assert_eq!(
                d.nodes[&0].params,
                [Value::Path(dir().join("a.tif")), Value::Choice(0), Value::Choice(0), Value::Choice(0)]
            );
            let again = from_text(&to_text(&d, &dir()), &dir()).unwrap();
            assert_eq!(target(&again, 1), to);
        }
    }

    #[test]
    fn images_below_the_project_move_with_it() {
        let text = to_text(&rich(), &dir());
        let moved = std::env::temp_dir().join("elsewhere");
        let d = from_text(&text, &moved).unwrap();
        assert_eq!(d.nodes[&0].path(), moved.join("lights").join("m 42.tif"));
        assert_eq!(d.nodes[&5].path(), std::env::temp_dir().join("out.tif"));
    }

    #[test]
    fn damaged_files_are_refused() {
        let grouped = to_text(&rich(), Path::new(""));
        for cut in (0..grouped.len()).step_by(11).filter(|c| grouped.is_char_boundary(*c)) {
            let _ = from_text(&grouped[..cut], Path::new("")); // must not panic
        }
        for (from, to) in [("  group 5", "  group 99"), ("  group ", "  group x"), ("  result ", "  result x")] {
            assert!(grouped.contains(from), "{from} in\n{grouped}");
            assert!(from_text(&grouped.replacen(from, to, 1), Path::new("")).is_err(), "{from} -> {to} was accepted");
        }
        let good = to_text(&Doc::starter(), Path::new(""));
        let head = format!("{HEAD} {VERSION}");
        for (from, to) in [
            (head.as_str(), "hello"),
            (&head, "node-editor project 999"),
            ("node 1 exposure", "node 0 exposure"),
            ("node 1 exposure", "node 1 teapot"),
            ("node 1 exposure", "node x exposure"),
            ("  in 0 2\n", "  in 0 77\n"),
            ("  in 0 2\n", "  in 9 2\n"),
            ("  in 0 1\n", "  in 0 4\n"), // a loop
            ("set 0.3", "set nan"),
            ("set 0.3", "set 7"),
            ("set 0.3\n", ""),
            ("view 1", "view 70"),
            ("view 1", "frozen 0"),
            ("view 1", "what 1"),
        ] {
            assert!(good.contains(from), "{from}");
            assert!(from_text(&good.replacen(from, to, 1), Path::new("")).is_err(), "{from} -> {to} was accepted");
        }
        for cut in (0..good.len()).step_by(7) {
            let _ = from_text(&good[..cut], Path::new("")); // must not panic
        }
    }

    #[test]
    fn saving_replaces_the_file() {
        let path = std::env::temp_dir().join(format!("node-editor-{}.{EXTENSION}", std::process::id()));
        save(&Doc::default(), &path).unwrap();
        save(&Doc::starter(), &path).unwrap();
        assert_eq!(load(&path).unwrap().nodes, Doc::starter().nodes);
        std::fs::remove_file(&path).unwrap();
        assert!(save(&Doc::default(), &path.join("no folder here")).is_err());
    }

    /// A project from before M5: READ had a shorter name, and subgraphs listed their open sockets.
    #[test]
    fn older_subgraphs_get_input_nodes() {
        let mut d = Doc::starter();
        let mut h = History::default();
        let want = Keys::of(&d.flat().0, 5);
        h.run(&mut d, Edit::Merge { ids: vec![2, 3, 4], bake: false }).unwrap();
        let text = to_text(&d, Path::new(""));
        let door = d.group_at(&[6]).unwrap().doc.doors()[0];
        let mut out = vec![];
        let mut skip = false;
        for line in text.lines() {
            if !line.starts_with("  ") {
                skip = line.starts_with(&format!("node {door} input "));
            }
            let door = door.to_string();
            let cut = line.starts_with("  in ") && line.split(' ').next_back() == Some(door.as_str());
            if skip || cut {
                continue;
            }
            let line = line.replace(" read_file ", " read ");
            out.push(if line.starts_with("  group ") { format!("{line} 2:0") } else { line });
        }
        let old = from_text(&out.join("\n"), Path::new("")).unwrap();
        assert_eq!(old.group_at(&[6]).unwrap().inputs(), [Ty::Image]);
        assert_eq!(Keys::of(&old.flat().0, 5), want);
    }

    /// Nodes that got other parameters since.
    #[test]
    fn projects_of_version_1_keep_their_look() {
        let old = |node: &str| {
            let text = format!("{HEAD} 1\ngraph\nnode 0 read_file 0 0 A\n  set \"\"\nnode 1 {node}  in 0 0\nview 1\n");
            let d = from_text(&text, Path::new("")).unwrap_or_else(|e| panic!("{e}\n{text}"));
            assert!(from_text(&to_text(&d, Path::new("")), Path::new("")).unwrap() == d);
            d.nodes[&1].params.clone()
        };
        let f = Value::Float;
        let p = old("deconvolution 0 0 B\n  set 3\n  set 10\n  set 2\n");
        assert_eq!(p, [f(3.0), f(10.0), f(2.0), f(0.0)]);
        let c = |p: &[[f32; 2]]| Value::Curve(p.into());
        let same = c(&[[0.0, 0.0], [1.0, 1.0]]);
        let p = old("curves 0 0 B\n  set g\n  set 0,0 0.5,0.7 1,1\n");
        assert_eq!(p, [same.clone(), same.clone(), c(&[[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]), same]);
        let p = old("mtf_stretch 0 0 B\n  set 0.1\n  set 0.2\n  set 0.9\n");
        assert_eq!(p, [f(0.1), f(0.2), f(0.9), Value::Choice(1)], "it was per channel, and new nodes are not");
        let p = old("white_balance 0 0 B\n  set 0\n  set 0\n  set 3\n  set 1\n  set 0.25\n");
        assert_eq!(p[2..], [f(3.0), f(1.0), f(0.25)], "the sliders end earlier now");
        let p = old("wavelet_sharpen 0 0 B\n  set -1\n  set 0.5\n  set 0.3\n  set 5\n  set 0\n  set 2\n");
        assert_eq!(p, [0.0, 1.5, 1.3, 6.0, 1.0, 1.0, 2.0].map(f));
        let p = old("hsl 0 0 B\n  set -170\n  set 0.5\n  set 1.75\n");
        assert_eq!(p[..3], [f(-170.0), f(0.5), f(1.75)]);
        let fresh = Node::new(Kind::Hsl, String::new(), pos2(0.0, 0.0));
        assert_eq!(p[3..], fresh.params[3..]);
        // Sliders were wider. The values stay, but commands cannot set them any more.
        let p = old("exposure 0 0 B\n  set -9.5\n  set 0.4\n  set 0.1\n");
        assert_eq!(p, [f(-9.5), f(0.4), f(0.1)]);
        let mut d = Doc::starter();
        let mut set = |v| History::default().run(&mut d, Edit::Set { id: 1, param: 0, value: f(v) }).is_ok();
        assert!(set(5.0) && !set(-9.5));
    }

    #[test]
    fn nodes_that_were_split_up_still_open() {
        let old = |node: &str| {
            let text =
                format!("{HEAD} 4\ngraph\nnode 0 read_file 0 0 A\n  set \"\"\n  set auto\nnode 1 {node}  in 0 0\n");
            let d = from_text(&text, Path::new(""))?;
            assert!(from_text(&to_text(&d, Path::new("")), Path::new("")).unwrap() == d);
            Ok::<_, String>(d.nodes[&1].clone())
        };
        let (c, f) = (Value::Choice, Value::Float);
        let n = old("bit_depth 0 0 B\n  set 4\n  set on\n").unwrap();
        assert_eq!((n.kind, &n.params[..]), (Kind::Threshold, &[f(4.0), c(1), f(0.5)][..]));
        let n = old("extract_channel 0 0 B\n  set green\n").unwrap();
        assert_eq!((n.kind, &n.params[..]), (Kind::Extract, &[c(0), c(1), c(0)][..]));
        let n = old("extract_channel 0 0 B\n  set luminance\n").unwrap();
        assert_eq!((n.kind, &n.params[0]), (Kind::ToLuminance, &c(0)));
        let n = old("extract_channel 0 0 B\n  set maximum\n").unwrap();
        assert_eq!((n.kind, &n.params[0]), (Kind::ToLuminance, &c(3)));
        assert!(old("extract_channel 0 0 B\n  set saturation\n").unwrap_err().contains("saturation"));
    }

    #[test]
    fn an_older_split_keeps_its_colors() {
        for (split, want) in [("-0.3", [0.3, 40.0, 200.0]), ("0.25", [0.25, 200.0, 40.0])] {
            let sets: String = ["0", "0", "0", "1", "0", "0", split].map(|v| format!("set {v}\n")).concat();
            let text = format!("{HEAD} 14\ngraph\nnode 0 image_mastering 0 0 M\n{sets}");
            let d = from_text(&text, Path::new("")).unwrap();
            assert_eq!(d.nodes[&0].params[6..], want.map(Value::Float));
        }
    }

    #[test]
    fn an_older_noise_reduction_works_as_it_did() {
        let of = |version: u32, sets: &str| {
            let text = format!("{HEAD} {version}\ngraph\nnode 0 noise_reduction 0 0 N\n{sets}");
            from_text(&text, Path::new("")).unwrap().nodes[&0].params.clone()
        };
        assert_eq!(of(14, "set 2\nset 3\nset 4\n")[3], Value::Choice(1));
        assert_eq!(of(VERSION, "set 2\nset 3\nset 4\nset each scale\n")[3], Value::Choice(0));
    }

    #[test]
    fn an_older_oval_lies_level() {
        let mut d = Doc::default();
        let id = d.add(Kind::RadialGradient, Default::default());
        d.node_mut(id).unwrap().params[6] = Value::Float(30.0);
        let text = to_text(&d, Path::new(""));
        let of = |t: &str| from_text(t, Path::new("")).map(|d| d.nodes[&id].params.clone());
        assert_eq!(of(&text).unwrap()[6], Value::Float(30.0));
        let last = text.lines().rfind(|l| l.trim().starts_with("set ")).unwrap();
        let old = text.replace(last, "").replacen(&format!("{HEAD} {VERSION}"), &format!("{HEAD} 14"), 1);
        assert_ne!(old.lines().next(), text.lines().next());
        assert_eq!(of(&old).unwrap()[6], Value::Float(0.0));
    }

    #[test]
    fn a_baked_plate_without_an_input_stays_as_it_is() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Add { kind: Kind::Constant, pos: pos2(0.0, 0.0) }).unwrap();
        let plate = d.last_added().unwrap();
        d.node_mut(0).unwrap().params[0] = Value::Path(dir().join("a.tif"));
        h.run(&mut d, Edit::Mix { id: plate, value: 0.5 }).unwrap();
        for to_mask in [false, true] {
            if to_mask {
                h.run(&mut d, Edit::Connect { from: plate, to: 1, input: 1, out: 0 }).unwrap();
            }
            let mut baked = d.clone();
            h.run(&mut baked, Edit::Merge { ids: vec![plate], bake: true }).unwrap();
            let back = from_text(&to_text(&baked, &dir()), &dir()).unwrap();
            let id = baked.last_added().unwrap();
            let key = |d: &Doc| Keys::of(&d.flat().0, id);
            assert_eq!((key(&back), back.stale()), (key(&baked), baked.stale()));
            assert!(back.stale().is_empty(), "{to_mask}");
        }
    }

    #[test]
    fn a_baked_node_remembers_its_file() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Merge { ids: vec![1, 2], bake: true }).unwrap();
        let id = d.last_added().unwrap();
        let file = std::env::temp_dir().join(format!("node-editor {} baked.tif", std::process::id()));
        std::fs::write(&file, "").unwrap();
        d.nodes[&id].unstored().unwrap().store(file.clone());
        let text = to_text(&d, &dir());
        let again = from_text(&text, &dir()).unwrap();
        assert_eq!(again, d);
        assert_eq!(again.nodes[&id].frozen.as_ref().unwrap().file(), Some(file.as_path()));
        // Undo and redo bring the same file back.
        h.undo(&mut d).unwrap();
        h.redo(&mut d).unwrap();
        assert!(d.nodes[&id].unstored().is_none());
        std::fs::remove_file(&file).unwrap();
        assert!(from_text(&text, &dir()).unwrap().nodes[&id].unstored().is_some(), "made again without its file");
    }

    #[test]
    fn outputs_are_saved_and_old_choices_become_wires() {
        let key = |d: &Doc, id: NodeId| Keys::of(&d.flat().0, id);
        let (mut d, mut h) = (Doc::starter(), History::default());
        for e in [
            Edit::Insert { kind: Kind::Background, after: 1 },
            Edit::Connect { from: 6, to: 4, input: 1, out: 1 },
            Edit::Insert { kind: Kind::StarNet, after: 0 },
        ] {
            h.run(&mut d, e).unwrap();
        }
        let text = to_text(&d, &dir());
        assert!(text.contains("  in 1 6 1\n") && text.contains("  in 0 6\n"), "{text}");
        assert_eq!(from_text(&text, &dir()).unwrap().nodes, d.nodes);
        assert!(from_text(&text.replace("  in 1 6 1\n", "  in 1 6 2\n"), &dir()).is_err(), "there is no third");
        // Until version 12, the choice said what came out. The same images must go through the wires now.
        let old = |d: &Doc| {
            let text = to_text(d, &dir()).replacen(&format!("{HEAD} {VERSION}"), &format!("{HEAD} 12"), 1);
            from_text(&text, &dir()).unwrap_or_else(|e| panic!("{e}\n{text}"))
        };
        h.run(&mut d, Edit::Connect { from: 6, to: 4, input: 1, out: 0 }).unwrap();
        assert_eq!(old(&d).nodes, d.nodes, "nothing changes where the first one was chosen");
        for (id, param, to) in [(6, 6, 2), (7, 1, 1)] {
            let mut before = d.clone();
            h.run(&mut before, Edit::Set { id, param, value: Value::Choice(1) }).unwrap();
            let now = old(&before);
            assert_eq!(now.nodes[&to].source(0), Some((id, 1)));
            // As the old app did it: whatever the node showed went into the wire.
            assert_eq!(key(&now, 5), Keys::of(&before, 5));
        }
        // A subgraph that ends in such a node.
        let mut inner = Doc::default();
        let door = inner.add(Kind::Input, pos2(0.0, 0.0));
        let stars = inner.add(Kind::StarNet, pos2(360.0, 0.0));
        let n = inner.node_mut(stars).unwrap();
        (n.inputs[0], n.params[1]) = (Some(door), Value::Choice(1));
        let mut d = Doc::starter();
        let group = d.add(Kind::Group, pos2(0.0, 900.0));
        let n = d.node_mut(group).unwrap();
        n.group = Some(Arc::new(Group { doc: Arc::new(inner), out: stars, fixed: true }));
        n.inputs = vec![Some(1)];
        d.node_mut(5).unwrap().inputs[0] = Some(group);
        let (flat, _) = old(&d).flat();
        let shown = crate::application::graph::doc::origin(&flat, 5).unwrap().2;
        assert_eq!((shown.kind, shown.choice(1)), (Kind::StarNet, 1));
    }
}
