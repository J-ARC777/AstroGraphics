//! The command line: the same commands as the menus and the mouse, typed. It reads what the console shows.
use std::path::PathBuf;

use egui::{Pos2, pos2};

use crate::application::graph::data::{MIX, parts};
use crate::application::graph::doc::{Doc, Edit, Hook, KINDS, Kind, NodeId};
use crate::application::graph::expr;
use crate::application::menus::{Cmd, NAMES};

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Edit(Edit),
    Cmd(Cmd),
    /// An image or a project.
    Open(PathBuf),
    SaveAs(PathBuf),
    Export(NodeId),
    /// Exports every image of a sequence.
    ExportAll(NodeId),
    /// Shows an image of the sequence, counted from 1.
    Image(usize),
    /// Runs a StarNet node.
    Run(NodeId),
    /// Where the StarNet program is.
    Tool(PathBuf),
    /// Adds a recipe, after a node if there is one.
    Recipe(String, Option<NodeId>),
    /// Saves the selected nodes under a name.
    SaveRecipe(String),
    /// Gives a node a look, or saves its numbers as one.
    Look(NodeId, String),
    SaveLook(NodeId, String),
    /// Sets the selected Pixel Math node, or adds one after the selected node.
    Math(String),
}

/// Graph commands, for `help`.
const USAGE: &[&str] = &[
    "add <kind> [x y]",
    "insert <kind> <node>",
    "place <kind> <x> <y> after | from | into <node>[.output][:input]",
    "duplicate | view | bypass | unbypass | freeze | unfreeze <node>     delete <node>…",
    "rename <node> <name>     swap <node> <kind>     frame <node>…",
    "move <node> <x> <y>     shift <node>… <dx> <dy>",
    "shrink | expand <node>…",
    "merge <node>…     subgraph <node>…",
    "stretch <node> <shadows> <midtones> <highlights>",
    "unpack | unpack_as_subgraph | rerun <node>",
    "starnet <node>     result <node> <file>     starnet_program <file>",
    "set <node>.<parameter> <value>     in numbers, v is the current value: set exposure_1.exposure v + 0.5",
    "reset <node> [parameter…]",
    "connect <node>[.output] <node>[:input]     such as connect starnet_1.stars layer_merge_1:2",
    "bind <data node>[.part] <node>.<parameter>     unbind <node>.<parameter>",
    "disconnect <node>[:input]     splice <node> <from> <to>[:input]     place_on <type> x y <from> <to>[:input]",
    "import <image>     import \"<image>\" x y     output <node>",
    "sequence <folder>     sequence \"<folder>\" x y     image <number>",
    "add_row <node>     remove_row <node> <row>",
    "pm \"<expression>\"     Pixel Math on the selected node",
    "recipe <name> [after <node>]     save_recipe <name>     the selected nodes",
    "look <node> <name>     save_look <node> <name>",
    "open <file>     save <file>     export [node]     export_all [node]",
];

pub fn help() -> Vec<String> {
    let kinds: Vec<_> = KINDS.iter().map(|k| k.id()).collect();
    let names: Vec<_> = NAMES.iter().map(|n| n.0).collect();
    let mut out: Vec<String> = USAGE.iter().map(|s| format!("- {s}")).collect();
    out.push(format!("- Kinds: {}", kinds.join(" ")));
    out.push(format!("- Without values: {}", names.join(" ")));
    out
}

