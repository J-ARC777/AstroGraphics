# [APP NAME]

    cargo run --release -- image.tif

A node-based image editor for TIFF and FITS. M2 state: a real graph with seven nodes (Read, Exposure,
Curves, Gauss Blur, Layer Blend, Pixel Math, Write) that cooks on the GPU, with A/B and AOI previews, a command
line and project files.

## Use

- Drop an image on the window or press Ctrl+O. It goes into the Read node that feeds the selected node.
- Drag from socket to socket to wire nodes. Drag a wire off an input to disconnect it. Right-click to add a node.
- Tab over the graph opens the node search. Enter adds the node at the cursor, Shift+Enter puts it after the
  selected node.
- V, B and F on a node view, bypass and freeze it. A frozen node keeps its result while you change things above it.
- Curves: click to add a point, drag to move it, right-click to remove it.
- Write never runs by itself. Press EXPORT (Ctrl+E). It will not overwrite a file that a Read node uses.
- Ctrl+Z undoes every graph change; a whole drag is one step. F5 cooks again and rereads changed files. Esc cancels.
- A compares the viewed node with a reference: drag the line. Left and Right step the reference along the chain.
  `compare_halves` shows both side by side instead.
- Q shows the selected node inside a region, over its input. Drag the tab to move the region, the edges to resize it.
- Ctrl+S saves a project (`.nodegraph`, a text file). Images are linked, not copied.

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

## How it works

| File | Job |
| --- | --- |
| `doc.rs` | Graph, node manifests, graph commands with undo, cache keys |
| `expr.rs` | Pixel Math parser, with a CPU evaluator and a WGSL translation |
| `cli.rs`, `search.rs` | Command line and node search |
| `project.rs` | Project files |
| `viewer.rs` | Image view, A/B and AOI |
| `engine.rs`, `*.wgsl` | Cooks on two threads (viewer and export), with a cache of a quarter of the memory |
| `image_io.rs` | TIFF and FITS |
| `graph.rs`, `canvas.rs` | Node canvas |
| `props.rs` | Parameter controls drawn from the manifests |

A slider move cooks a preview of at most 2048 px first, then the full image. A newer move stops the full
cook but never a preview, so a fast drag keeps showing results. Exports always use the full image.
Nothing is clamped between nodes. Integer exports clamp and round; float exports do not.

The view stretch is set when you view another node or open a file, and then stays, so that edits show.

wgpu fails if work is submitted while it resizes the window's surface. `Gate` in `engine.rs` therefore holds the
engine's GPU work back until the window has painted at its new size.

## Options

| Option | Effect |
| --- | --- |
| `--play script.txt` | Feeds scripted mouse and key input to the app and saves screenshots. See `src/play.rs` |
| `--make-sample out.tif` | Writes a synthetic 6000 x 4000 RGB 32-bit float TIFF (288 MB) |
| `--bench --report out.txt` | Runs the scripted benchmark at 2560 x 1440 (about 40 s) and writes the results |
| `--vsync` | Turns vsync on (off by default) |
| `--screenshot out.tif` | Saves one frame with the whole graph in view |
| `--graph-zoom 0.55` | Graph zoom for `--screenshot`, instead of fitting every node |
| `--size 1920x1200` | Window size for `--bench` and `--screenshot` |

Set `WGPU_BACKEND` to `vulkan` or `dx12` to choose a backend.

## Results, 18 December 2026

Core i7-1270P, Iris Xe, 32 GB, Vulkan, 2560 x 1440, 6000 x 4000 x 3 float image, 50 real nodes, `--bench`.
This is not the 16 GB reference machine.

| Median / p95 | Vsync off (default) | Vsync on |
| --- | --- | --- |
| View stretch, single move | 6.8 / 8.7 ms | 7.4 / 12.0 ms |
| View stretch, 125 Hz drag | 5.4 / 6.8 ms | 30.6 / 35.2 ms |
| Exposure node, single move | 10.3 / 14.1 ms | 44.0 / 52.1 ms |
| Exposure node, 125 Hz drag | 9.1 / 11.5 ms | 48.2 / 52.7 ms |
| Frame interval, all in motion | 3.1 / 3.9 ms | 16.7 / 17.9 ms |

Times run from the input to the finished GPU frame that shows its result. For the Exposure node that frame
shows the preview. The compositor and display add more.

Full 24 MP cooks take 20 to 75 ms for Exposure, Curves and Layer Blend, and about 220 ms for a blur of radius 6
(`cargo test --release cook_cost -- --ignored --nocapture`). The first cooks after opening a file can take some
300 ms longer, while the GPU memory is set up.

## Not real yet

Masks need a mono image: the mask nodes arrive in M3. The disabled items arrive with their milestones.
AOI still cooks the whole image, not only the region. Compressed FITS does not load.
