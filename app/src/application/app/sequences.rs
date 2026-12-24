//! Image sequences: importing one, going through its images, and exporting them all.
use super::*;
use crate::application::graph::doc::{Kind, Node as DocNode, sequences};
use crate::application::params::Scale;
use crate::application::sequence::{self, Roll, fits, roll};
use crate::application::ui::slider::{Bar, Change, Slide, slider};

/// An export of a sequence that waits for the lists of files.
pub(super) struct Sweep {
    pub(super) node: NodeId,
    pub(super) doc: Arc<Doc>,
    pub(super) key: u64,
    /// The images for every Read Sequence node, or why there can be no export.
    pub(super) lists: Result<Vec<(NodeId, Vec<PathBuf>)>, String>,
}

impl App {
    /// Lists the folders of sequences that are new in the graph, on another thread.
    pub(super) fn look_at_folders(&mut self, ctx: &egui::Context) {
        let new: HashSet<Roll> =
            (self.live.seen.nodes.values().filter_map(|n| roll(n))).filter(|r| !self.rolls.contains_key(r)).collect();
        for r in new {
            self.rolls.insert(r.clone(), vec![]);
            self.list_images(ctx, r);
        }
    }

    fn list_images(&mut self, ctx: &egui::Context, r: Roll) {
        self.background(ctx, move || {
            let files = sequence::files(&r);
            Done::Images(r, files)
        });
    }

    /// Looks for images that came or went.
    pub(super) fn look_again(&mut self, ctx: &egui::Context) {
        let used: HashSet<Roll> = self.live.seen.nodes.values().filter_map(|n| roll(n)).collect();
        self.rolls.retain(|r, _| used.contains(r));
        used.into_iter().for_each(|r| self.list_images(ctx, r));
    }

    pub(super) fn got_images(&mut self, ctx: &egui::Context, r: Roll, files: Vec<PathBuf>) {
        let some = !files.is_empty();
        self.rolls.insert(r.clone(), files);
        // An image that the names leave out makes room for the first one that fits.
        let out = |n: &DocNode| n.kind == Kind::Sequence && !fits(&r.1, n.path()) && roll(n).as_ref() == Some(&r);
        let ids: Vec<_> = self.live.seen.nodes.iter().filter(|(_, n)| some && out(n)).map(|(i, _)| *i).collect();
        if !ids.is_empty() {
            self.show_image(ctx, &ids, 0);
        }
    }

    fn images_of(&self, n: &DocNode) -> &[PathBuf] {
        roll(n).and_then(|r| self.rolls.get(&r)).map_or(&[], |v| v)
    }

    /// The sequences that the viewed image comes from, by their numbers in the flat graph. They go through
    /// their images together.
    pub(super) fn sequences_seen(&self) -> Vec<NodeId> {
        let seen = &self.live.seen;
        let all = seen.nodes.iter().filter(|(_, n)| n.kind == Kind::Sequence).map(|(i, _)| *i);
        let Some(shown) = self.subject_id() else { return vec![] };
        all.filter(|i| seen.is_upstream(*i, shown)).collect()
    }

    /// Which image of the sequences shows, counted from 0, and how many there are.
    pub(super) fn turn_of(&self, ids: &[NodeId]) -> Option<(Option<usize>, usize)> {
        let nodes = || ids.iter().filter_map(|i| self.live.seen.nodes.get(i));
        let count = nodes().map(|n| self.images_of(n).len()).min().filter(|c| *c > 0)?;
        let first = nodes().next()?;
        Some((self.images_of(first).iter().position(|p| p == first.path()), count))
    }

    /// Shows another image of these sequences.
    pub(super) fn show_image(&mut self, ctx: &egui::Context, ids: &[NodeId], to: usize) {
        for id in ids {
            let Some(n) = self.live.seen.nodes.get(id) else { continue };
            let Some(file) = self.images_of(n).get(to).cloned() else { continue };
            let Some(path) = self.live.places.place.get(id).cloned() else { continue };
            let (inner, above) = path.split_last().unwrap();
            // What was changed before is a step of its own.
            self.history.end_gesture();
            if let Err(e) = self.history.turn(&mut self.doc, above, *inner, file.clone()) {
                return self.log(format!("error {e}"), ERROR);
            }
            self.errors.remove(&path);
            if self.folder.0.parent() == file.parent() {
                self.folder.0 = file; // the filmstrip follows
            }
        }
        self.refresh();
        self.request();
        ctx.request_repaint();
    }

