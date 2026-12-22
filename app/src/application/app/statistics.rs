//! The STATISTICS panel: numbers about the viewed image, from the sample the scopes get.
use super::*;
use crate::application::engine::Small;

/// What the panel shows of one channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Channel {
    pub low: f32,
    pub high: f32,
    pub mean: f32,
    pub median: f32,
    pub deviation: f32,
    /// Median absolute deviation, scaled to match a standard deviation.
    pub mad: f32,
    /// Shares of the pixels at or below 0, and at or above 1.
    pub clipped: [f32; 2],
    /// The noise: the spread of what is left without neighbors, robust against stars and edges.
    pub noise: f32,
}

impl Channel {
    pub(super) fn snr(&self) -> Option<f32> {
        (self.noise > 0.0).then(|| self.median / self.noise)
    }
}

/// The numbers of each channel of a sample in rows.
pub(super) fn measure(small: &Small) -> Vec<Channel> {
    let [w, h] = small.size;
    small.channels.iter().map(|plane| channel(plane, w, h)).collect()
}

fn channel(plane: &[f32], w: usize, h: usize) -> Channel {
    let mut v: Vec<f32> = plane.iter().copied().filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return Channel::default();
    }
    let n = v.len() as f64;
    let mean = v.iter().map(|x| *x as f64).sum::<f64>() / n;
    let deviation = (v.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / n).sqrt();
    let clipped = [
        v.iter().filter(|x| **x <= 0.0).count() as f32 / n as f32,
        v.iter().filter(|x| **x >= 1.0).count() as f32 / n as f32,
    ];
    let (low, high) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    let median = crate::application::math::median(&mut v);
    v.iter_mut().for_each(|x| *x = (*x - median).abs());
    let mad = crate::application::math::median(&mut v) * 1.4826;
    // Each pixel less the mean of its four neighbors: flat areas and slopes go, noise stays, times sqrt(1 + 1/4).
    let mut rest = Vec::with_capacity(w * h);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let at = |dx: isize, dy: isize| plane[((y as isize + dy) as usize) * w + (x as isize + dx) as usize];
            let d = at(0, 0) - (at(-1, 0) + at(1, 0) + at(0, -1) + at(0, 1)) / 4.0;
            if d.is_finite() {
                rest.push(d.abs());
            }
        }
    }
    let noise =
        if rest.is_empty() { 0.0 } else { crate::application::math::median(&mut rest) * 1.4826 / 1.25f32.sqrt() };
    Channel { low, high, mean: mean as f32, median, deviation: deviation as f32, mad, clipped, noise }
}

/// The numbers as text, a line for each channel, for copying and the console.
pub(super) fn text(numbers: &[Channel], about: &str) -> String {
    let names: &[&str] = if numbers.len() == 1 { &["grey"] } else { &["red", "green", "blue"] };
    let mut out = format!("{about}\n");
    for (c, name) in numbers.iter().zip(names) {
        let snr = c.snr().map_or("-".into(), |s| format!("{s:.1}"));
        out += &format!(
            "{name}: low {:.5} high {:.5} mean {:.5} median {:.5} deviation {:.5} MAD {:.5} clipped {:.3}% / {:.3}% noise {:.6} SNR {snr}\n",
            c.low,
            c.high,
            c.mean,
            c.median,
            c.deviation,
            c.mad,
            c.clipped[0] * 100.0,
            c.clipped[1] * 100.0,
            c.noise
        );
    }
    out
}

impl App {
    /// The numbers of the viewed image, measured again only when it changes.
    pub(super) fn statistics(&mut self) -> Option<(Arc<Vec<Channel>>, String)> {
        let s = self.summary.as_ref()?;
        let key = Arc::as_ptr(&s.small) as usize;
        if self.stats_of.as_ref().is_none_or(|(k, _)| *k != key) {
            self.stats_of = Some((key, Arc::new(measure(&s.small))));
        }
        let numbers = self.stats_of.as_ref()?.1.clone();
        let img = self.shown.as_ref()?;
        let [w, h] = s.small.size;
        let about = format!(
            "{} × {} × {} · {} · from {} pixels at the viewer's size",
            img.full[0],
            img.full[1],
            img.channels,
            img.depth,
            w * h
        );
        Some((numbers, about))
    }

