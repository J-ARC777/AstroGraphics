//! The bars and panels around the viewer and the graph.
use super::*;
use crate::application::params::Scale;
use crate::application::ui::slider::{Change, Slide, slider};

pub(super) fn rtl() -> egui::Layout {
    egui::Layout::right_to_left(egui::Align::Center)
}

// Panels.
impl App {
    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            badge(ui, crate::NAME, TEXT);
            for (name, items) in MENUS {
                ui.menu_button(hotkey(name), |ui| {
                    ui.set_min_width(230.0);
                    ui.spacing_mut().interact_size.y = 24.0;
                    if name == NODES
                        && let Some(kind) = kinds_menu(ui)
                    {
                        let ctx = ui.ctx().clone();
                        self.run(&ctx, Cmd::Add(kind));
                        ui.close();
                    }
                    for &(label, key, cmd) in items {
                        if label.is_empty() {
                            ui.separator();
                            continue;
                        }
                        let on = match cmd {
                            Some(Cmd::Linked) => Some(self.stretch.linked),
                            Some(Cmd::Filmstrip) => Some(self.show[0]),
                            Some(Cmd::Properties) => Some(self.show[1]),
                            Some(Cmd::Console) => Some(self.show[2]),
                            Some(Cmd::FullGraph) => Some(self.graph_only.is_some()),
                            Some(Cmd::Layout(graph)) => Some(self.settings.graph_first == graph),
                            Some(Cmd::Pop(i)) => Some(self.pops[i]),
                            Some(Cmd::Compare(c)) if label != "A/B compare" => Some(self.layout.compare == c),
                            _ => None,
                        };
                        let label = match on {
                            Some(true) => format!("[x] {label}"),
                            Some(false) => format!("[ ] {label}"),
                            None => label.into(),
                        };
                        let item = egui::Button::new(label).shortcut_text(quiet(key));
                        let [undo, redo] = self.history.can();
                        let chosen = self.graph.selected.and_then(|i| self.level.nodes.get(&i));
                        let ready = match cmd {
                            Some(Cmd::Undo) => undo,
                            Some(Cmd::Redo) => redo,
                            Some(Cmd::Unpack) => chosen.is_some_and(|n| n.group.is_some() || n.result.is_some()),
                            Some(Cmd::Thaw) => chosen.is_some_and(|n| n.group.is_some() && n.is_merged()),
                            Some(Cmd::RerunStale) => !self.live.stale.is_empty(),
                            Some(Cmd::ApplyView) => self.shown.is_some(),
                            Some(
                                Cmd::Delete
                                | Cmd::Duplicate
                                | Cmd::Merge
                                | Cmd::Subgraph
                                | Cmd::SelectUp
                                | Cmd::SelectDown
                                | Cmd::View
                                | Cmd::Bypass
                                | Cmd::Freeze
                                | Cmd::Template,
                            ) => chosen.is_some(),
                            Some(Cmd::Into) => chosen.is_some_and(|n| n.group.is_some()),
                            Some(Cmd::Up) => !self.path.is_empty(),
                            c => c.is_some(),
                        };
                        if ui.add_enabled(ready, item).clicked()
                            && let Some(cmd) = cmd
                        {
                            let ctx = ui.ctx().clone();
                            self.run(&ctx, cmd);
                            ui.close();
                        }
                    }
                });
            }
            ui.with_layout(rtl(), |ui| {
                let mark = if self.dirty() { " *" } else { "" };
                ui.add(egui::Label::new(quiet(self.project_name() + mark)).truncate())
                    .on_hover_text("The project. * means unsaved changes.");
            });
        });
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.label(quiet(&self.gpu_name));
            if let Some((used, total)) = self.memory {
                ui.label(quiet(format!("MEM {used:.1}/{total:.0} GB")));
            }
            let (used, budget) = self.engine.memory();
            ui.label(quiet(format!("CACHE {:.1}/{:.0} GB", used as f32 / 1e9, budget as f32 / 1e9)));
            let fps = self.clock.fps().map_or("IDLE".into(), |f| format!("{f:.0} FPS"));
            let ms = self.latency.recent().map_or("– ms".into(), |m| format!("{m:.1} ms"));
            ui.label(small(format!("{fps} · SLIDER {ms}"))).on_hover_text(
                "Frame rate while drawing, and the median time from a slider move to the finished GPU frame that shows it.\n\
                 Display scan-out is not included.",
            );
            let jobs = self.status.jobs[0].is_some() as usize + self.status.queue.len();
            ui.label(quiet(format!("JOBS {jobs}")).color(if jobs > 0 { FOCUS } else { QUIET }));
            ui.with_layout(rtl(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let hints =
                    [("F4", "CONSOLE"), ("F3", "PROPERTIES"), ("H", "FIT"), ("CTRL+Z", "UNDO"), ("CTRL+O", "OPEN")];
                for (key, what) in hints {
                    if ui.available_width() < 130.0 {
                        break;
                    }
                    ui.label(quiet(what));
                    ui.label(RichText::new(key).font(semibold(13.0)).color(TEXT));
                    ui.add_space(6.0);
                }
            });
        });
    }

    /// What runs now. It has a row of its own only while the console is closed.
    pub(super) fn process(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(small("PROCESS").extra_letter_spacing(1.0));
            // Short cooks come and go with every slider move; showing them would only flicker.
            let long = |j: &&crate::application::engine::Job| j.verb != "cook" || j.started.elapsed().as_millis() > 250;
            let Some(job) = self.status.jobs.iter().rev().flatten().find(long) else {
                ui.label(quiet("IDLE"));
                return;
            };
            let f = job.progress;
            let place = self.live.places.place.get(&job.node).and_then(|p| p.split_last());
            let node = place.and_then(|(id, above)| self.doc.level(above)?.nodes.get(id));
            let name = node.map_or("", |n| &n.name);
            ui.label(small(format!("{} {name} · RUNNING", job.verb)).color(FOCUS));
            ui.with_layout(rtl(), |ui| {
                if ui.button("CANCEL").clicked() {
                    self.engine.cancel();
                }
                ui.label(quiet(format!("{:.1} s ELAPSED", job.started.elapsed().as_secs_f32())));
                ui.label(small(format!("{:3.0}%", f * 100.0)));
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, BORDER_STRONG), StrokeKind::Inside);
                ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * f), 0.0, FOCUS);
            });
        });
    }

    pub(super) fn console(&mut self, ui: &mut Ui) {
        header(ui, "CONSOLE", |ui| {
            ui.add_space(10.0);
            self.process(ui);
        });
        Panel::bottom("prompt")
            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 2)))
            .show(ui, |ui| self.prompt(ui));
        Frame::NONE.inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).min_scrolled_height(0.0).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.spacing_mut().interact_size.y = 18.0;
                    for (time, text, color) in &self.log {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(time).color(QUIET));
                            ui.add(egui::Label::new(RichText::new(text).color(*color)).wrap());
                        });
                    }
                },
            );
        });
    }

    pub(super) fn prompt(&mut self, ui: &mut Ui) {
        let id = ui.make_persistent_id("prompt");
        let ctx = ui.ctx().clone();
        let cli = &mut self.cli;
        if std::mem::take(&mut cli.focus) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if ctx.memory(|m| m.has_focus(id)) {
            let [up, down] =
                [Key::ArrowUp, Key::ArrowDown].map(|k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k)));
            let back = if up { (cli.back + 1).min(cli.past.len()) } else { cli.back - (down && cli.back > 0) as usize };
            if back != cli.back {
                cli.back = back;
                let n = cli.past.len();
                cli.text = if back == 0 { String::new() } else { cli.past[n - back].clone() };
                let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
                let end = egui::text::CCursor::new(cli.text.chars().count());
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(&ctx, id);
            }
        }
        let line = ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            ui.label(small(">"));
            let hint = "Type a command, or help. The ` key comes here.";
            let field = egui::TextEdit::singleline(&mut cli.text)
                .id(id)
                .hint_text(hint)
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(0.0, 22.0));
            ui.add(field.desired_width(f32::INFINITY))
        });
        if line.inner.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let text = std::mem::take(&mut cli.text).trim().to_owned();
            (cli.back, cli.focus) = (0, true);
            if !text.is_empty() {
                if cli.past.last() != Some(&text) {
                    cli.past.push(text.clone());
                }
                self.run_line(&ctx, &text);
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn filmstrip(&mut self, ui: &mut Ui) {
        header(ui, "FILMSTRIP", |_| ());
        let (mut open, mut pick) = (None, None);
        section(ui, "FILES", |ui| {
            let (current, files) = &self.folder;
            let Some(dir) = current.parent() else {
                ui.label(quiet("No folder open"));
                return;
            };
            ui.add(egui::Label::new(quiet(dir.display().to_string())).truncate());
            egui::ScrollArea::vertical().max_height(ui.available_height() * 0.6).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 10.0);
                    for path in files {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        if thumb(ui, &name, path == current) {
                            open = Some(path.clone());
                        }
                    }
                });
            });
        });
        section(ui, "SUBGRAPHS", |ui| {
            // StarNet results hold finished pixels, as merged subgraphs do.
            let all = self.doc.find_all(&|n| n.group.is_some() || n.result.is_some());
            if all.is_empty() {
                ui.label(quiet("None yet"))
                    .on_hover_text("Drop an image here, or select nodes and press Ctrl+G or F9.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for path in all {
                    let (id, above) = path.split_last().unwrap();
                    let n = &self.doc.level(above).unwrap().nodes[id];
                    ui.horizontal(|ui| {
                        ui.add_space(14.0 * above.len() as f32);
                        let on = self.path.starts_with(&path) || self.path == above && self.level.viewed == Some(*id);
                        let tip = "Click to view it. Double-click to open it.";
                        let button = toggle(ui, on, &n.name).on_hover_text(format!("{}\n{tip}", n.summary()));
                        // Quick clicks elsewhere just before count as well.
                        if (button.double_clicked() || button.triple_clicked()) && n.group.is_some() {
                            pick = Some((path.clone(), true));
                        } else if button.clicked() {
                            pick = Some((path.clone(), false));
                        }
                        if self.live.stale.contains(&path) {
                            badge(ui, "STALE", WARN);
                        } else if n.is_merged() {
                            badge(ui, "BAKED", BUFFER);
                        }
                    });
                }
            });
        });
        match pick {
            Some((path, true)) => self.go(path, None),
            Some((path, false)) => {
                let (id, above) = path.split_last().unwrap();
                if self.path != above {
                    self.go(above.to_vec(), None);
                }
                self.graph.select(Some(*id));
                let ctx = ui.ctx().clone();
                self.run_edits(&ctx, vec![Edit::View(*id)]);
            }
            None => {}
        }
        if let Some(p) = open {
            self.open(ui.ctx(), None, p);
        }
    }

    pub(super) fn properties(&mut self, ui: &mut Ui) {
        header(ui, "PROPERTIES", |_| ());
        let (mut edits, mut ask, mut enter) = (vec![], None, None);
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            let Some((id, node)) = self.graph.selected.and_then(|i| Some((i, self.level.nodes.get(&i)?))) else {
                ui.label(quiet("Select a node"));
                return;
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(&node.name).font(semibold(17.0)));
                let class = match node.kind.class() {
                    _ if node.is_merged() => "BAKED",
                    _ if node.group.is_some() => "SUBGRAPH",
                    Class::Buffer => "BUFFER / I/O",
                    Class::Live => "PIXEL OP",
                    Class::Analysis => "ANALYSIS",
                    Class::Mask => "MASK",
                    Class::Data => "DATA",
                };
                let more = self.graph.selection().len() - 1;
                ui.label(quiet(if more > 0 { format!("{class} · {more} MORE SELECTED") } else { class.into() }));
            });
            let path = join(&self.path, id);
            for (_, (e, _)) in self.errors.iter().filter(|(p, _)| p.starts_with(&path)) {
                ui.label(small(e).color(ERROR));
            }
            if self.too_small().is_some_and(|(i, _)| i == id) {
                ui.label(small("Too small to see at this zoom. Look at 100%.").color(WARN));
            }
            if self.live.stale.contains(&path) {
                ui.label(small("STALE: what is above it changed after it was made.").color(WARN));
            }
            ui.horizontal(|ui| {
                let flags = [
                    (self.level.viewed == Some(id), "VIEW", Edit::View(id), !node.is_data()),
                    (node.bypass, "BYPASS", Edit::Bypass(id), node.can_bypass()),
                    (
                        node.frozen.is_some(),
                        "FREEZE",
                        Edit::Freeze(id),
                        node.output().is_some() && node.kind != Kind::Output,
                    ),
                ];
                for (on, label, edit, possible) in flags {
                    if ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner.clicked() {
                        edits.push(edit);
                    }
                }
            });
            if let Some(g) =
                self.doc.group_at(&self.path).filter(|_| node.output().is_some() && node.kind != Kind::Output)
            {
                let tip = "This node's output is the subgraph's. Click again to follow the last node of the stack.";
                let out = g.end() == id;
                let text = if out && g.fixed { "SUBGRAPH OUTPUT · CHOSEN" } else { "SUBGRAPH OUTPUT" };
                if toggle(ui, out, text).on_hover_text(tip).clicked() {
                    edits.push(Edit::Output(id));
                }
            }
            if node.frozen.is_some() && node.group.is_none() {
                ui.label(quiet("Frozen: changes here and upstream wait until you unfreeze it."));
            }
            let first = node.inputs.first().copied().flatten().map(|i| self.flat_id(i));
            if node.kind.spec().only_color && first.and_then(|i| self.channels.get(&i)) == Some(&1) {
                ui.label(small(crate::application::ui::graph_view::NO_COLORS).color(WARN));
            }
            ask = props::params(ui, &self.level, id, self.behind.as_ref(), &mut edits);
            self.about_file(ui, id, node);
            let key = (node.kind == Kind::Background).then(|| Keys::of(&self.live.seen, self.flat_id(id)));
            key.and_then(|k| self.engine.fit(k)).into_iter().for_each(|n| _ = ui.label(quiet(n)));
            if let Some(g) = &node.group {
                ui.label(quiet(format!("CONTENTS · {}", node.summary())));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut inner: Vec<_> = g.doc.nodes.values().collect();
                    inner.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
                    inner.iter().for_each(|n| _ = ui.label(small(&n.name)));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("OPEN").on_hover_text("Shows the graph inside (I). U goes back out.").clicked() {
                        enter = Some(id);
                    }
                    let buttons = if node.is_merged() {
                        vec![("RE-RUN", Edit::Rerun(id)), ("UNPACK AS SUBGRAPH", Edit::Thaw(id))]
                    } else {
                        vec![("BAKE", Edit::Freeze(id))]
                    };
                    for (label, edit) in buttons.into_iter().chain([("UNPACK INTO GRAPH", Edit::Unpack(id))]) {
                        if ui.button(label).clicked() {
                            edits.push(edit);
                        }
                    }
                });
            }
            if node.kind == Kind::StarNet {
                let waiting = self.status.queue.contains(&self.flat_id(id));
                ui.horizontal(|ui| {
                    let label = if node.result.is_some() { "RE-RUN" } else { "RUN" };
                    if ui.add_enabled(!waiting, egui::Button::new(label)).clicked() {
                        ask = Some(Ask::Run(id));
                    }
                    if waiting && ui.button("CANCEL").clicked() {
                        self.engine.cancel();
                    }
                    if ui.button("CHOOSE PROGRAM…").clicked() {
                        ask = Some(Ask::Program);
                    }
                });
                let path = self.settings.starnet.as_ref();
                let text = path.map_or("no StarNet program chosen".into(), |p| p.display().to_string());
                ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
                ui.label(small("16-BIT ROUND TRIP: 32F → 16 → 32F").color(WARN));
                ui.label(quiet(
                    "Runs your own StarNet command-line program. Mix, mask and output change without a new run. \
                     StarNet has its own license: astrophotography only.",
                ));
            }
            ui.separator();
            ui.label(quiet("SCOPE · HISTOGRAM OF THE VIEWED NODE (DATA, LOG)"));
            props::histogram(ui, self.summary.as_ref().map(|s| s.histogram.as_slice()));
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(10).show(ui, body));
        let ctx = ui.ctx().clone();
        self.run_edits(&ctx, edits);
        if let Some(id) = enter {
            self.enter(id);
        }
        match ask {
            Some(Ask::Open(id)) => self.pick_file(&ctx, Pick::Open(Some(join(&self.path, id)))),
            Some(Ask::Folder(node)) => self.pick_file(&ctx, Pick::Folder { node, export: false }),
            Some(Ask::Export(id)) => self.export(&ctx, id),
            Some(Ask::Run(id)) => self.run_starnet(&ctx, id),
            Some(Ask::Program) => self.pick_file(&ctx, Pick::StarNet(None)),
            None => {}
        }
    }

    pub(super) fn viewer_bar(&mut self, ui: &mut Ui) {
        header(ui, "VIEWER", |ui| {
            let out = self.level.viewed.and_then(|i| self.level.nodes.get(&i)).map_or("none", |n| &n.name);
            // The buttons on the right come first when there is little room.
            let buttons = if matches!(self.layout.compare, Compare::Wipe | Compare::Halves) { 640.0 } else { 520.0 };
            let room = ui.available_width() - buttons;
            if room > 70.0 {
                let text = egui::Label::new(quiet(format!("OUT: {out}"))).truncate();
                ui.scope(|ui| (ui.set_max_width(room), ui.add(text)));
            }
            ui.with_layout(rtl(), |ui| {
                if let Some(img) = self.part.as_ref().map(|p| &p.img).or(self.shown.as_ref()) {
                    let label = match (img.reduced > 0, self.view.zoom >= 1.0) {
                        (true, _) => quiet("PREVIEW").color(WARN),
                        (_, true) => small("EXACT"),
                        _ => quiet("REDUCED"),
                    };
                    let label = if ui.available_width() > 320.0 { label } else { quiet("") };
                    ui.label(label).on_hover_text(
                        "EXACT shows data pixels one to one or larger. REDUCED averages them to fit.\n\
                         PREVIEW is a quick cook at lower resolution; the full one follows at once.",
                    );
                    if ui.available_width() > 260.0 {
                        ui.label(quiet(format!("{:.0}%", self.view.zoom * 100.0)));
                    }
                }
                let ctx = ui.ctx().clone();
                if ui.button("1:1").clicked() {
                    self.run(&ctx, Cmd::Actual);
                }
                if ui.button("FIT").clicked() {
                    self.run(&ctx, Cmd::Fit);
                }
                let compare = self.layout.compare;
                let ab = matches!(compare, Compare::Wipe | Compare::Halves);
                let reference = self.reference_name();
                let comparable = reference.is_some();
                if ab && comparable {
                    // Right to left, so listed in reverse.
                    for (label, cmd, tip) in [
                        (">", Cmd::StepForward, "Reference one node closer (Right)"),
                        ("<", Cmd::StepBack, "Reference one node back (Left)"),
                    ] {
                        if ui.button(label).on_hover_text(tip).clicked() {
                            self.run(&ctx, cmd);
                        }
                    }
                    if self.target().is_some_and(|t| t.1.is_none()) {
                        ui.label(small("NOTHING TO COMPARE").color(WARN)).on_hover_text(
                            "REF is on the viewed node, or has no image yet. View another node, or press T.",
                        );
                    } else if self.reference.is_none() && self.shown.is_some() && self.waiting.is_none() {
                        let tip = "Only images of one size can lie on top of each other.";
                        ui.label(small("OTHER SIZE").color(WARN)).on_hover_text(tip);
                    }
                }
                if let Some(name) = reference.filter(|_| ab || ui.available_width() > 420.0) {
                    let tip = "The reference for A/B. T puts it on the selected node, and T again back on the source.";
                    ui.label(quiet(format!("REF: {name}"))).on_hover_text(tip);
                }
                let region = compare == Compare::Region;
                for (on, possible, label, cmd, tip) in [
                    (
                        region,
                        region || self.region_nodes().is_some(),
                        "AOI",
                        Compare::Region,
                        "Shows the selected node inside a region, over its input (Alt+Shift+A)",
                    ),
                    (
                        ab,
                        ab || comparable,
                        "A/B",
                        Compare::Wipe,
                        "Compares the viewed node with the one that has the REF flag (\\)",
                    ),
                ] {
                    let button = ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner;
                    if button.on_hover_text(tip).clicked() {
                        self.run(&ctx, Cmd::Compare(if on { compare } else { cmd }));
                    }
                }
            });
        });
    }

    /// The selected or the viewed node, when all it does is smaller than a pixel of the screen, and how large
    /// the image is shown.
    pub(super) fn too_small(&self) -> Option<(NodeId, f32)> {
        let (viewed, zoom) = (self.level.viewed?, self.view.zoom);
        self.shown.as_ref()?;
        let hidden = |id: &NodeId| {
            let Some(n) = self.level.nodes.get(id).filter(|n| !n.bypass && n.mix > 0.0) else { return false };
            n.kind.spec().detail.is_some_and(|f| f(n) * zoom < 1.0)
        };
        let selected = self.graph.selected.filter(|s| self.level.is_upstream(*s, viewed));
        selected.into_iter().chain([viewed]).find(hidden).map(|id| (id, zoom))
    }

    /// What a file holds, or where one will go.
    fn about_file(&self, ui: &mut Ui, id: NodeId, node: &crate::application::graph::doc::Node) {
        if let (Kind::Read, Some(Some(f))) = (node.kind, self.files.get(node.path())) {
            let colors = if f.channels == 1 { "MONO" } else { "RGB" };
            ui.label(quiet(format!("{colors} · {} · {} × {}", f.depth, f.size[0], f.size[1])));
            if node.choice(1) == 0 {
                ui.label(quiet(match f.linear() {
                    Some(true) => "Looks linear: it is nearly black",
                    Some(false) => "Looks normalized: it is bright enough",
                    None => "Cannot tell whether it is linear",
                }));
            }
        }
        if node.kind == Kind::Write {
            let Some(path) = target(&self.live.flat, id) else {
                ui.label(quiet("EXPORT asks for a folder first"));
                return;
            };
            ui.add(egui::Label::new(small(format!("Writes {}", path.display()))).wrap());
            ui.label(quiet("If there is such a file, the new one gets a number."));
        }
        let input = node.inputs.first().copied().flatten();
        if node.kind == Kind::StarNet
            && let Some(linear) = input.and_then(|i| self.linear(i))
            && linear != (node.choice(0) == 1)
        {
            let is = if linear { "linear" } else { "stretched" };
            ui.label(small(format!("The image seems to be {is}. Set input to match.")).color(WARN));
        }
    }

    /// Whether the image of a node is linear, if somebody said so or it can be guessed.
    pub(super) fn linear(&self, id: NodeId) -> Option<bool> {
        is_linear(&self.live.seen, self.flat_id(id), &|n| self.file_linear(n))
    }

    /// What a Read File node says about its file, or what the file looks like.
    pub(super) fn file_linear(&self, n: &crate::application::graph::doc::Node) -> Option<bool> {
        match n.choice(1) {
            0 => self.files.get(n.path()).copied().flatten()?.linear(),
            c => Some(c == 1),
        }
    }

    /// What helps when there is nothing to see: an image to open, or another way to look.
    pub(super) fn viewer_help(&mut self, ui: &mut Ui, viewer: Rect) {
        let ctx = ui.ctx().clone();
        if self.shown.is_none() {
            let at = Rect::from_center_size(viewer.center() + vec2(0.0, 40.0), vec2(130.0, 26.0));
            if self.hint == WELCOME && ui.put(at, egui::Button::new("OPEN IMAGE…")).clicked() {
                self.run(&ctx, Cmd::Open);
            }
            return;
        }
        let linear = self.level.viewed.and_then(|i| self.linear(i));
        if self.summary.as_ref().is_some_and(|s| self.stretch.dark(&s.stats))
            && linear != Some(false)
            && note(ui, viewer, viewer.top() + 8.0, "AUTOSTRETCH", "LINEAR DATA IS NEARLY BLACK")
        {
            self.stretch.mode = Mode::Autostretch;
            if let Some(s) = &self.summary {
                self.stretch.reset(&s.stats);
            }
            self.changed_at = Some(self.frame_start);
            ctx.request_repaint();
        }
    }

    /// Says over the image why nothing seems to happen.
    pub(super) fn small_note(&mut self, ui: &mut Ui, viewer: Rect) {
        let Some((id, zoom)) = self.too_small() else { return };
        let text = format!("{} IS TOO FINE TO SEE AT {:.0}%", self.level.nodes[&id].name, zoom * 100.0);
        if note(ui, viewer, viewer.bottom() - 42.0, "VIEW AT 100%", &text) {
            self.run(&ui.ctx().clone(), Cmd::Actual);
        }
    }

    pub(super) fn stretch_strip(&mut self, ui: &mut Ui) {
        // Two rows where there is not enough room for one.
        let room = ui.available_width();
        let narrow = room < 660.0;
        ui.horizontal(|ui| {
            if !narrow {
                ui.set_min_height(42.0); // as high as the two sliders, so that the rest is centered
            }
            if room > 480.0 {
                badge(ui, "VIEW STRETCH", WARN);
            }
            let before = self.stretch.mode;
            let normalized = self.stretch.normalized;
            egui::ComboBox::from_id_salt("mode")
                .width(if room > 340.0 { 130.0 } else { 88.0 })
                .selected_text(if self.stretch.auto() { "AUTOSTRETCH" } else { "LINEAR" })
                .show_ui(ui, |ui| {
                    if normalized {
                        ui.label(quiet(
                            "The image is normalized,\nso there is nothing to stretch.\nRead File can say otherwise.",
                        ));
                        return;
                    }
                    ui.selectable_value(&mut self.stretch.mode, Mode::Linear, "LINEAR");
                    ui.selectable_value(&mut self.stretch.mode, Mode::Autostretch, "AUTOSTRETCH");
                });
            let mut changed = self.stretch.mode != before;
            if let (true, Some(s)) = (changed, &self.summary) {
                self.stretch.reset(&s.stats);
            }
            if toggle(ui, self.stretch.linked, "LINKED").clicked() {
                self.stretch.linked ^= true;
                changed = true;
            }
            if !narrow {
                let wide = (ui.available_width() - 130.0).max(140.0);
                changed |= self.stretch_sliders(ui, wide);
            }
            if changed {
                self.changed_at = Some(self.frame_start);
            }
            let button = ui.add_enabled(self.shown.is_some(), egui::Button::new("APPLY AS NODE"));
            if button.on_hover_text("Adds an MTF Stretch node that does what the view does (Ctrl+Shift+A)").clicked() {
                let ctx = ui.ctx().clone();
                self.run(&ctx, Cmd::ApplyView);
            }
        });
        if narrow && self.stretch_sliders(ui, ui.available_width()) {
            self.changed_at = Some(self.frame_start);
        }
    }

    /// LO and HI. True when one of them changed.
    fn stretch_sliders(&mut self, ui: &mut Ui, wide: f32) -> bool {
        let top = self.summary.as_ref().map_or(1.0, |i| i.stats.iter().fold(1.0f32, |a, s| a.max(s.max)));
        let mut changed = false;
        let defaults = self.stretch.defaults();
        ui.allocate_ui(vec2(wide, 40.0), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.spacing_mut().button_padding = vec2(4.0, 1.0);
                for (name, value) in [("LO", &mut self.stretch.lo), ("HI", &mut self.stretch.hi)] {
                    let default = defaults[(name == "HI") as usize];
                    let range = Slide { min: 0.0, max: top, default, decimals: 4, scale: Scale::Even };
                    let to = match slider(ui, egui::Id::unique(("view stretch", name)), name, *value, range) {
                        Some(Change::To(v)) => v,
                        Some(Change::Reset) => default,
                        None => continue,
                    };
                    (*value, changed) = (to, true);
                }
            });
        });
        changed
    }

    pub(super) fn graph_bar(&mut self, ui: &mut Ui) {
        let (mut to, mut shut, mut new) = (None, None, false);
        let name = |path: &[NodeId]| match path.split_last() {
            Some((id, above)) => self.doc.level(above).map_or("?", |d| &d.nodes[id].name),
            None => "MAIN",
        };
        // Each tab with its name and the way to it.
        let tabs: Vec<_> = (self.tabs.iter().map(|t| {
            let way: Vec<&str> = (0..=t.path.len()).map(|n| name(&t.path[..n])).collect();
            (t.path == self.path, name(&t.path).to_owned(), way.join(" > "))
        }))
        .collect();
        header(ui, "GRAPH", |ui| {
            // The buttons at the right keep their place.
            let all = ui.available_width();
            let room = (all - if all > 500.0 { 360.0 } else { 220.0 }).max(90.0);
            let strip = egui::ScrollArea::horizontal().id_salt("tabs").max_width(room).auto_shrink([true, true]);
            strip.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, (on, name, way)) in tabs.iter().enumerate() {
                        let tab = toggle(ui, *on, name);
                        if *on && ui.data(|d| d.get_temp(ui.scope_id().with("seen"))) != Some(way.clone()) {
                            ui.data_mut(|d| d.insert_temp(ui.scope_id().with("seen"), way.clone()));
                            tab.scroll_to_me(None);
                        }
                        let close = if i > 0 { "\nThe cross closes the tab, and the graph stays" } else { "" };
                        let tab = tab.on_hover_text(format!("{way}\nU goes up one level{close}"));
                        if tab.clicked() {
                            to = Some(i);
                        }
                        let cross = i > 0 && ui.add(egui::Button::new(quiet("×")).frame(false)).clicked();
                        if cross || tab.middle_clicked() {
                            shut = Some(i);
                        }
                        ui.add_space(4.0);
                    }
                    new = ui.button("+").on_hover_text("New graph, next to the others in MAIN").clicked();
                });
            });
            ui.with_layout(rtl(), |ui| {
                let g = &mut self.graph;
                let mid = vec2(ui.max_rect().width() * 0.5, 150.0);
                if ui.button("1:1").clicked() {
                    g.zoom_about(1.0, mid);
                }
                if toggle(ui, g.fit, "FIT").clicked() {
                    g.fit = true;
                }
                if ui.button("+").clicked() {
                    g.zoom_about((g.zoom * 10.0).round() / 10.0 + 0.1, mid);
                }
                ui.label(small(format!("{:3.0}%", g.zoom * 100.0)));
                if ui.button("−").clicked() {
                    g.zoom_about((g.zoom * 10.0).round() / 10.0 - 0.1, mid);
                }
                if ui.available_width() > 240.0 {
                    ui.spacing_mut().slider_width = 60.0;
                    let grid = egui::Slider::new(&mut self.settings.grid, 0.0..=1.0).show_value(false);
                    let grid = ui.add(grid).on_hover_text("How strong the gridlines are");
                    if grid.drag_stopped() || grid.changed() && !grid.dragged() {
                        let _ = self.settings.save(); // only a matter of looks
                    }
                    ui.label(quiet("GRID"));
                }
                if ui.available_width() > 700.0 {
                    // Right to left, so listed in reverse.
                    legend(ui, Glyph::Diamond, ANALYSIS, "DATA");
                    let sockets = [(Ty::Mask, None, "MASK"), (Ty::Image, Some(1), "MONO"), (Ty::Image, Some(3), "RGB")];
                    for (ty, channels, name) in sockets {
                        let (glyph, color) = ty.socket(channels);
                        legend(ui, glyph, color, name);
                    }
                    ui.label(RichText::new("|").color(BORDER_STRONG));
                    ui.add_space(9.0);
                    legend(ui, Glyph::Open, QUIET, "LIVE OP");
                    legend(ui, Glyph::HalfCircle, theme::MASK, "MASK");
                    legend(ui, Glyph::Diamond, ANALYSIS, "ANALYSIS");
                    legend(ui, Glyph::Square, BUFFER, "BUFFER");
                }
            });
        });
        if new {
            self.run(&ui.ctx().clone(), Cmd::NewGraph);
        } else if let Some(i) = shut {
            self.close_tab(i);
        } else if let Some(i) = to
            && self.tabs[i].path != self.path
        {
            let path = self.tabs[i].path.clone();
            // Going up, the subgraph that one was in stays selected.
            let inside = self.path.strip_prefix(path.as_slice()).and_then(|p| p.first()).copied();
            self.go(path, inside);
        }
    }
}