    /// Goes to the next or the previous image, and stays at the ends.
    pub(super) fn step_image(&mut self, ctx: &egui::Context, by: i64) {
        let ids = self.sequences_seen();
        let Some((at, count)) = self.turn_of(&ids) else {
            return self.log("error the viewed image is not from a sequence".into(), ERROR);
        };
        let to = at.map_or(0, |a| (a as i64 + by).clamp(0, count as i64 - 1) as usize);
        if at != Some(to) {
            self.show_image(ctx, &ids, to);
        }
    }

    /// Goes to an image by its number, counted from 1.
    pub(super) fn go_to_image(&mut self, ctx: &egui::Context, number: usize) {
        let ids = self.sequences_seen();
        match self.turn_of(&ids) {
            Some((_, count)) if (1..=count).contains(&number) => self.show_image(ctx, &ids, number - 1),
            Some((_, count)) => self.log(format!("error the sequence has images 1 to {count}"), ERROR),
            None => self.log("error the viewed image is not from a sequence".into(), ERROR),
        }
    }

    /// Shows this file if it belongs to a sequence in sight. Returns whether it does.
    pub(super) fn show_file(&mut self, ctx: &egui::Context, file: &std::path::Path) -> bool {
        let ids = self.sequences_seen();
        let place = |i: &NodeId| self.images_of(self.live.seen.nodes.get(i)?).iter().position(|p| p == file);
        let found = ids.iter().find_map(place).filter(|to| self.turn_of(&ids).is_some_and(|(_, count)| *to < count));
        found.inspect(|to| self.show_image(ctx, &ids, *to)).is_some()
    }

    /// `3/24` for a Read Sequence node, or a subgraph with one in it.
    pub(super) fn turn_label(&self, path: &[NodeId]) -> Option<String> {
        let (seen, place) = (&self.live.seen, &self.live.places.place);
        let inside = |i: &NodeId| place.get(i).is_some_and(|p| p.starts_with(path));
        let id = seen.nodes.iter().find(|(i, n)| n.kind == Kind::Sequence && inside(i))?.0;
        let (at, count) = self.turn_of(&[*id])?;
        Some(format!("{}/{count}", at.map_or("-".into(), |a| (a + 1).to_string())))
    }

    /// Buttons for the previous and the next image, with the number between them. Returns the image to show.
    fn pager(&self, ui: &mut Ui, ids: &[NodeId]) -> Option<usize> {
        let (at, count) = self.turn_of(ids)?;
        let mut to = None;
        let back = ui.add_enabled(at != Some(0), egui::Button::new("<"));
        if back.on_hover_text(self.with_key("The image before", Cmd::Image(-1))).clicked() {
            to = Some(at.map_or(0, |a| a - 1));
        }
        // As wide as the last one, so that the buttons stay where they are.
        let digits = count.to_string().len();
        let number = at.map_or("-".into(), |a| (a + 1).to_string());
        ui.label(small(format!("{number:>digits$} / {count}")));
        let on = ui.add_enabled(at != Some(count - 1), egui::Button::new(">"));
        if on.on_hover_text(self.with_key("The next image", Cmd::Image(1))).clicked() {
            to = Some(at.map_or(0, |a| a + 1));
        }
        to
    }

