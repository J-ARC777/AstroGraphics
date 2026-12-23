//! Recipes: nodes that were saved under a name, to use them in any project. Each is a file in a folder of the app.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::pos2;

use crate::application::graph::doc::{Doc, Kind, NodeId, Value};
use crate::application::graph::project::{self, EXTENSION};
use crate::application::params::in_name;

pub struct Recipe {
    pub name: String,
    pub about: String,
    pub doc: Arc<Doc>,
    /// It came with the app.
    pub example: bool,
}

#[derive(Default)]
pub struct Shelf {
    pub folder: PathBuf,
    /// Those of the user first, by name, then the examples.
    pub all: Vec<Arc<Recipe>>,
    /// Files that could not be read, so that each is reported once.
    broken: Vec<String>,
}

impl Shelf {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, ..Self::default() }
    }

    /// Looks at the folder again. Returns what is wrong with files that were fine before.
    pub fn refresh(&mut self) -> Vec<String> {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|f| f.path());
        let mut files: Vec<PathBuf> = files.filter(|p| p.extension().is_some_and(|e| e == EXTENSION)).collect();
        files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        let (mut all, mut broken) = (vec![], vec![]);
        for path in files {
            match project::load(&path) {
                Ok(doc) if !doc.nodes.is_empty() => {
                    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    all.push(Arc::new(Recipe { name, about: contents(&doc), doc: Arc::new(doc), example: false }));
                }
                Ok(_) => broken.push(format!("{}: there are no nodes in it", path.display())),
                Err(e) => broken.push(e),
            }
        }
        // One of the user with the same name takes the place of an example.
        let taken = |r: &Recipe| all.iter().any(|a: &Arc<Recipe>| same(&a.name, &r.name));
        let rest: Vec<_> = examples().into_iter().filter(|r| !taken(r)).map(Arc::new).collect();
        all.extend(rest);
        self.all = all;
        let news = broken.iter().filter(|b| !self.broken.contains(b)).cloned().collect();
        self.broken = broken;
        news
    }

    pub fn find(&self, name: &str) -> Option<&Arc<Recipe>> {
        self.all.iter().find(|r| same(&r.name, name.trim()))
    }

    /// Saves nodes under a name. What had this name before is replaced.
    pub fn save(&mut self, name: &str, doc: &Doc) -> Result<(), String> {
        let name = checked(name)?;
        std::fs::create_dir_all(&self.folder).map_err(|e| format!("{}: {e}", self.folder.display()))?;
        project::save_copy(doc, &self.folder.join(format!("{name}.{EXTENSION}")))
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase() // as Windows compares the names of files
}

/// The name as a file can have it, or what is wrong with it.
pub fn checked(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let first = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str())
        || first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && first.ends_with(char::is_numeric);
    if name.is_empty() {
        Err("a recipe needs a name".into())
    } else if !name.chars().all(in_name) || name.ends_with('.') {
        Err("these cannot be in the name: < > : \" / \\ | ? * or a dot at the end".into())
    } else if device || name.chars().count() > 80 {
        Err(format!("{name} cannot be the name of a file"))
    } else {
        Ok(name)
    }
}

/// What is in it, from left to right.
fn contents(doc: &Doc) -> String {
    let mut nodes: Vec<_> = doc.nodes.values().filter(|n| !matches!(n.kind, Kind::Dot | Kind::Frame)).collect();
    nodes.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
    let n = nodes.len();
    let mut names: Vec<_> = nodes.iter().take(8).map(|n| n.name.as_str()).collect();
    if n > 8 {
        names.push("…");
    }
    format!("{n} node{}: {}", if n == 1 { "" } else { "s" }, names.join(", "))
}

fn examples() -> Vec<Recipe> {
    let all = [
        (
            "Highlight Mask",
            "Selects the bright parts of an image and feathers their edge. Open it to change where bright begins. For a stretched image.",
            highlight_mask(),
        ),
        (
            "Custom SCNR",
            "Takes off a green cast, but only where the image is brighter than its background. Open it to change the \
             amount and where it begins.",
            custom_scnr(),
        ),
    ];
    let made = all.into_iter().filter_map(|(name, about, doc)| {
        Some(Recipe { name: name.into(), about: about.into(), doc: Arc::new(doc.ok()?), example: true })
    });
    made.collect()
}

