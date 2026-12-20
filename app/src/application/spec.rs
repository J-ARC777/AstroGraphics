//! The nodes that need no code of their own in `doc.rs`: what they are called, their sockets and parameters.
//! What they do to pixels is in `filters.rs`.
use crate::application::graph::doc::{Kind, Param, ParamKind};
use crate::application::ui::graph_view::{Class, Ty};

/// How the engine makes a node's result.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Work {
    /// Each pixel by itself. Shares a pass with its neighbors.
    Pixel,
    /// Each pixel by itself, after a look at the whole image.
    Measured,
    /// Passes that look at other pixels nearby.
    Passes,
    /// Makes an image of another size or direction.
    Geometry,
}

pub struct Spec {
    pub kind: Kind,
    pub name: &'static str,
    pub group: &'static str,
    /// What it does, and other words people may search for.
    pub about: (&'static str, &'static str),
    pub inputs: &'static [Ty],
    pub output: Ty,
    pub params: &'static [Param],
    pub work: Work,
}

impl Spec {
    /// With the host's mix and mask: the second socket is the mask.
    pub fn strip(&self) -> bool {
        self.inputs.len() > 1 && self.inputs[1] == Ty::Mask
    }
    pub fn class(&self) -> Class {
        if self.output == Ty::Mask { Class::Mask } else { Class::Live }
    }
}

