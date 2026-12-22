# AstroGraphics

    cargo run --release -- image.tif

A node-based image editor for TIFF, FITS, PNG and JPG, at milestone M6, which is about the way of working: copying,
swapping and framing nodes so far. M5 brought the nodes for single images, with controls to grab in their properties. It cooks on the GPU, with A/B and AOI previews, subgraphs, a command line and project files.

Every node, with its inputs, outputs and parameter ranges, is in the HTML pages of [docs](docs/index.html), one page for each node, linked to
each other; the console commands are in [docs/cli.html](docs/cli.html), and the licenses in
[docs/licenses.html](docs/licenses.html). They open from disk in any browser, and Help > Docs in browser opens them. In the app, the ? next to a node's name shows a short help, and a click on it opens the NODE
REFERENCE window at that node (also Help > Node reference, or `node_reference` in the console).

| Group | Nodes |
| --- | --- |
| BUFFER / IO | Read File, Write, Switch, Input and Output (inside subgraphs) |
| ADJUST | Exposure, Curves, Pixel Math, Levels, Shadows Highlights, Local Contrast, CLAHE, HDR Multiscale, Dehaze, White Balance, Saturation, HSL, Hue Curves, Color Balance, SCNR, Selective Color, Unpurple, Black and White, Invert, Gradient Map, LUT, Background Extract, Background Neutral, Vignette, Lens Profile, Chromatic Aberration, Retouch, Bit Depth, Threshold, Relight, Calibrate |
| GEOMETRY | Crop, Rotate, Resample, Transform |
| FILTER | Gauss, Box, Motion, Radial, Lens and Surface Blur, StarNet, Minimum, Maximum, Unsharp Mask, High Pass, Wavelet Sharpen, Deconvolution, Glow, Convolve, Normal Map, Pixelate, Star Reduction, Synthetic Stars, Diffraction Spikes |
| NOISE | Noise Reduction, Median, Cosmetic Correction, Banding Reduction, Add Noise |
| STRETCH | MTF, GHS, Asinh, Masked Stretch |
| CHANNEL | Layer Merge, Channel Extract, Channel Bind, Channel Mixer, Swizzle, RGB to Luminance, Luminance Insert, Constant |
| MASK | Star Mask, Luminance Mask, Combine Mask, Mask Refine, Linear Gradient, Radial Gradient, Color Range |
| ANALYSIS | Star Detect |
| DATA | Float, Int, Bool, Enum, Vector, Color, Curve, Path |

## Use

- Panels follow the window's size and keep the share you drag them to. The filmstrip and the properties go as
  wide as you pull them, until the room between them is too small for the graph. Ctrl++, Ctrl+- and Ctrl+0 change
  the size of the whole interface (Window menu), and the app remembers it. It starts at 87 % of the design.
- Drop an image on the window or press Ctrl+O. It gets a subgraph of its own, named after the file, and that opens.
  The main graph shows one node per image. Dropping an image that is already there opens its subgraph again.
- A new project is empty. Press Tab over the graph to add nodes, or drop an image there.
- Read File shows what the file holds. Its "data" says whether that is linear, as from a camera, or normalized, so
  already stretched. Auto guesses: linear if the median brightness is below 0.1 and the file has more than 8 bits.
  This changes no pixel. On normalized images the viewer stays in LINEAR, and AUTOSTRETCH leaves them as they are.
- Its "debayer" turns a raw one-channel color sensor image into colors as the file loads (bilinear), with the
  camera's pattern (RGGB, BGGR, GRBG or GBRG). That happens before the previews are made, so they show colors too.
- The viewer starts in LINEAR and shows the values as they are. Linear data is nearly black then, and a button in
  the viewer offers AUTOSTRETCH.
- To read a file directly where you are, add a Read File node and press OPEN FILE.
- Drag from socket to socket to wire nodes. Drag a wire off an input to disconnect it. Right-click to add a node.
- Put a new node on a wire, or drag a node without wires onto one, and it goes into that wire. The wire lights up first.
  Let go of a new wire over empty graph to choose a node for its end.
- Orange nodes are files and baked pixels, white nodes make masks. Blue sockets and wires are RGB, grey ones are mono,
  white ones are masks and violet ones are data. Point at a socket
  to read its type. A wire that fades from grey to blue takes a mono image into a node that works on colors, such as
  Saturation, which then does nothing. The number on a wire is its bit depth.
