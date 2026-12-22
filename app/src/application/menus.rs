//! App commands, their shortcuts, and the menu bar contents, from the Menus artboard. Items without a command are shown disabled.
use egui::{Key, Modifiers};

use crate::application::graph::doc::Kind;
use crate::application::ui::viewer::Compare;

/// Commands without arguments. Changes to the graph are `doc::Edit`s, which can be undone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    New,
    OpenProject,
    Save,
    SaveAs,
    Open,
    Export,
    ImportSequence,
    /// Exports every image of a sequence.
    ExportAll,
    /// Shows another image of the sequence, so many further.
    Image(i8),
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    /// Makes another kind of node out of the selected one.
    Swap,
    /// Puts a dot into the wire under the mouse.
    Dot,
    /// Puts a frame around the selected nodes.
    Frame,
    /// Asks for a name to save the selected nodes under.
    SaveRecipe,
    /// Lists the recipes in the console.
    Recipes,
    RecipeFolder,
    Preferences,
    Add(Kind),
    /// Looks at the files on disk again.
    Reload,
    /// Empties the console.
    Clear,
    Cancel,
    Exit,
    /// A node that gets selected is viewed, too.
    PreviewSelected,
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Filmstrip,
    Properties,
    Console,
    Scopes,
    /// Shows or hides the STATISTICS panel.
    Statistics,
    /// Prints the numbers of the STATISTICS panel in the console.
    PrintStatistics,
    /// The viewer stays on its node, or follows again.
    Pin,
    /// Lays a mask over the image in a color.
    MaskOverlay,
    ResetLayout,
    /// Size of the interface, in steps. 0 is the usual size.
    Scale(i8),
    CommandLine,
    AddNode,
    /// Turns a compare mode on, or off if it is on.
    Compare(Compare),
    StepBack,
    StepForward,
    /// The viewer shows the next or the previous channel alone, or all.
    Channel(i8),
    /// The image fills the window, until it is called again or Esc is pressed.
    FullImage,
    /// The whole graph in sight again.
    FitGraph,
    /// Another name for the selected node.
    Rename,
    /// Only the graph, or everything again.
    FullGraph,
    /// Adds a graph, and opens it in a tab.
    NewGraph,
    /// Where the panels are: false puts the image first, true the graph.
    Layout(bool),
    /// Opens a copy of a panel as a window of its own, or closes it. A place in `POPS`.
    Pop(usize),
    Help,
    /// The window with every node's help.
    NodeReference,
    /// Opens a page of the HTML docs in the browser: the node pages, the console or the licenses.
    Docs(&'static str),
    /// Says what the program is, its version and its license.
    About,
    Syntax,
    Merge,
    Subgraph,
    Unpack,
    Thaw,
    /// Runs every merged node again whose input changed.
    RerunStale,
    SelectAll,
    SelectUp,
    SelectDown,
    /// Turns the view stretch into an MTF Stretch node.
    ApplyView,
    /// Flags of the selected node.
    View,
    Bypass,
    Freeze,
    /// Puts the REF flag on the selected node, or back on the source.
    Template,
    /// Opens the selected subgraph, and goes back out.
    Into,
    Up,
    /// The window where keys are given to commands.
    Keys,
    /// An arrow key: steps the A/B reference sideways, or selects the next node that way.
    Arrow(i8, i8),
}

impl Cmd {
    /// Whether it runs again and again while its key is held down.
    pub fn repeats(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Undo | Redo | Arrow(..) | StepBack | StepForward | ZoomIn | ZoomOut | Scale(_) | Channel(_) | Image(_)
        )
    }
}

