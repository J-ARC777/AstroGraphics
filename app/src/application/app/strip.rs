//! The filmstrip: files next to the open one, and the subgraphs.
use super::*;
use crate::application::thumbs::{Key as Pic, Thumb, Thumbs};
use egui::Pos2;

const TILE: Vec2 = vec2(86.0, 80.0);
const PICTURE: f32 = 58.0; // height, with the name below it
const GAP: Vec2 = vec2(6.0, 8.0);
const HEADER: f32 = 28.0;
const SIDES: f32 = 10.0;
/// How long a subgraph stays as it is before its picture is made again.
const REST: f32 = 0.4;

pub(super) struct Strip {
    pub(super) thumbs: Thumbs,
    subs: HashMap<Vec<NodeId>, Sub>,
    /// The picture that the engine works on.
    asked: Option<(u64, Pic)>,
    /// Some subgraph in sight waits for its turn, or for the end of the edits.
    late: bool,
    /// A file on its way to the graph or the viewer.
    pub(super) carry: Option<PathBuf>,
    /// The file and the level that were open last, to bring the new ones into view.
    was: (PathBuf, Vec<NodeId>),
}

/// The picture of a subgraph that belongs to it now, since when that is so, and the one to show until then.
struct Sub {
    now: Pic,
    since: Instant,
    shown: Option<Pic>,
}

/// A place in the strip.
struct Tile<'a> {
    name: &'a str,
    tip: String,
    current: bool,
    badge: Option<(&'static str, Color32)>,
}

impl Strip {
    pub(super) fn new(folder: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            thumbs: Thumbs::new(folder, wake),
            subs: HashMap::new(),
            asked: None,
            late: false,
            carry: None,
            was: Default::default(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.asked.is_some() || self.late || self.thumbs.busy()
    }

    /// Subgraphs of another project can have the same numbers.
    pub(super) fn forget(&mut self) {
        self.subs.clear();
    }
}

impl App {
    /// The engine made a picture.
    pub(super) fn got_thumb(&mut self, key: u64, picture: Result<egui::ColorImage, String>) {
        if let Some((_, pic)) = self.strip.asked.take_if(|a| a.0 == key) {
            self.strip.thumbs.keep(&self.ctx, pic, picture);
        }
    }

    /// The picture a subgraph should have, when it has an image.
    fn pic_of(&self, path: &[NodeId]) -> Option<(Pic, NodeId, Option<bool>)> {
        let flat = *self.live.places.at.get(path)?;
        let seen = &self.live.seen;
        let output = seen.nodes.get(&flat)?.output()?;
        let files = sources(seen, flat);
        if !matches!(output, Ty::Image | Ty::Mask) || files.is_empty() || files.iter().any(|f| f.as_os_str().is_empty())
        {
            return None;
        }
        // A mask shows as it is.
        let linear = if output == Ty::Mask { Some(false) } else { is_linear(seen, flat, &|n| self.file_linear(n)) };
        let key = Keys::of(seen, flat) ^ linear.map_or(0, |l| 1 + l as u64);
        Some((Pic::Cooked(key, files), flat, linear))
    }

    pub(super) fn filmstrip(&mut self, ui: &mut Ui) {
        header(ui, "FILMSTRIP", |_| ());
        ui.spacing_mut().scroll =
            egui::style::ScrollStyle { bar_width: 7.0, foreground_color: true, ..egui::style::ScrollStyle::solid() };
        let area = egui::ScrollArea::vertical().id_salt("strip").auto_shrink(false);
        area.show_viewport(ui, |ui, view| self.strip_tiles(ui, view));
    }