/// Every command word, for the page in `docs`.
#[cfg(test)]
pub fn commands() -> Vec<String> {
    let mut out = vec![];
    for part in USAGE.iter().flat_map(|l| l.split("     ")) {
        let words: Vec<&str> = part.split_whitespace().collect();
        // A command is followed by its values, by `|` and another command, or by nothing; the rest is a note.
        let is_command = |i: usize| {
            words[i].chars().all(|c| c.is_ascii_lowercase() || c == '_')
                && words.get(i + 1).is_none_or(|w| w.starts_with(['<', '[', '|', '"']))
        };
        let mut i = 0;
        while i < words.len() && is_command(i) {
            out.push(words[i].to_string());
            if words.get(i + 1) != Some(&"|") {
                break;
            }
            i += 2;
        }
    }
    out.extend(NAMES.iter().map(|n| n.0.to_string()));
    out.dedup();
    out
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

/// `middle` is where a new node goes when no position is given.
pub fn parse(doc: &Doc, line: &str, middle: Pos2) -> Result<Line, String> {
    let line = line.trim();
    let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let (verb, rest) = (verb.to_lowercase(), rest.trim());
    if rest.is_empty()
        && let Some((_, cmd)) = NAMES.iter().find(|n| n.0 == verb)
    {
        return Ok(Line::Cmd(*cmd));
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    let usage = || {
        let line = USAGE.iter().find(|u| u.split_whitespace().any(|w| w == verb));
        line.map_or(format!("\"{verb}\" is not a command; try help"), |u| format!("usage: {u}"))
    };
    let count = |range: std::ops::RangeInclusive<usize>| {
        if range.contains(&words.len()) { Ok(()) } else { Err(usage()) }
    };
    let number = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(usage);
    let kind = |s: &str| Kind::from_id(s).ok_or_else(|| format!("there is no kind of node \"{s}\"; try help"));
    // `blend_1:2` is the second input of that node. Without a number it is the first.
    let socket = |s: &str| -> Result<(NodeId, usize), String> {
        let (name, input) = s.split_once(':').unwrap_or((s, "1"));
        let input: usize = input.parse().ok().filter(|i| *i > 0).ok_or_else(usage)?;
        Ok((doc.find(name)?, input - 1))
    };
    // `starnet_1.stars` is that output of the node. Without a name it is the first.
    let output = |s: &str| -> Result<(NodeId, usize), String> {
        let (name, part) = match (doc.find(s), s.rsplit_once('.')) {
            (Err(_), Some(parts)) => parts,
            (found, _) => return Ok((found?, 0)),
        };
        let id = doc.find(name)?;
        let n = &doc.nodes[&id];
        let found = n.outputs().iter().position(|o| o.eq_ignore_ascii_case(part));
        Ok((id, found.ok_or_else(|| format!("{} has no output \"{part}\"", n.name))?))
    };
    let many = |words: &[&str]| -> Result<Vec<NodeId>, String> {
        if words.is_empty() { Err(usage()) } else { words.iter().map(|w| doc.find(w)).collect() }
    };
    let one = || count(1..=1).and_then(|_| doc.find(words[0]));
    Ok(Line::Edit(match verb.as_str() {
        "add" => {
            count(1..=3)?;
            let pos = match words[1..] {
                [] => {
                    // Not over another node.
                    let mut p = middle;
                    while doc.nodes.values().any(|n| n.crowds(p)) {
                        p.y += 150.0;
                    }
                    p
                }
                [x, y] => pos2(number(x)?, number(y)?),
                _ => return Err(usage()),
            };
            Edit::Add { kind: kind(words[0])?, pos }
        }
        "insert" => {
            count(2..=2)?;
            Edit::Insert { kind: kind(words[0])?, after: doc.find(words[1])? }
        }
        "place" => {
            count(5..=5)?;
            let hook = match words[3] {
                "after" => Hook::After(doc.find(words[4])?),
                "from" => {
                    let (from, out) = output(words[4])?;
                    Hook::From(from, out)
                }
                "into" => {
                    let (to, input) = socket(words[4])?;
                    Hook::Into(to, input)
                }
                _ => return Err(usage()),
            };
            Edit::Place { kind: kind(words[0])?, pos: pos2(number(words[1])?, number(words[2])?), hook }
        }
        "stretch" => {
            count(4..=4)?;
            let mtf = [number(words[1])?, number(words[2])?, number(words[3])?];
            Edit::Stretch { after: doc.find(words[0])?, mtf }
        }
        "delete" if words.len() > 1 => Edit::DeleteAll(many(&words)?),
        "delete" => Edit::Delete(one()?),
        "shift" => {
            count(3..=usize::MAX)?;
            let (ids, by) = words.split_at(words.len() - 2);
            Edit::Shift { ids: many(ids)?, by: egui::vec2(number(by[0])?, number(by[1])?) }
        }
        "merge" | "subgraph" => Edit::Merge { ids: many(&words)?, bake: verb == "merge" },
        "unpack" => Edit::Unpack(one()?),
        "unpack_as_subgraph" => Edit::Thaw(one()?),
        "rerun" => Edit::Rerun(one()?),
        "starnet" => return one().map(Line::Run),
        "starnet_program" if !rest.is_empty() => return Ok(Line::Tool(unquote(rest).into())),
        "result" => {
            let (node, path) = rest.split_once(char::is_whitespace).ok_or_else(usage)?;
            Edit::Result { id: doc.find(node)?, path: unquote(path.trim()).into(), key: None }
        }
        "duplicate" => Edit::Duplicate(one()?),
        "view" => Edit::View(one()?),
        "bypass" => Edit::Bypass(one()?),
        "unbypass" | "unfreeze" => {
            let id = one()?;
            let n = &doc.nodes[&id];
            match (verb.as_str(), n.bypass, n.frozen.is_some()) {
                ("unbypass", true, _) => Edit::Bypass(id),
                ("unfreeze", _, true) => Edit::Freeze(id),
                _ => {
                    return Err(format!(
                        "{} is not {}",
                        n.name,
                        if verb == "unbypass" { "bypassed" } else { "frozen" }
                    ));
                }
            }
        }
        "rename" if words.len() > 1 => {
            let (node, name) = rest.split_once(char::is_whitespace).ok_or_else(usage)?;
            Edit::Rename { id: doc.find(node)?, name: unquote(name.trim()).into() }
        }
        "swap" => {
            count(2..=2)?;
            Edit::Swap { id: doc.find(words[0])?, kind: kind(words[1])? }
        }
        "frame" => Edit::Frame { ids: many(&words)?, pos: middle },
        "shrink" | "expand" => Edit::Small { ids: many(&words)?, on: verb == "shrink" },
        "freeze" => Edit::Freeze(one()?),
        "output" => Edit::Output(one()?),
        "import" | "sequence" if !rest.is_empty() => {
            // A place comes after the quotes.
            let parts = rest.strip_prefix('"').and_then(|r| r.split_once('"'));
            let place = parts.and_then(|(path, after)| {
                let (x, y) = after.trim().split_once(' ')?;
                Some((path, pos2(x.parse().ok()?, y.trim().parse().ok()?)))
            });
            let (path, at) = place.map_or((unquote(rest), None), |(path, at)| (path, Some(at)));
            if verb == "import" { Edit::Import(path.into(), at) } else { Edit::Sequence(path.into(), at) }
        }
        "add_row" => Edit::AddRow(one()?),
        "remove_row" => {
            count(2..=2)?;
            let row: usize = words[1].parse().ok().filter(|r| *r > 0).ok_or_else(usage)?;
            Edit::RemoveRow { id: doc.find(words[0])?, row: row - 1 }
        }
        "move" => {
            count(3..=3)?;
            Edit::Move { id: doc.find(words[0])?, pos: pos2(number(words[1])?, number(words[2])?) }
        }
        "connect" => {
            count(2..=2)?;
            let (to, input) = socket(words[1])?;
            let (from, out) = output(words[0])?;
            Edit::Connect { from, to, input, out }
        }
        "splice" => {
            count(3..=3)?;
            let (to, input) = socket(words[2])?;
            Edit::Splice { id: doc.find(words[0])?, from: doc.find(words[1])?, to, input }
        }
        "place_on" => {
            count(5..=5)?;
            let (to, input) = socket(words[4])?;
            let pos = pos2(number(words[1])?, number(words[2])?);
            Edit::PlaceOn { kind: kind(words[0])?, pos, from: doc.find(words[3])?, to, input }
        }
        "disconnect" => {
            count(1..=1)?;
            let (to, input) = socket(words[0])?;
            Edit::Disconnect { to, input }
        }
        "bind" => {
            count(2..=2)?;
            let (from, part) = words[0].split_once('.').unwrap_or((words[0], ""));
            let from = doc.find(from)?;
            let n = &doc.nodes[&from];
            let find = || (0..parts(n.kind)).find(|i| n.param(*i).name.eq_ignore_ascii_case(part));
            let part = if part.is_empty() { Some(0) } else { find() };
            let part = part.ok_or_else(|| format!("{} has no such part", n.name))?;
            let (to, param) = slot(doc, words[1]).ok_or_else(usage)??;
            Edit::Bind { from, part, to, param }
        }
        "unbind" => {
            count(1..=1)?;
            let (to, param) = slot(doc, words[0]).ok_or_else(usage)??;
            Edit::Unbind { to, param }
        }
        "set" => {
            let (target, value) = rest.split_once(char::is_whitespace).ok_or_else(usage)?;
            let (node, param) = target.split_once('.').ok_or_else(usage)?;
            set(doc, doc.find(node)?, &param.to_lowercase(), value.trim())?
        }
        "reset" if !words.is_empty() => {
            let id = doc.find(words[0])?;
            let n = &doc.nodes[&id];
            let find = |w: &&str| {
                let found = (0..n.params.len()).find(|i| n.param_name(*i).eq_ignore_ascii_case(today(n.kind, w)));
                found.ok_or_else(|| format!("{} has no {w}", n.name))
            };
            Edit::Reset { id, params: words[1..].iter().map(find).collect::<Result<_, _>>()? }
        }
        "setall" => {
            let mut words = rest.split_whitespace();
            let id = doc.find(words.next().ok_or_else(usage)?)?;
            let n = &doc.nodes[&id];
            let (mut values, words) = (vec![], words.collect::<Vec<_>>());
            for pair in words.chunks(2) {
                let [name, v] = pair else { return Err(usage()) };
                let found = (0..n.params.len()).find(|i| n.param(*i).name.eq_ignore_ascii_case(today(n.kind, name)));
                let i = found.ok_or_else(|| format!("{} has no {name}", n.name))?;
                values.push((i, v.parse().map_err(|_| format!("{v} is not a number"))?));
            }
            Edit::SetAll { id, values }
        }
        "recipe" if !rest.is_empty() => {
            // The name of a recipe can have " after " in it, too.
            let after = rest.rsplit_once(" after ").and_then(|(name, node)| Some((name, doc.find(node.trim()).ok()?)));
            let (name, after) = after.map_or((rest, None), |(name, id)| (name.trim(), Some(id)));
            return Ok(Line::Recipe(unquote(name).into(), after));
        }
        "look" | "save_look" => {
            let (node, name) = rest.split_once(char::is_whitespace).ok_or_else(usage)?;
            let (id, name) = (doc.find(node)?, unquote(name.trim()).to_owned());
            return Ok(if verb == "look" { Line::Look(id, name) } else { Line::SaveLook(id, name) });
        }
        "save_recipe" if !rest.is_empty() => return Ok(Line::SaveRecipe(unquote(rest).into())),
        "pm" if !rest.is_empty() => return Ok(Line::Math(unquote(rest).into())),
        "open" if !rest.is_empty() => return Ok(Line::Open(unquote(rest).into())),
        "save" if !rest.is_empty() => return Ok(Line::SaveAs(unquote(rest).into())),
        "export" => return one().map(Line::Export),
        "export_all" => return one().map(Line::ExportAll),
        "image" => {
            count(1..=1)?;
            return words[0].parse().map(Line::Image).map_err(|_| usage());
        }
        _ => return Err(usage()),
    }))
}

/// The name that a parameter has now, for one that had another before.
fn today(kind: Kind, name: &str) -> &str {
    let was = |old: &str| name.eq_ignore_ascii_case(old);
    match kind {
        // Write had one path for the folder and the name.
        Kind::Write if was("file") => "folder",
        Kind::Glow if was("above") => "threshold",
        Kind::Mastering if was("split") => "split_tone",
        _ => name,
    }
}

/// A parameter written as `exposure_1.exposure`. `None` without a point.
fn slot(doc: &Doc, text: &str) -> Option<Result<(NodeId, usize), String>> {
    let (node, param) = text.split_once('.')?;
    Some(doc.find(node).and_then(|id| {
        let n = &doc.nodes[&id];
        let mut all = (0..n.params.len()).chain(n.kind.has_strip().then_some(MIX));
        let param = today(n.kind, param);
        let found = all.find(|i| n.slot_name(*i).eq_ignore_ascii_case(param));
        Ok((id, found.ok_or_else(|| format!("{} has no \"{param}\"", n.name))?))
    }))
}

fn set(doc: &Doc, id: NodeId, param: &str, text: &str) -> Result<Edit, String> {
    let n = &doc.nodes[&id];
    if param == "mix" && n.kind.has_strip() {
        let value = expr::number(text, n.mix)?;
        return if (0.0..=1.0).contains(&value) {
            Ok(Edit::Mix { id, value })
        } else {
            Err("mix goes from 0 to 1".into())
        };
    }
    let param = today(n.kind, param);
    let names: Vec<String> = (0..n.params.len()).map(|i| n.param_name(i)).collect();
    // `opacity` alone means row 1.
    let found = names.iter().position(|p| p == param).or_else(|| names.iter().position(|p| *p == format!("{param}1")));
    let i = found.ok_or_else(|| {
        let mix = if n.kind.has_strip() { ", mix" } else { "" };
        format!("{} has no \"{param}\", only {}{mix}", n.name, names.join(", "))
    })?;
    let value = n.param(i).read(text, &|t| expr::number(t, n.float(i)))?;
    Ok(Edit::Set { id, param: i, value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{History, Value};

    fn doc() -> Doc {
        let (mut d, mut h) = (Doc::starter(), History::default());
        h.run(&mut d, Edit::Add { kind: Kind::Math, pos: Pos2::ZERO }).unwrap();
        d
    }
    fn line(s: &str) -> Result<Line, String> {
        parse(&doc(), s, pos2(7.0, 2000.0))
    }

    #[test]
    fn an_output_has_a_name() {
        let mut d = Doc::starter();
        let id = d.add(Kind::StarNet, pos2(0.0, 900.0));
        let edit = |s: &str| parse(&d, s, pos2(0.0, 0.0));
        let stars = Edit::Connect { from: id, to: 4, input: 1, out: 1 };
        assert_eq!(edit("connect starnet_1.stars layer_merge_1:2"), Ok(Line::Edit(stars.clone())));
        assert_eq!(stars.text(&d), "connect starnet_1.stars layer_merge_1:2");
        let first = Edit::Connect { from: id, to: 4, input: 1, out: 0 };
        assert_eq!(edit("connect starnet_1.starless layer_merge_1:2"), Ok(Line::Edit(first.clone())));
        assert_eq!(edit("connect starnet_1 layer_merge_1:2"), Ok(Line::Edit(first)));
        assert!(edit("connect starnet_1.moon layer_merge_1:2").unwrap_err().contains("no output"));
        assert!(edit("connect read_file_1.stars layer_merge_1:2").is_err());
        let place = Edit::Place { kind: Kind::Blur, pos: pos2(3.0, 4.0), hook: Hook::From(id, 1) };
        assert_eq!(edit(&place.text(&d)), Ok(Line::Edit(place)));
    }

    #[test]
    fn the_console_text_of_every_edit_can_be_typed() {
        let d = doc();
        for e in [
            Edit::Add { kind: Kind::Blur, pos: pos2(7.0, 2000.0) },
            Edit::Insert { kind: Kind::Math, after: 1 },
            Edit::Place { kind: Kind::Math, pos: pos2(3.0, -4.0), hook: Hook::After(1) },
            Edit::Place { kind: Kind::Math, pos: pos2(3.0, -4.0), hook: Hook::From(1, 0) },
            Edit::Place { kind: Kind::Math, pos: pos2(3.0, -4.0), hook: Hook::Into(4, 1) },
            Edit::Delete(3),
            Edit::Duplicate(4),
            Edit::Move { id: 1, pos: pos2(-40.0, 12.0) },
            Edit::Set { id: 0, param: 0, value: Value::Path(r"D:\my images\m 42.tif".into()) },
            Edit::Set { id: 1, param: 1, value: Value::Float(-0.25) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [0.5, 0.75], [1.0, 1.0]]) },
            Edit::Set { id: 4, param: 0, value: Value::Choice(3) },
            Edit::Set { id: 4, param: 1, value: Value::Float(0.5) },
            Edit::Set { id: 5, param: 2, value: Value::Choice(2) },
            Edit::Set { id: 5, param: 1, value: Value::Expr("m42 final".into()) },
            Edit::Set { id: 6, param: 0, value: Value::Expr("G = min(G, (R + B) / 2)".into()) },
            Edit::Mix { id: 3, value: 0.75 },
            Edit::Reset { id: 2, params: vec![0, 3] },
            Edit::Reset { id: 4, params: vec![1] },
            Edit::Reset { id: 1, params: vec![] },
            Edit::SetAll { id: 1, values: vec![(0, 0.5), (1, -0.125)] },
            Edit::Connect { from: 0, to: 4, input: 1, out: 0 },
            Edit::Disconnect { to: 4, input: 1 },
            Edit::View(2),
            Edit::Bypass(2),
            Edit::Freeze(2),
            Edit::Output(2),
            Edit::Import(r"D:\my images\m 42.tif".into(), None),
            Edit::Import(r"D:\my images\m 42.tif".into(), Some(pos2(-20.0, 300.0))),
            Edit::Sequence(r"D:\my images\m 1.tif".into(), None),
            Edit::Sequence(r"D:\my images\m 1.tif".into(), Some(pos2(-20.0, 300.0))),
            Edit::AddRow(4),
            Edit::RemoveRow { id: 4, row: 1 },
            Edit::DeleteAll(vec![1, 2]),
            Edit::Stretch { after: 1, mtf: [0.0123, 0.0004, 1.0] },
            Edit::Shift { ids: vec![1, 2], by: egui::vec2(-5.0, 8.0) },
            Edit::Merge { ids: vec![1, 2], bake: true },
            Edit::Merge { ids: vec![3], bake: false },
            Edit::Swap { id: 1, kind: Kind::Levels },
            Edit::Frame { ids: vec![1, 2], pos: pos2(7.0, 2000.0) },
            Edit::Small { ids: vec![1, 2], on: true },
            Edit::Small { ids: vec![2], on: false },
            Edit::Unpack(1),
            Edit::Thaw(1),
            Edit::Rerun(1),
            Edit::Result { id: 3, path: r"C:\my files\a.tif".into(), key: None },
        ] {
            let text = e.text(&d);
            assert_eq!(line(&text), Ok(Line::Edit(e)), "{text}");
        }
    }

    #[test]
    fn a_new_node_does_not_cover_another() {
        let d = doc();
        let Ok(Line::Edit(Edit::Add { pos, .. })) = parse(&d, "add curves", Pos2::ZERO) else { panic!() };
        assert!(d.nodes.values().all(|n| (n.pos.x - pos.x).abs() >= 320.0 || (n.pos.y - pos.y).abs() >= 130.0));
    }

    #[test]
    fn old_names_of_parameters_work() {
        let mut d = doc();
        let id = d.add(Kind::Glow, pos2(0.0, 900.0));
        for name in ["threshold", "above"] {
            let set = Edit::Set { id, param: 2, value: Value::Float(0.3) };
            assert_eq!(parse(&d, &format!("set glow_1.{name} 0.3"), Pos2::ZERO), Ok(Line::Edit(set)));
            let reset = Edit::Reset { id, params: vec![2] };
            assert_eq!(parse(&d, &format!("reset glow_1 {name}"), Pos2::ZERO), Ok(Line::Edit(reset)));
        }
    }

    #[test]
    fn short_forms_work() {
        assert_eq!(line("UNDO"), Ok(Line::Cmd(Cmd::Undo)));
        assert_eq!(line("delete"), Ok(Line::Cmd(Cmd::Delete)));
        assert_eq!(
            line("connect read_file_1 write_1"),
            Ok(Line::Edit(Edit::Connect { from: 0, to: 5, input: 0, out: 0 }))
        );
        let opacity = Edit::Set { id: 4, param: 1, value: Value::Float(0.6) };
        assert_eq!(line("set layer_merge_1.opacity v * 2"), Ok(Line::Edit(opacity)));
        assert_eq!(line("pm \"R = in2\""), Ok(Line::Math("R = in2".into())));
        assert_eq!(line("look exposure_1 Warm Negative"), Ok(Line::Look(1, "Warm Negative".into())));
        assert_eq!(line("save_look exposure_1 \"My sky\""), Ok(Line::SaveLook(1, "My sky".into())));
        assert!(line("look exposure_1").is_err() && line("look nothing_1 X").is_err());
        assert_eq!(line("recipe My Look"), Ok(Line::Recipe("My Look".into(), None)));
        assert_eq!(line("recipe \"Look after dark\""), Ok(Line::Recipe("Look after dark".into(), None)));
        assert_eq!(
            line("recipe Look after dark after exposure_1"),
            Ok(Line::Recipe("Look after dark".into(), Some(1)))
        );
        assert_eq!(line("open a b.tif"), Ok(Line::Open("a b.tif".into())));
        assert_eq!(line("export write_1"), Ok(Line::Export(5)));
        assert_eq!(line("export_all write_1"), Ok(Line::ExportAll(5)));
        assert_eq!(line("export_all"), Ok(Line::Cmd(Cmd::ExportAll)));
        assert_eq!(line("image 12"), Ok(Line::Image(12)));
        assert!(line("image next").is_err());
    }

    #[test]
    fn mistakes_are_explained() {
        for (s, part) in [
            ("frobnicate 3", "not a command"),
            ("add teapot", "no kind of node"),
            ("view nothing_1", "there is no node"),
            ("set exposure_1.expo 1", "only exposure, offset, gamma, mix"),
            ("set exposure_1.exposure 99", "goes from -5 to 5"),
            ("set exposure_1.exposure", "usage: set"),
            ("set layer_merge_1.mode1 glow", "one of: normal"),
            ("set pixel_math_1.expression v +", "not finished"),
            ("set curves_1.rgb 0,0 1", "list of points"),
            ("set exposure_1.mix 3", "from 0 to 1"),
            ("connect read_file_1 write_1:0", "usage: connect"),
            ("move read_file_1 1", "usage: move"),
            ("move read_file_1 inf 0", "usage: move"),
        ] {
            let e = line(s).unwrap_err();
            assert!(e.contains(part), "{s}: {e}");
        }
    }
}
