//! All that a node file needs. Start one with `use crate::nodes::prelude::*;`.
//!
//! A node is a [`Spec`]: its texts, sockets, parameters and the [`Work`] that makes its pixels. The shortest
//! work is a [`Pixel`], WGSL that turns the color `v` at the place `p` into a new one:
//!
//! ```text
//! pub const NODE: Spec = Spec {
//!     name: "GAIN",
//!     group: "ADJUST",
//!     about: "Multiplies every pixel.",
//!     params: &[float("gain", 0.0, 4.0, 1.0, 2)],
//!     work: Work::Pixel(Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return v * $gain; }")),
//!     ..OP
//! };
//! ```
//!
//! One line in `nodes/mod.rs` adds it to the app. The app gives it sliders, mix, mask, undo, saving and menus.
//! `application/engine/nodes.wgsl` has the functions that its WGSL can call. Nothing clamps values, and a
//! node should not either, unless that is what it is for.
pub use egui::{Sense, Stroke, Ui, Vec2, vec2};

pub use crate::application::engine::kernels::Noise;
pub use crate::application::engine::stars::{Stars, mask as star_disc, spread};
pub use crate::application::graph::doc::Node;
pub use crate::application::io::image_io::Planes;
pub use crate::application::looks::Look;
pub use crate::application::math::{Mtf, gaussian, hue_at, median, slopes};
pub use crate::application::params::{
    FAR, OFF_ON, Param, ParamKind, Scale, Value, choice, dark, float, grid, param, scaled,
};
pub use crate::application::spec::*;
pub use crate::application::ui::plots::{Area, GAP, Live, Picture, channel, channels, disk, reset, snap, table};
pub use crate::application::ui::slider::fine;
pub use crate::application::ui::theme::{BG, TEXT, quiet, toggle};
#[cfg(test)]
pub use crate::nodes::Kind;
