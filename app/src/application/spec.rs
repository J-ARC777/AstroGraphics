//! What a node declares. The files in `src/nodes` use this, the parameter library and `nodes::prelude`,
//! and nothing else of the app. The app in turn knows nodes only by their [`Spec`].
use std::ops::Range;

use egui::{TextureHandle, Ui};

use crate::application::engine::stars::Stars;
use crate::application::graph::doc::{Node, plain};
use crate::application::io::image_io::Planes;
use crate::application::looks::Look;
use crate::application::math::Tones;
use crate::application::params::{Param, ParamKind};
use crate::nodes::{KINDS, Kind, SPECS};

/// What a node is for. The graph shows each class in its own way.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Class {
    Buffer,
    Live,
    Analysis,
    Mask,
    /// Holds values, no pixels.
    Data,
}

/// What goes through a wire.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ty {
    Image,
    Mask,
    Data,
    Points,
}

/// Categories in the menus and the search dialog.
pub const GROUPS: [&str; 11] = [
    "BUFFER / IO",
    "ADJUST",
    "GEOMETRY",
    "FILTER",
    "NOISE",
    "STRETCH",
    "CHANNEL",
    "MASK",
    "ANALYSIS",
    "DATA",
    "SUBGRAPHS",
];

/// Answers whether a parameter shows, or one of its options.
pub type Offers = fn(&Node, usize, Option<usize>) -> bool;

pub struct Spec {
    pub name: &'static str,
    /// One of [`GROUPS`].
    pub group: &'static str,
    /// What the node does, in a sentence.
    pub about: &'static str,
    /// Other words people may search for.
    pub words: &'static str,
    pub class: Class,
    pub inputs: &'static [Ty],
    /// It has as many image inputs as it needs, up to this number: one is always open. 0 for a node with those above.
    pub grows: usize,
    pub output: Option<Ty>,
    /// The first input only says how large the result is. Without a wire, [`Doc::lend_sizes`] finds an image for that.
    ///
    /// [`Doc::lend_sizes`]: crate::application::graph::doc::Doc
    pub free: bool,
    /// For a node with several outputs: their names, and the choice among the parameters whose first options are
    /// these. That choice says what the view shows; a wire always carries the output that it comes from.
    pub outputs: Option<(usize, &'static [&'static str])>,
    pub channels: Channels,
    pub params: &'static [Param],
    /// Named sets of its numbers. With any, the node has a list of them, and the user can save more.
    pub looks: &'static [Look],
    /// The parameters, an image and a mask input repeat for every row.
    pub rows: bool,
    /// Leaves an image without colors alone.
    pub only_color: bool,
    pub work: Work,
    /// A control of its own above the sliders.
    pub panel: Option<Panel>,
    /// For nodes that change small things only: how large those are, in pixels of the image. Where that is
    /// less than a pixel on the screen, nothing of the node can show, and the app says so.
    pub detail: Option<fn(&Node) -> f32>,
    /// Which parameters show, and which options of a choice, when that depends on the others: asked with the
    /// parameter's place, and then with that of each option too.
    pub offers: Option<Offers>,
    /// Called after a parameter got a new value, with its place, to bring others in line with it.
    pub settle: Option<fn(&mut Node, usize)>,
    /// Turns the parameters of an older project into those of today, as text. With the last version of
    /// project files that needs it.
    pub old: Option<(u32, Older)>,
}

/// A pixel op with the host's mix and mask. Other specs start from this one.
pub const OP: Spec = Spec {
    name: "",
    group: "",
    about: "",
    words: "",
    class: Class::Live,
    inputs: &[Ty::Image, Ty::Mask],
    grows: 0,
    output: Some(Ty::Image),
    free: false,
    outputs: None,
    channels: Channels::Same,
    params: &[],
    looks: &[],
    rows: false,
    only_color: false,
    work: Work::Group,
    panel: None,
    detail: None,
    offers: None,
    settle: None,
    old: None,
};
/// Makes a mask from an image.
pub const MASK: Spec =
    Spec { class: Class::Mask, inputs: &[Ty::Image], output: Some(Ty::Mask), channels: Channels::One, ..OP };

