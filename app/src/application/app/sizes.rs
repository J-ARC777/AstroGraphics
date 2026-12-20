//! How the panels share the window.
use super::*;

/// Sizes of the panels as shares of the window, so that they follow it. Dragging an edge changes a share.
pub(super) struct Sizes {
    pub(super) window: egui::Vec2,
    pub(super) shares: [f32; 4],
    /// Sizes in the last frame.
    pub(super) seen: [f32; 4],
    /// Frames for which the panels must take their size from here.
    pub(super) set: u8,
}
pub(super) const FILMSTRIP: usize = 0;
pub(super) const PROPERTIES: usize = 1;
pub(super) const CONSOLE: usize = 2;
pub(super) const GRAPH: usize = 3;
/// Least and most points of each panel.
pub(super) const LIMITS: [[f32; 2]; 4] = [[130.0, 340.0], [250.0, 560.0], [128.0, 500.0], [130.0, 1200.0]];

impl Default for Sizes {
    fn default() -> Self {
        Self { window: egui::Vec2::ZERO, shares: [0.11, 0.17, 0.125, 0.28], seen: [0.0; 4], set: 2 }
    }
}

impl Sizes {
    pub(super) fn whole(&self, i: usize) -> f32 {
        if i < CONSOLE { self.window.x } else { self.window.y }
    }
    pub(super) fn limits(&self, i: usize) -> [f32; 2] {
        // The image always keeps some room.
        let most = self.whole(i) * if i == GRAPH { 0.6 } else { 0.35 };
        [LIMITS[i][0], LIMITS[i][1].min(most).max(LIMITS[i][0])]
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
