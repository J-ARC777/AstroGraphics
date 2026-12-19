//! App commands, their shortcuts, and the menu bar contents, from the Menus artboard. Items without a command are shown disabled.
use egui::{Key, Modifiers};

use crate::doc::Kind;
use crate::viewer::Compare;

/// Commands without arguments. Changes to the graph are `doc::Edit`s, which can be undone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    New,
    OpenProject,
    Save,
    SaveAs,
    Open,
    Export,
    Undo,
    Redo,
    Duplicate,
    Delete,
    Add(Kind),
    Cook,
    Cancel,
    Exit,
    Linked,
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Filmstrip,
    Properties,
    Console,
    ResetLayout,
    CommandLine,
    AddNode,
    /// Turns a compare mode on, or off if it is on.
    Compare(Compare),
    StepBack,
    StepForward,
    Help,
    Syntax,
}

/// The commands by name, for the command line.
pub const NAMES: &[(&str, Cmd)] = &[
    ("new", Cmd::New),
    ("open_project", Cmd::OpenProject),
    ("save", Cmd::Save),
    ("save_as", Cmd::SaveAs),
    ("open", Cmd::Open),
    ("export", Cmd::Export),
    ("undo", Cmd::Undo),
    ("redo", Cmd::Redo),
    ("duplicate", Cmd::Duplicate),
    ("delete", Cmd::Delete),
    ("cook", Cmd::Cook),
    ("cancel", Cmd::Cancel),
    ("exit", Cmd::Exit),
    ("linked", Cmd::Linked),
    ("zoom_in", Cmd::ZoomIn),
    ("zoom_out", Cmd::ZoomOut),
    ("fit", Cmd::Fit),
    ("actual", Cmd::Actual),
    ("compare", Cmd::Compare(Compare::Wipe)),
    ("compare_halves", Cmd::Compare(Compare::Halves)),
    ("aoi", Cmd::Compare(Compare::Region)),
    ("step_back", Cmd::StepBack),
    ("step_forward", Cmd::StepForward),
    ("filmstrip", Cmd::Filmstrip),
    ("properties", Cmd::Properties),
    ("console", Cmd::Console),
    ("reset_layout", Cmd::ResetLayout),
    ("help", Cmd::Help),
    ("syntax", Cmd::Syntax),
];

pub type Item = (&'static str, &'static str, Option<Cmd>);
const SEP: Item = ("", "", None);
const fn i(label: &'static str, key: &'static str) -> Item {
    (label, key, None)
}
const fn c(label: &'static str, key: &'static str, cmd: Cmd) -> Item {
    (label, key, Some(cmd))
}

