//! How the panels share the window.
use super::*;

/// Sizes of the panels as shares of the window, so that they follow it. Dragging an edge changes a share.
#[derive(Clone)]
pub(super) struct Sizes {
    /// Least and most points of each panel, and the most as a share of the window.
    limits: [([f32; 2], f32); 6],
    pub(super) window: egui::Vec2,
    pub(super) shares: [f32; 6],
    /// Sizes in the last frame.
    pub(super) seen: [f32; 6],
    /// Frames for which the panels must take their size from here.
    pub(super) set: u8,
    /// Whether the panels at the sides show: FILMSTRIP, which the console can share, and the one at the right.
    pub(super) sides: [bool; 2],
}

/// The least room between the panels at the sides: the header of the graph needs that much.
pub(super) const MIDDLE: f32 = 480.0;
pub(super) const FILMSTRIP: usize = 0;
pub(super) const PROPERTIES: usize = 1;
pub(super) const CONSOLE: usize = 2;
pub(super) const GRAPH: usize = 3;
pub(super) const SCOPES: usize = 4;
pub(super) const STATISTICS: usize = 5;

impl Default for Sizes {
    fn default() -> Self {
        let limits = [
            ([130.0, 340.0], 0.35),
            ([250.0, 560.0], 0.35),
            ([128.0, 500.0], 0.35),
            ([130.0, 1200.0], 0.6),
            ([140.0, 900.0], 0.6),
            ([120.0, 600.0], 0.45),
        ];
        let shares = [0.11, 0.17, 0.125, 0.28, 0.32, 0.27];
        Self { limits, window: egui::Vec2::ZERO, shares, seen: [0.0; 6], set: 2, sides: [true; 2] }
    }
}

impl Sizes {
    /// For the layout with the graph in the middle. There, GRAPH is the height of the image, and the console is
    /// below the filmstrip.
    pub(super) fn graph_first() -> Self {
        let limits = [
            ([180.0, 700.0], 0.3),
            ([300.0, 1400.0], 0.5),
            ([150.0, 1400.0], 0.7),
            ([180.0, 1200.0], 0.7),
            ([140.0, 600.0], 0.3),
            ([120.0, 500.0], 0.3),
        ];
        Self { limits, shares: [0.17, 0.3, 0.36, 0.5, 0.18, 0.22], ..Self::default() }
    }
}

impl Sizes {
    pub(super) fn whole(&self, i: usize) -> f32 {
        if i < CONSOLE { self.window.x } else { self.window.y }
    }
    pub(super) fn limits(&self, i: usize) -> [f32; 2] {
        let ([least, points], share) = self.limits[i];
        if i <= PROPERTIES {
            // As far as the other side and some room between them. That one stays where it is.
            let other = if self.sides[1 - i] { self.seen[1 - i].max(self.least(1 - i)) } else { 0.0 };
            return [least, (self.window.x - MIDDLE - other).max(least)];
        }
        // The image always keeps some room.
        [least, points.min(self.whole(i) * share).max(least)]
    }
    fn least(&self, i: usize) -> f32 {
        self.limits[i].0[0]
    }
    /// The widths of the panels at the sides by their shares, both smaller where they would not fit.
    pub(super) fn widths(&self) -> [f32; 2] {
        let w = [0, 1].map(|i| if self.sides[i] { (self.shares[i] * self.window.x).max(self.least(i)) } else { 0.0 });
        let over = w[0] + w[1] - (self.window.x - MIDDLE);
        // Each gives up a part of what it has above its least.
        let spare = [0, 1].map(|i| if self.sides[i] { w[i] - self.least(i) } else { 0.0 });
        let f = if over > 0.0 && spare[0] + spare[1] > 0.0 { (over / (spare[0] + spare[1])).min(1.0) } else { 0.0 };
        [0, 1].map(|i| w[i] - spare[i] * f)
    }
    /// Call once a frame with the window's size.
    pub(super) fn follow(&mut self, window: egui::Vec2) {
        self.set = if window != self.window { 2 } else { self.set.saturating_sub(1) };
        self.window = window;
    }
    pub(super) fn range(&self, i: usize) -> std::ops::RangeInclusive<f32> {
        let [least, most] = self.limits(i);
        let now = if i <= PROPERTIES { self.widths()[i] } else { (self.shares[i] * self.whole(i)).clamp(least, most) };
        if self.set > 0 { now..=now } else { least..=most }
    }
    /// Call inside a panel with its size. Its contents can make it larger too, and that changes no share.
    pub(super) fn keep(&mut self, ui: &Ui, i: usize, size: f32) {
        let before = std::mem::replace(&mut self.seen[i], size);
        if self.set == 0 && (size - before).abs() > 0.5 && ui.input(|i| i.pointer.any_down()) {
            self.shares[i] = size / self.whole(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_and_the_middle_fill_the_window() {
        for sizes in [Sizes::default(), Sizes::graph_first()] {
            for width in [700.0, 1000.0, 1280.0, 1920.0, 2560.0, 3840.0] {
                for shares in [[0.01, 0.01], [0.99, 0.99], [0.9, 0.05], [0.05, 0.9], [0.5, 0.5], [0.2, 0.3]] {
                    for sides in [[true, true], [true, false], [false, true]] {
                        let mut s = Sizes { sides, ..sizes.clone() };
                        s.shares[..2].copy_from_slice(&shares);
                        s.follow(egui::vec2(width, 900.0));
                        let w = s.widths();
                        let what = format!("{width} {shares:?} {sides:?}: {w:?}");
                        let leasts = [0, 1].map(|i| if sides[i] { s.least(i) } else { 0.0 });
                        assert!((0..2).all(|i| w[i] >= leasts[i] && (sides[i] || w[i] == 0.0)), "{what}");
                        if leasts[0] + leasts[1] + MIDDLE <= width {
                            assert!(w[0] + w[1] + MIDDLE <= width + 0.01, "{what}");
                        }
                        // As far as one can pull each, with the other where it is.
                        s.seen[..2].copy_from_slice(&w);
                        for i in (0..2).filter(|i| sides[*i]) {
                            let most = s.limits(i)[1];
                            let fits = w[1 - i] + most + MIDDLE <= width + 0.01;
                            assert!(fits || most == s.least(i), "{what}, most of {i} is {most}");
                            if w[1 - i] + s.least(i) + MIDDLE < width - 1.0 {
                                assert!(w[1 - i] + most + MIDDLE >= width - 0.01, "{what}: {i} stops early at {most}");
                            }
                        }
                    }
                }
            }
        }
    }
}