/// Holds values for the parameters of other nodes.
pub const DATA: Spec = Spec { group: "DATA", class: Class::Data, inputs: &[], output: None, work: Work::Data, ..OP };

/// Channels of the result.
#[derive(Clone, Copy)]
pub enum Channels {
    /// As the first input.
    Same,
    One,
    Three,
    /// As the image input that has most.
    Most,
    /// The parameters decide, with the channels of the first input.
    Count(fn(&Node, u32) -> u32),
}

impl Channels {
    /// How many a new node of this kind makes from a color image, unless that depends on more.
    pub fn of_new(self, kind: Kind) -> Option<u32> {
        match self {
            Channels::One => Some(1),
            Channels::Three => Some(3),
            Channels::Count(f) => Some(f(&Node::new(kind, String::new(), Default::default()), 3)),
            Channels::Same | Channels::Most => None,
        }
    }
}

pub type Older = fn(Vec<String>) -> Vec<String>;
/// The numbers of a pixel op, and a note for the user.
pub type Numbers = fn(&Node, &Measured) -> (Vec<f32>, Option<String>);
/// Draws a panel. Returns what its handles changed: which parameter, and its new value.
pub type Draw = fn(&mut Ui, &Node, Option<&Behind>) -> Vec<(usize, f32)>;

/// How the engine makes a node's result.
#[derive(Clone, Copy)]
pub enum Work {
    /// Each pixel by itself. Shares a pass with its neighbors.
    Pixel(Pixel),
    /// The same, with other images: one step for each of them.
    Layers(Pixel, fn(&Node) -> Vec<Layer>),
    /// Each pixel by itself, with numbers from a look at the whole image, and a note about them.
    Measured(Pixel, Numbers),
    /// Passes that look at other pixels nearby. The last one gets the mix and the mask. None: nothing changes.
    Passes(fn(&Node, &At, &mut Chain)),
    /// Makes an image of another size or direction.
    Geometry(fn(&Node, [u32; 2]) -> Warp),
    // The engine does the rest itself.
    Read,
    Write,
    Input,
    Output,
    /// Passes its input on, whatever that is.
    Dot,
    /// Only something to look at in the graph.
    Frame,
    Group,
    Math,
    StarNet(Pixel),
    Stars,
    /// A mono image drawn on the processor from the stars of the first input.
    Drawn(Drawing),
    /// Passes on the input that its first parameter chooses. The graph follows it; nothing cooks.
    Switch,
    Data,
}

/// Draws an image from a list of stars: the node, the stars in pixels of the full image, the size of the
/// image to draw, and how many pixels of the full image one of its pixels stands for.
pub type Drawing = fn(&Node, &Stars, [usize; 2], f32) -> Vec<f32>;

/// A pixel op.
#[derive(Clone, Copy)]
pub struct Pixel {
    /// WGSL with `fn pixel(v: vec3f, p: vec2u) -> vec3f`. `v` is the color, with all three the same in a mono
    /// image, and `p` the place. `$name` reads a number. `nodes.wgsl` lists what else there is. Functions
    /// beside `pixel` need names that no other node uses.
    pub code: &'static str,
    /// Names of the numbers. Empty: the node's parameters, in their order.
    pub names: &'static [&'static str],
    /// The numbers. `None` when the node would change nothing.
    pub args: fn(&Node, &At) -> Option<Vec<f32>>,
}

impl Pixel {
    /// Reads the parameters as they are.
    pub const fn of(code: &'static str) -> Self {
        Self { code, names: &[], args: |n, _| Some(plain_args(n)) }
    }
}

/// Numbers and choices of a node, in their order.
pub fn plain_args(n: &Node) -> Vec<f32> {
    (0..n.params.len()).map(|i| n.float(i) + n.choice(i) as f32).collect()
}

