//! Switch: one of four images goes on. A data node can choose which.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SWITCH",
    group: "BUFFER / IO",
    about: "Passes on one of its four inputs. Wire versions in and choose, or let an Int or Enum node choose.",
    words: "select choose alternative version utility",
    inputs: &[Ty::Image, Ty::Image, Ty::Image, Ty::Image],
    params: &[choice("input", &["1", "2", "3", "4"])],
    work: Work::Switch,
    ..OP
};
