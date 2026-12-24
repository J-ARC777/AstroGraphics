//! Runs without a user: measurements, screenshots and played scripts.
use super::*;

impl App {
    pub(super) fn run_bench(&mut self, ctx: &egui::Context, dt: Option<f32>, cpu: Option<f32>) {
        let Some(bench) = &mut self.bench else { return };
        let step = bench.step(ctx, self.shown.is_some() && self.status.jobs[0].is_none(), &self.latency, dt, cpu);
        if let Some((v, at)) = step.slider {
            self.stretch.lo = v * 0.01;
            self.changed_at = Some(at);
        }
        if let Some((v, at)) = step.param {
            self.frame_start = at;
            self.edit(Edit::Set { id: 1, param: 0, value: Value::Float(v) });
        }
        if let Some(t) = step.motion {
            self.stretch.lo = 0.005 + 0.005 * (t * 3.0).sin();
            self.view.fit = false;
            self.view.zoom = 0.45 + 0.3 * (t * 0.9).sin();
            self.view.center = vec2((t * 1.3).sin() * 500.0, (t * 1.7).cos() * 300.0);
            self.graph.fit = false;
            self.graph.zoom = 0.42 + 0.14 * (t * 0.8).sin(); // keeps most of the 50 nodes on screen
            self.graph.pan = vec2(-60.0 + 60.0 * (t * 1.1).sin(), -80.0 + 80.0 * (t * 1.9).cos());
        }
        if let Some(report) = step.report {
            let info = self.gpu.adapter.get_info();
            let px = ctx.content_rect().size() * ctx.pixels_per_point();
            let text = format!(
                "{} · {:?} · {}x{} px · vsync {} · {} nodes\n{report}",
                info.name,
                info.backend,
                px.x,
                px.y,
                self.args.vsync,
                self.doc.nodes.len()
            );
            match &self.args.report {
                Some(p) => std::fs::write(p, text).expect("could not write the report"),
                None => println!("{text}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// `--screenshot out.tif`: saves one frame once the image is in, then quits.
    pub(super) fn run_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.args.screenshot.clone() else { return };
        match self.args.graph_zoom {
            Some(z) => (self.graph.zoom, self.graph.fit) = (z, false),
            None => self.graph.fit = true, // show all nodes
        }
        ctx.request_repaint();
        if self.args.file.is_none() || !self.restretch && self.status.jobs[0].is_none() {
            self.frames_shown += 1;
        }
        if self.frames_shown != 20 {
            return;
        }
        save_screen(ctx, path, true);
    }

    /// `--play script`: see the module.
    pub(super) fn run_play(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(play) = &mut self.play else { return };
        if let Some(mouse) = play.counted() {
            raw.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone));
            raw.focused = true;
            if let Some(p) = mouse {
                raw.events.push(egui::Event::PointerMoved(p));
                ctx.request_repaint();
            }
            self.idle_at = Instant::now();
            return;
        }
        ctx.request_repaint();
        // The real mouse must not disturb the script.
        raw.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone));
        raw.focused = true;
        let jobs = self.status.jobs.iter().flatten().count() + self.status.queue.len();
        let idle = self.waiting.is_none() && !self.strip.busy() && !self.plotting && self.busy == 0 && jobs == 0;
        if idle {
            self.idle_at = Instant::now();
        } else if self.idle_at.elapsed().as_secs() >= 30 {
            let jobs: Vec<_> = self.status.jobs.iter().flatten().map(|j| (j.verb, j.node, j.progress)).collect();
            eprintln!("stuck: view {:?}, busy {}, jobs {jobs:?}", self.waiting, self.busy);
            eprintln!("queue {:?}, asked {:?}, viewed {:?}", self.status.queue, self.asked.is_some(), self.doc.viewed);
            std::process::exit(3);
        }
        match play.next(idle) {
            Ok(Some(Act::Input(events))) => raw.events.extend(events),
            Ok(Some(Act::Shot(path))) => {
                self.pop_shot = self.args.windows.then(|| path.clone());
                save_screen(ctx, path, false);
            }
            Ok(Some(Act::Count(seconds, near))) => {
                play.count(seconds, near);
                // Nothing else may wake the app.
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs_f32(seconds + 0.05));
                    ctx.request_repaint();
                });
            }
            Ok(Some(Act::Size(s))) => {
                // Scripts count the window in points of the design, whatever the interface size.
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(s / ctx.zoom_factor()));
            }
            Ok(Some(Act::Restart)) => self.start_over(ctx),
            Ok(_) => {}
            Err(()) if self.args.play.is_empty() => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(()) => {
                let size = self.args.size.unwrap_or([1280.0, 800.0]);
                self.play = Some(Play::load(&self.args.play.remove(0)).afresh(size.into()));
            }
        }
    }

    /// Puts everything a script can change back as it was at the start, in the same window.
    pub(super) fn start_over(&mut self, ctx: &egui::Context) {
        // Not all of egui's memory: the theme is in there too.
        ctx.memory_mut(|m| (m.stop_text_input(), m.data.clear(), m.reset_areas()));
        egui::Popup::close_all(ctx);
        (self.asking, self.after_save, self.waiting) = (None, None, None);
        (self.cli, self.layout, self.split, self.layouts) =
            (Cli::default(), Layout::default(), Compare::Wipe, [None; 2]);
        (self.overlay, self.scopes) = (false, Default::default());
        (self.settings.graph_first, self.pops) = (false, Default::default());
        self.reset_layout(ctx);
        (self.full, self.space_down, self.peek) = (None, None, false);
        (self.view, self.stretch, self.graph) = (View::start(), Stretch::start(), Graph::new(None));
        (self.prefs, self.clip) = (false, Default::default());
        self.log.clear();
        self.set_doc(ctx, Doc::default(), None);
        if let Some(f) = self.args.file.clone() {
            self.open_any(ctx, f);
        }
    }
}

pub(super) fn save_screen(ctx: &egui::Context, path: PathBuf, close: bool) {
    let done = ctx.clone();
    ctx.request_screenshot(move |img| {
        let rgb: Vec<u8> = img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
        let [w, h] = img.resolution().map(|v| v as u32);
        let file = std::fs::File::create(path).expect("could not create the screenshot");
        tiff::encoder::TiffEncoder::new(file)
            .and_then(|mut e| e.write_image::<tiff::encoder::colortype::RGB8>(w, h, &rgb))
            .expect("could not write the screenshot");
        if close {
            done.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
}
