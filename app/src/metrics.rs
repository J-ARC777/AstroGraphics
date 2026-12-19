//! Input-to-image latency and frame timing.
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::wgpu;

/// Measures from an input timestamp until the GPU has finished the frame that shows it.
/// Display scan-out and the desktop compositor come after that and are not included.
pub struct Latency {
    samples: Mutex<Vec<f32>>, // milliseconds
    wake: mpsc::Sender<()>,
}

impl Latency {
    pub fn new(device: wgpu::Device, ctx: egui::Context) -> Arc<Self> {
        let (wake, rx) = mpsc::channel::<()>();
        let this = Arc::new(Self { samples: Mutex::default(), wake });
        let weak = Arc::downgrade(&this);
        // wgpu only reports finished work while polled, so poll off the GUI thread until it lands.
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                let Some(this) = weak.upgrade() else { return };
                let before = this.count();
                let start = Instant::now();
                while this.count() == before && start.elapsed() < Duration::from_secs(1) {
                    let _ = device.poll(wgpu::PollType::Poll);
                    std::thread::sleep(Duration::from_micros(250));
                }
                ctx.request_repaint_after(Duration::from_millis(100)); // refresh the status bar
            }
        });
        this
    }

    /// Call while recording the frame that shows the result of an input made at `input_at`.
    pub fn track(self: &Arc<Self>, encoder: &wgpu::CommandEncoder, input_at: Instant) {
        let this = self.clone();
        encoder.on_submitted_work_done(move || {
            this.samples.lock().unwrap().push(input_at.elapsed().as_secs_f32() * 1e3);
        });
        let _ = self.wake.send(());
    }

    pub fn count(&self) -> usize {
        self.samples.lock().unwrap().len()
    }

    pub fn samples(&self) -> Vec<f32> {
        self.samples.lock().unwrap().clone()
    }

    /// Median of the most recent samples.
    pub fn recent(&self) -> Option<f32> {
        let s = self.samples.lock().unwrap();
        let tail = &s[s.len().saturating_sub(30)..];
        (!tail.is_empty()).then(|| percentile(tail, 0.5))
    }
}

pub fn percentile(values: &[f32], p: f32) -> f32 {
    if values.is_empty() {
        return f32::NAN;
    }
    let mut v = values.to_vec();
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p).round() as usize]
}

/// Frame rate over the current run of back-to-back frames. egui only repaints on demand,
/// so gaps between interactions are idle time and not slow frames.
#[derive(Default)]
pub struct FrameClock {
    last: Option<Instant>,
    recent: std::collections::VecDeque<f32>,
}

impl FrameClock {
    pub fn tick(&mut self) -> Option<f32> {
        let now = Instant::now();
        let dt = self.last.replace(now).map(|l| (now - l).as_secs_f32() * 1e3);
        match dt {
            Some(ms) if ms < 100.0 => {
                self.recent.push_back(ms);
                if self.recent.len() > 60 {
                    self.recent.pop_front();
                }
            }
            _ => self.recent.clear(),
        }
        dt
    }

    pub fn fps(&self) -> Option<f32> {
        (self.recent.len() >= 5).then(|| 1e3 * self.recent.len() as f32 / self.recent.iter().sum::<f32>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentiles() {
        let v: Vec<f32> = (0..=100).rev().map(|x| x as f32).collect();
        assert_eq!(percentile(&v, 0.5), 50.0);
        assert_eq!(percentile(&v, 0.95), 95.0);
        assert!(percentile(&[], 0.5).is_nan());
    }
}
