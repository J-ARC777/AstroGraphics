//! How the panels share the window.
use super::*;

/// Sizes of the panels as shares of the window, so that they follow it. Dragging an edge changes a share.
pub(super) struct Sizes {
    /// Least and most points of each panel, and the most as a share of the window.
    limits: [([f32; 2], f32); 5],
    pub(super) window: egui::Vec2,
    pub(super) shares: [f32; 5],
    /// Sizes in the last frame.
    pub(super) seen: [f32; 5],
    /// Frames for which the panels must take their size from here.
    pub(super) set: u8,
}
pub(super) const FILMSTRIP: usize = 0;
pub(super) const PROPERTIES: usize = 1;
pub(super) const CONSOLE: usize = 2;
pub(super) const GRAPH: usize = 3;
pub(super) const SCOPES: usize = 4;

impl Default for Sizes {
    fn default() -> Self {
        let limits = [
            ([130.0, 340.0], 0.35),
            ([250.0, 560.0], 0.35),
            ([128.0, 500.0], 0.35),
            ([130.0, 1200.0], 0.6),
            ([140.0, 900.0], 0.6),
        ];
        Self { limits, window: egui::Vec2::ZERO, shares: [0.11, 0.17, 0.125, 0.28, 0.32], seen: [0.0; 5], set: 2 }
    }
}

impl Sizes {
    /// For the layout with the graph in the middle. There, GRAPH is the height of the image.
    pub(super) fn graph_first() -> Self {
        let limits = [
            ([180.0, 700.0], 0.3),
            ([300.0, 1400.0], 0.5),
            ([128.0, 500.0], 0.35),
            ([180.0, 1200.0], 0.7),
            ([140.0, 600.0], 0.3),
        ];
        Self { limits, shares: [0.17, 0.3, 0.16, 0.5, 0.18], ..Self::default() }
    }
}

impl Sizes {
    pub(super) fn whole(&self, i: usize) -> f32 {
        if i < CONSOLE { self.window.x } else { self.window.y }
    }
    pub(super) fn limits(&self, i: usize) -> [f32; 2] {
        // The image always keeps some room.
        let ([least, points], share) = self.limits[i];
        [least, points.min(self.whole(i) * share).max(least)]
    }
    /// Call once a frame with the window's size.
    pub(super) fn follow(&mut self, window: egui::Vec2) {
        self.set = if window != self.window { 2 } else { self.set.saturating_sub(1) };
        self.window = window;
    }
    pub(super) fn range(&self, i: usize) -> std::ops::RangeInclusive<f32> {
        let [least, most] = self.limits(i);
        let now = (self.shares[i] * self.whole(i)).clamp(least, most);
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
