//! Enum: one option of a choice, by its name.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "ENUM",
    about: "An option by its name, for every choice that has one of that name.",
    words: "choice option menu mode list",
    params: &[param("option", ParamKind::Option)],
    ..DATA
};