/// A step of a pixel op that reads another image, in WGSL `other(p)`.
pub struct Layer {
    pub args: Vec<f32>,
    pub mix: f32,
    /// Number of the mask's input.
    pub mask: Option<usize>,
    /// Number of the image's input.
    pub other: usize,
    /// What to call the image when it is missing, if the node cannot do without.
    pub needs: Option<&'static str>,
}

/// The size at which a node cooks.
#[derive(Clone, Copy)]
pub struct At<'a> {
    /// How many pixels of the full image one pixel stands for, along a side.
    pub scale: f32,
    pub full: [u32; 2],
    /// For a chain that asked for it with [`Chain::noise`].
    pub look: Option<&'a Measured>,
}

impl At<'_> {
    /// Width by height of the image.
    pub fn aspect(&self) -> f32 {
        self.full[0] as f32 / self.full[1] as f32
    }
}

/// What a look at the whole image found.
#[derive(Debug)]
pub struct Measured {
    /// Middle value of each channel.
    pub median: Vec<f32>,
    /// Spread of the noise of each channel, at the size it was measured.
    pub noise: Vec<f32>,
    /// The same in each wavelet layer: of the brightness, and of what each channel has beside it. Only for a chain
    /// that asked for it with [`Chain::layers`].
    pub layers: Vec<[f32; 4]>,
    /// A small copy of the image.
    pub small: Planes,
}

/// One pass over the image.
pub struct Kernel {
    /// WGSL with `fn kernel(p: vec2u) -> vec3f`. `load_src(p)` and `near(p)` read the image it works on,
    /// `load_other(p)` the node's input, `load_third(p)` and `load_extra3(p)` further ones.
    /// `$name` reads a number, or use `args` itself.
    pub code: &'static str,
    pub names: &'static [&'static str],
    /// How many pixels away it looks.
    pub reach: fn(&[f32]) -> u32,
}

/// One pass of a filter. It reads image `from` and, if it needs more, those in `with`. Image 0 is the
/// node's input, and pass number i makes image i + 1.
pub struct Pass {
    pub kernel: &'static Kernel,
    pub args: Vec<f32>,
    pub from: usize,
    pub with: Vec<usize>,
    /// Texel reads per pixel and channel.
    pub cost: f32,
}

#[derive(Default)]
pub struct Chain {
    pub passes: Vec<Pass>,
    /// The noise of the image decides something. `At` has it then.
    pub noise: bool,
    /// So does the noise of each wavelet layer.
    pub layers: bool,
}

impl Chain {
    /// Returns the number of the new image.
    pub fn add(&mut self, kernel: &'static Kernel, args: Vec<f32>, from: usize, with: &[usize], cost: f32) -> usize {
        self.passes.push(Pass { kernel, args, from, with: with.to_vec(), cost });
        self.passes.len()
    }

    /// Asks for a measurement of the noise. Returns it for red, green and blue; zeros while it is not known.
    pub fn noise(&mut self, at: &At) -> [f32; 3] {
        self.noise = true;
        at.look.map_or([0.0; 3], |m| [0, 1, 2].map(|i| m.noise[i.min(m.noise.len() - 1)]))
    }

    /// Asks for a measurement of the noise in each wavelet layer. Returns it; nothing while it is not known.
    pub fn layers(&mut self, at: &At) -> Vec<[f32; 4]> {
        (self.noise, self.layers) = (true, true);
        at.look.map_or(vec![], |m| m.layers.clone())
    }

    /// How far the passes look sideways.
    pub fn reach(&self) -> u32 {
        let mut far = vec![0u32];
        for p in &self.passes {
            let before = p.with.iter().chain([&p.from]).map(|i| far[*i]).max().unwrap();
            far.push((p.kernel.reach)(&p.args) + before);
        }
        far[far.len() - 1]
    }
}

pub const SAMPLING: &[&str] = &["Lanczos", "Bicubic", "Bilinear", "Nearest", "Area"];
/// The place of Nearest in [`SAMPLING`].
pub const NEAREST: usize = 3;

/// Where the pixels of an image come from: `at = m * p + t`, in pixels of the full images.
/// The longest side of an image that the GPU can hold, from the device once it is there.
pub static GPU_LIMIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(16384);

