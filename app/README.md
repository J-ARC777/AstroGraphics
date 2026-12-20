# AstroGraphics

    cargo run --release -- image.tif

A node-based image editor for TIFF and FITS, at milestone M5: the nodes for single images, and controls to grab in
their properties. It cooks on the GPU, with A/B and AOI previews, subgraphs, a command line and project files.

| Group | Nodes |
| --- | --- |
| BUFFER / IO | Read File, Input (inside subgraphs), Write |
| ADJUST | Exposure, Curves, Pixel Math, Levels, Shadows Highlights, Local Contrast, White Balance, Saturation, HSL, Hue Curves, Color Balance, SCNR, Black and White, Invert, Background Extract, Background Neutral, Vignette, Crop, Rotate, Resample, Bit Depth |
| FILTER | Gauss, Box, Motion and Surface Blur, StarNet, Minimum, Maximum, Unsharp Mask, High Pass, Wavelet Sharpen, Deconvolution, Glow |
| NOISE | Noise Reduction, Median, Add Noise |
| STRETCH | MTF, GHS, Asinh |
| CHANNEL | Layer Blend, Extract Channel, Combine RGB, Channel Mixer, Luminance Insert |
| MASK | Star Mask, Lum Range, Mask Merge, Mask Refine, Linear Gradient, Radial Gradient, Color Range |
| ANALYSIS | Star Detect |

## Use

- Panels follow the window's size and keep the share you drag them to. Ctrl++, Ctrl+- and Ctrl+0 change the size of the
  whole interface (Window menu), and the app remembers it. It starts at 87 % of the design.
- Drop an image on the window or press Ctrl+O. It gets a subgraph of its own, named after the file, and that opens.
  The main graph shows one node per image. Dropping an image that is already there opens its subgraph again.
- A new project has an empty Read File node, wired to Write. The first image takes its place.
- Read File shows what the file holds. Its "data" says whether that is linear, as from a camera, or normalized, so
  already stretched. Auto guesses: linear if the middle of some pixels is below 0.1 and the file has more than 8 bits.
  This changes no pixel. The viewer and StarNet use it for their hints.
- The viewer starts in LINEAR and shows the values as they are. Linear data is nearly black then, and a button in
  the viewer offers AUTOSTRETCH.
- To read a file directly where you are, add a Read File node and press OPEN FILE.
- Drag from socket to socket to wire nodes. Drag a wire off an input to disconnect it. Right-click to add a node.
  Let go of a new wire over empty graph to choose a node for its end.
- Blue sockets and wires are RGB, white ones are mono, and round sockets are masks. Point at a socket to read its type.
- Tab over the graph opens the node search, and Tab again closes it. The arrow keys choose a node and its group.
  After Enter or a click the node follows the mouse until you click; Esc drops it. Shift+Enter also wires it after the
  selected node. The viewer moves to a new node as soon as it has an image.
- V, B and F view, bypass and freeze the selected node; so do the flags on it. A frozen node keeps its result while you change things above it.
- Write never runs by itself. Press EXPORT (Ctrl+E). It saves into a folder, under the name you give, or else
  under the image's name with `_edit`. If there is such a file already, the new one gets a number.
- Ctrl+Z undoes every graph change; a whole drag is one step. F5 cooks again and rereads changed files. Esc cancels.
- \ compares the viewed node with the one that has the REF flag: drag the line, which keeps its place on the image.
  When it is out of sight, a tab at the edge brings it back; a double-click puts it in the middle of the view.
  REF is on the Read File that the viewed node comes from. T puts it on the selected node, where it stays, and T
  again sends it back. Left and Right move it along the chain while you compare.
  `compare_halves` shows both side by side instead.
- Alt+Shift+A shows the selected node inside a region, over its input. Drag the tab to move the region, the edges to resize it.
- Ctrl+S saves a project (`.nodegraph`, a text file). Images are linked, not copied.

- H fits the image and the graph. The arrow keys select the next node, except Left and Right during A/B.
- Click with Shift, or drag with Shift over empty graph, to select several nodes.
- APPLY AS NODE turns the view stretch into an MTF node, with one curve for all channels.