fn set(d: &mut Doc, id: NodeId, values: &[(&str, f32)]) -> Result<(), String> {
    let n = d.node_mut(id)?;
    for (name, v) in values {
        let i = (0..n.params.len()).find(|i| n.param(*i).name == *name).ok_or("no such parameter")?;
        n.params[i] = Value::Float(*v);
    }
    Ok(())
}

/// The nodes as a subgraph with a name. Node 0 stands for what comes in.
fn boxed(mut d: Doc, name: &str, end: NodeId) -> Result<Doc, String> {
    let mut inside: Vec<NodeId> = d.nodes.keys().copied().filter(|i| *i != 0 && *i != end).collect();
    inside.push(end);
    let id = d.group(&inside)?;
    d.node_mut(id)?.name = name.into();
    Ok(d.part(|i, _| i == id))
}

fn highlight_mask() -> Result<Doc, String> {
    let mut d = Doc::default();
    let image = d.add(Kind::Dot, pos2(0.0, 0.0));
    let luma = d.add(Kind::Luma, pos2(360.0, 0.0));
    let refine = d.add(Kind::MaskRefine, pos2(720.0, 0.0));
    d.node_mut(luma)?.inputs[0] = Some(image);
    d.node_mut(refine)?.inputs[0] = Some(luma);
    set(&mut d, luma, &[("low", 0.6), ("softness", 0.15)])?;
    set(&mut d, refine, &[("feather", 8.0)])?;
    boxed(d, "HIGHLIGHT MASK", refine)
}

fn custom_scnr() -> Result<Doc, String> {
    let mut d = Doc::default();
    let image = d.add(Kind::Dot, pos2(0.0, 0.0));
    let luma = d.add(Kind::Luma, pos2(360.0, 162.0));
    let scnr = d.add(Kind::Scnr, pos2(720.0, 0.0));
    d.node_mut(luma)?.inputs[0] = Some(image);
    d.node_mut(scnr)?.inputs[..2].copy_from_slice(&[Some(image), Some(luma)]);
    set(&mut d, luma, &[("low", 0.1), ("softness", 0.08)])?;
    set(&mut d, scnr, &[("amount", 0.8)])?;
    boxed(d, "CUSTOM SCNR", scnr)
}