- Drag with the left button to move a node, or the graph or image where nothing else is. The middle button moves
  them wherever you begin. Drag with the right button to select nodes in a box and open a menu for them. A right-click
  on a node opens the same menu: Combine into Subgraph, Bake to Image and more. Hold a wire, a node or a box at the
  edge of the graph, and the graph moves that way.
- Tab over the graph opens the node search, and Tab again closes it. The arrow keys choose a node and its group.
  After Enter or a click the node follows the mouse until you click; Esc drops it. Shift+Enter also wires it after the
  selected node. The viewer moves to a new node as soon as it has an image.
- V and B view and bypass the selected node, and the V and B flags on a node do the same. A light bar under the flags
  marks the viewed node, and an orange one a bypassed node. V on the viewed node goes back to the node that was viewed
  before. A node is never both: a bypass moves the view to what feeds the node, and back when it is turned on again.
- Graph › Freeze node freezes the selected node, which gets a FREEZE tag, and unfreezes it again.
- F2, or Rename in a node's menu, gives a node another name. C brings the whole graph into sight.
- A click on an output, or on an empty input, picks up a wire. The next click puts it down; Esc or a right-click drops
  it. Dragging works, too.
- With PREVIEW SELECTED over the image, a node is viewed as soon as you select it. Otherwise only V changes the view.
- With several nodes selected, the one closest to the mouse leads: it has the thick outline, its properties show, and V
  and B work on it.
- A frozen node keeps its result while you change things above it, for example to compare with it or to try
  something upstream without moving what is below. It does not make cooking faster: unchanged results are kept anyway.
- Write never runs by itself. Press EXPORT (Ctrl+E). It saves into a folder, under the name you give, or else
  under the image's name with `_edit`. If there is such a file already, the new one gets a number.
- Ctrl+Z undoes every graph change; a whole drag is one step. F5 bakes the selected nodes. Esc cancels.
- \ compares the viewed node with the one that has the REF flag: drag the line, which keeps its place on the image.
  When it is out of sight, a tab at the edge brings it back; a double-click puts it in the middle of the view.
  REF is on the Read File that the viewed node comes from. T puts it on the selected node, where it stays, and T
  again sends it back. Left and Right move it along the chain while you compare.
  `compare_halves` shows both side by side instead.
- Alt+Shift+A shows the viewed node inside a region, over its input. Drag the tab to move the region, the edges to resize it.
- Ctrl+S saves a project (`.nodegraph`, a text file). Images are linked, not copied.

