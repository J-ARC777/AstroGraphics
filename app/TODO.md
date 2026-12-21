# To do

Requests that are queued, in the user's words where it helps. Strike them off as they land.

## Hotkeys
- Finish and check the keyboard shortcuts window (Help › Keyboard shortcuts, F12): rebinding, conflicts, reset.
  Maybe a keyboard picture of the keys in use.
- F toggles the full-window image; Space shows it while held (instead of holding F).
- C centers the graph.
- Shift+1 / Shift+2 switch between the image and graph layouts.
- F2 renames a node, subgraphs most of all. Right-click › Rename too.

## Graph look
- No white node when selected: a bar below the V/B buttons, above the text. Orange when the node is bypassed.
- A node cannot be both viewed and bypassed.
- Subgraph nodes clearly labeled SUBGRAPH and in their own color, a purple that differs from the lavender of
  analysis nodes (for example #b07cc6 with a dark plum fill). A baked subgraph keeps its baked look.
- Darker background colors.
- The wire stays straight longer after an output before it turns.
- Drag a wire out of an output (as well as into an input), and drop a wire between two nodes as a click does.

## Viewer and layout
- A small, quiet tag "Use [ ] to toggle channels" to the right of the RGB channel readout.
- Switching to the graph layout centers the image.
- Full-window image: show a proxy at once, or a loading bar, instead of a delay.
- No underlines under the first letters of the menus.
- No "AstroGraphics" badge in the menu bar.

## Console
- Room below the last line, so what is typed stands apart from what ran.
- Always scrolled to the last line.
- Toggles say what they did: "unfreeze" and not "freeze" again (bypass and view too).

## Properties
- The fine button reads F, not ÷10.
- RGB to Luminance: moving a slider resized the window, maybe the histogram.

## Nodes
- Layer Merge: a Color blend mode. Label the inputs A and B, so it is clear that B is laid over A.
- Rename Lum Range to Luminance Mask.
- Crop: common ratios.
- Opening a subgraph views its last node, not its first.
- Baked images offer no subgraph actions and cannot bake themselves again.
- Check: Levels after a bypassed Exposure looked far too dark until Levels was touched again. Could be a stale
  histogram or cached measurement.
