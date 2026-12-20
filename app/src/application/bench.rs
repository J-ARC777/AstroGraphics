//! Scripted measurement: `astrographics --bench image.tif`.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::application::metrics::{Latency, percentile};

const SINGLE_MOVES: usize = 200;
const DRAG_MOVES: usize = 600;
const MOTION: Duration = Duration::from_secs(8);

// Markers sent through the inbox between phases.
const NEXT: f32 = -1.0;
const END: f32 = -2.0;

enum Phase {
    Wait(u32),
    Slider,
    Motion(Instant),
    Done,
}

pub struct Bench {
    phase: Phase,
    /// Slider move posted by the driver thread: position from 0 to 1, and when it was made.
    inbox: Arc<Mutex<Option<(f32, Instant)>>>,
    /// Number of latency samples taken when each slider phase ended.
    ends: Vec<usize>,
    frames: Vec<f32>,
    cpu: Vec<f32>,
}

/// What the app must apply this frame.
#[derive(Default)]
pub struct Step {
    /// Move of the view stretch, or of a node parameter that has to cook.
    pub slider: Option<(f32, Instant)>,
    pub param: Option<(f32, Instant)>,
    pub motion: Option<f32>, // seconds since the motion phase began
    pub report: Option<String>,
}

impl Bench {
    pub fn new() -> Self {
        Self { phase: Phase::Wait(0), inbox: Arc::default(), ends: vec![], frames: vec![], cpu: vec![] }
    }

    pub fn step(
        &mut self,
        ctx: &egui::Context,
        loaded: bool,
        latency: &Latency,
        dt: Option<f32>,
        cpu_ms: Option<f32>,
    ) -> Step {
        let mut step = Step::default();
        match self.phase {
            Phase::Wait(n) => {
                ctx.request_repaint();
                if loaded {
                    self.phase = Phase::Wait(n + 1);
                }
                if n > 60 {
                    self.phase = Phase::Slider;
                    let (inbox, ctx) = (self.inbox.clone(), ctx.clone());
                    std::thread::spawn(move || drive_slider(&inbox, &ctx));
                }
            }
            Phase::Slider => match self.inbox.lock().unwrap().take() {
                Some((v, _)) if v == NEXT => self.ends.push(latency.count()),
                Some((v, _)) if v == END => {
                    self.ends.push(latency.count());
                    self.phase = Phase::Motion(Instant::now());
                    ctx.request_repaint();
                }
                other if self.ends.len() < 2 => step.slider = other,
                other => step.param = other,
            },
            Phase::Motion(start) => {
                ctx.request_repaint();
                let t = start.elapsed();
                if t > Duration::from_millis(250) {
                    self.frames.extend(dt);
                    self.cpu.extend(cpu_ms);
                }
                step.motion = Some(t.as_secs_f32());
                if t > MOTION {
                    self.phase = Phase::Done;
                    step.report = Some(self.report(latency));
                }
            }
            Phase::Done => {}
        }
        step
    }

    fn report(&self, latency: &Latency) -> String {
        let row = |name: &str, v: &[f32]| {
            let [p50, p95, p99, max] = [0.5, 0.95, 0.99, 1.0].map(|p| percentile(v, p));
            let n = v.len();
            format!("{name:<35} p50 {p50:6.2}  p95 {p95:6.2}  p99 {p99:6.2}  max {max:6.2} ms  (n {n})\n")
        };
        let late = self.frames.iter().filter(|f| **f > 25.0).count();
        let n = self.frames.len();
        let fps = 1e3 * n as f32 / self.frames.iter().sum::<f32>();
        let samples = latency.samples();
        let phase = |i: usize| &samples[if i == 0 { 0 } else { self.ends[i - 1] }..self.ends[i]];
        row("view stretch, single move -> done", phase(0))
            + &row("view stretch, 125 Hz drag -> done", phase(1))
            + &row("exposure node, single move -> done", phase(2))
            + &row("exposure node, 125 Hz drag -> done", phase(3))
            + &row("frame interval, all in motion", &self.frames)
            + &row("CPU per frame, all in motion", &self.cpu)
            + &format!("{fps:.1} fps mean, {late} of {n} frames over 25 ms\n")
    }
}

/// Moves come from another thread at uneven times, like a hand makes them, so the result
/// includes the event-loop wake-up and any wait for vsync.
fn drive_slider(inbox: &Mutex<Option<(f32, Instant)>>, ctx: &egui::Context) {
    let post = |value: f32, at: Option<Instant>| {
        let mut slot = inbox.lock().unwrap();
        // If a move is still unread, keep its earlier time: never flatter the result.
        let at = at.or(slot.map(|(_, t)| t)).unwrap_or_else(Instant::now);
        *slot = Some((value, at));
        drop(slot);
        ctx.request_repaint();
    };
    let marker = |m| {
        std::thread::sleep(Duration::from_millis(300)); // let the last frame finish
        post(m, Some(Instant::now()));
    };
    let wave = |i: usize| 0.5 + 0.5 * (i as f32 * 0.1).sin();
    for last in [false, true] {
        for i in 0..SINGLE_MOVES {
            std::thread::sleep(Duration::from_micros(20_000 + (i as u64 * 7919) % 30_000));
            post(wave(i), None);
        }
        marker(NEXT);
        std::thread::sleep(Duration::from_millis(100));
        for i in 0..DRAG_MOVES {
            std::thread::sleep(Duration::from_millis(8));
            post(wave(i), None);
        }
        if !last {
            marker(NEXT);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    marker(END);
}