/// The same, as a number.
pub fn gpu_limit() -> u32 {
    GPU_LIMIT.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Warp {
    pub size: [u32; 2],
    pub m: [[f32; 2]; 2],
    pub t: [f32; 2],
    /// One of [`SAMPLING`].
    pub sampling: usize,
}

impl Warp {
    /// How far around a place to look in the source, in its pixels. A smaller image averages what it leaves out.
    pub fn support(&self, shrink: f32) -> f32 {
        let widen = shrink.max(1.0);
        match self.sampling {
            0 => 3.0 * widen,
            1 => 2.0 * widen,
            2 => widen,
            4 => 0.5 * widen,
            _ => 0.0,
        }
    }
}

/// The advanced part of a node's properties, such as handles on a curve.
#[derive(Clone, Copy)]
pub struct Panel {
    /// Draws the node's input, so the app has to look at that.
    pub shows_input: bool,
    pub draw: Draw,
    /// Which parameters get a slider below it, when not all do.
    pub sliders: Option<fn(&Ui, &Node) -> Range<usize>>,
}

/// What the node gets as its input.
pub struct Behind {
    /// For each channel, to see what a curve makes of it.
    pub tones: Vec<Tones>,
    /// Some pixels of a color image.
    pub some: Vec<[f32; 3]>,
    pub picture: TextureHandle,
    /// The whole image, in pixels.
    pub size: [u32; 2],
}

impl Kind {
    /// The names of the outputs, for a kind that has several.
    pub fn outputs(self) -> &'static [&'static str] {
        self.spec().outputs.map_or(&[], |o| o.1)
    }

    pub fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.spec().name
    }
    /// The name in commands and project files.
    pub fn id(self) -> String {
        plain(self.name())
    }
    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.to_lowercase();
        let id = match id.as_str() {
            "read" => "read_file", // names from before
            "remove_green" => "scnr",
            "combine_rgb" => "channel_bind",
            "extract_channel" => "channel_extract",
            "mask_merge" => "combine_mask",
            "layer_blend" => "layer_merge",
            "lum_range" => "luminance_mask",
            id => id,
        };
        KINDS.into_iter().chain([Kind::Group]).find(|k| k.id() == id)
    }
    pub fn group(self) -> &'static str {
        self.spec().group
    }
    pub fn class(self) -> Class {
        self.spec().class
    }
    /// Parameters of the node, or of one row.
    pub fn params(self) -> &'static [Param] {
        self.spec().params
    }

    /// It makes files, and nothing comes out of it in the graph.
    pub fn writes(self) -> bool {
        matches!(self.spec().work, Work::Write)
    }

    /// Its image comes from a file.
    pub fn reads(self) -> bool {
        matches!(self.spec().work, Work::Read)
    }

    /// The result has another size, or its pixels are in other places.
    pub fn moves_pixels(self) -> bool {
        matches!(self.spec().work, Work::Geometry(_))
    }

    /// Its properties show what comes in.
    pub fn shows_input(self) -> bool {
        self.spec().panel.is_some_and(|p| p.shows_input)
            || self.params().iter().any(|p| matches!(p.kind, ParamKind::Curve))
    }

    /// Gets the host's mix and mask strip. A node with rows has an opacity and a mask in each of them,
    /// which do the same job.
    pub fn has_strip(self) -> bool {
        matches!(self.spec().inputs, [Ty::Image, Ty::Mask, ..])
    }

    /// Can show its effect inside a region, over its own input. A mask made from an image shows over that image.
    pub fn previews(self) -> bool {
        // A region over the input makes no sense where the pixels moved, or where the input is no picture.
        let pictures = matches!(self.spec().inputs.first(), Some(Ty::Image | Ty::Mask));
        let masks = self.spec().inputs.first() == Some(&Ty::Mask);
        (self.class() == Class::Live || self.class() == Class::Mask && pictures || masks) && !self.moves_pixels()
    }
}

/// By name, so that a new node does not change the keys of the others in saved projects.
impl std::hash::Hash for Kind {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.name().hash(h);
    }
}