## Controls in the properties

- Double-click a slider, a name or a handle to get its default back. ÷10 next to a slider, or Shift while you drag,
  makes it ten times finer.
- Curves has four curves: RGB for all channels, then one each for R, G and B. The buttons only choose which one you edit.
- Levels has the same four sets: black, gamma, white and the range to put out.
- HSL shifts hue, saturation and lightness for all colors, and for eight regions of hue. Drag a region's handles to
  change where it begins and ends.
- Curves and Hue Curves: click to add a point, drag to move it, right-click to remove it.
- The stretches, Levels and Lum Range show their curve over the histogram of the node's input. Drag its handles.
  DARK END spreads out the dark values, where linear data is.
- Color Balance has a wheel each for shadows, midtones and highlights. Double-click one to take its color off.
- Wavelet Sharpen: drag a bar for each size of detail. 1 leaves it as it is, 0 removes it, and more sharpens.
- Crop, the gradients and Vignette: drag the frame on the small picture of the input.

The sliders below do the same, and a drag is one undo step.

## Good to know about the nodes

- Background Extract fits a smooth sky to a grid of samples, leaves out those on bright objects, and subtracts or
  divides by it. Use it on linear data, and set "show" to Background to see what it takes off. A nebula that fills the
  image looks like sky to it, so keep the degree low then.
- Deconvolution wants linear data too. Set "fwhm" to the width of your stars in pixels.
  Such fine changes do not show in a small view, and a button there offers 100 %.
- Noise Reduction, Deconvolution and Background Extract look at the whole image first, so the preview of a
  halved image can differ a little from the full one.
- Crop, Rotate and Resample change the image's size, so A/B cannot lay such a result over its source. Both images of
  a blend must have one size.
- Bit Depth is the only node that cuts off values below 0 and above 1 in images.

## Subgraphs

I or a double-click opens the selected subgraph, and U goes back out. The names above the graph show where you are.
Every level has its own viewed node. From outside, a subgraph shows only its output: the last node of the stack,
marked OUT. "Set as output" on a node inside chooses another one, and the same again returns to the last one.
What comes in from outside arrives at Input nodes; add or delete them to change the subgraph's inputs. Write nodes
exist in the main graph only. The filmstrip lists every subgraph at every level: click to view, double-click to open.

A merged subgraph opens too. Inside, you see its live nodes; outside it keeps its pixels until RE-RUN.

## Merging

F9 merges the selected nodes into one that keeps its pixels, and Ctrl+G makes a live subgraph. The selection must
have one output. A merged node is marked STALE when something above it changes; it never cooks again by itself.
RE-RUN (or Shift+F5 for all) does that. Unpack it as a live subgraph, or back into the graph.

## StarNet

The app contains no StarNet. Get the command-line version yourself, press CHOOSE PROGRAM on a StarNet node, then
RUN. The image goes out and comes back as 16-bit TIFF, so it loses depth, and the node says so. The result merges
by itself. Mix, mask and output (starless or stars) change without a new run.

StarNet has its own license: not open source, and for astrophotography only. Read it before use.

Results are kept in `%LOCALAPPDATA%\astrographics\results`. Nothing deletes them, and a project only links to them.
The program's path is in `%APPDATA%\astrographics\settings.txt`. Set `ASTROGRAPHICS_DATA` to use another folder for both.
Settings from when the app was called node-editor are copied once. Older results stay in the old folder, because projects
link to them there.

## Pixel Math

`v * 2` works on every channel. `R = ...; G = ...; B = ...` sets single channels, and the others stay.
`K = ...` makes a mono image, which can be a mask. Names: `v` or `in1`, `in2`, `in3`, `R G B`, `in2.r`,
`x y w h`, `pi`. Operations without a real result (`1 / 0`, `sqrt(-1)`) give 0. `syntax` in the command line lists
every function.

## Command line

