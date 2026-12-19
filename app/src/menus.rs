//! Menu bar contents, from the Menus artboard. Items without a command are shown disabled.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Open,
    Exit,
    Linked,
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Aoi,
    Filmstrip,
    Properties,
    Console,
    ResetLayout,
}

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
    ("File", &[i("New project", "Ctrl+N"), i("Open project…", ""), i("Open recent", ""), SEP, i("Save", "Ctrl+S"),
        i("Save as…", "Ctrl+Shift+S"), SEP, c("Import image…", "Ctrl+O", Cmd::Open), i("Import sequence…", "Ctrl+Shift+I"),
        i("Export…", "Ctrl+E"), i("Send to new file…", ""), SEP, i("Project settings…", ""), c("Exit", "Alt+F4", Cmd::Exit)]),
    ("Edit", &[i("Undo", "Ctrl+Z"), i("Redo", "Ctrl+Y"), SEP, i("Cut", "Ctrl+X"), i("Copy", "Ctrl+C"), i("Paste", "Ctrl+V"),
        i("Duplicate", "Ctrl+D"), i("Delete", "Del"), SEP, i("Select all", "Ctrl+A"), i("Select upstream", "Shift+U"),
        i("Select downstream", "Shift+D"), SEP, i("Command line", "`"), i("Preferences…", "Ctrl+,")]),
    ("Graph", &[i("Add node…", "Tab"), i("Swap node…", "Shift+S"), i("Insert dot", "."), i("Add frame", "Shift+F"), SEP,
        i("Merge selection", "F9"), i("Unpack as subgraph", ""), i("Unpack into graph", ""), i("Make subgraph", "Ctrl+G"),
        i("Save as recipe…", ""), SEP, i("Cook", "F5"), i("Re-run stale", "Shift+F5"), i("Cancel job", "Esc"), SEP,
        i("Work-item graph", "Ctrl+1"), i("Image graph", "Ctrl+2"), i("Up one level", "U")]),
    ("Nodes", &[i("Input / Output", ""), i("Preprocessing", ""), i("Analysis", ""), i("Linear", ""), i("Stretch", ""),
        i("Tone", ""), i("Color", ""), i("Detail", ""), i("Blur and morphology", ""), i("Stars", ""), i("Geometry", ""),
        i("Masks", ""), i("Channels", ""), i("Compositing", ""), i("Finishing", ""), i("Helpers", ""), i("Data", ""),
        i("Graph utility", ""), SEP, i("Recipes", "")]),
    ("View", &[i("View stretch", ""), c("Linked channels", "L", Cmd::Linked), i("Apply view as node", "Ctrl+Shift+A"), SEP,
        c("Zoom in", "+", Cmd::ZoomIn), c("Zoom out", "-", Cmd::ZoomOut), c("Fit", "F", Cmd::Fit),
        c("Actual pixels 1:1", "1", Cmd::Actual), SEP, i("Channel", ""), i("Overlays", ""), i("Scopes", ""), SEP, i("Dim theme", "")]),
    ("Preview", &[i("A/B compare", "A"), c("AOI region", "Q", Cmd::Aoi), SEP, i("Reference", ""), i("Step back", "Left"),
        i("Step forward", "Right"), i("Pin subject", "P"), SEP, i("Split: wipe", ""), i("Split: half and half", ""), i("Mask overlay", "M")]),
    ("Window", &[c("Filmstrip", "F1", Cmd::Filmstrip), c("Properties", "F3", Cmd::Properties), c("Console", "F4", Cmd::Console),
        i("Scopes", ""), SEP, i("Layouts", ""), c("Reset layout", "", Cmd::ResetLayout)]),
    ("Help", &[i("Command reference", ""), i("Keyboard map", "F12"), i("Node reference", ""), i("Expression syntax", ""), SEP, i("About", "")]),
];
