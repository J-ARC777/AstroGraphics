# The console

Press the backtick key (`` ` ``) to open the console, type a command, and press Enter. While the cursor is in the
console every key types there; the same key closes it, and Esc gives the keys back to the app. Every command does the same
thing as a menu item or a mouse action, and can be undone with Ctrl+Z. `help` lists the commands in the app, and
`syntax` shows the Pixel Math syntax.

The nodes and their parameters are in [nodes/README.md](nodes/README.md).

## Names

- A node is named by its title in lowercase, with `_` for spaces: EXPOSURE 1 is `exposure_1` and READ FILE 1 is
  `read_file_1`. Case does not matter.
- A node type is named by its console name, such as `exposure`, `gauss_blur` or `star_detect`. The node pages list
  each one.
- `<node>:2` means the node's second input. Without a number, the first input is meant.
- Paths with spaces go in quotes: `open "D:\My Images\m42.tif"`.
- A command works in the graph that is open. `into` opens the selected subgraph, and `up` goes back out.

## Adding and wiring nodes

| Command | What it does |
| --- | --- |
| `add <type> [x y]` | Adds a node, at a place in the graph if you give one. `add curves` |
| `insert <type> <node>` | Adds a node after another one. What that one fed takes the new node instead. `insert asinh exposure_1` |
| `place <type> <x> <y> after <node>` | The same as `insert`, at a place. |
| `place <type> <x> <y> from <node>` | Adds a node at a place, fed by a node whose other wires stay. |
| `place <type> <x> <y> into <node>[:input]` | Adds a node at a place that feeds an input. |
| `place_on <type> <x> <y> <from> <to>[:input]` | Adds a node into the wire from one node to an input of another. `place_on invert 900 80 curves_1 layer_blend_1` |
| `splice <node> <from> <to>[:input]` | Puts a node into the wire from one node to an input of another. |
| `connect <from> <to>[:input]` | Wires a node's output to an input. `connect star_detect_1 star_mask_1` |
| `disconnect <node>[:input]` | Takes the wire off an input. |
| `duplicate <node>` | Copies a node with its parameters. |
| `delete <node>…` | Deletes nodes. What they fed takes their first input, so a chain stays wired. |
| `move <node> <x> <y>` | Moves a node to a place. |
| `shift <node>… <dx> <dy>` | Moves several nodes by the same distance. |
| `shrink <node>…` | Shows only the names and sockets of nodes. |
| `expand <node>…` | Shows small nodes whole again. |
| `route <node>[:input] [x y x …]` | Says where the wire to an input turns, counted from its start; the last of several x from its end. Without numbers the app chooses. `route curves_1 50 90 -24` |
| `stretch <node> <shadows> <midtones> <highlights>` | Adds an MTF stretch with these numbers after a node. |

## Parameters

| Command | What it does |
| --- | --- |
| `set <node>.<parameter> <value>` | Sets a parameter. In numbers, `v` is the current value: `set exposure_1.exposure v + 0.5`. Options are named: `set retouch_1.mode clone`. Rows count from 1: `set layer_merge_1.opacity2 0.5`. `mix` is the MIX slider, from 0 to 1. |
| `reset <node> [parameter…]` | Puts parameters back to those of a new node; all of them without names. |
| `setall <node> <parameter> <value> …` | Sets several parameters of one node as one undo step. |
| `bind <data node>[.part] <node>.<parameter>` | Lets a data node drive a parameter. `bind float_1 exposure_1.exposure` |
| `unbind <node>.<parameter>` | Gives the parameter back to its slider. |
| `add_row <node>` | Adds a row to a node with rows, such as Layer Merge. |
| `remove_row <node> <row>` | Removes a row. |
| `pm "<expression>"` | Sets the selected Pixel Math node, or adds one after the selected node. `pm "$T * 0.5"` |

## Viewing

| Command | What it does |
| --- | --- |
| `view <node>` | Shows a node's result in the viewer. |
| `bypass <node>` | Lets the image pass through the node unchanged. If the node is viewed, the view goes to what feeds it. On a bypassed node it does the same as `unbypass`. |
| `unbypass <node>` | Turns a bypassed node on again. |
| `freeze <node>` | Keeps the node's result as it is while what is above it changes. On a frozen node it does the same as `unfreeze`. |
| `unfreeze <node>` | Lets a frozen node follow what is above it again. |
| `rename <node> <name>` | Gives a node another name. `rename exposure_1 First Exposure` |
| `swap <node> <type>` | Makes another type of node out of one. Its wires and the parameters that both have stay. `swap gauss_blur_1 box_blur` |
| `frame <node>…` | Puts a frame around nodes. |
| `output <node>` | Inside a subgraph: makes the node its output. |

## Subgraphs and baking

| Command | What it does |
| --- | --- |
| `subgraph <node>…` | Puts nodes into a subgraph that stays live. |
| `merge <node>…` | Bakes nodes to an image, a 32-bit file in the results folder. Unpack brings the nodes back. |
| `unpack <node>` | Puts the nodes of a subgraph or a baked node back into the graph. |
| `unpack_as_subgraph <node>` | Turns a baked node back into a live subgraph. |
| `rerun <node>` | Bakes a baked node again from its nodes. |
| `import <image>` or `import "<image>" x y` | Puts an image into the graph as a subgraph of its own. |

## Sequences

| Command | What it does |
| --- | --- |
| `sequence <folder>` or `sequence "<folder>" x y` | Puts the images of a folder into the graph as a sequence, a subgraph with a Read Sequence node. An image picks the folder that it is in, and shows first. |
| `image <number>` | Shows an image of the sequence, counted from 1. `next_image` and `previous_image` go one further. |
| `export_all [node]` | Exports a Write node once for every image of its sequence. |

## Recipes

| Command | What it does |
| --- | --- |
| `recipe <name> [after <node>]` | Adds the nodes of a recipe, in the middle of the graph or after a node. `recipe Highlight Mask after exposure_1` |
| `save_recipe <name>` | Saves the selected nodes as a recipe. One with the same name is replaced. Without a name it asks for one. |
| `recipes` | Lists the recipes. |
| `recipe_folder` | Opens the folder with the recipes. Each is a file with its name. |

## StarNet

| Command | What it does |
| --- | --- |
| `starnet <node>` | Runs a StarNet node. |
| `result <node> <file>` | Gives a StarNet node a result that was made elsewhere. |
| `starnet_program <file>` | Says where the StarNet program is. |

## Files

| Command | What it does |
| --- | --- |
| `open <file>` | Opens an image or a project. |
| `save <file>` | Saves the project under a name. |
| `export [node]` | Writes the result of a node, or of the selected one, to a file. |

## Commands without values

These do what the menu item or key of the same name does, often on the selected node.

| Group | Commands |
| --- | --- |
| Files | `new` `open_project` `open` `save` `save_as` `export` `reload` `exit` |
| Sequences | `import_sequence` `next_image` `previous_image` `export_all` |
| Editing | `undo` `redo` `copy` `cut` `paste` `duplicate` `delete` `bake` `cook` `merge_selection` `make_subgraph` `rerun_stale` `clear` `cancel` |
| Selecting | `select_all` `select_upstream` `select_downstream` |
| Recipes | `save_recipe` `recipes` `recipe_folder` |
| Nodes | `swap_node` `insert_dot` `add_frame` `view` `bypass` `freeze` `template` `apply_view` `into` `up` `new_graph` |
| Viewer | `preview_selected` `zoom_in` `zoom_out` `fit` `actual` `compare` `compare_halves` `aoi` `step_back` `step_forward` `next_channel` `previous_channel` `pin` `mask_overlay` |
| Layout | `full_image` `full_graph` `fit_graph` `image_layout` `graph_layout` `filmstrip` `properties` `console` `scopes` `statistics` `print_statistics` `reset_layout` `pop_viewer` `pop_graph` `pop_properties` `pop_filmstrip` `pop_console` `pop_scopes` `pop_statistics` |
| Interface | `preferences` `larger_interface` `smaller_interface` `usual_interface` |
| Help | `help` `syntax` `node_reference` `keyboard_shortcuts` |

`template` makes the selected node the A/B reference. `cook` and `bake` both bake the selection.

## Starting the app

```powershell
astrographics.exe [image or project] [--size 1920x1200] [--scale 1.25] [--play script.txt]
```

- `--size` sets the window size, and `--scale` the size of the interface, from 0.5 to 3.
- `--play` feeds a script of mouse and key input to the app, for checking the interface. Each line is one of
  `click x y`, `rclick x y`, `dclick x y`, `drag x1 y1 x2 y2`, `hold x1 y1 x2 y2`, `release x y`, `move x y`,
  `wheel x y amount`, `type text`, `key Name [ctrl] [shift] [alt]`, `wait` (about 40 frames), `size w h` and `shot file.tif`.
