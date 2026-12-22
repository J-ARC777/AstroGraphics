<p align="center"><img src="app/assets/logo.png" alt="AstroGraphics logo" width="160"></p>

# AstroGraphics

## What is AstroGraphics

AstroGraphics is a lightweight node-based image processor with a focus on multi-source astrophotography compositing workflows and other advanced image processing features. While many modern software packages and editing pipelines for astrophotography rely on destructive processing, intermediary file storage, niche features spread across different software, limited customizability, and utilitarian UX, the goal of AstroGraphics was to take a page from the 3D graphics industry and move the entire processing stack into a node-based architecture. With AstroGraphics you can take an image all the way from a linear stack to a final composite with synthetic luminance frames, nebulosity processing (separate StarNet++ integration), star re-composition, and the whole host of standard editing suite features to nail down the final look, all without ever having to save out an intermediary file or jump software. Additionally, the software is intended to be fully modular and customizable to your specific needs, including documentation for how to write custom image processing nodes. As an amateur astrophotographer with a general interest in better understanding image processing, this platform is essentially intended to be my dream open-source image processing playground.

## AI Disclosure

While I know some programming, I could not have built anything of this scale to the quality I want for the end product, so this beta version of the program has been entirely built through the use of Artificial Intelligence (AI) and Claude Code. As such, and especially with this being such a rapid app development, the software is most definitely in an early beta phase and I expect there to be a large handful of quirks I may have not yet encountered in testing.

This app does not rely on any form of active generative AI to analyze, generate and/or otherwise modify/alter images, masks, or data in any way (besides allowing a StarNet++ integration). No generative AI images and/or features are used or planned/promoted for this software. While AI was used extensively to create the software itself, I want to uphold as best I can a general culture of limited AI use in astrophotography itself.

## Download and run

AstroGraphics runs on Windows and needs a GPU with Vulkan or DirectX 12. There is no installer: keep `astrographics.exe` and its `docs` folder together, and start the exe. It opens TIFF, FITS, PNG and JPG files.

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