    fn strip_tiles(&mut self, ui: &mut Ui, view: Rect) {
        let shut = [0, 1].map(|i| egui::Id::unique(("strip shut", i)));
        let open = shut.map(|id| !ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false)));
        let (top, wide) = (ui.max_rect().min, ui.available_width());
        let across = (((wide - 2.0 * SIDES + GAP.x) / (TILE.x + GAP.x)).floor() as usize).max(1);
        let tall = |n: usize| n.div_ceil(across) as f32 * (TILE.y + GAP.y);
        let subs = self.doc.find_all(&|n| n.group.is_some() || n.result.is_some());
        let files = self.folder.1.len();
        let has_folder = self.folder.0.parent().is_some();
        // FILES with a line for the folder, then SUBGRAPHS. Each has a line when it is empty.
        let files_at = HEADER + 28.0;
        let second = if open[0] { files_at + tall(files) + 6.0 } else { HEADER };
        let subs_at = second + HEADER + 8.0;
        let end = if open[1] { subs_at + tall(subs.len()).max(24.0) } else { second + HEADER };
        ui.set_height(end);
        let place = |at: f32, i: usize| {
            let (col, row) = ((i % across) as f32, (i / across) as f32);
            Rect::from_min_size(top + vec2(SIDES, at) + vec2(col, row) * (TILE + GAP), TILE)
        };
        let in_sight = |at: f32, n: usize| {
            let row = |y: f32| ((y - at) / (TILE.y + GAP.y)).floor().max(0.0) as usize;
            (row(view.min.y) * across).min(n)..((row(view.max.y) + 1) * across).min(n)
        };
        let text = |ui: &Ui, at: f32, text: &str| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.into(), regular(13.0), QUIET);
            job.wrap = egui::text::TextWrapping::truncate_at_width(wide - 2.0 * SIDES);
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(top + vec2(SIDES, at), galley, QUIET);
        };
        // What was just opened comes into view, below the header that stays.
        let show = |ui: &Ui, r: Rect| {
            let none = egui::style::ScrollAnimation::none();
            ui.scroll_to_rect_animation(r.with_min_y(r.min.y - HEADER), None, none)
        };
        let is_open = |app: &Self, p: &[NodeId]| {
            let (id, above) = p.split_last().unwrap();
            app.path.starts_with(p) || app.path == above && app.level.viewed == Some(*id)
        };
        let now = (self.folder.0.clone(), join(&self.path, self.level.viewed.unwrap_or(NodeId::MAX)));
        if files > 0
            && self.strip.was.0 != now.0
            && let Some(i) = self.folder.1.iter().position(|p| *p == now.0)
        {
            show(ui, place(files_at, i));
            self.strip.was = now.clone();
        } else if self.strip.was.1 != now.1 {
            if let Some(i) = subs.iter().rposition(|p| is_open(self, p)).filter(|_| open[1]) {
                show(ui, place(subs_at, i));
            }
            self.strip.was.1 = now.1.clone();
        }
        let mut wanted = vec![];
        self.strip.late = false;
        let (mut pick, mut load) = (None, None);
        if open[0] {
            let dir = self.folder.0.parent().map(|d| d.display().to_string());
            text(ui, HEADER + 6.0, dir.as_deref().filter(|_| has_folder).unwrap_or("No folder open"));
            for i in in_sight(files_at, files) {
                let path = self.folder.1[i].clone();
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let pic = Pic::File(path.clone());
                let tile = Tile {
                    name: &name,
                    tip: format!("{name}\nClick opens it. Drag it to the graph to add it there"),
                    current: path == self.folder.0,
                    badge: None,
                };
                let resp = self.tile(ui, place(files_at, i), ("file", i), tile, Some(&pic), &mut wanted);
                if resp.clicked() {
                    load = Some(path.clone());
                }
                // A window of its own cannot hand things over.
                if resp.drag_started() && ui.ctx().viewport_id() == ViewportId::ROOT {
                    self.strip.carry = Some(path);
                }
            }
        }
        if open[1] {
            if subs.is_empty() {
                text(ui, subs_at, "None yet");
            }
            for i in in_sight(subs_at, subs.len()) {
                let path = &subs[i];
                let (id, above) = path.split_last().unwrap();
                let n = self.doc.level(above).unwrap().nodes[id].clone();
                let names = (1..path.len())
                    .filter_map(|k| Some(self.doc.level(&path[..k - 1])?.nodes.get(&path[k - 1])?.name.as_str()));
                let way: Vec<&str> = names.chain([n.name.as_str()]).collect();
                let badge = match n.is_merged() {
                    _ if self.live.stale.contains(path) => Some(("STALE", WARN)),
                    true => Some(("BAKED", BUFFER)),
                    _ => None,
                };
                let tile = Tile {
                    name: &n.name,
                    tip: format!("{}\n{}\nClick views it. Double-click opens it", way.join(" > "), n.summary()),
                    current: is_open(self, path),
                    badge,
                };
                let pic = self.sub_pic(path, &mut wanted);
                let resp = self.tile(ui, place(subs_at, i), ("sub", i), tile, pic.as_ref(), &mut vec![]);
                // Quick clicks elsewhere just before count as well.
                if (resp.double_clicked() || resp.triple_clicked()) && n.group.is_some() {
                    pick = Some((path.clone(), true));
                } else if resp.clicked() {
                    pick = Some((path.clone(), false));
                }
            }
        }
        if !self.args.bench {
            self.strip.thumbs.want(wanted);
        }
        // The headers stay at the top, and the second one pushes the first one away.
        let first = view.min.y.min(second - HEADER).max(0.0);
        for (i, (title, at)) in [("FILES", first), ("SUBGRAPHS", second.max(view.min.y))].into_iter().enumerate() {
            let r = Rect::from_min_size(top + vec2(0.0, at), vec2(wide, HEADER));
            let resp = ui.interact(r, shut[i].with("bar"), Sense::click());
            let p = ui.painter();
            p.rect_filled(r, 0.0, RAISED);
            let c = pos2(r.left() + 15.0, r.center().y);
            let tri =
                if open[i] { [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)] } else { [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)] };
            let points = tri.map(|(x, y)| c + vec2(x, y)).into();
            p.add(egui::Shape::convex_polygon(points, QUIET, Stroke::NONE));
            p.text(pos2(r.left() + 26.0, c.y), egui::Align2::LEFT_CENTER, title, regular(13.0), QUIET);
            if resp.clicked() {
                ui.data_mut(|d| d.insert_temp(shut[i], open[i]));
            }
        }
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
        if let Some(p) = load.filter(|p| !self.show_file(ui.ctx(), p)) {
            self.open(ui.ctx(), None, p);
        }
    }

    /// The picture to show for a subgraph now. Asks for a newer one once the graph rests.
    fn sub_pic(&mut self, path: &[NodeId], wanted: &mut Vec<Pic>) -> Option<Pic> {
        let (pic, flat, linear) = self.pic_of(path)?;
        let sub = self.strip.subs.entry(path.to_vec()).or_insert_with(|| Sub {
            now: pic.clone(),
            since: Instant::now(),
            shown: None,
        });
        if sub.now != pic {
            (sub.now, sub.since) = (pic.clone(), Instant::now());
        }
        let rest = REST - sub.since.elapsed().as_secs_f32();
        match self.strip.thumbs.get(&pic) {
            Some(Thumb::Missing) if rest > 0.0 => {
                self.strip.late = true;
                self.ctx.request_repaint_after_secs(rest);
            }
            Some(Thumb::Missing) => {
                self.strip.late = !self.args.bench;
                // One at a time, and after the image that somebody waits for.
                if self.strip.asked.is_none() && self.waiting.is_none() && !self.args.bench {
                    let Pic::Cooked(key, _) = pic else { unreachable!() };
                    self.engine.thumb(self.live.seen.clone(), flat, key, linear);
                    self.strip.asked = Some((key, pic));
                }
            }
            Some(_) => sub.shown = Some(pic),
            None => wanted.push(pic),
        }
        sub.shown.clone()
    }

    fn tile(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        id: (&str, usize),
        tile: Tile,
        pic: Option<&Pic>,
        wanted: &mut Vec<Pic>,
    ) -> egui::Response {
        let resp = ui.interact(r, ui.scope_id().with(id), Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(r.expand(1.0).intersect(ui.clip_rect()));
        let frame = r.with_max_y(r.top() + PICTURE);
        let edge = if tile.current || resp.hovered() { TEXT } else { BORDER };
        p.rect_filled(frame, 0.0, CHIP);
        let mut tip = tile.tip;
        let middle = |text: &str, ink| {
            p.text(frame.center(), egui::Align2::CENTER_CENTER, text, regular(12.0), ink);
        };
        match pic.map(|pic| (pic, self.strip.thumbs.get(pic))) {
            Some((_, Some(Thumb::Ready(t)))) => paint_picture(&p, t, frame.shrink(1.0), Color32::WHITE),
            Some((_, Some(Thumb::Bad(e)))) => {
                middle(
                    if id.0 == "sub" { "NO IMAGE" } else { "CANNOT READ" },
                    if id.0 == "sub" { QUIET } else { ERROR },
                );
                tip = format!("{tip}\n{e}");
            }
            Some((pic, None)) => {
                middle("…", QUIET);
                wanted.push(pic.clone());
            }
            _ => middle("…", QUIET),
        }
        let line = if tile.current { 2.0 } else { 1.0 };
        p.rect_stroke(frame, 0.0, Stroke::new(line, edge), StrokeKind::Inside);
        if let Some((text, fill)) = tile.badge {
            let text = p.layout_no_wrap(text.into(), semibold(11.0), BG);
            let back = Rect::from_min_size(frame.min + vec2(3.0, 3.0), text.size() + vec2(6.0, 0.0));
            p.rect_filled(back, 1.0, fill);
            p.galley(back.min + vec2(3.0, 0.0), text, BG);
        }
        let name = r.with_min_y(frame.bottom() + 3.0);
        let ink = if tile.current { BG } else { TEXT };
        if tile.current {
            p.rect_filled(name, 0.0, TEXT);
        }
        let mut job = egui::text::LayoutJob::simple_singleline(tile.name.into(), regular(12.0), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(name.width() - 4.0);
        let galley = p.layout_job(job);
        p.galley(name.min + vec2(2.0, (name.height() - galley.size().y) / 2.0), galley, ink);
        resp.on_hover_text(tip)
    }

    /// Moves a file from the filmstrip along with the mouse, and drops it.
    pub(super) fn carry(&mut self, ctx: &egui::Context) {
        self.graph.mark = None;
        let Some(path) = self.strip.carry.clone() else { return };
        let Some(at) = ctx.pointer_latest_pos() else { return };
        let on_graph = self.graph_rect.contains(at);
        let read = |id: &NodeId| self.level.nodes.get(id).is_some_and(|n| n.kind.reads());
        let node = self.graph.node_under(self.graph_rect, at).filter(|_| on_graph).filter(read);
        if !ctx.input(|i| i.pointer.any_down()) {
            self.strip.carry = None;
            self.history.end_gesture();
            if let Some(id) = node {
                self.open(ctx, Some(join(&self.path, id)), path);
            } else if on_graph {
                let pos: Pos2 = self.graph.under(self.graph_rect, at) - vec2(150.0, 41.0);
                self.graph.fit = false; // keep the view still around the mouse
                self.run_edits(ctx, vec![Edit::Import(path, Some(pos))]);
            } else if self.image_rect.contains(at) {
                self.open(ctx, None, path);
            }
            return;
        }
        self.graph.mark = node;
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("carry")));
        let r = Rect::from_min_size(at + vec2(10.0, 10.0), vec2(TILE.x, PICTURE));
        p.rect_filled(r, 0.0, CHIP.gamma_multiply(0.6));
        if let Some(Thumb::Ready(t)) = self.strip.thumbs.get(&Pic::File(path)) {
            paint_picture(&p, t, r.shrink(1.0), Color32::from_white_alpha(150));
        }
        let drops = on_graph || self.image_rect.contains(at);
        p.rect_stroke(r, 0.0, Stroke::new(1.0, if drops { FOCUS } else { BORDER }), StrokeKind::Inside);
        ctx.set_cursor_icon(if drops { egui::CursorIcon::Grabbing } else { egui::CursorIcon::NoDrop });
        ctx.request_repaint();
    }
}

/// As large as fits, in its own shape.
fn paint_picture(p: &egui::Painter, t: &egui::TextureHandle, room: Rect, tint: Color32) {
    let size = t.resolution_vec2();
    let scale = (room.width() / size.x).min(room.height() / size.y);
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    p.image(t.id(), Rect::from_center_size(room.center(), size * scale), uv, tint);
}
