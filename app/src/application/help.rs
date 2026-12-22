//! What each node does, its sockets and its parameters, as text: for the help in the app and the pages in `docs`.
#[cfg(test)]
use crate::application::graph::doc::KINDS;
use crate::application::graph::doc::Kind;
use crate::application::params::{Param, ParamKind};
#[cfg(test)]
use crate::application::spec::GROUPS;
use crate::application::spec::{Channels, Class, Ty};

fn socket(t: Ty) -> &'static str {
    match t {
        Ty::Image => "image",
        Ty::Mask => "mask",
        Ty::Data => "number",
        Ty::Points => "stars (from Star Detect)",
    }
}

/// The sockets that go in, one line.
pub fn inputs(kind: Kind) -> String {
    let s = kind.spec();
    let mut names: Vec<String> = s.inputs.iter().map(|t| socket(*t).to_string()).collect();
    // Pixel ops take an optional mask after their image; it limits where they work.
    if s.inputs.starts_with(&[Ty::Image, Ty::Mask]) {
        names[1] = "mask (optional, where the node works)".into();
    }
    if s.rows {
        names.push("one image and mask more for each row".into());
    }
    if names.is_empty() { "none".into() } else { names.join(", ") }
}

/// What comes out, one line.
pub fn output(kind: Kind) -> String {
    let s = kind.spec();
    if s.class == Class::Data {
        return "values that drive parameters of other nodes (drag the wire onto a node)".into();
    }
    if kind == Kind::Switch {
        return "the image of the chosen input".into();
    }
    let Some(t) = s.output else { return "none".into() };
    let what = socket(t);
    if !matches!(t, Ty::Image | Ty::Mask) {
        return what.into();
    }
    let channels = match s.channels {
        Channels::Same => "with the channels of its input",
        Channels::One => "mono",
        Channels::Three => "RGB",
        Channels::Most => "with as many channels as its widest input",
        Channels::Count(_) => "with channels as its parameters say",
    };
    format!("{what}, {channels}")
}

fn number(v: f32, decimals: usize) -> String {
    format!("{v:.decimals$}")
}

/// Range or options, and the value of a new node.
pub fn values(p: &Param) -> String {
    match p.kind {
        ParamKind::Float { max, default, decimals, .. } if max == crate::application::params::FAR => {
            format!("any number, default {}", number(default, decimals))
        }
        ParamKind::Float { min, max, default, decimals, .. } => {
            format!("{} to {}, default {}", number(min, decimals), number(max, decimals), number(default, decimals))
        }
        ParamKind::Choice(o) => format!("{}; default {}", o.join(" / "), p.show(&p.default())),
        ParamKind::Open => "a file to read".into(),
        ParamKind::Folder => "a folder".into(),
        ParamKind::Name if p.name == "only" => "a part of the file names; empty for all images".into(),
        ParamKind::Name => "a file name".into(),
        ParamKind::Curve => "a curve: points x,y from 0 to 1".into(),
        ParamKind::Hue => "a curve over the hue circle".into(),
        ParamKind::Expr => "an expression".into(),
        ParamKind::Numbers => {
            format!("a square of numbers, rows apart by `;`; default `{}`", p.show(&p.default()).trim_matches('"'))
        }
        ParamKind::Option => "the name of an option".into(),
    }
}

/// The parameters worth listing: of numbered ones such as x1 … x6 only the first, named `x1 … x6`.
pub fn listed(params: &[Param]) -> Vec<(String, &Param)> {
    let split = |n: &str| {
        let base = n.trim_end_matches(|c: char| c.is_ascii_digit());
        (base.len(), n[base.len()..].parse::<usize>().ok())
    };
    let mut out = vec![];
    for p in params {
        let (cut, k) = split(p.name);
        match k {
            Some(1) => {
                let base = &p.name[..cut];
                let last = params
                    .iter()
                    .filter_map(|q| (q.name[..split(q.name).0] == *base).then(|| split(q.name).1).flatten())
                    .max();
                out.push((format!("{base}1 … {base}{}", last.unwrap_or(1)), p));
            }
            Some(_) if params.iter().any(|q| q.name == format!("{}1", &p.name[..cut])) => {}
            _ => out.push((p.name.to_string(), p)),
        }
    }
    out
}

/// The help of a node as Markdown, with a heading of the given level.
#[cfg(test)]
pub fn node(kind: Kind, level: usize) -> String {
    let s = kind.spec();
    let mut out = format!("{} {}\n\n{}\n\n", "#".repeat(level), s.name, s.about);
    out += &format!("- Console name: `{}`\n", kind.id());
    out += &format!("- In: {}\n- Out: {}\n", inputs(kind), output(kind));
    if s.only_color {
        out += "- Works on colors: a mono image goes through unchanged.\n";
    }
    if s.rows {
        out += "- The parameters repeat for every row; ADD ROW adds one.\n";
    }
    if !s.words.is_empty() {
        out += &format!("- Search words: {}\n", s.words);
    }
    if !s.params.is_empty() {
        out += "\n| Parameter | Values |\n| --- | --- |\n";
        for (name, p) in listed(s.params) {
            out += &format!("| {name} | {} |\n", values(p).replace('|', "\\|"));
        }
    }
    out
}

