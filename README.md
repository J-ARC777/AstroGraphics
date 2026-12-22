<p align="center"><img src="app/assets/logo.png" alt="AstroGraphics logo" width="160"></p>

# AstroGraphics

## What is AstroGraphics

AstroGraphics is a lightweight, node-based image processor focused on multi-source astrophotography compositing and advanced image processing. Many astrophotography workflows rely on destructive processing, intermediate file management, niche features spread across several programs, limited customization and utilitarian interfaces. AstroGraphics takes a page from the 3D graphics industry and moves the whole processing stack into a node graph.

With AstroGraphics you can take an image from a linear stack all the way to a final composite, with synthetic luminance, nebulosity processing (through a separate StarNet++ integration), star recomposition, and the full range of standard editing tools to nail the final look, without ever saving an intermediate file or switching software. It is also built to be extended, with documentation for writing your own image processing nodes.

As an amateur astrophotographer with a general interest in understanding image processing better, this is essentially my dream open-source image processing playground.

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
