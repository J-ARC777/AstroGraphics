//! Project files: the graph as plain text.
//!
//! The file is a list of graphs. The last one is the project; those before it are the snapshots that
//! frozen nodes keep. Images stay where they are: paths below the project's folder are stored relative
//! to it, so the folder can move.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::pos2;

use crate::doc::{Doc, Kind, Node, NodeId, Value};

const HEAD: &str = "node-editor project 1";
pub const EXTENSION: &str = "nodegraph";

pub fn is_project(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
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
            let near = near.map(|p| Value::Path(p.into()));
            own += &format!("  set {}\n", n.param(i).show(near.as_ref().unwrap_or(v)));
        }
        if n.mix != 1.0 {
            own += &format!("  mix {}\n", n.mix);
        }
        for (i, from) in n.inputs.iter().enumerate() {
            if let Some(from) = from {
                own += &format!("  in {i} {from}\n");
            }
        }
        if n.bypass {
            own += "  bypass\n";
        }
        if let Some(f) = &n.frozen {
            // Nodes frozen together share snapshots, so write each one once.
            let at = done.iter().position(|d| *d == Arc::as_ptr(f)).unwrap_or_else(|| {
                write_graph(f, dir, done, out);
                done.push(Arc::as_ptr(f));
                done.len() - 1
            });
            own += &format!("  frozen {at}\n");
        }
    }
    if let Some(v) = doc.viewed {
        own += &format!("view {v}\n");
    }
    *out += "graph\n";
    *out += &own;
}

fn to_text(doc: &Doc, dir: &Path) -> String {
    let mut out = format!("{HEAD}\n");
    write_graph(doc, dir, &mut vec![], &mut out);
    out
}

/// Nodes of a graph being read, and the viewed one.
type Parts = (BTreeMap<NodeId, Arc<Node>>, Option<NodeId>);

