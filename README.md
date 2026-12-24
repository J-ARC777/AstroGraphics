<p align="center"><img src="app/assets/logo.png" alt="AstroGraphics logo" width="160"></p>

# AstroGraphics

## What is AstroGraphics

AstroGraphics is a lightweight, node-based image processor focused on multi-source astrophotography compositing and advanced image processing. Many astrophotography workflows rely on destructive processing, intermediate file management, niche features spread across several programs, limited customization and utilitarian interfaces. AstroGraphics takes a page from the 3D graphics industry and moves the whole processing stack into a single node graph.

With AstroGraphics you can take an image from a linear stack all the way to a final composite, with synthetic luminance, nebulosity processing (through a separate StarNet++ integration), star recomposition, and the full range of standard editing tools to nail the final look, without ever saving an intermediate file or switching software. It is also built to be extended, with documentation for writing your own image processing nodes.

As an amateur astrophotographer with a general interest in understanding image processing better, this is essentially my dream open-source image processing playground.

## Features

**Compositing and multi-file workflow**
- Work with many images in one project: each file opens as its own graph, and all of them come together in the main graph
- Combine stacks from different filters, telescopes or nights, for example LRGB, narrowband, or stars and nebulosity edited apart
- Layer merging with blend modes, opacity and a mask for each layer, and Transform to place images of different sizes on one canvas
- Synthetic luminance, channel combination and star recomposition
- A filmstrip with the files of the folder and every graph in the project; drag a file in to add it
- Image sequences: one graph for a whole folder, exported in one go
- Process Reel Export: a small image of every step of your edit, to share how it was made

**Node graph**
- Non-destructive node graph with a large image processing library: every step stays editable, without files in between
- Subgraphs, recipes (saved groups of nodes), frames, and full undo
- Bake a branch to pixels and unpack it again later
- Data nodes that drive the parameters of several other nodes at once

**Astrophotography**
- Stretches: MTF, GHS, asinh and masked stretch
- Background extraction and neutralization, green noise removal (SCNR), noise reduction, deconvolution and cosmetic correction
- Star detection, star masks, star reduction, synthetic stars and diffraction spikes
- Star removal through a separate StarNet++ installation

**General editing**
- Levels, curves, HSL, hue curves, color balance, selective color, white balance and LUTs
- Masks by brightness, color, gradient or stars
- Sharpening, blurs, local contrast, HDR, dehaze, retouching, lens corrections, crop and transform
- Pixel Math for formulas of your own
- Image Mastering for the final look, with looks you can save

**Viewing**
- Live histograms in the tools, plus waveform, RGB parade, vectorscope and image statistics
- A/B comparison, view of a region, mask overlay, and an automatic stretch for viewing linear data
- GPU processing in 32-bit float

**Files**
- Opens TIFF, FITS, PNG, JPG and DNG; writes TIFF, FITS, PNG and JPG
- Reads and embeds color profiles (sRGB, Display P3, Adobe RGB), and carries EXIF and FITS metadata over, with or without the location

**Customizing**
- Editable keyboard shortcuts, two layouts, pop-out panels and a command console
- Documentation for writing your own nodes

**Not included**
- Stacking, alignment and plate solving: start from stacked images, and align them to each other before you combine them

## AI disclosure

While I know some programming, I could not have built something of this scale to the quality I want on my own, so this beta has been built entirely with artificial intelligence, using Claude Code. Because of that, and because development has moved so quickly, the software is very much an early beta, and I expect a good handful of quirks I haven't run into in testing yet.

The app does not use generative AI to analyze, create or alter images, masks or data in any way. The one exception is the optional StarNet++ integration, a separately installed machine-learning tool for star removal. No generative AI images or features are used, planned or promoted for this software. AI was used extensively to build the software itself, but I want to uphold, as best I can, a culture of limited AI use in astrophotography itself.

## Download and run

AstroGraphics runs on Windows and needs a GPU with Vulkan or DirectX 12. There is no installer: keep `astrographics.exe` and its `docs` folder together, and start the exe. It opens TIFF, FITS, PNG and JPG files, and camera raw as DNG. Proprietary raw formats (CR2, CR3, NEF, ARW, RAF and others) are not supported; convert them to DNG first, for example with the free Adobe DNG Converter.

## Build from source

With [Rust](https://rustup.rs/) and the Visual Studio C++ build tools installed:

```
cd app
cargo build --release
```

The program is then `app/target/release/astrographics.exe`.

## External Feature Integration

**Supports StarNet++ CLI Integration:** the STARNET node removes stars with StarNet++, run as a separate command-line program. It is not included; install it from its official site, <https://starnetastro.com/>. AstroGraphics finds it in its default folder, or asks for it on the first RUN.

StarNet++ is made by Nikita Misiura and comes under its own license. AstroGraphics is not affiliated with or endorsed by StarNet++ or its author.

## Documentation

The documentation is a set of web pages in `app/docs`. Open them from disk in a browser, or from the Help menu in the app.

- [Using AstroGraphics](app/docs/guide.html): controls, wiring, comparing, subgraphs and sequences
- [All nodes](app/docs/index.html), with their inputs, outputs and parameters
- [Making your own nodes](app/docs/develop.html)
- [Console commands](app/docs/cli.html)

## License

AstroGraphics is open source under the [MIT license](LICENSE). The licenses of the font and libraries it uses are in [app/docs/licenses.html](app/docs/licenses.html).