    pub(super) fn statistics_area(&mut self, ui: &mut Ui) {
        theme::fixed(ui, |ui| {
            egui::Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("STATISTICS").font(semibold(13.0)).color(TEXT));
                    let got = self.statistics();
                    if let Some((numbers, about)) = &got
                        && ui.small_button("COPY").on_hover_text("Copies the numbers as text.").clicked()
                    {
                        ui.ctx().copy_text(text(numbers, about));
                    }
                });
                let Some((numbers, about)) = self.statistics() else {
                    ui.label(quiet("Nothing is viewed."));
                    return;
                };
                ui.add(egui::Label::new(quiet(about)).wrap());
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| table_of(ui, &numbers));
            });
        });
    }
}

/// A row of the table: its name, and how it shows a channel.
type Row = (&'static str, fn(&Channel) -> String);

fn table_of(ui: &mut Ui, numbers: &[Channel]) {
    let names: &[&str] = if numbers.len() == 1 { &["GREY"] } else { &["R", "G", "B"] };
    let rows: [Row; 9] = [
        ("low", |c| format!("{:.5}", c.low)),
        ("high", |c| format!("{:.5}", c.high)),
        ("mean", |c| format!("{:.5}", c.mean)),
        ("median", |c| format!("{:.5}", c.median)),
        ("deviation", |c| format!("{:.5}", c.deviation)),
        ("MAD", |c| format!("{:.5}", c.mad)),
        ("clip low %", |c| format!("{:.3}", c.clipped[0] * 100.0)),
        ("clip high %", |c| format!("{:.3}", c.clipped[1] * 100.0)),
        ("noise", |c| format!("{:.6}", c.noise)),
    ];
    egui::Grid::new("statistics").num_columns(numbers.len() + 1).spacing([12.0, 3.0]).show(ui, |ui| {
        ui.label("");
        names.iter().take(numbers.len()).for_each(|n| _ = ui.label(quiet(*n)));
        ui.end_row();
        for (name, f) in rows {
            ui.label(quiet(name));
            numbers.iter().for_each(|c| _ = ui.label(f(c)));
            ui.end_row();
        }
        ui.label(quiet("SNR"));
        numbers.iter().for_each(|c| _ = ui.label(c.snr().map_or("-".into(), |s| format!("{s:.1}"))));
        ui.end_row();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known numbers come out of a known image: a ramp with noise of a known size.
    #[test]
    fn the_numbers_match_a_known_image() {
        let [w, h] = [200usize, 150];
        let mut seed = 12345u64;
        let mut gauss = || {
            // Box-Muller on a small LCG: the same numbers every time.
            let mut u = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
            };
            ((-2.0 * u().ln()).sqrt() * (std::f64::consts::TAU * u()).cos()) as f32
        };
        let plane: Vec<f32> = (0..w * h).map(|i| 0.2 + 0.001 * (i % w) as f32 + 0.01 * gauss()).collect();
        let mut clipped = plane.clone();
        clipped[0] = 1.5;
        clipped[1] = -0.2;
        let c = channel(&clipped, w, h);
        assert!((c.noise - 0.01).abs() < 0.0008, "noise {}", c.noise);
        assert!((c.median - 0.2995).abs() < 0.003, "median {}", c.median);
        assert!((c.mean - 0.2995).abs() < 0.003, "mean {}", c.mean);
        assert_eq!((c.low, c.high), (-0.2, 1.5));
        assert_eq!(c.clipped, [1.0 / (w * h) as f32; 2]);
        // A ramp from 0.2 to 0.4 spreads by its width over the square root of 12.
        let ramp = 0.2 / 12f32.sqrt();
        assert!((c.deviation - (ramp * ramp + 0.0001).sqrt()).abs() < 0.003, "deviation {}", c.deviation);
        assert!(c.snr().unwrap() > 25.0);
        let all = text(&[c], "test");
        assert!(all.contains("grey: low -0.20000 high 1.50000"), "{all}");
    }
}