#[rustfmt::skip]
pub const MENUS: [(&str, &[Item]); 8] = [
    ("File", &[c("New project", "Ctrl+N", Cmd::New), c("Open project…", "", Cmd::OpenProject), i("Open recent", ""), SEP, c("Save", "Ctrl+S", Cmd::Save),
        c("Save as…", "Ctrl+Shift+S", Cmd::SaveAs), SEP, c("Import image…", "Ctrl+O", Cmd::Open), i("Import sequence…", "Ctrl+Shift+I"),
        c("Export", "Ctrl+E", Cmd::Export), i("Send to new file…", ""), SEP, i("Project settings…", ""), c("Exit", "Alt+F4", Cmd::Exit)]),
    ("Edit", &[c("Undo", "Ctrl+Z", Cmd::Undo), c("Redo", "Ctrl+Y", Cmd::Redo), SEP, i("Cut", "Ctrl+X"), i("Copy", "Ctrl+C"), i("Paste", "Ctrl+V"),
        c("Duplicate", "Ctrl+D", Cmd::Duplicate), c("Delete", "Del", Cmd::Delete), SEP, i("Select all", "Ctrl+A"), i("Select upstream", "Shift+U"),
        i("Select downstream", "Shift+D"), SEP, c("Command line", "`", Cmd::CommandLine), i("Preferences…", "Ctrl+,")]),
    ("Graph", &[c("Add node…", "Tab", Cmd::AddNode), i("Swap node…", "Shift+S"), i("Insert dot", "."), i("Add frame", "Shift+F"), SEP,
        i("Merge selection", "F9"), i("Unpack as subgraph", ""), i("Unpack into graph", ""), i("Make subgraph", "Ctrl+G"),
        i("Save as recipe…", ""), SEP, c("Cook", "F5", Cmd::Cook), i("Re-run stale", "Shift+F5"), c("Cancel job", "Esc", Cmd::Cancel), SEP,
        i("Work-item graph", "Ctrl+1"), i("Image graph", "Ctrl+2"), i("Up one level", "U")]),
    ("Nodes", &[c("Read", "", Cmd::Add(Kind::Read)), c("Exposure", "", Cmd::Add(Kind::Exposure)),
        c("Curves", "", Cmd::Add(Kind::Curves)), c("Gauss Blur", "", Cmd::Add(Kind::Blur)),
        c("Layer Blend", "", Cmd::Add(Kind::Blend)), c("Pixel Math", "", Cmd::Add(Kind::Math)), c("Write", "", Cmd::Add(Kind::Write)), SEP,
        i("Input / Output", ""), i("Preprocessing", ""), i("Analysis", ""), i("Linear", ""), i("Stretch", ""),
        i("Tone", ""), i("Color", ""), i("Detail", ""), i("Blur and morphology", ""), i("Stars", ""), i("Geometry", ""),
        i("Masks", ""), i("Channels", ""), i("Compositing", ""), i("Finishing", ""), i("Helpers", ""), i("Data", ""),
        i("Graph utility", ""), SEP, i("Recipes", "")]),
    ("View", &[i("View stretch", ""), c("Linked channels", "L", Cmd::Linked), i("Apply view as node", "Ctrl+Shift+A"), SEP,
        c("Zoom in", "+", Cmd::ZoomIn), c("Zoom out", "-", Cmd::ZoomOut), c("Fit", "F", Cmd::Fit),
        c("Actual pixels 1:1", "1", Cmd::Actual), SEP, i("Channel", ""), i("Overlays", ""), i("Scopes", ""), SEP, i("Dim theme", "")]),
    ("Preview", &[c("A/B compare", "A", Cmd::Compare(Compare::Wipe)), c("AOI region", "Q", Cmd::Compare(Compare::Region)), SEP, i("Reference", ""), c("Step back", "Left", Cmd::StepBack),
        c("Step forward", "Right", Cmd::StepForward), i("Pin subject", "P"), SEP, c("Split: wipe", "", Cmd::Compare(Compare::Wipe)), c("Split: half and half", "", Cmd::Compare(Compare::Halves)), i("Mask overlay", "M")]),
    ("Window", &[c("Filmstrip", "F1", Cmd::Filmstrip), c("Properties", "F3", Cmd::Properties), c("Console", "F4", Cmd::Console),
        i("Scopes", ""), SEP, i("Layouts", ""), c("Reset layout", "", Cmd::ResetLayout)]),
    ("Help", &[c("Command reference", "", Cmd::Help), i("Keyboard map", "F12"), i("Node reference", ""), c("Expression syntax", "", Cmd::Syntax), SEP, i("About", "")]),
];

const fn k(m: Modifiers, key: Key, cmd: Cmd) -> (Modifiers, Key, Cmd) {
    (m, key, cmd)
}
const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;

/// Checked in order, so a combination comes before its shorter form.
pub const SHORTCUTS: &[(Modifiers, Key, Cmd)] = &[
    k(CTRL.plus(Modifiers::SHIFT), Key::S, Cmd::SaveAs),
    k(CTRL, Key::S, Cmd::Save),
    k(CTRL, Key::N, Cmd::New),
    k(NONE, Key::Backtick, Cmd::CommandLine),
    k(NONE, Key::A, Cmd::Compare(Compare::Wipe)),
    k(NONE, Key::Q, Cmd::Compare(Compare::Region)),
    k(NONE, Key::ArrowLeft, Cmd::StepBack),
    k(NONE, Key::ArrowRight, Cmd::StepForward),
    k(CTRL, Key::O, Cmd::Open),
    k(CTRL, Key::E, Cmd::Export),
    k(CTRL.plus(Modifiers::SHIFT), Key::Z, Cmd::Redo),
    k(CTRL, Key::Z, Cmd::Undo),
    k(CTRL, Key::Y, Cmd::Redo),
    k(CTRL, Key::D, Cmd::Duplicate),
    k(NONE, Key::Delete, Cmd::Delete),
    k(NONE, Key::F5, Cmd::Cook),
    k(NONE, Key::Escape, Cmd::Cancel),
    k(NONE, Key::L, Cmd::Linked),
    k(NONE, Key::F, Cmd::Fit),
    k(NONE, Key::Num1, Cmd::Actual),
    k(NONE, Key::Plus, Cmd::ZoomIn),
    k(NONE, Key::Minus, Cmd::ZoomOut),
    k(NONE, Key::F1, Cmd::Filmstrip),
    k(NONE, Key::F3, Cmd::Properties),
    k(NONE, Key::F4, Cmd::Console),
];
