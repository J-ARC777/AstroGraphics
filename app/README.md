# M0: UI and GPU spike

    cargo run --release -- image.tif

| Option | Effect |
| --- | --- |
| `--make-sample out.tif` | Writes a synthetic 6000 x 4000 RGB 32-bit float TIFF (288 MB) |
| `--bench --report out.txt` | Runs the scripted benchmark at 2560 x 1440 (about 20 s) and writes the results |
| `--vsync` | Turns vsync on (off by default) |
| `--screenshot out.tif` | Saves one frame with the whole graph in view |
| `--graph-zoom 0.55` | Graph zoom for `--screenshot`, instead of fitting every node |
| `--size 1920x1200` | Window size for `--bench` and `--screenshot` |

Set `WGPU_BACKEND` to `vulkan` or `dx12` to choose a backend.

## Results, 18 December 2026

Core i7-1270P, Iris Xe, 32 GB, 2560 x 1440, 6000 x 4000 x 3 float image, 50 nodes.
This is not the 16 GB reference machine. A repeat run gave a 4.9 ms drag median with vsync off, so expect 5 to 11 ms.

| Vulkan | Vsync on | Vsync off |
| --- | --- | --- |
| Single slider move to finished GPU frame, median / p95 | 8.3 / 13.1 ms | 8.7 / 12.2 ms |
| 125 Hz slider drag, median / p95 | 31.0 / 35.2 ms | 11.2 / 15.4 ms |
| Frame interval with viewer, graph and slider all moving, median / p99 | 16.5 / 22.6 ms | 4.9 / 8.2 ms |

An earlier DX12 run was slower for single moves: 20.9 ms median, against 6.6 ms on Vulkan.

Latency ends when the GPU finishes the frame. The desktop compositor and the display add more.
During a drag it counts from the oldest move not yet shown, so it is a pessimistic figure.

The table predates the graph canvas change that scales every line with the zoom. Runs after it, on a
busier PC, gave 60 fps with vsync on, and 101 to 162 fps and 9 to 14 ms drag medians with it off.
Drawing the 50-node graph alone costs about 2 ms of CPU per frame
(`cargo test --release -- --ignored --nocapture draw_cost`).

## Not real yet

Nodes are placeholders and nothing cooks. MIX, the curve, the AOI box and disabled menu items are layout only.
The stretch, histogram, file list, memory, latency and load progress are real.
