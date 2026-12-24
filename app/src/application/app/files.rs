//! Opening, saving, exporting, and StarNet runs.
use super::*;
use crate::application::engine::starnet;
use crate::application::io::dng;
use crate::application::reel::{self, Step};

/// How many baked nodes have no file yet.
fn unstored(doc: &Doc) -> usize {
    doc.find_all(&|n| n.unstored().is_some()).len()
}

impl App {
    /// Runs `work` on another thread; the result comes back through `poll`.
    pub(super) fn background(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
        let (tx, ctx) = (self.done.0.clone(), ctx.clone());
        self.busy += 1;
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    /// A project or an image.
    pub(super) fn open_any(&mut self, ctx: &egui::Context, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if is_project(&path) {
            self.leave(ctx, Leave::Open(Some(path)));
        } else if is_image(&path) {
            self.open(ctx, None, path);
        } else if path.is_dir() {
            self.import_sequence(ctx, path, None);
        } else if let Some(advice) = dng::advice(&path) {
            self.log(format!("error {advice}"), ERROR);
        } else {
            self.log(
                format!("error {}: only projects, folders, TIFF, FITS, PNG, JPG and DNG open", path.display()),
                ERROR,
            );
        }
    }

    /// For Open recent.
    fn remember(&mut self, project: &std::path::Path) {
        if let Err(e) = self.settings.remember(project) {
            self.log(format!("error {e}"), ERROR);
        }
    }

    pub(super) fn dirty(&self) -> bool {
        !self.doc.same_nodes(&self.saved) || unstored(&self.doc) < self.unlinked
    }

    /// Leaves the current graph, after asking about unsaved changes.
    pub(super) fn leave(&mut self, ctx: &egui::Context, to: Leave) {
        if self.dirty() {
            self.asking = Some(to);
        } else {
            self.leave_now(ctx, to);
        }
        ctx.request_repaint();
    }

    pub(super) fn leave_now(&mut self, ctx: &egui::Context, to: Leave) {
        match to {
            Leave::New => self.set_doc(ctx, Doc::default(), None),
            Leave::Open(None) => self.pick_file(ctx, Pick::Project),
            Leave::Open(Some(path)) => self.background(ctx, move || match project::load(&path) {
                Ok(doc) => Done::Loaded(path, doc),
                Err(e) => Done::Failed(e),
            }),
            Leave::Exit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Replaces the whole graph. This cannot be undone.
    pub(super) fn set_doc(&mut self, ctx: &egui::Context, doc: Doc, path: Option<PathBuf>) {
        let name = path.as_ref().map_or("new project".into(), |p| format!("project {}", p.display()));
        self.log(name, TEXT);
        self.engine.forget();
        self.unlinked = unstored(&doc);
        (self.saved, self.doc, self.project) = (doc.clone(), doc, path);
        self.history = History::default();
        self.path.clear();
        self.tabs = vec![Tab::default()];
        self.refresh();
        (self.shown, self.part, self.reference, self.summary) = (None, None, None, None);
        (self.asked, self.subject, self.restretch) = (None, Default::default(), true);
        self.errors.clear();
        self.strip.forget();
        self.views.clear();
        self.written.clear();
        self.swept.clear();
        self.graph.select(self.doc.viewed);
        self.graph.fit = true;
        self.graph.forget();
        (self.against, self.pin, self.mask) = (None, None, None);
        self.close_menu();
        let mut reads = self.live.flat.nodes.values().filter(|n| n.kind.reads()).map(|n| n.path().to_path_buf());
        match reads.find(|p| !p.as_os_str().is_empty()) {
            Some(p) => self.list_folder(ctx, p),
            None => self.folder = Default::default(),
        }
    }

    pub(super) fn save(&mut self, ctx: &egui::Context, path: Option<PathBuf>) {
        let Some(path) = path else { return self.pick_file(ctx, Pick::SaveProject) };
        let path = std::path::absolute(&path).unwrap_or(path);
        let path = if is_project(&path) { path } else { path.with_added_extension(project::EXTENSION) };
        let doc = self.doc.clone();
        self.background(ctx, move || match project::save(&doc, &path) {
            Ok(()) => Done::Saved(path, doc),
            Err(e) => Done::Failed(e),
        });
    }

    /// Puts a file into the given Read File node. Without one, the image gets a subgraph of its own in the
    /// main graph, and that opens. An image that is there already just opens.
    pub(super) fn open(&mut self, ctx: &egui::Context, node: Option<Vec<NodeId>>, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.history.end_gesture();
        if let Some(node) = node {
            let Some((id, above)) = node.split_last() else { return };
            self.edit_at(above.to_vec(), Edit::Set { id: *id, param: 0, value: Value::Path(path.clone()) });
            if self.path == above && self.level.viewed.is_none() {
                self.edit(Edit::View(*id));
            }
        } else {
            let there = self.doc.find_all(&|n| n.kind == Kind::Read && n.path() == path);
            let inside = there.into_iter().find(|p| p.len() > 1).map(|p| p[..p.len() - 1].to_vec());
            let place = inside.or_else(|| {
                self.edit(Edit::Import(path.clone(), None)).then(|| self.doc.last_added()).flatten().map(|id| vec![id])
            });
            let Some(place) = place else { return };
            self.go(place, None);
        }
        self.list_folder(ctx, path);
    }

    /// On another thread: a network drive can take its time.
    pub(super) fn list_folder(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.folder.0 = path.clone();
        self.background(ctx, move || Done::Listed(image_io::list_folder(&path)));
    }

    /// Where a node goes when nothing says where.
    pub(super) fn middle(&self) -> egui::Pos2 {
        self.graph.center(self.graph_rect.size())
    }

    pub(super) fn pick_file(&mut self, ctx: &egui::Context, pick: Pick) {
        let name = self.project.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        self.background(ctx, move || {
            let all = image_io::endings();
            let dialog = rfd::FileDialog::new();
            let path = match pick {
                Pick::Open(_) => dialog.add_filter("Images", &all).pick_file(),
                Pick::Folder { .. } | Pick::Sequence => dialog.pick_folder(),
                Pick::Project => dialog.add_filter("Projects", &[project::EXTENSION]).pick_file(),
                Pick::SaveProject => dialog
                    .add_filter("Projects", &[project::EXTENSION])
                    .set_file_name(name.unwrap_or(format!("untitled.{}", project::EXTENSION)))
                    .save_file(),
                Pick::Lut(_) => dialog.add_filter("Color lookup tables", &["cube", "CUBE"]).pick_file(),
                Pick::StarNet(_) => dialog.add_filter("StarNet program", &["exe", "cmd", "bat"]).pick_file(),
            };
            path.map_or(Done::Dismissed, |p| Done::Picked(pick, p))
        });
    }

    /// Runs the Write or Process Reel Export node at this path.
    pub(super) fn export(&mut self, ctx: &egui::Context, node: Vec<NodeId>) {
        let Some((id, above)) = node.split_last() else { return };
        let Some(n) = self.doc.level(above).and_then(|d| d.nodes.get(id)).cloned() else { return };
        if !n.kind.writes() {
            return self.log("error only Write and Process Reel Export nodes export".into(), ERROR);
        }
        if n.path().as_os_str().is_empty() {
            return self.pick_file(ctx, Pick::Folder { node, then: Then::Export });
        }
        self.errors.remove(&node);
        self.log(format!("> export {}", crate::application::graph::doc::plain(&n.name)), TEXT);
        if n.kind == Kind::Reel {
            let Some(flat) = self.live.places.at.get(&node).copied() else {
                return self.log(format!("error {} is inside a baked subgraph; open that first", n.name), ERROR);
            };
            let steps = self.steps(&node);
            let key = self.reel_key(&n, &steps);
            self.engine.reel(self.live.seen.clone(), flat, steps, key);
        } else {
            self.engine.export(self.live.flat.clone(), *id);
        }
    }

    /// What the Process Reel Export node at this path shows.
    pub(super) fn steps(&self, path: &[NodeId]) -> Vec<Step> {
        let seen = &self.live.seen;
        let Some((id, above)) = path.split_last() else { return vec![] };
        let Some(level) = self.doc.level(above) else { return vec![] };
        let flat = self.live.places.at.get(path).and_then(|i| seen.nodes.get(i));
        let Some((n, flat)) = level.nodes.get(id).zip(flat) else { return vec![] };
        reel::steps(level, n, &|i| {
            let from = (*flat.inputs.get(i)?)?;
            let mask = seen.nodes.get(&from)?.output() == Some(Ty::Mask);
            let linear = if mask { Some(false) } else { is_linear(seen, from, &|n| self.file_linear(n)) };
            Some((from, linear))
        })
    }

    /// Changes when the files of such a node would.
    pub(super) fn reel_key(&self, n: &crate::application::graph::doc::Node, steps: &[Step]) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        format!("{:?}", n.params).hash(&mut h);
        for s in steps {
            (Keys::of(&self.live.seen, s.node), &s.name, &s.text, s.linear).hash(&mut h);
        }
        h.finish()
    }

    /// Runs the user's StarNet on a node's input.
    pub(super) fn run_starnet(&mut self, ctx: &egui::Context, id: NodeId) {
        self.run_starnet_at(ctx, &join(&self.path, id));
    }

    pub(super) fn run_starnet_at(&mut self, ctx: &egui::Context, path: &[NodeId]) {
        let Some((id, above)) = path.split_last() else { return };
        let Some(n) = self.doc.level(above).and_then(|d| d.nodes.get(id)).filter(|n| n.kind == Kind::StarNet) else {
            return self.log("error only StarNet nodes run; use rerun for baked ones".into(), ERROR);
        };
        let name = n.name.clone();
        let Some(program) = self.starnet.as_ref().map(|p| p.path.clone()) else {
            self.log("warn  StarNet2 was not found, so choose its command-line program".into(), WARN);
            return self.pick_file(ctx, Pick::StarNet(Some(path.to_vec())));
        };
        let Some(flat) = self.live.places.at.get(path).copied() else { return };
        if self.status.queue.contains(&flat) {
            return;
        }
        self.errors.remove(path);
        self.log(format!("> starnet {}", crate::application::graph::doc::plain(&name)), TEXT);
        let tool = Tool { program, results: self.settings.results.clone() };
        self.engine.starnet(self.live.seen.clone(), flat, tool);
        self.status = self.engine.status();
    }

    /// Looks for StarNet2 in the background: the program that was chosen, or else an installed one.
    pub(super) fn seek_starnet(&mut self, ctx: &egui::Context) {
        let chosen = self.settings.starnet.clone();
        self.background(ctx, move || Done::StarNet(starnet::find(chosen.as_deref())));
    }

    pub(super) fn set_starnet(&mut self, program: PathBuf) -> bool {
        let program = std::path::absolute(&program).unwrap_or(program);
        match self.settings.set_starnet(program.clone()) {
            Ok(()) => {
                self.log("StarNet program set".into(), TEXT);
                self.starnet = Some(starnet::Program { path: program, version: None, float: true, license: None });
                let ctx = self.ctx.clone();
                self.seek_starnet(&ctx);
            }
            Err(e) => {
                self.log(format!("error {e}"), ERROR);
                return false;
            }
        }
        true
    }

    /// Runs stale merged nodes at every level again, those above others first.
    pub(super) fn rerun_stale(&mut self, ctx: &egui::Context) {
        let waits = |app: &Self, path: &Vec<NodeId>| {
            let flat = |p: &Vec<NodeId>| app.live.places.at.get(p).copied().unwrap_or(p[0]);
            app.live.stale.iter().any(|s| s != path && app.live.seen.is_upstream(flat(s), flat(path)))
        };
        let node = |app: &Self, path: &Vec<NodeId>| {
            let (id, above) = path.split_last().unwrap();
            app.doc.level(above).unwrap().nodes[id].clone()
        };
        for _ in 0..self.live.flat.nodes.len() {
            let ready = |p: &&Vec<NodeId>| node(self, p).group.is_some() && !waits(self, p);
            let Some(path) = self.live.stale.iter().filter(ready).min().cloned() else { break };
            let (id, above) = path.split_last().unwrap();
            if !self.edit_at(above.to_vec(), Edit::Rerun(*id)) {
                break;
            }
        }
        let mut left: Vec<_> = self.live.stale.iter().cloned().collect();
        left.sort();
        for path in left {
            let n = node(self, &path);
            if n.kind == Kind::StarNet && !waits(self, &path) {
                self.run_starnet_at(ctx, &path);
            } else {
                self.log(format!("warn  {} stays stale: a StarNet run above it comes first", n.name), WARN);
            }
        }
    }

    pub(super) fn export_node(&mut self, ctx: &egui::Context, id: NodeId) {
        self.export(ctx, join(&self.path, id));
    }

    pub(super) fn finish(&mut self, ctx: &egui::Context, done: Done) {
        self.busy -= 1;
        match done {
            Done::Picked(Pick::Open(node), path) => self.open(ctx, node, path),
            Done::Picked(Pick::Lut(node), path) => {
                if let Some((id, above)) = node.split_last() {
                    self.edit_at(above.to_vec(), Edit::Set { id: *id, param: 0, value: Value::Path(path) });
                }
            }
            Done::Picked(Pick::Folder { node, then }, path) => {
                let Some((id, above)) = node.split_last() else { return };
                self.edit_at(above.to_vec(), Edit::Set { id: *id, param: 0, value: Value::Path(path) });
                match then {
                    _ if self.doc.level(above).is_none_or(|d| !d.nodes.contains_key(id)) => {}
                    Then::Nothing => {}
                    Then::Export => self.export(ctx, node),
                    Then::ExportAll => self.export_all(ctx, *id),
                }
            }
            Done::Picked(Pick::Sequence, path) => self.import_sequence(ctx, path, None),
            Done::Sequence(first, at) => self.add_sequence(ctx, first, at),
            Done::Images(roll, files) => self.got_images(ctx, roll, files),
            Done::Lists(sweep) => self.start_sweep(sweep),
            Done::Picked(Pick::Project, path) => self.leave_now(ctx, Leave::Open(Some(path))),
            Done::Picked(Pick::SaveProject, path) => self.save(ctx, Some(path)),
            Done::Picked(Pick::StarNet(node), path) => {
                if self.set_starnet(path)
                    && let Some((id, above)) = node.as_deref().and_then(|n| n.split_last())
                    && self.path == above
                {
                    self.run_starnet(ctx, *id);
                }
            }
            Done::Dismissed => self.after_save = None,
            Done::Listed(files) => self.folder.1 = files,
            Done::StarNet(found) => (self.starnet, self.starnet_sought) = (found, true),
            Done::Info(path, info, said) => {
                self.said.insert(path.clone(), said);
                self.files.insert(path, info);
                self.foretell();
            }
            Done::Saved(path, doc) => {
                self.log(format!("saved {}", path.display()), TEXT);
                self.unlinked = unstored(&doc);
                self.remember(&path);
                (self.project, self.saved) = (Some(path), doc);
                if let Some(to) = self.after_save.take() {
                    self.leave(ctx, to);
                }
            }
            Done::Loaded(path, doc) => {
                self.remember(&path);
                self.set_doc(ctx, doc, Some(path));
            }
            Done::Failed(e) => {
                self.after_save = None;
                self.log(format!("error {e}"), ERROR);
            }
        }
    }

    /// Asks what to do with unsaved changes.
    pub(super) fn ask_about_changes(&mut self, ctx: &egui::Context) {
        let Some(to) = self.asking.clone() else { return };
        let name = self.project_name();
        let frame = Frame::NONE.fill(PANEL).stroke(Stroke::new(1.0, TEXT)).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("unsaved")).frame(frame).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("UNSAVED CHANGES").font(semibold(14.0)));
            ui.add_space(4.0);
            ui.label(format!("Save the changes to {name}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("SAVE").clicked() {
                    self.asking = None;
                    self.after_save = Some(to.clone());
                    self.save(ctx, self.project.clone());
                }
                if ui.button("DON'T SAVE").clicked() {
                    self.asking = None;
                    self.leave_now(ctx, to.clone());
                }
                if ui.button("CANCEL").clicked() {
                    self.asking = None;
                }
            });
        });
        if modal.should_close() {
            self.asking = None;
        }
    }
}