    /// The pager in the viewer, over the lower edge of the image.
    pub(super) fn pager_in_viewer(&mut self, ui: &mut Ui, room: Rect) {
        let ids = self.sequences_seen();
        let Some((_, count)) = self.turn_of(&ids).filter(|_| room.width() > 260.0 && room.height() > 120.0) else {
            return;
        };
        let file = self.live.seen.nodes[&ids[0]].file_name();
        let named = room.width() > 620.0;
        let digits = count.to_string().len() as f32;
        let wide = 110.0 + 2.0 * digits * 8.0 + if named { 230.0 } else { 0.0 };
        let r = Rect::from_center_size(pos2(room.center().x, room.bottom() - 28.0), vec2(wide, 36.0));
        ui.painter().rect(r, 3.0, PANEL, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        // Clicks between the buttons are not for the image below.
        ui.interact(r, egui::Id::unique("pager"), Sense::click_and_drag());
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut to = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 3.0))).layout(layout), |ui| {
            to = self.pager(ui, &ids);
            if named {
                ui.add(egui::Label::new(quiet(&file)).truncate()).on_hover_text(file);
            }
        });
        if let Some(to) = to {
            self.show_image(&ui.ctx().clone(), &ids, to);
        }
    }

    /// The pager in the properties of a Read Sequence node, with a slider for long sequences. Returns the
    /// image to show, and in which sequences.
    pub(super) fn about_sequence(&self, ui: &mut Ui, id: NodeId) -> Option<(Vec<NodeId>, usize)> {
        let flat = self.flat_id(id);
        let Some(n) = self.live.seen.nodes.get(&flat).filter(|n| !n.path().as_os_str().is_empty()).cloned() else {
            ui.label(quiet("Open one image, and the others in its folder come along."));
            return None;
        };
        let together = self.sequences_seen();
        let ids = if together.contains(&flat) { together } else { vec![flat] };
        let Some((at, count)) = self.turn_of(&ids) else {
            let text = if self.busy > 0 { "Looking for images…" } else { "NO IMAGES WITH THIS IN THEIR NAME" };
            ui.label(small(text).color(WARN));
            return None;
        };
        let own = self.images_of(&n).len();
        let folder = n.path().parent().map_or(String::new(), |p| p.display().to_string());
        let what = if own == 1 { "image" } else { "images" };
        ui.add(egui::Label::new(quiet(format!("{own} {what} in {folder}"))).wrap());
        if own != count {
            let text = format!("The shortest of the sequences that show together has {count}.");
            ui.label(small(text).color(WARN));
        }
        let mut to = None;
        if count > 1 {
            let range = Slide {
                min: 1.0,
                max: count as f32,
                default: 1.0,
                decimals: 0,
                scale: Scale::Even,
                bar: Bar::None,
                tip: "",
            };
            let now = at.map_or(1.0, |a| (a + 1) as f32);
            to = match slider(ui, egui::Id::unique(("image", id)), &format!("{:<10}", "image"), now, range) {
                Some(Change::To(v)) => Some(v.round().clamp(1.0, count as f32) as usize - 1),
                Some(Change::Reset) => Some(0),
                None => None,
            };
            to = to.filter(|t| at != Some(*t));
        }
        let to = ui.horizontal(|ui| self.pager(ui, &ids)).inner.or(to);
        to.map(|to| (ids, to))
    }

    /// The button on a Write node that exports a whole sequence. Returns whether it was clicked.
    pub(super) fn sweep_button(&self, ui: &mut Ui, id: NodeId) -> bool {
        let doc = &self.live.flat;
        let ids = match sequences(doc, id) {
            Ok(ids) if ids.is_empty() => return false,
            Ok(ids) => ids,
            Err(e) => {
                ui.add(egui::Label::new(small(format!("No export of all images: {e}")).color(WARN)).wrap());
                return false;
            }
        };
        let count = ids.iter().map(|i| self.images_of(&doc.nodes[i]).len()).min().unwrap_or(0);
        let waiting = self.status.queue.contains(&id);
        let button = ui.add_enabled(!waiting, egui::Button::new(format!("EXPORT ALL {count} IMAGES")));
        let tip = self.with_key("Runs the graph on every image of the sequence, one file each", Cmd::ExportAll);
        ui.label(quiet("EXPORT writes the image that shows, EXPORT ALL one file for each."));
        button.on_hover_text(tip).clicked()
    }

    /// A folder, or one image of the sequence.
    pub(super) fn import_sequence(&mut self, ctx: &egui::Context, path: PathBuf, at: Option<egui::Pos2>) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.background(ctx, move || {
            if is_image(&path) && path.is_file() {
                return Done::Sequence(path, at);
            }
            match sequence::images(&path).into_iter().next() {
                Some(first) => Done::Sequence(first, at),
                None => {
                    Done::Failed(format!("{}: no TIFF, FITS, PNG, JPG or DNG images in this folder", path.display()))
                }
            }
        });
    }

    pub(super) fn add_sequence(&mut self, ctx: &egui::Context, first: PathBuf, at: Option<egui::Pos2>) {
        self.history.end_gesture();
        let added = self.edit(Edit::Sequence(first.clone(), at));
        // Like an image that is opened, it shows its graph.
        if added
            && at.is_none()
            && let Some(id) = self.doc.last_added()
        {
            self.go(vec![id], None);
        }
        if added {
            self.request();
            self.list_folder(ctx, first);
        }
    }

    /// Exports a Write node once for every image. The folders are read again first.
    pub(super) fn export_all(&mut self, ctx: &egui::Context, node: NodeId) {
        let Some(n) = self.doc.nodes.get(&node).filter(|n| n.kind == Kind::Write) else {
            return self.log("error only Write nodes export".into(), ERROR);
        };
        let (doc, name) = (self.live.flat.clone(), n.name.to_lowercase());
        let ids = match sequences(&doc, node) {
            Ok(ids) if ids.is_empty() => {
                return self.log(format!("error {name} gets no image from a sequence; use export"), ERROR);
            }
            Ok(ids) => ids,
            Err(e) => return self.log(format!("error {e}"), ERROR),
        };
        if n.path().as_os_str().is_empty() {
            return self.pick_file(ctx, Pick::Folder { node: vec![node], then: Then::ExportAll });
        }
        self.errors.remove(&vec![node]);
        self.log(format!("> export_all {}", crate::application::graph::doc::plain(&name)), TEXT);
        let key = without_images(&doc, node);
        self.background(ctx, move || {
            let lists = lists(&doc, node, &ids);
            Done::Lists(Sweep { node, doc, key, lists })
        });
    }

    pub(super) fn start_sweep(&mut self, s: Sweep) {
        let lists = match s.lists {
            Ok(l) => l,
            Err(e) => return self.log(format!("error {e}"), ERROR),
        };
        let count = lists.first().map_or(0, |l| l.1.len());
        let turns = (0..count).map(|k| lists.iter().map(|(id, files)| (*id, files[k].clone())).collect());
        self.engine.export_all(s.doc, s.node, turns.collect(), s.key);
        self.status = self.engine.status();
    }
}