The ` key moves to it. The console shows every edit as a command, and each can be typed again. `help` lists them.

    set exposure_1.exposure v + 0.5
    insert gauss_blur exposure_1
    pm "G = min(G, (R + B) / 2)"
    connect star_mask_1 curves_1:2
    place median 400 80 after exposure_1
    reset exposure_1 gamma
    set write_1.folder "D:\edits"
    merge exposure_1 curves_1
    import "D:\images\m42.tif"
    into
    up

## How it works

The code has two parts. `src/nodes` holds the nodes, one file each: texts, sockets, parameters, the math as WGSL, and
its own controls if it has any. `src/application` is the app around them, and knows nodes only by what they declare.

| In `src/application` | Job |
| --- | --- |
| `spec.rs`, `params.rs` | What a node declares; the library of parameter types |
| `math.rs` | Formulas that nodes, engine and window share |
| `graph/doc.rs` | Graph, graph commands with undo, cache keys |
| `graph/expr.rs` | Pixel Math parser, with a CPU evaluator and a WGSL translation |
| `graph/merge.rs` | Subgraphs, their levels, merged nodes, and the flat graph the engine gets |
| `graph/project.rs`, `settings.rs` | Project files (version 4; older ones are converted when opened), and what the app remembers on this computer |
| `app.rs`, `app/*.rs` | The window: files, panels, sizes, scripted runs |
| `engine/*.rs` | Cooks on two threads (viewer and export): `cook.rs` makes a node's result, `cache.rs` keeps it, `gpu.rs` runs it |
| `engine/kernels.rs`, `*.wgsl` | Puts the nodes' code into shaders, and the passes that several nodes use |
| `engine/stars.rs`, `starnet.rs` | Star detection and star masks on the CPU; runs the user's StarNet |
| `io/image_io.rs` | TIFF and FITS |
| `ui/graph_view.rs`, `canvas.rs` | Node canvas |
| `ui/viewer.rs` | Image view, A/B and AOI |
| `ui/props.rs`, `slider.rs`, `plots.rs` | Draws the parameters; curves, wheels and frames for the nodes' own controls |
| `ui/search.rs`, `cli.rs`, `menus.rs` | Node search, command line, menus and keys |

A new node needs a file in `src/nodes` and one line in `src/nodes/mod.rs`. For many the math is one line too:

```rust
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GAIN",
    group: "ADJUST",
    about: "Multiplies every pixel.",
    words: "brighter",
    params: &[float("gain", 0.0, 4.0, 1.0, 2)],
    work: Work::Pixel(Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return v * $gain; }")),
    ..OP
};
```

It then has sliders, mix, mask, undo, saving, search and previews. `src/nodes/prelude.rs` lists what else it can use.

A slider move cooks what is in sight first, as sharp as the screen can show it, and then the full image. Zoomed in
to 1:1, that first picture has the real pixels. A newer move stops the full cook but never the first one, so a fast
drag keeps showing results. Until the full image is in, the older one shows around the new part. Exports always use
the full image.

All nodes that treat each pixel by itself run together: one pass over the image does up to
32 nodes in a row. Their times are then shares of one pass, marked `~`. A run ends at a node that several others read,
at the input of the node you edit, and at every other kind of node (blur, sizes, Pixel Math). One shader does every
run from a list of steps, so nothing compiles while you work, and runs give the same bits as single nodes.

The cache keeps what takes longest to make for its size and was used last, and above all what the edited node reads.
Its size follows the free memory: an eighth of the memory stays free for other programs, and the cache takes at most
a third. A graphics card with its own memory gets a fixed quarter of the system's memory, up to 8 GB; that is untested.
It does not use the disk.
Nothing is clamped between nodes. Integer exports clamp and round; float exports do not.

The view stretch is set when you view another node or open a file, and then stays, so that edits show.

wgpu fails if work is submitted while it resizes the window's surface. `Gate` in `engine/mod.rs` therefore holds the
engine's GPU work back until the window has painted at its new size. When such a resize fails anyway, wgpu 30.0.2
also loses the callbacks for finished work, so the engine takes an empty queue as an answer too. It never asks for a
single submission: that panics when another thread polls at the same moment.

## Options

| Option | Effect |
| --- | --- |
| `--play script.txt` | Feeds scripted mouse and key input to the app and saves screenshots. Repeat it to play more scripts in the same window, which stays behind the others. See `src/application/play.rs` |
| `--make-sample out.tif` | Writes a synthetic 6000 x 4000 RGB 32-bit float TIFF (288 MB) |
| `--bench --size 2560x1440 --scale 1 --report out.txt` | Runs the scripted benchmark at 2560 x 1440 (about 40 s) and writes the results |
| `--nodes 200` | A chain of that many nodes for `--bench`, instead of 50 nodes in branches |
| `--vsync` | Turns vsync on (off by default) |
| `--screenshot out.tif` | Saves one frame with the whole graph in view |
| `--graph-zoom 0.55` | Graph zoom for `--screenshot`, instead of fitting every node |
| `--size 1920x1200` | Window size for `--bench`, `--screenshot` and `--play`. Without it the window fills the screen except the taskbar |
| `--scale 1` | Size of the interface for this run. Scripts with fixed coordinates need it, and `--size` too |

Set `WGPU_BACKEND` to `vulkan` or `dx12` to choose a backend.

## Results, 19 December 2026

Core i7-1270P, Iris Xe, 32 GB, Vulkan, 2560 x 1440, 6000 x 4000 x 3 float image, 50 real nodes, `--bench`.
This is not the 16 GB reference machine.

| Median / p95 | M3 | M4 |
| --- | --- | --- |
| View stretch, single move | 9.2 / 12.7 ms | 9.5 / 13.1 ms |
| View stretch, 125 Hz drag | 10.5 / 15.2 ms | 10.1 / 14.6 ms |
| Exposure node, single move | 16.0 / 22.0 ms | 15.9 / 21.1 ms |
| Exposure node, 125 Hz drag | 19.2 / 27.2 ms | 20.9 / 31.3 ms |
| Frame interval, all in motion | 6.8 / 10.3 ms | 7.0 / 12.0 ms |

Vsync is off, as by default. Times run from the input to the finished GPU frame that shows its result. For the
Exposure node that frame shows the preview. The compositor and display add more. Both versions ran one after the
other. M3 took about 11 ms for the Exposure drag earlier that day, so compare versions only in one sitting. Windows
halves the speed of background apps; test runs turn that off for themselves and never take the focus.

Larger graphs are where M4 pays. These are chains with a blend and a blur in every ten nodes, with the whole image in
view and no window (`NODES=50 cargo test --release graph_cost -- --ignored --nocapture`), one run each, M3 → M4:

| Nodes, edited node | First move | Median move in a drag | Full image |
| --- | --- | --- | --- |
| 12, second | 485 → 18 ms | 25 → 15 ms | 914 → 520 ms |
| 12, last exposure | 111 → 11 ms | 3 → 2 ms | 112 → 122 ms |
| 50, second | 877 → 93 ms | 77 → 39 ms | 3952 → 829 ms |
| 50, last exposure | 912 → 93 ms | 14 → 9 ms | 1877 → 352 ms |
| 200, second | 2460 → 719 ms | 926 → 154 ms | 8494 → 2913 ms |
| 200, last exposure | 2089 → 478 ms | 20 → 9 ms | 7249 → 326 ms |

In the window, a move at the top of 200 nodes shows after about 330 ms (`--bench --nodes 200`). While full images cook
there, single frames can take up to 0.1 s: the first use of a new 300 MB texture holds up all other GPU work. The
engine therefore submits at most one such texture at a time.

Full 24 MP cooks take 20 to 75 ms for Exposure, Curves and Layer Blend, and about 220 ms for a blur of radius 6
(`cargo test --release cook_cost -- --ignored --nocapture`). The first cooks after opening a file can take some
300 ms longer, while the GPU memory is set up. Finding stars in 24 MP takes about 60 ms, plus reading the image back.

## Not real yet

These nodes of the design do not exist yet:

- for a later astro pass: SPCC, plate solving, align to a reference node. Stacking is not planned.
- local histogram equalization (CLAHE), HDR multiscale, dehaze, LUT, gradient map, lens profiles and chromatic aberration,
  radial and lens blur, free convolution kernels, synthetic stars, diffraction spikes, the DATA group, switches, retouching.

The disabled items arrive with their milestones. StarNet was tested only with a stand-in program so far.
Compressed FITS does not load.