/// The commands by name, for the command line.
pub const NAMES: &[(&str, Cmd)] = &[
    ("new", Cmd::New),
    ("open_project", Cmd::OpenProject),
    ("save", Cmd::Save),
    ("save_as", Cmd::SaveAs),
    ("open", Cmd::Open),
    ("export", Cmd::Export),
    ("import_sequence", Cmd::ImportSequence),
    ("export_all", Cmd::ExportAll),
    ("next_image", Cmd::Image(1)),
    ("previous_image", Cmd::Image(-1)),
    ("undo", Cmd::Undo),
    ("redo", Cmd::Redo),
    ("copy", Cmd::Copy),
    ("cut", Cmd::Cut),
    ("paste", Cmd::Paste),
    ("swap_node", Cmd::Swap),
    ("insert_dot", Cmd::Dot),
    ("add_frame", Cmd::Frame),
    ("save_recipe", Cmd::SaveRecipe),
    ("recipes", Cmd::Recipes),
    ("recipe_folder", Cmd::RecipeFolder),
    ("preferences", Cmd::Preferences),
    ("duplicate", Cmd::Duplicate),
    ("delete", Cmd::Delete),
    ("bake", Cmd::Merge),
    ("cook", Cmd::Merge),
    ("reload", Cmd::Reload),
    ("clear", Cmd::Clear),
    ("cancel", Cmd::Cancel),
    ("exit", Cmd::Exit),
    ("preview_selected", Cmd::PreviewSelected),
    ("zoom_in", Cmd::ZoomIn),
    ("zoom_out", Cmd::ZoomOut),
    ("fit", Cmd::Fit),
    ("actual", Cmd::Actual),
    ("compare", Cmd::Compare(Compare::Wipe)),
    ("compare_halves", Cmd::Compare(Compare::Halves)),
    ("aoi", Cmd::Compare(Compare::Region)),
    ("step_back", Cmd::StepBack),
    ("step_forward", Cmd::StepForward),
    ("next_channel", Cmd::Channel(1)),
    ("previous_channel", Cmd::Channel(-1)),
    ("full_image", Cmd::FullImage),
    ("full_graph", Cmd::FullGraph),
    ("new_graph", Cmd::NewGraph),
    ("image_layout", Cmd::Layout(false)),
    ("graph_layout", Cmd::Layout(true)),
    ("pop_viewer", Cmd::Pop(0)),
    ("pop_graph", Cmd::Pop(1)),
    ("pop_properties", Cmd::Pop(2)),
    ("pop_filmstrip", Cmd::Pop(3)),
    ("pop_console", Cmd::Pop(4)),
    ("pop_scopes", Cmd::Pop(5)),
    ("pop_statistics", Cmd::Pop(6)),
    ("filmstrip", Cmd::Filmstrip),
    ("properties", Cmd::Properties),
    ("console", Cmd::Console),
    ("scopes", Cmd::Scopes),
    ("statistics", Cmd::Statistics),
    ("print_statistics", Cmd::PrintStatistics),
    ("pin", Cmd::Pin),
    ("mask_overlay", Cmd::MaskOverlay),
    ("reset_layout", Cmd::ResetLayout),
    ("larger_interface", Cmd::Scale(1)),
    ("smaller_interface", Cmd::Scale(-1)),
    ("usual_interface", Cmd::Scale(0)),
    ("help", Cmd::Help),
    ("syntax", Cmd::Syntax),
    ("node_reference", Cmd::NodeReference),
    ("docs", Cmd::Docs("index.html")),
    ("licenses", Cmd::Docs("licenses.html")),
    ("guide", Cmd::Docs("guide.html")),
    ("develop", Cmd::Docs("develop.html")),
    ("about", Cmd::About),
    ("keyboard_shortcuts", Cmd::Keys),
    ("merge_selection", Cmd::Merge),
    ("make_subgraph", Cmd::Subgraph),
    ("rerun_stale", Cmd::RerunStale),
    ("select_all", Cmd::SelectAll),
    ("select_upstream", Cmd::SelectUp),
    ("select_downstream", Cmd::SelectDown),
    ("apply_view", Cmd::ApplyView),
    ("view", Cmd::View),
    ("bypass", Cmd::Bypass),
    ("freeze", Cmd::Freeze),
    ("template", Cmd::Template),
    ("fit_graph", Cmd::FitGraph),
    ("into", Cmd::Into),
    ("up", Cmd::Up),
];

