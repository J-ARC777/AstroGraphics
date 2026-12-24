//! The bars and panels around the viewer and the graph.
use super::*;
use crate::application::engine::starnet;
use crate::application::graph::doc::bits;
use crate::application::params::Scale;
use crate::application::ui::slider::{Bar, Change, Slide, slider};

pub(super) fn rtl() -> egui::Layout {
    egui::Layout::right_to_left(egui::Align::Center)
}

// Panels.
/// A console narrower than this has a row of its own for what runs.
const NARROW: f32 = 640.0;

impl App {
    pub(super) fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            for (name, items) in MENUS {
                ui.menu_button(name, |ui| {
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
                        if key == crate::application::menus::HEADER {
                            ui.label(quiet(label).small());
                            continue;
                        }
                        if label == RECENT {
                            self.recent_menu(ui);
                            continue;
                        }
                        if label == RECIPES {
                            self.recipes_menu(ui);
                            continue;
                        }
                        let on = match cmd {
                            Some(Cmd::Preferences) if self.prefs => Some(true),
                            Some(Cmd::PreviewSelected) => Some(self.settings.preview_selected),
                            Some(Cmd::Filmstrip) => Some(self.show[0]),
                            Some(Cmd::Properties) => Some(self.show[1]),
                            Some(Cmd::Console) => Some(self.show[2]),
                            Some(Cmd::Scopes) => Some(self.show[3]),
                            Some(Cmd::Statistics) => Some(self.show[4]),
                            Some(Cmd::Pin) => Some(self.pin.is_some()),
                            Some(Cmd::MaskOverlay) => Some(self.overlay),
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
                        // The keys the user gave it, unless the app reads that key in its own way.
                        let key = match cmd {
                            Some(c) if crate::application::keys::fixed(c).is_none() => self.settings.keys.text(c),
                            _ => key.to_string(),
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
                                | Cmd::Copy
                                | Cmd::Cut
                                | Cmd::Swap
                                | Cmd::Duplicate
                                | Cmd::Merge
                                | Cmd::Subgraph
                                | Cmd::SaveRecipe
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

    fn recent_menu(&mut self, ui: &mut Ui) {
        let mut open = None;
        ui.add_enabled_ui(!self.settings.recent.is_empty(), |ui| {
            ui.menu_button(RECENT, |ui| {
                for p in &self.settings.recent {
                    let name = p.file_stem().unwrap_or_default().to_string_lossy();
                    if ui.button(name).on_hover_text(p.display().to_string()).clicked() {
                        open = Some(p.clone());
                    }
                }
            });
        });
        if let Some(path) = open {
            ui.close();
            self.open_any(&ui.ctx().clone(), path);
        }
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
            // One frame more, so that it says IDLE after the last one. A later frame would take the place of one that
            // is asked for already.
            if self.clock.fps().is_some() && !ui.ctx().has_requested_repaint() {
                ui.ctx().request_repaint_after_secs(0.15);
            }
            let ms = self.latency.recent().map_or("– ms".into(), |m| format!("{m:.1} ms"));
            ui.label(small(format!("{fps} · SLIDER {ms}"))).on_hover_text(
                "Frame rate while drawing, and the median time from a slider move to the finished GPU frame that shows it.\n\
                 Display scan-out is not included.",
            );
            let jobs = self.status.jobs[0].is_some() as usize + self.status.queue.len();
            ui.label(quiet(format!("JOBS {jobs}")).color(if jobs > 0 { FOCUS } else { QUIET }));
            ui.with_layout(rtl(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let hints = [
                    (Cmd::Statistics, "STATISTICS"),
                    (Cmd::Console, "CONSOLE"),
                    (Cmd::Properties, "PROPERTIES"),
                    (Cmd::Fit, "FIT"),
                    (Cmd::Undo, "UNDO"),
                    (Cmd::Open, "OPEN"),
                ];
                for (cmd, what) in hints {
                    let key = self.settings.keys.text(cmd).to_uppercase();
                    if key.is_empty() {
                        continue;
                    }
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
            let narrow = ui.available_width() < NARROW;
            // Short cooks come and go with every slider move; showing them would only flicker.
            let long = |j: &&crate::application::engine::Job| j.verb != "cook" || j.started.elapsed().as_millis() > 250;
            let job = self.status.jobs.iter().rev().flatten().find(long);
            if !narrow || job.is_none() {
                ui.label(small("PROCESS").extra_letter_spacing(1.0));
            }
            let Some(job) = job else {
                ui.label(quiet("IDLE"));
                return;
            };
            let f = job.progress;
            let place = self.live.places.place.get(&job.node).and_then(|p| p.split_last());
            let node = place.and_then(|(id, above)| self.doc.level(above)?.nodes.get(id));
            let name = node.map_or("", |n| &n.name);
            let part = self.status.sweep.filter(|s| s.0 == job.node);
            let part = part.map_or(String::new(), |(_, done, count)| format!(" · IMAGE {} OF {count}", done + 1));
            if narrow {
                ui.with_layout(rtl(), |ui| {
                    if ui.button("CANCEL").clicked() {
                        self.engine.cancel();
                    }
                    ui.label(small(format!("{:3.0}%", f * 100.0)));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        cut(ui, 0.0, small(format!("{} {name}{part}", job.verb)).color(FOCUS));
                    });
                });
                return;
            }
            ui.label(small(format!("{} {name}{part} · RUNNING", job.verb)).color(FOCUS));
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

    /// Long lines wrap, and never make the panel wider.
    pub(super) fn console(&mut self, ui: &mut Ui) {
        fixed(ui, |ui| self.console_in(ui));
    }

    fn console_in(&mut self, ui: &mut Ui) {
        let narrow = ui.available_width() < NARROW;
        header(ui, "CONSOLE", |ui| {
            if !narrow {
                ui.add_space(10.0);
                self.process(ui);
            }
        });
        let row = Frame::NONE.inner_margin(Margin::symmetric(10, 2));
        Panel::bottom("prompt").frame(row).show(ui, |ui| self.prompt(ui));
        if narrow {
            // No room for it in the header.
            Panel::bottom("running").exact_size(28.0).frame(row).show(ui, |ui| {
                ui.horizontal_centered(|ui| self.process(ui));
            });
        }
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
                    // Room between what ran and what is typed.
                    ui.add_space(28.0);
                    if std::mem::take(&mut self.log_grew) {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                },
            );
        });
    }

    pub(super) fn prompt(&mut self, ui: &mut Ui) {
        let id = prompt_id();
        let ctx = ui.ctx().clone();
        let key = self.settings.keys.text(Cmd::CommandLine);
        let does = if ctx.memory(|m| m.has_focus(id)) { "closes the console" } else { "comes here" };
        let hint = match key.as_str() {
            "" => "Type a command, or help.".to_owned(),
            _ if ui.available_width() < NARROW => "Type a command, or help.".to_owned(),
            key => format!("Type a command, or help. The {key} key {does}."),
        };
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

    /// Only the user makes the panel wider or narrower, never what is in it.
    pub(super) fn properties(&mut self, ui: &mut Ui) {
        fixed(ui, |ui| self.properties_of(ui));
    }

    fn properties_of(&mut self, ui: &mut Ui) {
        header(ui, "PROPERTIES", |_| ());
        let (mut edits, mut ask, mut enter, mut turn) = (vec![], None, None, None);
        let mut view = None;
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            let Some((id, node)) = self.graph.selected.and_then(|i| Some((i, self.level.nodes.get(&i)?))) else {
                ui.label(quiet("Select a node"));
                return;
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    cut(ui, 26.0, RichText::new(&node.name).font(semibold(17.0))).on_hover_text(&node.name);
                    if node.group.is_none() && !node.is_merged() {
                        crate::application::help::mark(ui, node.kind);
                    }
                });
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
            let inside = self.doc.group_at(&self.path);
            let inside = inside.filter(|_| node.output().is_some() && node.kind != Kind::Output);
            let output = |ui: &mut Ui, edits: &mut Vec<Edit>| {
                let Some(g) = inside else { return };
                let tip = "This node's output is the subgraph's. Click again to follow the last node of the stack.";
                if toggle(ui, g.end() == id, "SUBGRAPH OUTPUT").on_hover_text(tip).clicked() {
                    edits.push(Edit::Output(id));
                }
            };
            let one_row = ui.available_width() > 400.0;
            ui.horizontal(|ui| {
                let flags = [
                    (
                        self.level.viewed == Some(id),
                        "VIEW",
                        Edit::View(id),
                        !node.is_data() && node.kind != Kind::Frame,
                    ),
                    (node.bypass, "BYPASS", Edit::Bypass(id), node.can_bypass()),
                ];
                for (on, label, edit, possible) in flags {
                    if ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner.clicked() {
                        match edit {
                            Edit::View(id) => view = Some(id),
                            e => edits.push(e),
                        }
                    }
                }
                if one_row {
                    output(ui, &mut edits);
                }
            });
            if !one_row {
                output(ui, &mut edits);
            }
            if node.frozen.is_some() && node.group.is_none() {
                ui.label(quiet("Frozen: changes here and upstream wait until you unfreeze it."));
            }
            if let Some(f) = node.frozen.as_ref().filter(|_| node.group.is_some()) {
                let path = f.file().map(|p| p.display().to_string());
                let text = match &path {
                    Some(p) => format!("Finished pixels, 32F: {p}"),
                    None if self.status.queue.contains(&self.flat_id(id)) => "Writing the pixels…".into(),
                    None => "No file. It is cooked from what it holds.".into(),
                };
                ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
            }
            let first = node.inputs.first().copied().flatten().map(|i| self.flat_id(i));
            if node.kind.spec().only_color && first.and_then(|i| self.channels.get(&i)) == Some(&1) {
                ui.label(small(crate::application::ui::graph_view::NO_COLORS).color(WARN));
            }
            let to = ["8", "16", "32F"].get(node.choice(0)).filter(|_| node.kind == Kind::BitDepth);
            let from = first.and_then(|i| self.depths.get(&i)).copied();
            if let (Some(to), Some(from)) = (to, from.filter(|d| to.is_some_and(|t| bits(d) < bits(t)))) {
                ui.add(egui::Label::new(small(more_bits(from, to)).color(WARN)).wrap());
            }
            ask = props::params(ui, &self.level, id, self.behind.as_ref(), &self.looks, &mut edits);
            if node.kind == Kind::Write && self.sweep_button(ui, id) {
                ask = Some(Ask::ExportAll(id));
            }
            self.about_file(ui, id, node);
            if node.kind == Kind::Sequence {
                turn = self.about_sequence(ui, id);
            }
            let key = matches!(node.kind, Kind::Background | Kind::Resample)
                .then(|| Keys::of(&self.live.seen, self.flat_id(id)));
            key.and_then(|k| self.engine.fit(k)).into_iter().for_each(|n| _ = ui.label(quiet(n)));
            // A baked node is an image. All it offers is the way back, and an update when it is out of date.
            if node.group.is_some() && node.is_merged() {
                ui.horizontal_wrapped(|ui| {
                    if self.live.stale.contains(&path) && ui.button("UPDATE").clicked() {
                        edits.push(Edit::Rerun(id));
                    }
                    let tip = "Brings back the nodes that it was made from.";
                    if ui.button("UNPACK INTO GRAPH").on_hover_text(tip).clicked() {
                        edits.push(Edit::Unpack(id));
                    }
                });
            }
            if let Some(g) = node.group.as_ref().filter(|_| !node.is_merged()) {
                ui.label(quiet(format!("CONTENTS · {}", node.summary())));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut inner: Vec<_> = g.doc.nodes.values().collect();
                    inner.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
                    inner.iter().for_each(|n| _ = cut(ui, 0.0, small(&n.name)));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("OPEN").on_hover_text(self.with_key("Shows the graph inside", Cmd::Into)).clicked() {
                        enter = Some(id);
                    }
                    for (label, edit) in [("BAKE", Edit::Freeze(id)), ("UNPACK INTO GRAPH", Edit::Unpack(id))] {
                        if ui.button(label).clicked() {
                            edits.push(edit);
                        }
                    }
                });
            }
            if node.kind == Kind::StarNet {
                let waiting = self.status.queue.contains(&self.flat_id(id));
                ui.horizontal_wrapped(|ui| {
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
                let found = self.starnet.as_ref();
                match found {
                    Some(p) => {
                        let version = p.version.as_ref().map_or(String::new(), |v| format!("StarNet2 {v} · "));
                        let text = format!("{version}{}", p.path.display());
                        ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
                    }
                    None if self.starnet_sought => {
                        let text = "NO STARNET: the StarNet2 command-line program was not found. Install it from its \
                                    site, or choose the program if you have it. The GUI version does not work here.";
                        ui.label(small(text).color(WARN));
                    }
                    None => _ = ui.label(quiet("Looking for StarNet2…")),
                }
                ui.horizontal_wrapped(|ui| {
                    if found.is_none() && ui.button("GET STARNET2").on_hover_text(starnet::SITE).clicked() {
                        starnet::show(starnet::SITE.as_ref());
                    }
                    let license = found.and_then(|p| p.license.as_ref());
                    if let Some(l) = license
                        && ui.button("STARNET2 LICENSE").on_hover_text(l.display().to_string()).clicked()
                    {
                        starnet::show(l.as_os_str());
                    }
                });
                if found.is_some_and(|p| !p.float) {
                    let text = "16-BIT ROUND TRIP: 32F → 16 → 32F. This version of StarNet takes no 32-bit files. \
                                StarNet2 2.6.2 does.";
                    ui.add(egui::Label::new(small(text).color(WARN)).wrap());
                }
                ui.label(quiet(
                    "StarNet2 removes the stars, as a program of its own under its own license: astrophotography only. \
                     You agree to that by using it. It needs at least 512 x 512 pixels. Mix, mask and output change \
                     without a new run.",
                ));
            }
            // The scopes panel shows it larger.
            if !self.show[3] {
                ui.separator();
                ui.label(quiet("SCOPE · HISTOGRAM OF THE VIEWED NODE (DATA, LOG)"));
                props::histogram(ui, self.summary.as_ref().map(|s| &s.histogram));
            }
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(10).show(ui, body));
        let ctx = ui.ctx().clone();
        self.run_edits(&ctx, edits);
        if let Some((ids, to)) = turn {
            self.show_image(&ctx, &ids, to);
        }
        if let Some(id) = view {
            self.toggle_view(id);
        }
        if let Some(id) = enter {
            self.enter(id);
        }
        match ask {
            Some(Ask::Open(id)) if self.level.nodes.get(&id).is_some_and(|n| n.kind == Kind::Lut) => {
                self.pick_file(&ctx, Pick::Lut(join(&self.path, id)))
            }
            Some(Ask::Open(id)) => self.pick_file(&ctx, Pick::Open(Some(join(&self.path, id)))),
            Some(Ask::Folder(id)) => {
                self.pick_file(&ctx, Pick::Folder { node: join(&self.path, id), then: Then::Nothing })
            }
            Some(Ask::Export(id)) => self.export(&ctx, join(&self.path, id)),
            Some(Ask::ExportAll(id)) => self.export_all(&ctx, id),
            Some(Ask::Run(id)) => self.run_starnet(&ctx, id),
            Some(Ask::SaveLook(id, name)) => self.save_look(id, &name),
            Some(Ask::RemoveLook(id, name)) => self.remove_look(id, &name),
            Some(Ask::Program) => self.pick_file(&ctx, Pick::StarNet(None)),
            None => {}
        }
    }

    pub(super) fn viewer_bar(&mut self, ui: &mut Ui) {
        header(ui, "VIEWER", |ui| {
            let out = self.subject_path().and_then(|p| Some(self.name_of(&p)?.to_owned())).unwrap_or("none".into());
            let tip = "The viewer stays on this node, whatever you select, add or open. V on a node takes it off.";
            if toggle(ui, self.pin.is_some(), "PIN").on_hover_text(self.with_key(tip, Cmd::Pin)).clicked() {
                self.run(&ui.ctx().clone(), Cmd::Pin);
            }
            // The buttons on the right come first when there is little room.
            let buttons = if matches!(self.layout.compare, Compare::Wipe | Compare::Halves) { 860.0 } else { 740.0 };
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
                        (">", Cmd::StepForward, "Reference one node closer"),
                        ("<", Cmd::StepBack, "Reference one node back"),
                    ] {
                        if ui.button(label).on_hover_text(self.with_key(tip, cmd)).clicked() {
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
                        "Shows the viewed node inside a region, over its input",
                    ),
                    (
                        ab,
                        ab || comparable,
                        "A/B",
                        Compare::Wipe,
                        "Compares the viewed node with the one that has the REF flag",
                    ),
                ] {
                    let button = ui.add_enabled_ui(possible, |ui| toggle(ui, on, label)).inner;
                    if button.on_hover_text(self.with_key(tip, Cmd::Compare(cmd))).clicked() {
                        self.run(&ctx, Cmd::Compare(if on { compare } else { cmd }));
                    }
                }
                let tip = "Lays the mask of the selected or the viewed node over the image";
                if toggle(ui, self.overlay, "MASK").on_hover_text(self.with_key(tip, Cmd::MaskOverlay)).clicked() {
                    self.run(&ctx, Cmd::MaskOverlay);
                }
                let label = if ui.available_width() > 190.0 { "PREVIEW SELECTED" } else { "SEL" };
                let tip =
                    "Preview Selected: a node that you select is viewed at once. Without it only V changes the view.";
                if toggle(ui, self.settings.preview_selected, label).on_hover_text(tip).clicked() {
                    self.run(&ctx, Cmd::PreviewSelected);
                }
            });
        });
    }