- ] and [ step through the channels of the viewed image: RGB, red, green, blue. The box at the top left of the viewer
  says which one you see, or MONO or MASK.
- AUTOSTRETCH stretches all channels with one black point and one curve, which keeps the colors.
- F12 opens the keyboard shortcuts. The keyboard at the top shows which keys are in use; click Shift, Ctrl or Alt on
  it, or hold them, to see the others, and click a key to see what it runs. In the list, click a key to change it or +
  to add one. A key that another command has moves only after you agree.
- F shows the image on the whole window until you press it again, and Space while you hold it. G does the same as F
  for the graph.
- GRID above the graph sets how strong the dots behind the nodes are, from 0 to 100. Nodes snap to the dots when
  you drag or place them; hold Alt to move them freely.
- The Window menu has two layouts (Shift+1 and Shift+2), one with the image in the middle and one with the graph. In the second one the image
  never gets smaller than its frame. The same menu opens a copy of any panel in a window that stays in front.
- H fits the image. The arrow keys select the next node, except Left and Right during A/B.
- P pins the viewed node: the viewer stays on it, whatever you select, add or open. P again, or V on a node, ends that.
- M lays a mask over the image in a color: that of the selected node, or of the viewed one. A mask that is viewed
  itself lies over the image it was made from. Edit > Preferences has the color.
- F6 opens the scopes below the properties: histogram, waveform, RGB parade and vectorscope, one or all. They follow
  a drag, and show the values as seen after the view stretch, or those of the data. Window > Scopes window has room for
  all of them.
- F7 opens STATISTICS: below the properties and scopes around the image, and between the properties and the image
  around the graph. For each channel of the viewed image: low, high, mean, median, standard deviation, MAD, the
  share of clipped pixels at both ends, the noise (the spread of what is left without neighbors) and SNR, with the
  size and bit depth. It measures the sample the scopes get at the viewer's size, so it costs nothing while you
  drag; previews smooth the noise a little. COPY puts the numbers on the clipboard, and `print_statistics` writes
  them in the console. Stars are counted by STAR DETECT, which shows its count and FWHM.
- Click with Shift, or drag with Shift over empty graph, to add to the selected nodes.
- Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste nodes with the wires between them, also into another project or
  another window of the app. On the clipboard they are text.
- Save as recipe, in the Graph menu and the right-click menu, keeps the selected nodes under a name for every project.
  Recipes are in the node search (Tab), under Nodes > Recipes and in the console. After a node or at the end of a wire
  they connect themselves. Highlight Mask and Custom SCNR come with the app. Each recipe is a file in the `recipes`
  folder beside the settings; Nodes > Recipes > Open recipe folder shows it, to rename, delete or share them.
- Shift+S makes another kind of node out of the selected one. Wires stay, and so do parameters that both have.
- Alt+click on a wire, or . with the mouse over it, puts a dot into it, to lead the wire around other nodes. Its
  sockets show when the mouse is near. A deleted node takes the dots that only led to it or on from it.
  Dots are not in the node search; the console's `add dot` and the node docs still know them.
- Drag any part of a wire sideways to move it, and double-click that wire to let the app choose its way again.
- Double-click a node to show only its name and sockets, and again to show everything. A subgraph opens instead;
  its right-click menu makes it small, and does so for all selected nodes too.
- ` opens the console and puts the cursor there, so that every key types a command. ` again closes it. Around the
  image the console starts hidden; an error or a warning then shows at the bottom, and a click on it opens the console.
- Shift+F puts a frame around the selected nodes and asks for its title. Drag the title to move what is inside, and
  the corner to change the size. A double-click on the title changes it, and the properties have the color.
- Ctrl+, opens the preferences. File > Open recent has the last ten projects.
- APPLY AS NODE turns the view stretch into an MTF node, with one curve for all channels.

## Controls in the properties

- Double-click a slider, a name or a handle to get its default back. F (fine) next to a slider, or Shift while you drag,
  makes it ten times finer.
- Curves has four curves: RGB for all channels, then one each for R, G and B. The buttons only choose which one you edit.
- Levels has the same four sets: black, gamma, white and the range to put out.
- HSL shifts hue, saturation and lightness for all colors, and for eight regions of hue. Drag a region's handles to
  change where it begins and ends.
- Curves and Hue Curves: click to add a point, drag to move it, right-click to remove it.
- Every histogram is live. The stretches, Levels, Curves and Luminance Mask show that of their result, which follows
  while you drag a handle; the thin grey line is the input. Where red, green and blue lie on each other, the image has
  no color cast, and MEDIAN gives the middle value of each channel in numbers. Luminance Mask shows what it selects.
  DARK END spreads out the dark values, where linear data is.
- Color Balance has a wheel each for shadows, midtones and highlights. Double-click one to take its color off.
- Wavelet Sharpen: drag a bar for each size of detail. 1 leaves it as it is, 0 removes it, and more sharpens. The finest
  size is mostly noise, so detail weaker than `noise` times the measured noise is not strengthened. At 0 everything is.
- Crop, the gradients and Vignette: drag the frame on the small picture of the input. So for the center of Radial Blur.
- Retouch works on the image while it is selected and the viewer shows it or its input: a click places a spot,
  a drag paints a row of spots (for a satellite trail; their pixels come from beside the row), a ring drags,
  right-click on a ring removes it, Shift+wheel sizes the next spots and the one under the mouse, and Alt+click
  sets where the last spot takes its pixels. Up to 40 spots, each with its own size. The small picture in its
  properties still works too. Heal takes only the detail from there, Clone the pixels themselves.
- Background Extract fits a smooth sky to a grid of samples, leaves out those on bright objects, and subtracts or
  divides by it. Use it on linear data, and set "show" to Background to see what it takes off. A nebula that fills the
  image looks like sky to it, so keep the degree low then.
- Deconvolution wants linear data too. Set "fwhm" to the width of your stars in pixels.
  Such fine changes do not show in a small view, and a button there offers 100 %.
- Noise Reduction, Deconvolution and Background Extract look at the whole image first, so the preview of a
  halved image can differ a little from the full one.
- Crop, Rotate and Resample change the image's size, so A/B cannot lay such a result over its source. Both images of
  a blend must have one size.
- Bit Depth converts to 8, 16 or 32 bits, and cuts off values below 0 and above 1 for the first two. Threshold has the
  steps and the hard cut to black and white.
- Channel Extract has a switch for each channel. One gives a mono image, several give a color image without the others.
- RGB to Luminance takes the luminance weights, the average, the maximum, or your own weights, and shows them.
- Synthetic Stars and Diffraction Spikes take the stars of a Star Detect node and draw a mono layer. Lay it over the
  image, or over a starless one, with Layer Merge in Screen or Add mode.
- Lens Profile takes the numbers k1 and k2 of a lens profile, as other programs and lens databases give them; the app
  has no database. Chromatic Aberration moves red and blue by pixels at the corners.
- Normal Map takes brightness as height and makes normals, x y z as red green blue. Relight lights the image
  over them from an azimuth and elevation, with ambient, a light color and a highlight. Level places keep their
  brightness; Shade also darkens slopes away from the light, Light only brightens.
- LUT reads .cube files, 1D and 3D. Convolve takes a square of numbers, such as `1 2 1; 2 4 2; 1 2 1`.
- Switch passes on one of four inputs. An Int or Enum node can choose it.
- CLAHE equalizes each tile of the image by itself; "limit" caps the contrast it adds. HDR Multiscale brings down bright
  areas larger than its radius and keeps their detail. Dehaze takes off what even the darkest places nearby have.
- Float, Int and Vector have a min and a max, which set the range of their sliders.
- Data nodes hold a value that drives parameters of other nodes. Drag their wire onto a node and choose the parameter,
  or type `bind`. They work within one graph.

## Subgraphs

I or a double-click opens the selected subgraph, and U goes back out. The tabs above the graph show the open graphs; +
makes a new one, which is a subgraph in MAIN, and × only closes the tab.
Every level has its own viewed node. From outside, a subgraph shows only its output: its Output node, or else the last
node of the stack, marked OUT. SUBGRAPH OUTPUT on a node inside chooses another one, and the same again returns to
that. What comes in from outside arrives at Input nodes. Write nodes exist in the main graph only.

Ctrl+G makes a subgraph of the selected nodes, in the middle of where they were. If several of them have an output, it shows the one you selected last, and
you connect its Output node as you like.

## Baking

F5 bakes the selected nodes into one that keeps its pixels. With several outputs it bakes what is viewed. A baked
node is marked STALE when something above it changes; it never cooks again by itself. RE-RUN (or Shift+F5 for all) does
that. It opens like a subgraph and can be unpacked, so nothing is lost.

The pixels go into a 32-bit TIFF in the `results` folder, see below, and come from there from then on, even without the image
they were made from. The operations stay in the project only to unpack or run again. If the file is
gone when a project opens, it is made again from them. A baked list of stars has no file.

## Filmstrip

FILES shows the images in the folder of the open one, SUBGRAPHS every subgraph at every level with its current output.
The pictures are always stretched, except normalized images and masks, and they change shortly after you stop editing.

- Click a file to open it. Drag it onto the graph to add it there as a subgraph, or onto a Read File node to change its
  file. Esc, or a drop elsewhere, leaves things as they are.
- Click a subgraph to view it, double-click to open it.

The pictures are kept in the `thumbs` folder next to the results. When the app starts it deletes the oldest ones above 200 MB.

## Image sequences

File > Import sequence… (Ctrl+Shift+O) takes a folder, and so does dropping one on the window. The folder becomes one
node in the main graph, a subgraph with a Read Sequence node in it. Open it like any subgraph: the graph inside, and what
follows in the main graph, works on every image of the folder.

- PgDn and PgUp go to the next and the previous image, and so do the buttons in the viewer and a click in the filmstrip.
  Going through the images is no step to undo.
- Images sort by the numbers in their names. ONLY on the Read Sequence node picks those with something in their name,
  such as `ha`.
- EXPORT ALL on the Write node (Ctrl+Shift+E) writes one file for every image, named after it, or with numbers after a
  name of your own. EXPORT still writes only the image that shows. CANCEL keeps what is written. A file that cannot be
  read is reported and left out.
- The export has to go to another folder than the images are in.
- Two sequences in one graph go through their images together, so they need the same number of them.
- Baked and frozen nodes and StarNet results hold the pixels of one image. After a sequence they stop EXPORT ALL, which
  says which node it is.

There is no stacking: every image stays an image of its own.

## StarNet

**Supports StarNet++ CLI Integration:** the STARNET node removes stars with StarNet++ (StarNet2), run as a separate
command-line program. StarNet++ is not included: download and install it from its official site,
<https://starnetastro.com/>.

Setup:

1. Install StarNet2 with its installer, in the folder it suggests (`C:\Program Files\StarNet2`). AstroGraphics finds
   `StarNet2\bin\starnet2.exe` there by itself, or on the PATH, and checks it. Edit > Preferences > STARNET shows which
   program it found.
2. If StarNet2 is somewhere else, the first RUN of a STARNET node asks for its `starnet2.exe`. CHOOSE… under Edit >
   Preferences > STARNET, or CHOOSE PROGRAM… in the node's properties, changes it later; that also takes an older
   StarNet. The app keeps the choice. A STARNET node says NO STARNET while there is none.
3. Add a STARNET node and press RUN. The image goes out and comes back as 16-bit TIFF, so it loses depth, and the node
   says so. The result is baked by itself. Mix, mask and output (starless or stars) change without a new run.

StarNet++ is made by Nikita Misiura. AstroGraphics is not affiliated with or endorsed by StarNet++ or its author.
StarNet++ is used under its own license, which comes with it: not open source, and for astrophotography only. STARNET2
LICENSE in the node's properties opens it. Read it before use.

Results of StarNet and of baking are kept in `%LOCALAPPDATA%\astrographics\results`. Nothing deletes them, and a project only links to them.
The program's path is in `%APPDATA%\astrographics\settings.txt`. Set `ASTROGRAPHICS_DATA` to use another folder for both.
Settings from when the app was called node-editor are copied once. Older results stay in the old folder, because projects
link to them there.

## Licenses

AstroGraphics is under the MIT license, in [LICENSE](../LICENSE). It builds in the Roboto Mono font (SIL Open Font
License 1.1) and about 140 Rust libraries, all under permissive licenses (MIT, Apache-2.0, BSD, Zlib, ISC,
Unicode-3.0); where one offers a choice that includes the GPL, the app takes the permissive side. Their full texts
and copyright lines are in [docs/licenses.html](docs/licenses.html), also under Help > Licenses.
`python tools/licenses.py` writes that page again, and a test fails when a library is missing from it or brings a
license outside the allowed list, so no GPL library can slip in. StarNet++ is not included; it runs under its own
license, from your own install.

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
    sequence "D:\images\lights"
    into
    up
    clear

## How it works

The code has two parts. `src/nodes` holds the nodes, one file each: texts, sockets, parameters, the math as WGSL, and
its own controls if it has any. `src/application` is the app around them, and knows nodes only by what they declare.

| In `src/application` | Job |
| --- | --- |
| `spec.rs`, `params.rs` | What a node declares; the library of parameter types |
| `math.rs` | Formulas that nodes, engine and window share |
| `graph/doc.rs` | Graph, graph commands with undo, cache keys |
| `graph/expr.rs` | Pixel Math parser, with a CPU evaluator and a WGSL translation |
| `graph/merge.rs` | Subgraphs, their levels, baked nodes, and the flat graph the engine gets |
| `graph/project.rs`, `settings.rs` | Project files (version 4; older ones are converted when opened), and what the app remembers on this computer |
| `app.rs`, `app/*.rs` | The window: files, panels, sizes, scripted runs |
| `engine/*.rs` | Cooks on two threads (viewer and export): `cook.rs` makes a node's result, `cache.rs` keeps it, `gpu.rs` runs it |
| `engine/kernels.rs`, `*.wgsl` | Puts the nodes' code into shaders, and the passes that several nodes use |
| `engine/stars.rs`, `starnet.rs` | Star detection and star masks on the CPU; runs the user's StarNet |
| `io/image_io.rs` | TIFF, FITS, PNG and JPG |
| `sequence.rs`, `app/sequences.rs` | Which files make a sequence; going through them and exporting all |
| `thumbs.rs`, `app/strip.rs` | Pictures for the filmstrip, and the filmstrip |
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
| `--windows` | With `--play`, opens copies of panels as real windows and takes pictures of them too |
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

The disabled items arrive with their milestones. Compressed FITS does not load.