/// Label with its first letter underlined, DOS style.
pub(super) fn hotkey(name: &str) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat { font_id: regular(14.0), color: TEXT, ..Default::default() };
    let first = egui::TextFormat { underline: Stroke::new(1.0, TEXT), ..format.clone() };
    job.append(&name[..1], 0.0, first);
    job.append(&name[1..], 0.0, format);
    job
}

pub(super) fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(title);
    let mut open = ui.data(|d| d.get_temp(id).unwrap_or(true));
    let frame = Frame::NONE.fill(RAISED).inner_margin(Margin::symmetric(10, 4));
    let bar = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let tri =
                if open { [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)] } else { [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)] };
            let points = tri.map(|(x, y)| r.center() + vec2(x, y)).into();
            ui.painter().add(egui::Shape::convex_polygon(points, QUIET, Stroke::NONE));
            ui.add(egui::Label::new(quiet(title).extra_letter_spacing(1.0)).selectable(false));
        });
    });
    if ui.interact(bar.response.rect, id, Sense::click()).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        Frame::NONE.inner_margin(Margin::symmetric(10, 8)).show(ui, add);
    }
}

/// File tile; returns true when clicked. Thumbnail images come later.
pub(super) fn thumb(ui: &mut Ui, name: &str, current: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(72.0, 70.0), Sense::click());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let edge = if current || resp.hovered() { TEXT } else { BORDER };
    p.rect(r.with_max_y(r.top() + 48.0), 0.0, CHIP, Stroke::new(1.0, edge), StrokeKind::Inside);
    let text = r.with_min_y(r.top() + 52.0);
    if current {
        p.rect_filled(text, 0.0, TEXT);
    }
    let ink = if current { BG } else { TEXT };
    p.text(text.left_top() + vec2(2.0, 0.0), egui::Align2::LEFT_TOP, name, regular(13.0), ink);
    resp.on_hover_text(name).clicked()
}

/// A line of text over the viewer with a button that helps. True when that is pressed.
fn note(ui: &mut Ui, viewer: Rect, top: f32, button: &str, text: &str) -> bool {
    // In the middle, as wide as it was in the last frame.
    let key = egui::Id::unique(("note", button));
    let width: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(540f32).min(viewer.width());
    let at = Rect::from_min_size(pos2(viewer.center().x - width / 2.0, top), vec2(width.max(540.0), 34.0));
    let at = at.intersect(viewer);
    let layout = egui::Layout::top_down(egui::Align::Min);
    let frame = Frame::NONE.fill(PANEL).stroke(Stroke::new(1.0, BORDER)).inner_margin(Margin::symmetric(8, 4));
    let add = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            let pressed = ui.button(button).clicked();
            ui.add(egui::Label::new(small(text).color(WARN)).truncate());
            pressed
        })
        .inner
    };
    let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(layout), |ui| frame.show(ui, add)).inner;
    if (shown.response.rect.width() - width).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, shown.response.rect.width()));
        ui.ctx().request_repaint();
    }
    shown.inner
}
