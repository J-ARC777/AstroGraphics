//! Pixel Math: a formula for each pixel. `graph/expr.rs` reads it and writes its shader.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "PIXEL MATH",
    group: "ADJUST",
    about: "Computes each pixel from a formula that can read up to three images.",
    words: "expression formula combine channels mask",
    inputs: &[Ty::Image, Ty::Mask, Ty::Image, Ty::Image],
    params: &[param("expression", ParamKind::Expr)],
    work: Work::Math,
    ..OP
};