    /// The selected or the viewed node, when all it does is smaller than a pixel of the screen, and how large
    /// the image is shown.
    pub(super) fn too_small(&self) -> Option<(NodeId, f32)> {
        let (viewed, zoom) = (self.shown_here()?, self.view.zoom);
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
        if let (true, Some(Some(f))) = (node.kind.reads(), self.files.get(node.path())) {
            let colors = if f.channels == 1 { "MONO" } else { "RGB" };
            ui.label(quiet(format!("{colors} · {} · {} × {}", f.depth, f.size[0], f.size[1])));
            if node.choice(1) == 0 {
                ui.label(quiet(match f.linear() {
                    _ if image_io::is_raw(node.path()) => "Linear, with the camera's white balance",
                    Some(true) => "Looks linear: it is nearly black",
                    Some(false) => "Looks normalized: it is bright enough",
                    None => "Cannot tell whether it is linear",
                }));
            }
            self.about_image(ui, id, node.path());
        }
        if node.kind == Kind::Write {
            let Some(path) = target(&self.live.flat, id) else {
                ui.label(quiet("EXPORT asks for a folder first"));
                return;
            };
            ui.add(egui::Label::new(small(format!("Writes {}", path.display()))).wrap());
            ui.label(quiet("If there is such a file, the new one gets a number."));
        }
        if node.kind == Kind::Reel {
            let names = crate::application::reel::names(node, &self.steps(&join(&self.path, id)));
            if names.is_empty() {
                ui.label(quiet("Wire the steps to show into it, in their order."));
            } else {
                ui.label(small(format!("Writes {} image{}", names.len(), if names.len() == 1 { "" } else { "s" })));
                names.iter().for_each(|n| _ = ui.add(egui::Label::new(quiet(n)).truncate()));
                ui.label(quiet("If there are such files, the new ones get a number."));
            }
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

    /// The metadata of a file, folded away.
    fn about_image(&self, ui: &mut Ui, id: NodeId, path: &std::path::Path) {
        let said = self.said.get(path).map_or(&[][..], |s| &s[..]);
        if said.is_empty() {
            ui.label(quiet("No metadata"));
            return;
        }
        let title = quiet(format!("METADATA · {}", said.len()));
        egui::CollapsingHeader::new(title).id_salt(("metadata", id)).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                ui.spacing_mut().item_spacing.y = 3.0;
                for (name, value) in said {
                    ui.horizontal(|ui| {
                        ui.label(small(format!("{name:<9}")).color(QUIET));
                        ui.add(egui::Label::new(small(value)).truncate()).on_hover_text(value);
                    });
                }
            });
        });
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
        let linear = self.target().and_then(|(id, _)| is_linear(&self.live.seen, id, &|n| self.file_linear(n)));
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
            if !narrow {
                let wide = (ui.available_width() - 130.0).max(140.0);
                changed |= self.stretch_sliders(ui, wide);
            }
            if changed {
                self.changed_at = Some(self.frame_start);
            }
            let button = ui.add_enabled(
                self.shown.is_some(),
                egui::Button::new(if room > 340.0 { "APPLY AS NODE" } else { "APPLY" }),
            );
            if button
                .on_hover_text(self.with_key("Adds an MTF Stretch node that does what the view does", Cmd::ApplyView))
                .clicked()
            {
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
        let mut changed = false;
        let [lo, _, hi] = self.stretch.defaults();
        ui.allocate_ui(vec2(wide, 40.0), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.spacing_mut().button_padding = vec2(4.0, 1.0);
                // Black is nearly always close to 0, so its slider has most of its room there.
                let both =
                    [("LO", &mut self.stretch.lo, lo, Scale::Dark), ("HI", &mut self.stretch.hi, hi, Scale::Even)];
                for (name, value, default, scale) in both {
                    let range = Slide { min: 0.0, max: 1.0, default, decimals: 4, scale, bar: Bar::None, tip: "" };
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
            let room = (all - if all > 500.0 { 390.0 } else { 262.0 }).max(90.0);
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
                });
            });
            // Always in reach, however many tabs there are.
            new = ui.button("+").on_hover_text("New graph, next to the others in MAIN").clicked();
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
                if ui.available_width() > 280.0 {
                    ui.spacing_mut().slider_width = 60.0;
                    let grid = egui::Slider::new(&mut self.settings.grid, 0.0..=100.0).step_by(1.0).fixed_decimals(0);
                    let grid = ui.add(grid).on_hover_text(
                        "How strong the grid is, from 0 to 100. Nodes snap to it; hold Alt to move them freely.",
                    );
                    if grid.drag_stopped() || grid.changed() && !grid.dragged() {
                        let _ = self.settings.save(); // only a matter of looks
                    }
                    ui.label(quiet("GRID"));
                }
                if ui.available_width() > 775.0 {
                    // Right to left, so listed in reverse.
                    ui.add_space(9.0);
                    ui.label(RichText::new("|").color(BORDER_STRONG));
                    ui.add_space(9.0);
                    let (glyph, color) = Ty::Points.socket(None);
                    legend(ui, glyph, color, "STARS");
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

/// What Bit Depth says when it gives more bits than it gets.
fn more_bits(from: &str, to: &str) -> String {
    let [from, to] = [from, to].map(|d| d.trim_end_matches('F'));
    format!(
        "The input has {from} bits. Converting to {to} gives room for more steps, not more detail: the image keeps \
         the {from}-bit steps it has. This node is for turning deep images into files of fewer bits."
    )
}