const fn f(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    Param { name, kind: ParamKind::Float { min, max, default, decimals } }
}
const fn c(name: &'static str, options: &'static [&'static str]) -> Param {
    Param { name, kind: ParamKind::Choice(options) }
}

const ONE: &[Ty] = &[Ty::Image];
const STRIP: &[Ty] = &[Ty::Image, Ty::Mask];
const OFF_ON: &[&str] = &["Off", "On"];
const ON_OFF: &[&str] = &["On", "Off"];
pub const SAMPLING: &[&str] = &["Lanczos", "Bicubic", "Bilinear", "Nearest"];

macro_rules! specs {
    ($($kind:ident $name:literal $group:literal $about:literal $words:literal $work:ident $inputs:expr => $out:ident [$($p:expr),* $(,)?])*) => {
        /// In menu order.
        pub const SPECS: &[Spec] = &[$(Spec {
            kind: Kind::$kind, name: $name, group: $group, about: ($about, $words), inputs: $inputs,
            output: Ty::$out, params: &[$($p),*], work: Work::$work,
        }),*];
    };
}

specs! {
    Levels "LEVELS" "ADJUST" "Sets black, white and middle brightness, and the range to put out."
        "histogram gamma contrast" Pixel STRIP => Image
        [f("black", 0.0, 1.0, 0.0, 4), f("gamma", 0.1, 5.0, 1.0, 2), f("white", 0.0, 1.0, 1.0, 4),
         f("out_black", 0.0, 1.0, 0.0, 3), f("out_white", 0.0, 1.0, 1.0, 3)]
    ShadowsHighlights "SHADOWS HIGHLIGHTS" "ADJUST" "Lifts shadows and holds back highlights, and keeps local contrast."
        "recover fill light tone" Passes STRIP => Image
        [f("shadows", -1.0, 1.0, 0.3, 2), f("highlights", -1.0, 1.0, 0.3, 2), f("radius", 1.0, 200.0, 40.0, 0)]
    LocalContrast "LOCAL CONTRAST" "ADJUST" "Strengthens or softens structures of about this size."
        "clarity texture detail" Passes STRIP => Image
        [f("amount", -1.0, 3.0, 0.5, 2), f("radius", 1.0, 200.0, 30.0, 0), c("midtones", ON_OFF)]
    WhiteBalance "WHITE BALANCE" "ADJUST" "Makes the image warmer or cooler, and corrects green or magenta casts."
        "temperature tint color cast" Pixel STRIP => Image
        [f("temperature", -100.0, 100.0, 0.0, 1), f("tint", -100.0, 100.0, 0.0, 1),
         f("red", 0.1, 4.0, 1.0, 3), f("green", 0.1, 4.0, 1.0, 3), f("blue", 0.1, 4.0, 1.0, 3)]
    Saturation "SATURATION" "ADJUST" "Makes colors stronger or weaker. Vibrance works most on the weak ones."
        "vibrance color vivid" Pixel STRIP => Image
        [f("saturation", 0.0, 4.0, 1.0, 2), f("vibrance", -1.0, 1.0, 0.0, 2)]
    Hsl "HSL" "ADJUST" "Turns every hue, and changes saturation and lightness." "hue saturation lightness color" Pixel STRIP => Image
        [f("hue", -180.0, 180.0, 0.0, 1), f("saturation", -1.0, 1.0, 0.0, 2), f("lightness", -2.0, 2.0, 0.0, 2)]
    HueCurves "HUE CURVES" "ADJUST" "Changes hue, saturation and lightness of single colors with curves over the hue."
        "selective color hsl" Pixel STRIP => Image
        [Param { name: "hue", kind: ParamKind::Hue }, Param { name: "saturation", kind: ParamKind::Hue },
         Param { name: "lightness", kind: ParamKind::Hue }]
    ColorBalance "COLOR BALANCE" "ADJUST" "Colors shadows, midtones and highlights with one wheel each."
        "lift gamma gain wheels grade" Pixel STRIP => Image
        [f("lift_r", -0.5, 0.5, 0.0, 3), f("lift_g", -0.5, 0.5, 0.0, 3), f("lift_b", -0.5, 0.5, 0.0, 3),
         f("gamma_r", 0.2, 5.0, 1.0, 3), f("gamma_g", 0.2, 5.0, 1.0, 3), f("gamma_b", 0.2, 5.0, 1.0, 3),
         f("gain_r", 0.0, 4.0, 1.0, 3), f("gain_g", 0.0, 4.0, 1.0, 3), f("gain_b", 0.0, 4.0, 1.0, 3)]
    RemoveGreen "REMOVE GREEN" "ADJUST" "Takes off green, or magenta, that the other channels do not explain."
        "scnr cast unpurple magenta noise" Pixel STRIP => Image
        [f("amount", 0.0, 1.0, 1.0, 2), c("color", &["Green", "Magenta"]), c("limit", &["Average", "Maximum"]),
         c("brightness", &["Keep", "Change"])]
    BlackWhite "BLACK AND WHITE" "ADJUST" "Turns color into grey, with a weight for each channel." "monochrome grey desaturate" Pixel STRIP => Image
        [f("red", -2.0, 2.0, 0.2126, 3), f("green", -2.0, 2.0, 0.7152, 3), f("blue", -2.0, 2.0, 0.0722, 3)]
    Invert "INVERT" "ADJUST" "Turns the image into its negative." "negative" Pixel STRIP => Image []
    Background "BACKGROUND EXTRACT" "ADJUST" "Fits a smooth sky to dark places in the image and takes it off."
        "gradient removal light pollution dbe abe flatten" Measured STRIP => Image
        [c("model", &["Polynomial", "Spline"]), f("degree", 1.0, 5.0, 2.0, 0), f("samples", 6.0, 40.0, 20.0, 0),
         f("tolerance", 0.5, 5.0, 2.0, 1), f("smoothing", 0.0, 1.0, 0.3, 2), c("correction", &["Subtract", "Divide"]),
         c("show", &["Corrected", "Background"])]
    Neutralize "BACKGROUND NEUTRAL" "ADJUST" "Makes the sky grey by shifting the channels to one level."
        "neutralize color cast" Measured STRIP => Image
        [c("level", &["Average", "Darkest"])]
    Vignette "VIGNETTE" "ADJUST" "Darkens or brightens the edges, also to correct a lens." "falloff edges finish" Pixel STRIP => Image
        [f("amount", -2.0, 2.0, -0.5, 2), f("size", 0.0, 1.5, 0.5, 2), f("softness", 0.01, 1.5, 0.6, 2),
         f("x", 0.0, 1.0, 0.5, 3), f("y", 0.0, 1.0, 0.5, 3)]
    Crop "CROP" "ADJUST" "Cuts the image to a rectangle." "geometry frame trim" Geometry ONE => Image
        [f("left", 0.0, 1.0, 0.0, 4), f("top", 0.0, 1.0, 0.0, 4), f("right", 0.0, 1.0, 1.0, 4), f("bottom", 0.0, 1.0, 1.0, 4)]
    Rotate "ROTATE" "ADJUST" "Turns and flips the image. The canvas grows so that nothing is lost."
        "geometry flip mirror straighten turn" Geometry ONE => Image
        [c("turn", &["0", "90", "180", "270"]), f("angle", -45.0, 45.0, 0.0, 2),
         c("flip", &["None", "Horizontal", "Vertical"]), c("sampling", SAMPLING)]
    Resample "RESAMPLE" "ADJUST" "Makes the image larger or smaller." "geometry resize scale bin" Geometry ONE => Image
        [f("scale", 0.05, 4.0, 0.5, 3), c("sampling", SAMPLING)]
    BitDepth "BIT DEPTH" "ADJUST" "Rounds to whole steps, as an integer file would. Cuts off below 0 and above 1."
        "quantize posterize dither" Pixel ONE => Image
        [f("bits", 1.0, 16.0, 8.0, 0), c("dither", OFF_ON)]

    BoxBlur "BOX BLUR" "FILTER" "Averages a square around each pixel." "smooth" Passes STRIP => Image [f("radius", 0.0, 100.0, 3.0, 0)]
    MotionBlur "MOTION BLUR" "FILTER" "Averages along a line." "directional smear" Passes STRIP => Image
        [f("length", 0.0, 200.0, 20.0, 0), f("angle", -90.0, 90.0, 0.0, 1)]
    SurfaceBlur "SURFACE BLUR" "FILTER" "Smooths areas and leaves edges alone." "bilateral smooth edge" Passes STRIP => Image
        [f("radius", 1.0, 12.0, 4.0, 1), f("range", 0.001, 0.5, 0.05, 3)]
    Minimum "MINIMUM" "FILTER" "Takes the darkest value nearby. Shrinks stars." "erode morphology star reduction" Passes STRIP => Image
        [f("radius", 0.0, 50.0, 1.0, 0)]
    Maximum "MAXIMUM" "FILTER" "Takes the brightest value nearby." "dilate morphology" Passes STRIP => Image [f("radius", 0.0, 50.0, 1.0, 0)]
    Unsharp "UNSHARP MASK" "FILTER" "Sharpens by adding the difference from a blurred copy." "sharpen detail" Passes STRIP => Image
        [f("radius", 0.3, 50.0, 2.0, 1), f("amount", 0.0, 5.0, 0.8, 2), f("threshold", 0.0, 0.1, 0.0, 4)]
    HighPass "HIGH PASS" "FILTER" "Keeps only structures smaller than the radius, around middle grey." "detail overlay" Passes STRIP => Image
        [f("radius", 0.3, 100.0, 5.0, 1), f("grey", 0.0, 1.0, 0.5, 2)]
    Wavelets "WAVELET SHARPEN" "FILTER" "Strengthens or weakens detail of each size by itself." "atrous multiscale layers detail" Passes STRIP => Image
        [f("1px", -1.0, 5.0, 0.0, 2), f("2px", -1.0, 5.0, 0.5, 2), f("4px", -1.0, 5.0, 0.3, 2), f("8px", -1.0, 5.0, 0.0, 2),
         f("16px", -1.0, 5.0, 0.0, 2), f("noise", 0.0, 5.0, 0.0, 1)]
    Deconvolve "DECONVOLUTION" "FILTER" "Reverses the blur of air and optics, for linear data (Richardson-Lucy)."
        "sharpen restore psf" Passes STRIP => Image
        [f("fwhm", 1.0, 12.0, 3.0, 2), f("iterations", 1.0, 50.0, 10.0, 0), f("protect", 0.0, 10.0, 2.0, 1)]
    Glow "GLOW" "FILTER" "Lets bright parts shine into their surroundings." "bloom orton halation soft" Passes STRIP => Image
        [f("radius", 1.0, 200.0, 30.0, 0), f("amount", 0.0, 2.0, 0.4, 2), f("above", 0.0, 1.0, 0.5, 2),
         c("mode", &["Screen", "Add", "Soft light"])]

    Denoise "NOISE REDUCTION" "NOISE" "Takes off noise on each scale. It measures the noise by itself."
        "denoise wavelet smooth luminance chroma" Passes STRIP => Image
        [f("luminance", 0.0, 10.0, 2.0, 1), f("color", 0.0, 10.0, 3.0, 1), f("scales", 1.0, 6.0, 4.0, 0)]
    Median "MEDIAN" "NOISE" "Takes the middle value nearby. Removes hot pixels." "despeckle cosmetic" Passes STRIP => Image
        [f("radius", 1.0, 3.0, 1.0, 0)]
    AddNoise "ADD NOISE" "NOISE" "Adds grain. The same seed gives the same grain." "grain film dither" Pixel STRIP => Image
        [f("amount", 0.0, 0.5, 0.02, 4), c("shape", &["Gaussian", "Uniform"]), c("color", &["Mono", "Color"]), f("seed", 0.0, 999.0, 1.0, 0)]

    Extract "EXTRACT CHANNEL" "CHANNEL" "Puts out one channel as a mono image, which can be a mask." "split channel to mask" Pixel ONE => Image
        [c("channel", &["Red", "Green", "Blue", "Luminance", "Maximum", "Saturation"])]
    Combine "COMBINE RGB" "CHANNEL" "Makes a color image from three mono images: red, green, blue." "merge channels narrowband sho hoo" Pixel
        &[Ty::Image, Ty::Image, Ty::Image] => Image []
    Mixer "CHANNEL MIXER" "CHANNEL" "Makes each channel from a mix of all three." "swizzle matrix swap" Pixel STRIP => Image
        [f("red_r", -2.0, 2.0, 1.0, 3), f("red_g", -2.0, 2.0, 0.0, 3), f("red_b", -2.0, 2.0, 0.0, 3),
         f("green_r", -2.0, 2.0, 0.0, 3), f("green_g", -2.0, 2.0, 1.0, 3), f("green_b", -2.0, 2.0, 0.0, 3),
         f("blue_r", -2.0, 2.0, 0.0, 3), f("blue_g", -2.0, 2.0, 0.0, 3), f("blue_b", -2.0, 2.0, 1.0, 3)]
    LumInsert "LUMINANCE INSERT" "CHANNEL" "Gives the first image the brightness of the second and keeps its colors." "lrgb combine" Pixel
        &[Ty::Image, Ty::Mask, Ty::Image] => Image [c("colors", &["Ratio", "Offset"])]

    LinearGradient "LINEAR GRADIENT" "MASK" "A mask that fades from one point to another." "graduated ramp" Pixel ONE => Mask
        [f("x1", 0.0, 1.0, 0.5, 3), f("y1", 0.0, 1.0, 0.2, 3), f("x2", 0.0, 1.0, 0.5, 3), f("y2", 0.0, 1.0, 0.8, 3), c("invert", OFF_ON)]
    RadialGradient "RADIAL GRADIENT" "MASK" "An oval mask with a soft edge." "ellipse circle vignette" Pixel ONE => Mask
        [f("x", 0.0, 1.0, 0.5, 3), f("y", 0.0, 1.0, 0.5, 3), f("width", 0.01, 1.5, 0.3, 3), f("height", 0.01, 1.5, 0.3, 3),
         f("softness", 0.0, 1.0, 0.5, 2), c("invert", OFF_ON)]
    ColorRange "COLOR RANGE" "MASK" "Selects pixels by their hue." "hue select" Pixel ONE => Mask
        [f("hue", 0.0, 360.0, 0.0, 0), f("width", 1.0, 180.0, 40.0, 0), f("softness", 1.0, 180.0, 30.0, 0),
         f("saturation", 0.0, 1.0, 0.1, 2), c("invert", OFF_ON)]
}

impl Kind {
    pub fn spec(self) -> Option<&'static Spec> {
        SPECS.iter().find(|s| s.kind == self)
    }
    pub fn work(self) -> Option<Work> {
        self.spec().map(|s| s.work)
    }
}