/// The same as plain text, for a tooltip.
pub fn tip(kind: Kind) -> String {
    let s = kind.spec();
    let mut out = format!("{}\n\nIn: {}\nOut: {}", s.about, inputs(kind), output(kind));
    if s.only_color {
        out += "\nWorks on colors only.";
    }
    // A quick look: a few parameters, and the reference has the rest.
    const FEW: usize = 6;
    let params = listed(s.params);
    if !params.is_empty() {
        out += "\n";
        for (name, p) in params.iter().take(FEW) {
            out += &format!("\n{name}: {}", values(p));
        }
        if params.len() > FEW {
            out += &format!("\n… and {} more", params.len() - FEW);
        }
    }
    out
}

/// Where a click on a "?" leaves its node until the app opens the reference.
fn asking() -> egui::Id {
    egui::Id::unique("node reference asked")
}

/// The node whose "?" was clicked since the last look, if any.
pub fn asked(ctx: &egui::Context) -> Option<Kind> {
    ctx.data_mut(|d| d.remove_temp::<Option<Kind>>(asking())).flatten()
}

/// A small round "?" that shows the help of a node while the mouse rests on it. A click opens the reference.
pub fn mark(ui: &mut egui::Ui, kind: Kind) -> egui::Response {
    use crate::application::ui::theme::{BORDER, QUIET, TEXT, regular};
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(asking(), Some(kind)));
    }
    if resp.hovered() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let ink = if resp.hovered() { TEXT } else { QUIET };
    ui.painter().circle_stroke(rect.center(), 7.0, egui::Stroke::new(1.0, if resp.hovered() { TEXT } else { BORDER }));
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", regular(11.0), ink);
    resp.on_hover_ui(|ui| {
        ui.set_max_width(380.0);
        ui.label(egui::RichText::new(kind.name()).font(crate::application::ui::theme::semibold(13.0)));
        ui.add(egui::Label::new(tip(kind)).wrap());
        ui.label(egui::RichText::new("Click: the node reference").color(QUIET));
    })
}

/// The file name of a group's page.
#[cfg(test)]
pub fn page(group: &str) -> String {
    group.to_lowercase().replace(" / ", "-").replace(' ', "-") + ".md"
}

/// All pages: the index first, then one for each group, as (file, text).
#[cfg(test)]
pub fn pages() -> Vec<(String, String)> {
    let mut index = String::from(
        "# AstroGraphics nodes\n\nMade from the node definitions in `src/nodes`; a test fails when these pages fall \
         behind them. Run `cargo test --release --target-dir target/check write_docs -- --ignored` to write them \
         again.\n\nThe console commands are in [cli.md](../cli.md).\n\n| Group | Nodes |\n| --- | --- |\n",
    );
    let mut out = vec![];
    for g in GROUPS {
        let kinds: Vec<Kind> = KINDS.iter().copied().filter(|k| k.spec().group == g).collect();
        if kinds.is_empty() {
            continue;
        }
        let names: Vec<String> = kinds.iter().map(|k| k.spec().name.to_string()).collect();
        index += &format!("| [{g}]({}) | {} |\n", page(g), names.join(", "));
        let mut text = format!("# {g}\n\n[All nodes](README.md)\n");
        for k in kinds {
            text += "\n";
            text += &node(k, 2);
        }
        out.push((page(g), text));
    }
    out.insert(0, ("README.md".into(), index));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn folder() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs").join("nodes")
    }

    #[test]
    #[ignore = "writes the pages in docs/nodes"]
    fn write_docs() {
        std::fs::create_dir_all(folder()).unwrap();
        for (name, text) in pages() {
            std::fs::write(folder().join(name), text).unwrap();
        }
    }

    #[test]
    fn the_node_pages_are_current() {
        for (name, text) in pages() {
            let have = std::fs::read_to_string(folder().join(&name)).unwrap_or_default().replace("\r\n", "\n");
            assert!(have == text, "docs/nodes/{name} is behind the nodes; run the ignored test write_docs");
        }
    }

    #[test]
    fn every_command_is_in_the_cli_page() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs").join("cli.md");
        let page = std::fs::read_to_string(path).unwrap();
        let words = crate::application::cli::commands();
        let missing: Vec<_> = words.iter().filter(|w| !page.contains(&format!("`{w}"))).collect();
        assert!(missing.is_empty(), "docs/cli.md does not have {missing:?}");
    }
}