fn from_text(text: &str, dir: &Path) -> Result<Doc, String> {
    let mut lines = text.lines().enumerate();
    match lines.next() {
        Some((_, HEAD)) => {}
        Some((_, l)) if l.starts_with("node-editor project") => {
            return Err("this project was made by a newer version".into());
        }
        _ => return Err("this is not a project file".into()),
    }
    let mut graphs: Vec<Arc<Doc>> = vec![];
    let mut open: Option<Parts> = None;
    let mut last: Option<(NodeId, Node)> = None;
    let mut param = 0;
    // An extra "graph" at the end closes the last one.
    for (i, line) in lines.chain([(usize::MAX, "graph")]) {
        let mut step = || -> Result<(), String> {
            let line = line.trim();
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            if matches!(word, "node" | "view" | "graph")
                && let (Some((id, n)), Some((nodes, _))) = (last.take(), &mut open)
                && nodes.insert(id, Arc::new(n)).is_some()
            {
                return Err("two nodes have the same number".into());
            }
            let number = |s: &str| s.parse::<f32>().map_err(|_| format!("\"{s}\" is not a number"));
            let id = |s: &str| s.parse::<NodeId>().map_err(|_| format!("\"{s}\" is not a node number"));
            match word {
                "" => return Ok(()),
                "graph" => {
                    if let Some((nodes, viewed)) = open.replace(Default::default()) {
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
                    let kind = Kind::from_id(kind).ok_or_else(|| format!("unknown kind of node \"{kind}\""))?;
                    let mut node = Node::new(kind, name.into(), pos2(number(x)?, number(y)?));
                    node.inputs.clear();
                    node.params.clear();
                    (last, param) = (Some((id(n)?, node)), 0);
                    return Ok(());
                }
                _ => {}
            }
            let (_, n) = last.as_mut().ok_or("a line is out of place")?;
            match word {
                "set" => {
                    let mut v = n.param(param).read(rest, &number)?;
                    if let Value::Path(p) = &mut v
                        && !p.as_os_str().is_empty()
                    {
                        *p = dir.join(&p); // an absolute path stays as it is
                    }
                    n.params.push(v);
                    param += 1;
                }
                "mix" => n.mix = number(rest)?,
                "bypass" => n.bypass = true,
                "in" => {
                    let (socket, from) = rest.split_once(' ').ok_or("an input line is incomplete")?;
                    let socket: usize = socket.parse().ok().filter(|s| *s < 64).ok_or("an input number is wrong")?;
                    if n.inputs.len() <= socket {
                        n.inputs.resize(socket + 1, None);
                    }
                    n.inputs[socket] = Some(id(from)?);
                }
                "frozen" => {
                    let at: Option<&Arc<Doc>> = rest.parse().ok().and_then(|i: usize| graphs.get(i));
                    n.frozen = Some(at.ok_or("a snapshot is missing")?.clone());
                }
                _ => return Err(format!("unknown word \"{word}\"")),
            }
            Ok(())
        };
        step().map_err(|e| if i == usize::MAX { e } else { format!("line {}: {e}", i + 1) })?;
        // Open inputs are not written, so fill them in once the parameters are known.
        if let Some((_, n)) = &mut last {
            let want = n.sockets().len();
            if n.inputs.len() < want && n.params.len() == param && param > 0 {
                n.inputs.resize(want, None);
            }
        }
    }
    let doc = graphs.pop().ok_or("the project is empty")?;
    Ok(Arc::unwrap_or_clone(doc))
}

/// Writes beside the old file first, so a failure cannot destroy it.
pub fn save(doc: &Doc, path: &Path) -> Result<(), String> {
    let text = to_text(doc, path.parent().unwrap_or(Path::new("")));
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
    use crate::doc::{Edit, History, KINDS};

    fn dir() -> PathBuf {
        std::env::temp_dir().join("project folder")
    }

    /// Every kind, value, flag and a snapshot inside a snapshot.
    fn rich() -> Doc {
        let (mut d, mut h) = (Doc::starter(), History::default());
        for e in [
            Edit::Set { id: 0, param: 0, value: Value::Path(dir().join("lights").join("m 42.tif")) },
            Edit::Set { id: 5, param: 0, value: Value::Path(std::env::temp_dir().join("out.tif")) },
            Edit::Set { id: 5, param: 1, value: Value::Choice(1) },
            Edit::Set { id: 1, param: 0, value: Value::Float(0.1 + 0.2) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [1.0 / 3.0, 0.7], [1.0, 1.0]]) },
            Edit::Mix { id: 1, value: 1.0 / 3.0 },
            Edit::Freeze(1),
            Edit::Freeze(2),
            Edit::Freeze(3),
            Edit::Bypass(3),
            Edit::AddRow(4),
            Edit::Insert { kind: Kind::Math, after: 2 },
            Edit::Set { id: 6, param: 0, value: Value::Expr("R = in2; G = R * \"1".replace('"', "")) },
            Edit::Connect { from: 0, to: 6, input: 3 },
            Edit::Duplicate(4),
            Edit::View(4),
        ] {
            h.run(&mut d, e).unwrap();
        }
        assert!(KINDS.iter().all(|k| d.nodes.values().any(|n| n.kind == *k)));
        d
    }

    #[test]
    fn projects_come_back_exactly() {
        let d = rich();
        let text = to_text(&d, &dir());
        let back = from_text(&text, &dir()).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!((&back.nodes, back.viewed), (&d.nodes, d.viewed));
        assert_eq!(to_text(&back, &dir()), text);
        assert_eq!(text.lines().filter(|l| *l == "graph").count(), 4, "each snapshot is stored once");
        let empty = from_text(&to_text(&Doc::default(), &dir()), &dir()).unwrap();
        assert!(empty.nodes.is_empty());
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
        let good = to_text(&Doc::starter(), Path::new(""));
        for (from, to) in [
            (HEAD, "hello"),
            (HEAD, "node-editor project 2"),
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
}