/// The images for each sequence, all of one length.
fn lists(doc: &Doc, node: NodeId, ids: &[NodeId]) -> Result<Vec<(NodeId, Vec<PathBuf>)>, String> {
    let mut out: Vec<(NodeId, Vec<PathBuf>)> = vec![];
    // Where the new files go, and what they are called.
    let to = target(doc, node);
    let to = to.as_ref().and_then(|p| Some((p.parent()?.canonicalize().ok()?, p)));
    for id in ids {
        let n = &doc.nodes[id];
        let r = roll(n).ok_or_else(|| format!("{} has no images yet", n.name))?;
        let files = sequence::files(&r);
        if files.is_empty() {
            return Err(format!("{} finds no images in {}", n.name, r.0.display()));
        }
        if let Some((folder, file)) = &to
            && r.0.canonicalize().is_ok_and(|f| f == *folder)
            && fits(&r.1, file)
        {
            return Err(
                "choose another folder for the export; in this one the new files would join the sequence".into()
            );
        }
        if let Some((_, first)) = out.first().filter(|f| f.1.len() != files.len()) {
            return Err(format!(
                "the sequences go through their images together, but one has {} and another {}",
                first.len(),
                files.len()
            ));
        }
        out.push((*id, files));
    }
    Ok(out)
}

/// A key for what a node does to all images, whichever shows.
pub(super) fn without_images(doc: &Doc, id: NodeId) -> u64 {
    let blank = |(i, n): (&NodeId, &Arc<DocNode>)| {
        let (folder, only) = roll(n)?;
        Some((*i, folder.join(only)))
    };
    let files: Vec<_> = doc.nodes.iter().filter_map(blank).collect();
    Keys::of(&doc.with_files(&files), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::History;

    /// A graph on a folder with these files, at the bottom of a temporary folder of its own.
    fn sequence_of(name: &str, files: &[&str]) -> (PathBuf, Doc) {
        let folder = std::env::temp_dir().join(format!("astrographics-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        files.iter().for_each(|f| std::fs::write(folder.join(f), "x").unwrap());
        let mut d = Doc::starter();
        let mut h = History::default();
        h.run(&mut d, Edit::Sequence(folder.join(files[0]), None)).unwrap();
        (folder, d)
    }

    #[test]
    fn an_export_takes_the_images_of_the_folder_but_never_adds_to_them() {
        let (folder, mut d) = sequence_of("lists", &["a_10.tif", "a_2.tif", "b_1.tif", "note.txt"]);
        let mut h = History::default();
        let (flat, _) = d.flat();
        let ids = sequences(&flat, 5).unwrap();
        assert_eq!(ids.len(), 1);
        let to = |d: &mut Doc, h: &mut History, v: PathBuf| {
            h.run(d, Edit::Set { id: 5, param: 0, value: Value::Path(v) }).unwrap();
            d.flat().0
        };
        let flat = to(&mut d, &mut h, folder.join("out"));
        let found = lists(&flat, 5, &ids).unwrap();
        let names: Vec<_> = found[0].1.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["a_2.tif", "a_10.tif", "b_1.tif"]);
        let flat = to(&mut d, &mut h, folder.clone());
        assert!(lists(&flat, 5, &ids).unwrap_err().contains("another folder"));
        // The key of an export does not depend on the image that shows, but on everything else.
        let key = without_images(&flat, 5);
        assert_eq!(key, without_images(&flat.with_files(&[(ids[0], folder.join("b_1.tif"))]), 5));
        h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(1.0) }).unwrap();
        assert_ne!(key, without_images(&d.flat().0, 5));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
