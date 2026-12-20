//! Curve: a curve for others to share.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CURVE",
    about: "A curve that several nodes can share.",
    words: "spline points tone",
    params: &[param("curve", ParamKind::Curve)],
    ..DATA
};