/// The panels that can be windows of their own, with their first size.
pub const POPS: [(&str, [f32; 2]); 7] = [
    ("Viewer", [900.0, 640.0]),
    ("Graph", [1000.0, 560.0]),
    ("Properties", [340.0, 700.0]),
    ("Filmstrip", [260.0, 640.0]),
    ("Console", [760.0, 260.0]),
    ("Scopes", [640.0, 520.0]),
    ("Statistics", [420.0, 360.0]),
];

pub type Item = (&'static str, &'static str, Option<Cmd>);
const SEP: Item = ("", "", None);
/// The key text that marks a header: a quiet line over a part of a menu, which does nothing.
pub const HEADER: &str = "header";
const fn h(label: &'static str) -> Item {
    (label, HEADER, None)
}
const fn i(label: &'static str, key: &'static str) -> Item {
    (label, key, None)
}
const fn c(label: &'static str, key: &'static str, cmd: Cmd) -> Item {
    (label, key, Some(cmd))
}

pub const NODES: &str = "Nodes";
/// The app lists the projects under it.
pub const RECENT: &str = "Open recent";
/// The app lists the recipes under it.
pub const RECIPES: &str = "Recipes";

#[rustfmt::skip]
pub const MENUS: [(&str, &[Item]); 8] = [
    ("File", &[c("New project", "Ctrl+N", Cmd::New), c("Open project…", "", Cmd::OpenProject), i(RECENT, ""), SEP, c("Save", "Ctrl+S", Cmd::Save),
        c("Save as…", "Ctrl+Shift+S", Cmd::SaveAs), SEP, c("Import image…", "Ctrl+O", Cmd::Open), c("Import sequence…", "Ctrl+Shift+O", Cmd::ImportSequence),
        c("Export", "Ctrl+E", Cmd::Export), c("Export all images", "Ctrl+Shift+E", Cmd::ExportAll), c("Reload files", "", Cmd::Reload), i("Send to new file…", ""), SEP, i("Project settings…", ""), c("Exit", "Alt+F4", Cmd::Exit)]),
    ("Edit", &[c("Undo", "Ctrl+Z", Cmd::Undo), c("Redo", "Ctrl+Y", Cmd::Redo), SEP, c("Cut", "Ctrl+X", Cmd::Cut), c("Copy", "Ctrl+C", Cmd::Copy), c("Paste", "Ctrl+V", Cmd::Paste),
        c("Duplicate", "Ctrl+D", Cmd::Duplicate), c("Delete", "Del", Cmd::Delete), SEP, c("Select all", "Ctrl+A", Cmd::SelectAll), c("Select upstream", "Shift+U", Cmd::SelectUp),
        c("Select downstream", "Shift+D", Cmd::SelectDown), SEP, c("Command line", "`", Cmd::CommandLine), c("Clear console", "", Cmd::Clear), c("Preferences…", "Ctrl+,", Cmd::Preferences)]),
    ("Graph", &[c("New graph", "", Cmd::NewGraph), c("Add node…", "Tab", Cmd::AddNode), c("Swap node…", "Shift+S", Cmd::Swap), c("Insert dot", ".", Cmd::Dot), c("Add frame", "Shift+F", Cmd::Frame), SEP,
        c("Bake to Image", "F5", Cmd::Merge), c("Unpack as subgraph", "", Cmd::Thaw), c("Unpack into graph", "", Cmd::Unpack), c("Combine into Subgraph", "Ctrl+G", Cmd::Subgraph),
        c("Save as recipe…", "", Cmd::SaveRecipe), SEP, c("Re-run stale", "Shift+F5", Cmd::RerunStale), c("Cancel job", "Esc", Cmd::Cancel), SEP,
        c("View node", "V", Cmd::View), c("Bypass node", "B", Cmd::Bypass), c("Freeze node", "", Cmd::Freeze), c("Rename node…", "F2", Cmd::Rename), SEP,
        c("Open subgraph", "I", Cmd::Into), c("Up one level", "U", Cmd::Up)]),
    // The node groups come first; the app adds them.
    (NODES, &[SEP, i(RECIPES, "")]),
    ("View", &[i("View stretch", ""), c("Apply view as node", "Ctrl+Shift+A", Cmd::ApplyView), SEP,
        c("Zoom in", "+", Cmd::ZoomIn), c("Zoom out", "-", Cmd::ZoomOut), c("Fit", "H", Cmd::Fit), c("Fit graph", "C", Cmd::FitGraph),
        c("Actual pixels 1:1", "1", Cmd::Actual), SEP, c("Next channel", "]", Cmd::Channel(1)), c("Previous channel", "[", Cmd::Channel(-1)), SEP, c("Next image", "PgDn", Cmd::Image(1)), c("Previous image", "PgUp", Cmd::Image(-1)), SEP, i("Dim theme", "")]),
    ("Preview", &[c("Preview Selected", "", Cmd::PreviewSelected), SEP, c("A/B compare", "\\", Cmd::Compare(Compare::Wipe)), c("AOI region", "Alt+Shift+A", Cmd::Compare(Compare::Region)), SEP, c("Move REF to node", "T", Cmd::Template), c("Step back", "Left", Cmd::StepBack),
        c("Step forward", "Right", Cmd::StepForward), c("Pin viewed node", "P", Cmd::Pin), SEP, c("Split: wipe", "", Cmd::Compare(Compare::Wipe)), c("Split: half and half", "", Cmd::Compare(Compare::Halves)), SEP, c("Mask overlay", "M", Cmd::MaskOverlay)]),
    ("Window", &[c("Filmstrip", "F1", Cmd::Filmstrip), c("Properties", "F3", Cmd::Properties), c("Console", "F4", Cmd::Console),
        c("Scopes", "F6", Cmd::Scopes), c("Statistics", "F7", Cmd::Statistics), SEP, c("Image on full window", "F", Cmd::FullImage), c("Graph on full window", "G", Cmd::FullGraph), SEP, h("POP-OUT WINDOWS"),
        c("Viewer window", "", Cmd::Pop(0)), c("Graph window", "", Cmd::Pop(1)), c("Properties window", "", Cmd::Pop(2)), c("Filmstrip window", "", Cmd::Pop(3)), c("Console window", "", Cmd::Pop(4)), c("Scopes window", "", Cmd::Pop(5)), c("Statistics window", "", Cmd::Pop(6)), SEP, c("Larger interface", "Ctrl++", Cmd::Scale(1)), c("Smaller interface", "Ctrl+-", Cmd::Scale(-1)),
        c("Reset Zoom", "Ctrl+0", Cmd::Scale(0)), SEP, c("Image layout", "Shift+1", Cmd::Layout(false)), c("Graph layout", "Shift+2", Cmd::Layout(true)), c("Reset layout", "", Cmd::ResetLayout)]),
    ("Help", &[c("Command reference", "", Cmd::Help), c("Keyboard shortcuts…", "F12", Cmd::Keys), c("Node reference", "", Cmd::NodeReference), c("Expression syntax", "", Cmd::Syntax), SEP, c("Using AstroGraphics in browser", "", Cmd::Docs("guide.html")), c("Docs in browser", "", Cmd::Docs("index.html")), c("Console commands in browser", "", Cmd::Docs("cli.html")), c("Making your own nodes in browser", "", Cmd::Docs("develop.html")), c("Licenses", "", Cmd::Docs("licenses.html")), SEP, c("About", "", Cmd::About)]),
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
    k(CTRL.plus(Modifiers::SHIFT), Key::A, Cmd::ApplyView),
    k(CTRL, Key::A, Cmd::SelectAll),
    k(CTRL, Key::C, Cmd::Copy),
    k(CTRL, Key::X, Cmd::Cut),
    k(CTRL, Key::V, Cmd::Paste),
    k(CTRL, Key::Comma, Cmd::Preferences),
    k(Modifiers::SHIFT, Key::S, Cmd::Swap),
    k(Modifiers::SHIFT, Key::F, Cmd::Frame),
    k(NONE, Key::Period, Cmd::Dot),
    k(CTRL, Key::G, Cmd::Subgraph),
    k(Modifiers::SHIFT, Key::U, Cmd::SelectUp),
    k(Modifiers::SHIFT, Key::D, Cmd::SelectDown),
    k(Modifiers::SHIFT, Key::F5, Cmd::RerunStale),
    k(Modifiers::SHIFT, Key::Num1, Cmd::Layout(false)),
    k(Modifiers::SHIFT, Key::Num2, Cmd::Layout(true)),
    k(NONE, Key::F, Cmd::FullImage),
    k(NONE, Key::C, Cmd::FitGraph),
    k(NONE, Key::F2, Cmd::Rename),
    k(NONE, Key::F9, Cmd::Merge),
    k(CTRL, Key::N, Cmd::New),
    k(NONE, Key::Backtick, Cmd::CommandLine),
    k(NONE, Key::Backslash, Cmd::Compare(Compare::Wipe)),
    k(Modifiers::ALT.plus(Modifiers::SHIFT), Key::A, Cmd::Compare(Compare::Region)),
    k(NONE, Key::V, Cmd::View),
    k(NONE, Key::B, Cmd::Bypass),
    k(NONE, Key::G, Cmd::FullGraph),
    k(NONE, Key::OpenBracket, Cmd::Channel(-1)),
    k(NONE, Key::CloseBracket, Cmd::Channel(1)),
    k(NONE, Key::T, Cmd::Template),
    k(NONE, Key::I, Cmd::Into),
    k(NONE, Key::U, Cmd::Up),
    k(NONE, Key::ArrowLeft, Cmd::Arrow(-1, 0)),
    k(NONE, Key::ArrowRight, Cmd::Arrow(1, 0)),
    k(NONE, Key::ArrowUp, Cmd::Arrow(0, -1)),
    k(NONE, Key::ArrowDown, Cmd::Arrow(0, 1)),
    k(CTRL, Key::Plus, Cmd::Scale(1)),
    k(CTRL, Key::Equals, Cmd::Scale(1)),
    k(CTRL, Key::Minus, Cmd::Scale(-1)),
    k(CTRL, Key::Num0, Cmd::Scale(0)),
    k(CTRL.plus(Modifiers::SHIFT), Key::O, Cmd::ImportSequence),
    k(CTRL, Key::O, Cmd::Open),
    k(CTRL.plus(Modifiers::SHIFT), Key::E, Cmd::ExportAll),
    k(CTRL, Key::E, Cmd::Export),
    k(NONE, Key::PageDown, Cmd::Image(1)),
    k(NONE, Key::PageUp, Cmd::Image(-1)),
    k(CTRL.plus(Modifiers::SHIFT), Key::Z, Cmd::Redo),
    k(CTRL, Key::Z, Cmd::Undo),
    k(CTRL, Key::Y, Cmd::Redo),
    k(CTRL, Key::D, Cmd::Duplicate),
    k(NONE, Key::Delete, Cmd::Delete),
    k(NONE, Key::F5, Cmd::Merge),
    k(NONE, Key::Escape, Cmd::Cancel),
    k(NONE, Key::H, Cmd::Fit),
    k(NONE, Key::Num1, Cmd::Actual),
    k(NONE, Key::Plus, Cmd::ZoomIn),
    k(NONE, Key::Minus, Cmd::ZoomOut),
    k(NONE, Key::F1, Cmd::Filmstrip),
    k(NONE, Key::F3, Cmd::Properties),
    k(NONE, Key::F4, Cmd::Console),
    k(NONE, Key::F6, Cmd::Scopes),
    k(NONE, Key::F7, Cmd::Statistics),
    k(NONE, Key::P, Cmd::Pin),
    k(NONE, Key::M, Cmd::MaskOverlay),
    k(NONE, Key::F12, Cmd::Keys),
];