pub fn folder_of(data: &Path) -> PathBuf {
    data.join("recipes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Edit, History, Hook};
    use crate::application::spec::Ty;

    #[test]
    fn a_recipe_goes_to_its_file_and_back() {
        let dir = std::env::temp_dir().join(format!("astro recipes {}", std::process::id()));
        let mut shelf = Shelf::new(dir.clone());
        assert!(shelf.refresh().is_empty() && shelf.all.len() == 2, "without a folder there are the examples");
        let mut d = Doc::starter();
        d.node_mut(1).unwrap().params[0] = Value::Float(1.5);
        shelf.save("  My Look ", &d.recipe(&[1, 2])).unwrap();
        std::fs::write(dir.join(format!("bad.{EXTENSION}")), "nonsense").unwrap();
        assert_eq!((shelf.refresh().len(), shelf.refresh().len()), (1, 0), "a bad file is told once");
        let r = shelf.find("my look").unwrap();
        assert_eq!((r.name.as_str(), r.doc.nodes.len(), r.example), ("My Look", 2, false));
        assert!(
            r.doc.nodes.values().any(|n| n.kind == Kind::Exposure && n.float(0) == 1.5) && r.about.starts_with('2')
        );
        // Again under this name, and under that of an example.
        shelf.save("My look", &d.recipe(&[1])).unwrap();
        shelf.save("highlight mask", &d.recipe(&[2])).unwrap();
        shelf.refresh();
        assert_eq!((shelf.all.len(), shelf.find("My Look").unwrap().doc.nodes.len()), (3, 1));
        assert!(!shelf.find("Highlight Mask").unwrap().example);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_must_be_good_for_files() {
        for bad in ["", "  ", "a/b", "..\\x", "what?", "end.", "con", "Lpt1", "nul.txt"] {
            assert!(checked(bad).is_err(), "{bad}");
        }
        for good in ["Custom SCNR", "v1.2 look", "Ünïcode", "console"] {
            assert_eq!(checked(good), Ok(good));
        }
    }

    #[test]
    fn the_examples_fit_after_an_image() {
        let all = examples();
        assert_eq!(all.len(), 2);
        for (r, ty) in all.iter().zip([Ty::Mask, Ty::Image]) {
            assert_eq!(r.doc.nodes.len(), 1);
            let n = r.doc.nodes.values().next().unwrap();
            assert_eq!((n.sockets(), n.output()), (vec![Ty::Image], Some(ty)), "{}", r.name);
            let (mut d, mut h) = (Doc::starter(), History::default());
            h.run(&mut d, Edit::Paste { from: r.doc.clone(), at: pos2(0.0, 0.0), hook: Some(Hook::After(1)) }).unwrap();
            let new = d.last_added().unwrap();
            assert_eq!(d.nodes[&new].inputs, [Some(1)]);
            // Only what makes an image stands in for the one before it.
            assert_eq!(d.nodes[&2].inputs[0], Some(if ty == Ty::Image { new } else { 1 }));
        }
    }

    #[test]
    fn a_recipe_is_wired_where_it_goes() {
        // 0 image, 1 exposure, 2 curves, 3 blur, 4 blend of 1 and 3, 5 write
        let mut d = Doc::starter();
        let kinds: Vec<_> = (0..5).map(|i| d.nodes[&i].kind).collect();
        assert_eq!(kinds, [Kind::Read, Kind::Exposure, Kind::Curves, Kind::Blur, Kind::Blend]);
        // A chain: its first node gets the wire, and what the node before fed gets its last one.
        let chain = Arc::new(d.recipe(&[1, 2]));
        let mut h = History::default();
        let last = d.last_added().unwrap();
        let fed: Vec<_> = d.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(3))).map(|(i, _)| *i).collect();
        let at = d.nodes[&3].pos + egui::vec2(360.0, 0.0);
        h.run(&mut d, Edit::Paste { from: chain.clone(), at, hook: Some(Hook::After(3)) }).unwrap();
        let [a, b] = [last + 1, last + 2];
        assert_eq!((d.nodes[&a].inputs[0], d.nodes[&b].inputs[0]), (Some(3), Some(a)));
        assert!(!fed.is_empty() && fed.iter().all(|i| d.nodes[i].inputs.contains(&Some(b))));
        let area = |i: NodeId| d.nodes[&i].area();
        assert!([a, b].iter().all(|n| (0..=last).all(|o| !area(o).intersects(area(*n)))), "none lies on another");
        // Into an input, and from a node whose other wires stay.
        h.run(&mut d, Edit::Paste { from: chain.clone(), at, hook: Some(Hook::Into(1, 0)) }).unwrap();
        assert_eq!(d.nodes[&1].inputs[0], d.last_added());
        h.undo(&mut d);
        h.run(&mut d, Edit::Paste { from: chain, at, hook: Some(Hook::From(0, 0)) }).unwrap();
        assert_eq!((d.nodes[&1].inputs[0], d.nodes[&(d.last_added().unwrap() - 1)].inputs[0]), (Some(0), Some(0)));
        // One node that fed two of them becomes a dot, so that one wire is enough.
        let mut two = Doc::starter();
        two.node_mut(3).unwrap().inputs[0] = Some(1);
        two.node_mut(2).unwrap().inputs[0] = Some(1);
        let both = two.recipe(&[2, 3]);
        let dot = both.last_added().unwrap();
        assert_eq!((both.nodes.len(), both.nodes[&dot].kind), (3, Kind::Dot));
        assert!([2, 3].iter().all(|i| both.nodes[i].inputs[0] == Some(dot)));
        let last = d.last_added().unwrap();
        h.run(&mut d, Edit::Paste { from: Arc::new(both), at, hook: Some(Hook::From(0, 0)) }).unwrap();
        assert!(d.nodes.iter().any(|(i, n)| *i > last && n.kind == Kind::Dot && n.inputs == [Some(0)]));
        // A list of stars has no place in it.
        let stars = d.add(Kind::Stars, pos2(0.0, 2000.0));
        let paste = Edit::Paste { from: Arc::new(d.recipe(&[1])), at, hook: Some(Hook::After(stars)) };
        assert!(!d.allows(&paste));
    }
}
