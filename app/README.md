# [APP NAME]

    cargo run --release -- image.tif

A node-based image editor for TIFF and FITS. M1 state: a real graph with six nodes (Read, Exposure,
Curves, Gauss Blur, Layer Blend, Write) that cooks on the GPU.

## Use

- Drop an image on the window or press Ctrl+O. It goes into the Read node that feeds the selected node.
- Drag from socket to socket to wire nodes. Drag a wire off an input to disconnect it. Right-click to add a node.
- V, B and F on a node view, bypass and freeze it. A frozen node keeps its result while you change things above it.
- Curves: click to add a point, drag to move it, right-click to remove it.
- Write never runs by itself. Press EXPORT (Ctrl+E). It will not overwrite a file that a Read node uses.
- Ctrl+Z undoes every graph change; a whole drag is one step. F5 cooks again and rereads changed files. Esc cancels.

## How it works

| File | Job |
| --- | --- |
| `doc.rs` | Graph, node manifests, graph commands with undo, cache keys |
| `engine.rs`, `*.wgsl` | Cooks on two threads (viewer and export), with a cache of a quarter of the memory |
| `image_io.rs` | TIFF and FITS |
| `graph.rs`, `canvas.rs` | Node canvas |
| `props.rs` | Parameter controls drawn from the manifests |

A slider move cooks a preview of at most 2048 px first, then the full image. A newer move stops the full
cook but never a preview, so a fast drag keeps showing results. Exports always use the full image.
Nothing is clamped between nodes. Integer exports clamp and round; float exports do not.

The view stretch is set when you view another node or open a file, and then stays, so that edits show.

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
| View stretch, single move | 6.2 / 9.3 ms | 7.0 / 11.5 ms |
| View stretch, 125 Hz drag | 5.3 / 6.6 ms | 30.2 / 34.8 ms |
| Exposure node, single move | 10.0 / 13.2 ms | 44.1 / 52.2 ms |
| Exposure node, 125 Hz drag | 8.0 / 9.3 ms | 48.2 / 52.5 ms |
| Frame interval, all in motion | 3.2 / 4.0 ms | 16.7 / 18.1 ms |

Times run from the input to the finished GPU frame that shows its result. For the Exposure node that frame
shows the preview. The compositor and display add more.

Full 24 MP cooks take 20 to 75 ms for Exposure, Curves and Layer Blend, and about 220 ms for a blur of radius 6
(`cargo test --release cook_cost -- --ignored --nocapture`). The first cooks after opening a file can take some
300 ms longer, while the GPU memory is set up.

## Not real yet

Masks need a mono image: the mask nodes arrive in M3. AOI, A/B and the other disabled items arrive with their
milestones. Projects cannot be saved yet. Compressed FITS does not load.
