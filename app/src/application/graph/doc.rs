//! The image graph: node manifests, typed wires, and edits that can be undone.
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Pos2, pos2, vec2};

use crate::application::graph::expr::Program;
use crate::application::graph::merge::Group;
use crate::application::spec::{Spec, Work};
use crate::application::ui::graph_view::{Class, Ty};

pub type NodeId = u32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Read,
    Exposure,
    Curves,
    Blur,
    Blend,
    Write,
    Math,
    Mtf,
    Ghs,
    Asinh,
    Stars,
    StarMask,
    Luma,
    MaskMerge,
    MaskRefine,
    StarNet,
    // The ones in `nodes.rs`.
    Levels,
    ShadowsHighlights,
    LocalContrast,
    WhiteBalance,
    Saturation,
    Hsl,
    HueCurves,
    ColorBalance,
    RemoveGreen,
    BlackWhite,
    Invert,
    Background,
    Neutralize,
    Vignette,
    Crop,
    Rotate,
    Resample,
    BitDepth,
    BoxBlur,
    MotionBlur,
    SurfaceBlur,
    Minimum,
    Maximum,
    Unsharp,
    HighPass,
    Wavelets,
    Deconvolve,
    Glow,
    Denoise,
    Median,
    AddNoise,
    Extract,
    Combine,
    Mixer,
    LumInsert,
    LinearGradient,
    RadialGradient,
    ColorRange,
    /// Inside a subgraph: what comes in from outside.
    Input,
    /// A subgraph or merged run. Made from other nodes, never added by itself.
    Group,
}

/// The kinds that can be added, in menu order.
pub const KINDS: [Kind; 55] = [
    Kind::Read,
    Kind::Input,
    Kind::Write,
    Kind::Exposure,
    Kind::Curves,
    Kind::Math,
    Kind::Blur,
    Kind::StarNet,
    Kind::Mtf,
    Kind::Ghs,
    Kind::Asinh,
    Kind::Blend,
    Kind::Luma,
    Kind::StarMask,
    Kind::MaskMerge,
    Kind::MaskRefine,
    Kind::Stars,
    Kind::Levels,
    Kind::ShadowsHighlights,
    Kind::LocalContrast,
    Kind::WhiteBalance,
    Kind::Saturation,
    Kind::Hsl,
    Kind::HueCurves,
    Kind::ColorBalance,
    Kind::RemoveGreen,
    Kind::BlackWhite,
    Kind::Invert,
    Kind::Background,
    Kind::Neutralize,
    Kind::Vignette,
    Kind::Crop,
    Kind::Rotate,
    Kind::Resample,
    Kind::BitDepth,
    Kind::BoxBlur,
    Kind::MotionBlur,
    Kind::SurfaceBlur,
    Kind::Minimum,
    Kind::Maximum,
    Kind::Unsharp,
    Kind::HighPass,
    Kind::Wavelets,
    Kind::Deconvolve,
    Kind::Glow,
    Kind::Denoise,
    Kind::Median,
    Kind::AddNoise,
    Kind::Extract,
    Kind::Combine,
    Kind::Mixer,
    Kind::LumInsert,
    Kind::LinearGradient,
    Kind::RadialGradient,
    Kind::ColorRange,
];

/// Categories in the menus and the search dialog.
pub const GROUPS: [&str; 10] =
    ["BUFFER / IO", "ADJUST", "FILTER", "NOISE", "STRETCH", "CHANNEL", "MASK", "ANALYSIS", "DATA", "SUBGRAPHS"];

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Float(f32),
    Choice(usize),
    Path(PathBuf),
    /// Control points, sorted by x.
    Curve(Vec<[f32; 2]>),
    /// A Pixel Math program.
    Expr(String),
}

pub enum ParamKind {
    Float {
        min: f32,
        max: f32,
        default: f32,
        decimals: usize,
    },
    Choice(&'static [&'static str]),
    Open,
    Save,
    Curve,
    /// A curve over the hue circle. One half changes nothing.
    Hue,
    Expr,
}

pub struct Param {
    pub name: &'static str,
    pub kind: ParamKind,
}

impl Param {
    fn default(&self) -> Value {
        match self.kind {
            ParamKind::Float { default, .. } => Value::Float(default),
            ParamKind::Choice(_) => Value::Choice(0),
            ParamKind::Open | ParamKind::Save => Value::Path(PathBuf::new()),
            ParamKind::Curve => Value::Curve(vec![[0.0, 0.0], [1.0, 1.0]]),
            ParamKind::Hue => Value::Curve(vec![[0.0, 0.5], [1.0, 0.5]]),
            ParamKind::Expr => Value::Expr("v".into()),
        }
    }

    fn check(&self, v: &Value) -> Result<(), String> {
        let ok = match (&self.kind, v) {
            (ParamKind::Float { min, max, .. }, Value::Float(v)) => {
                return if (min..=max).contains(&v) {
                    Ok(())
                } else {
                    Err(format!("{} goes from {min} to {max}", self.name))
                };
            }
            (ParamKind::Choice(o), Value::Choice(i)) => *i < o.len(),
            (ParamKind::Open | ParamKind::Save, Value::Path(_)) => true,
            (ParamKind::Curve | ParamKind::Hue, Value::Curve(p)) => {
                (2..=MAX_POINTS).contains(&p.len())
                    && p.iter().flatten().all(|v| v.is_finite())
                    && p.windows(2).all(|q| q[1][0] > q[0][0])
            }
            (ParamKind::Expr, Value::Expr(s)) => return Program::parse(s).map(|_| ()),
            _ => false,
        };
        if ok { Ok(()) } else { Err(format!("that value is not valid for {}", self.name)) }
    }

    /// The value as the console and project files show it.
    pub fn show(&self, v: &Value) -> String {
        match (v, &self.kind) {
            (Value::Float(v), _) => format!("{v}"),
            (Value::Choice(i), ParamKind::Choice(o)) => o[*i].to_lowercase(),
            (Value::Choice(i), _) => format!("{i}"),
            (Value::Path(p), _) => format!("\"{}\"", p.display()),
            (Value::Curve(c), _) => c.iter().map(|[x, y]| format!("{x},{y}")).collect::<Vec<_>>().join(" "),
            (Value::Expr(s), _) => format!("\"{s}\""),
        }
    }

    /// Reads what [`Param::show`] writes. `number` reads a number.
    pub fn read(&self, text: &str, number: &dyn Fn(&str) -> Result<f32, String>) -> Result<Value, String> {
        let text = text.trim();
        let bare = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
        let value = match self.kind {
            ParamKind::Float { .. } => Value::Float(number(text)?),
            ParamKind::Choice(o) => Value::Choice(
                o.iter()
                    .position(|n| n.eq_ignore_ascii_case(bare))
                    .ok_or_else(|| format!("{} is one of: {}", self.name, o.join(", ").to_lowercase()))?,
            ),
            ParamKind::Open | ParamKind::Save => Value::Path(bare.into()),
            ParamKind::Expr => Value::Expr(bare.into()),
            ParamKind::Curve | ParamKind::Hue => {
                let point = |p: &str| {
                    let (x, y) = p.split_once(',')?;
                    Some([x.parse().ok()?, y.parse().ok()?])
                };
                let points: Option<Vec<_>> = bare.split_whitespace().map(point).collect();
                Value::Curve(points.ok_or("a curve is a list of points, such as 0,0 0.5,0.6 1,1")?)
            }
        };
        self.check(&value)?;
        Ok(value)
    }
}

pub const MAX_POINTS: usize = 16;
pub const MAX_ROWS: usize = 4;
pub const MODES: &[&str] =
    &["Normal", "Add", "Subtract", "Multiply", "Screen", "Overlay", "Lighten", "Darken", "Difference"];
pub const DEPTHS: &[&str] = &["32F", "16", "8"];

const OFF_ON: ParamKind = ParamKind::Choice(&["Off", "On"]);
const MASK_OPS: &[&str] = &["Add", "Intersect", "Subtract"];

const fn float(name: &'static str, min: f32, max: f32, default: f32, decimals: usize) -> Param {
    Param { name, kind: ParamKind::Float { min, max, default, decimals } }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Read => "READ FILE",
            Kind::Input => "INPUT",
            Kind::Exposure => "EXPOSURE",
            Kind::Curves => "CURVES",
            Kind::Blur => "GAUSS BLUR",
            Kind::Blend => "LAYER BLEND",
            Kind::Write => "WRITE",
            Kind::Math => "PIXEL MATH",
            Kind::Mtf => "MTF STRETCH",
            Kind::Ghs => "GHS STRETCH",
            Kind::Asinh => "ASINH STRETCH",
            Kind::Stars => "STAR DETECT",
            Kind::StarMask => "STAR MASK",
            Kind::Luma => "LUM RANGE",
            Kind::MaskMerge => "MASK MERGE",
            Kind::MaskRefine => "MASK REFINE",
            Kind::StarNet => "STARNET",
            Kind::Group => "SUBGRAPH",
            _ => self.own().name,
        }
    }

    /// The name in commands and project files.
    pub fn id(self) -> String {
        plain(self.name())
    }
    pub fn from_id(id: &str) -> Option<Self> {
        let id = if id.eq_ignore_ascii_case("read") { "read_file" } else { id }; // its name before M5
        KINDS.into_iter().chain([Kind::Group]).find(|k| k.id() == id.to_lowercase())
    }

    /// One of [`GROUPS`].
    pub fn group(self) -> &'static str {
        match self {
            Kind::Read | Kind::Input | Kind::Write => "BUFFER / IO",
            Kind::Exposure | Kind::Curves | Kind::Math => "ADJUST",
            Kind::Blur | Kind::StarNet => "FILTER",
            Kind::Mtf | Kind::Ghs | Kind::Asinh => "STRETCH",
            Kind::Blend => "CHANNEL",
            Kind::Luma | Kind::StarMask | Kind::MaskMerge | Kind::MaskRefine => "MASK",
            Kind::Stars => "ANALYSIS",
            Kind::Group => "SUBGRAPHS",
            _ => self.own().group,
        }
    }

    /// What the node does, and other words people may search for.
    pub fn about(self) -> (&'static str, &'static str) {
        match self {
            Kind::Read => ("Loads a TIFF or FITS image.", "open load import file"),
            Kind::Input => ("Inside a subgraph: brings in an image, mask or stars from outside.", "subgraph in"),
            Kind::Write => ("Saves its input as TIFF or FITS when you press EXPORT.", "save export output file"),
            Kind::Exposure => {
                ("Brightens or darkens in stops, shifts the black level, and sets gamma.", "gain brightness levels")
            }
            Kind::Curves => ("Maps values through a smooth curve, for all channels or one.", "contrast tone levels"),
            Kind::Blur => ("Smooths the image with a bell-shaped kernel.", "gaussian smooth soften"),
            Kind::Blend => (
                "Stacks layers on a base image. Each row has a blend mode, opacity and mask.",
                "merge composite screen add multiply layers",
            ),
            Kind::Math => (
                "Computes each pixel from a formula that can read up to three images.",
                "expression formula combine channels mask",
            ),
            Kind::Mtf => (
                "Brightens faint data with a midtones curve between a black and a white point.",
                "histogram transfer levels midtones linear",
            ),
            Kind::Ghs => (
                "Adds contrast around one brightness and protects the shadows and highlights.",
                "generalized hyperbolic linear contrast",
            ),
            Kind::Asinh => ("Brightens faint data strongly and keeps star colors.", "arcsinh linear color"),
            Kind::Stars => ("Finds stars and measures their size and brightness.", "points fwhm find"),
            Kind::StarMask => ("Draws a soft disc on every star that Star Detect found.", "points"),
            Kind::Luma => ("Selects a range of brightness.", "luminance luminosity threshold highlights shadows"),
            Kind::MaskMerge => ("Adds, intersects or subtracts two masks.", "combine screen product union"),
            Kind::MaskRefine => {
                ("Grows or shrinks, feathers, tightens and inverts a mask.", "blur invert dilate erode levels")
            }
            Kind::StarNet => (
                "Removes stars with your own StarNet program. Runs only when you press RUN.",
                "starless stars remove ai",
            ),
            Kind::Group => ("Holds other nodes.", "merge"),
            _ => self.own().about,
        }
    }

    /// Can show its effect inside a region, over its own input.
    pub fn previews(self) -> bool {
        // A region over the input makes no sense where the pixels moved.
        (self.class() == Class::Live || matches!(self, Kind::MaskMerge | Kind::MaskRefine)) && !self.moves_pixels()
    }

    pub fn class(self) -> Class {
        match self {
            Kind::Read | Kind::Input | Kind::Write => Class::Buffer,
            Kind::Stars => Class::Analysis,
            Kind::Luma | Kind::StarMask | Kind::MaskMerge | Kind::MaskRefine => Class::Mask,
            _ => self.spec().map_or(Class::Live, |s| s.class()),
        }
    }

    /// Pixel ops that get the host's mix and mask strip. Layer Blend has an opacity and a mask
    /// in each row, which do the same job.
    pub fn has_strip(self) -> bool {
        use Kind::*;
        matches!(self, Exposure | Curves | Blur | Math | Mtf | Ghs | Asinh | StarNet)
            || self.spec().is_some_and(|s| s.strip())
    }

    fn own(self) -> &'static Spec {
        self.spec().expect("every other kind is in `nodes.rs`")
    }

    /// The result has another size, or its pixels are in other places.
    pub fn moves_pixels(self) -> bool {
        self.work() == Some(Work::Geometry)
    }

    /// Parameters of the node. For Layer Blend, the parameters of one row.
    fn params(self) -> &'static [Param] {
        const READ: &[Param] = &[Param { name: "file", kind: ParamKind::Open }];
        const EXPOSURE: &[Param] = &[
            float("exposure", -10.0, 10.0, 0.0, 2),
            float("offset", -0.5, 0.5, 0.0, 4),
            float("gamma", 0.1, 5.0, 1.0, 2),
        ];
        const CURVES: &[Param] = &[
            Param { name: "channel", kind: ParamKind::Choice(&["RGB", "R", "G", "B"]) },
            Param { name: "curve", kind: ParamKind::Curve },
        ];
        const BLUR: &[Param] = &[float("radius", 0.0, 100.0, 3.0, 1)];
        const BLEND: &[Param] =
            &[Param { name: "mode", kind: ParamKind::Choice(MODES) }, float("opacity", 0.0, 1.0, 1.0, 2)];
        const WRITE: &[Param] =
            &[Param { name: "file", kind: ParamKind::Save }, Param { name: "depth", kind: ParamKind::Choice(DEPTHS) }];
        const MTF: &[Param] = &[
            float("shadows", 0.0, 1.0, 0.0, 4),
            float("midtones", 0.0001, 0.9999, 0.5, 4),
            float("highlights", 0.0, 1.0, 1.0, 4),
        ];
        const GHS: &[Param] = &[
            float("stretch", 0.0, 10.0, 0.0, 2),
            float("focus", -5.0, 15.0, 0.0, 2),
            float("symmetry", 0.0, 1.0, 0.0, 4),
            float("shadows", 0.0, 1.0, 0.0, 4),
            float("highlights", 0.0, 1.0, 1.0, 4),
            Param { name: "color", kind: ParamKind::Choice(&["Per channel", "Keep color"]) },
        ];
        const ASINH: &[Param] = &[
            float("stretch", 0.0, 10.0, 0.0, 2),
            float("black", 0.0, 0.2, 0.0, 4),
            Param { name: "color", kind: ParamKind::Choice(&["Keep color", "Per channel"]) },
        ];
        const STARS: &[Param] = &[
            float("threshold", 2.0, 50.0, 6.0, 1),
            float("smallest", 0.5, 10.0, 1.5, 1),
            float("largest", 2.0, 60.0, 20.0, 1),
        ];
        const STAR_MASK: &[Param] = &[float("size", 0.2, 5.0, 1.5, 2), float("softness", 0.0, 1.0, 0.5, 2)];
        const LUMA: &[Param] = &[
            float("low", 0.0, 1.0, 0.2, 4),
            float("high", 0.0, 1.0, 1.0, 4),
            float("softness", 0.0, 0.5, 0.1, 4),
            Param { name: "invert", kind: OFF_ON },
        ];
        const MASK_MERGE: &[Param] = &[
            Param { name: "operation", kind: ParamKind::Choice(MASK_OPS) },
            // Screen for Add and product for Intersect belong together.
            Param { name: "math", kind: ParamKind::Choice(&["Screen", "Min/max"]) },
        ];
        const MASK_REFINE: &[Param] = &[
            float("grow", -50.0, 50.0, 0.0, 0),
            float("feather", 0.0, 100.0, 0.0, 1),
            float("black", 0.0, 1.0, 0.0, 2),
            float("white", 0.0, 1.0, 1.0, 2),
            Param { name: "invert", kind: OFF_ON },
        ];
        const STARNET: &[Param] = &[
            Param { name: "input", kind: ParamKind::Choice(&["Stretched", "Linear"]) },
            Param { name: "output", kind: ParamKind::Choice(&["Starless", "Stars"]) },
            Param { name: "stride", kind: ParamKind::Choice(&["256", "128", "64"]) },
        ];
        match self {
            Kind::Read => READ,
            Kind::Input => &[Param { name: "type", kind: ParamKind::Choice(&["Image", "Mask", "Stars"]) }],
            Kind::Exposure => EXPOSURE,
            Kind::Curves => CURVES,
            Kind::Blur => BLUR,
            Kind::Blend => BLEND,
            Kind::Write => WRITE,
            Kind::Math => &[Param { name: "expression", kind: ParamKind::Expr }],
            Kind::Mtf => MTF,
            Kind::Ghs => GHS,
            Kind::Asinh => ASINH,
            Kind::Stars => STARS,
            Kind::StarMask => STAR_MASK,
            Kind::Luma => LUMA,
            Kind::MaskMerge => MASK_MERGE,
            Kind::MaskRefine => MASK_REFINE,
            Kind::StarNet => STARNET,
            Kind::Group => &[],
            _ => self.own().params,
        }
    }
}

/// Names as commands write them: `GAUSS BLUR 1` is `gauss_blur_1`.
pub fn plain(name: &str) -> String {
    name.to_lowercase().replace(' ', "_")
}

/// The graph as it was when a node was frozen, always flat. The node's output is evaluated there.
#[derive(Clone, PartialEq, Debug)]
pub struct Frozen {
    pub doc: Arc<Doc>,
    /// The node's number in that graph.
    pub id: NodeId,
}

/// What a StarNet run left behind.
#[derive(Clone, PartialEq, Debug)]
pub struct Baked {
    pub path: PathBuf,
    /// The [`Doc::starnet_key`] it was made from.
    pub key: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Node {
    pub kind: Kind,
    pub name: String,
    pub pos: Pos2,
    pub params: Vec<Value>,
    pub mix: f32,
    /// The node that feeds each socket. Order: see [`Node::sockets`].
    pub inputs: Vec<Option<NodeId>>,
    pub bypass: bool,
    pub frozen: Option<Frozen>,
    /// Subgraphs only.
    pub group: Option<Arc<Group>>,
    /// StarNet only.
    pub result: Option<Baked>,
}

impl Node {
    pub fn new(kind: Kind, name: String, pos: Pos2) -> Self {
        let params = kind.params().iter().map(Param::default).collect();
        let mut n = Self {
            kind,
            name,
            pos,
            params,
            mix: 1.0,
            inputs: vec![],
            bypass: false,
            frozen: None,
            group: None,
            result: None,
        };
        n.inputs = vec![None; n.sockets().len()];
        n
    }

    pub fn param(&self, i: usize) -> &'static Param {
        let p = self.kind.params();
        &p[i % p.len()]
    }

    /// Holds finished pixels, which can be unpacked into operations again.
    pub fn is_merged(&self) -> bool {
        self.group.is_some() && self.frozen.is_some() || self.result.is_some()
    }
    pub fn is_live_group(&self) -> bool {
        self.group.is_some() && self.frozen.is_none() && !self.bypass
    }
    /// Bypass passes the first input on, so that must be what the node puts out.
    pub fn can_bypass(&self) -> bool {
        let first = self.sockets().first().copied();
        !matches!(self.kind, Kind::Read | Kind::Write) && first.is_some() && first == self.output()
    }

    /// Number of layer rows (Layer Blend only).
    pub fn rows(&self) -> usize {
        if self.kind == Kind::Blend { self.params.len() / 2 } else { 0 }
    }

    pub fn sockets(&self) -> Vec<Ty> {
        match self.kind {
            Kind::Read | Kind::Input => vec![],
            Kind::Write => vec![Ty::Image],
            Kind::Blend => {
                let mut v = vec![Ty::Image];
                (0..self.rows()).for_each(|_| v.extend([Ty::Image, Ty::Mask]));
                v
            }
            Kind::Math => vec![Ty::Image, Ty::Mask, Ty::Image, Ty::Image],
            Kind::Stars | Kind::Luma => vec![Ty::Image],
            Kind::StarMask => vec![Ty::Points],
            Kind::MaskMerge => vec![Ty::Mask, Ty::Mask],
            Kind::MaskRefine => vec![Ty::Mask],
            Kind::Group => self.group.as_ref().map_or(vec![], |g| g.inputs()),
            k => k.spec().map_or(vec![Ty::Image, Ty::Mask], |s| s.inputs.to_vec()),
        }
    }

    pub fn output(&self) -> Option<Ty> {
        match self.kind {
            Kind::Write => None,
            Kind::Input => Some([Ty::Image, Ty::Mask, Ty::Points][self.choice(0)]),
            Kind::Stars => Some(Ty::Points),
            Kind::Luma | Kind::StarMask | Kind::MaskMerge | Kind::MaskRefine => Some(Ty::Mask),
            Kind::Group => self.group.as_ref().and_then(|g| g.output()),
            k => Some(k.spec().map_or(Ty::Image, |s| s.output)),
        }
    }

    pub fn float(&self, i: usize) -> f32 {
        if let Value::Float(v) = self.params[i] { v } else { 0.0 }
    }
    pub fn choice(&self, i: usize) -> usize {
        if let Some(Value::Choice(v)) = self.params.get(i) { *v } else { 0 }
    }
    pub fn expr(&self) -> &str {
        if let Some(Value::Expr(s)) = self.params.first() { s } else { "" }
    }
    pub fn path(&self) -> &Path {
        if let Some(Value::Path(p)) = self.params.first() { p } else { Path::new("") }
    }
    pub fn file_name(&self) -> String {
        self.path().file_name().map_or("no file".into(), |n| n.to_string_lossy().into_owned())
    }

    fn shown_params(&self) -> String {
        let all: Vec<_> = self.params.iter().enumerate().map(|(i, v)| self.param(i).show(v)).collect();
        all.join(" · ")
    }

    /// The first few parameters that are not as they come.
    fn changed_params(&self) -> String {
        let all = self.params.iter().enumerate().map(|(i, v)| (self.param(i), v));
        let of = |(p, v): (&Param, &Value)| match v {
            Value::Float(v) => format!("{} {}", p.name, (v * 1e3).round() / 1e3),
            Value::Curve(_) => format!("{} curve", p.name),
            v => p.show(v),
        };
        let changed: Vec<_> = all.clone().filter(|(p, v)| p.default() != **v).map(of).take(2).collect();
        if changed.is_empty() { all.map(of).take(2).collect::<Vec<_>>().join(" · ") } else { changed.join(" · ") }
    }

    /// The canvas detail line.
    pub fn summary(&self) -> String {
        let mut s = match self.kind {
            Kind::Read | Kind::Write => self.file_name(),
            Kind::Input => format!("{} from outside", self.param(0).show(&self.params[0])),
            Kind::Exposure => format!("{:+.2} EV", self.float(0)),
            Kind::Curves => {
                let Value::Curve(p) = &self.params[1] else { return String::new() };
                format!("{} points", p.len())
            }
            Kind::Blur => format!("radius {:.1}", self.float(0)),
            Kind::Math => self.expr().to_owned(),
            Kind::Blend => {
                let n = self.rows();
                format!("{n} row{} · {}", if n == 1 { "" } else { "s" }, MODES[self.choice(0)].to_lowercase())
            }
            Kind::Mtf => format!("midtones {:.4}", self.float(1)),
            Kind::Ghs => format!("stretch {:.2} · at {:.3}", self.float(0), self.float(2)),
            Kind::Asinh => format!("stretch {:.2}", self.float(0)),
            Kind::Stars => format!("above {:.1} sigma", self.float(0)),
            Kind::StarMask => format!("size {:.2}", self.float(0)),
            Kind::Luma => format!("{:.3} to {:.3}", self.float(0), self.float(1)),
            Kind::MaskMerge => self.shown_params(),
            Kind::MaskRefine => format!("grow {:.0} · feather {:.1}", self.float(0), self.float(1)),
            Kind::StarNet => self.param(1).show(&self.params[1]),
            Kind::Group => {
                let n = self.group.as_ref().map_or(0, |g| g.ops());
                format!("{n} op{}", if n == 1 { "" } else { "s" })
            }
            _ => self.changed_params(),
        };
        if self.kind.has_strip() && self.mix < 1.0 {
            s += &format!(" · mix {:.0}%", self.mix * 100.0);
        }
        s
    }
}

#[derive(Clone, Default, Debug)]
pub struct Doc {
    pub nodes: BTreeMap<NodeId, Arc<Node>>,
    pub viewed: Option<NodeId>,
    next_id: NodeId,
}

/// The next free number does not count: it says nothing about the picture.
impl PartialEq for Doc {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes && self.viewed == other.viewed
    }
}

/// A graph command. Every change to the graph is one of these.
#[derive(Clone, PartialEq, Debug)]
pub enum Edit {
    Add {
        kind: Kind,
        pos: Pos2,
    },
    /// Adds a node after another one. What that one fed now takes the new node's output.
    Insert {
        kind: Kind,
        after: NodeId,
    },
    /// Adds an MTF Stretch with these shadows, midtones and highlights after a node.
    Stretch {
        after: NodeId,
        mtf: [f32; 3],
    },
    Delete(NodeId),
    DeleteAll(Vec<NodeId>),
    Duplicate(NodeId),
    Move {
        id: NodeId,
        pos: Pos2,
    },
    /// Moves several nodes by the same distance.
    Shift {
        ids: Vec<NodeId>,
        by: egui::Vec2,
    },
    Set {
        id: NodeId,
        param: usize,
        value: Value,
    },
    /// Several numbers of one node at once, as one handle moves them.
    SetAll {
        id: NodeId,
        values: Vec<(usize, f32)>,
    },
    Mix {
        id: NodeId,
        value: f32,
    },
    Connect {
        from: NodeId,
        to: NodeId,
        input: usize,
    },
    Disconnect {
        to: NodeId,
        input: usize,
    },
    View(NodeId),
    Bypass(NodeId),
    Freeze(NodeId),
    /// Inside a subgraph: makes this node its output. Again: back to the last node of the stack.
    Output(NodeId),
    /// Puts an image into the main graph as a subgraph of its own.
    Import(PathBuf),
    AddRow(NodeId),
    RemoveRow {
        id: NodeId,
        row: usize,
    },
    /// Puts nodes into a subgraph. With `bake` it is merged: it keeps its current pixels.
    Merge {
        ids: Vec<NodeId>,
        bake: bool,
    },
    /// Puts the contents back into the graph.
    Unpack(NodeId),
    /// Makes a merged node a live subgraph.
    Thaw(NodeId),
    /// Merges the current state of what is inside and above.
    Rerun(NodeId),
    /// The file a StarNet run made. Without a key it counts as made from the current input.
    Result {
        id: NodeId,
        path: PathBuf,
        key: Option<u64>,
    },
}

impl Edit {
    /// Edits with the same key in one mouse gesture become one undo step.
    fn gesture_key(&self) -> Option<(u8, NodeId, usize)> {
        match self {
            Edit::Move { id, .. } => Some((0, *id, 0)),
            Edit::Set { id, param, .. } => Some((1, *id, *param)),
            // Handles of one node differ in the first number they move.
            Edit::SetAll { id, values } => Some((4, *id, values.first()?.0)),
            Edit::Mix { id, .. } => Some((2, *id, 0)),
            Edit::Shift { ids, .. } => Some((3, *ids.first()?, ids.len())),
            _ => None,
        }
    }

    /// The command as the console shows it.
    pub fn text(&self, doc: &Doc) -> String {
        let name = |id: &NodeId| doc.nodes.get(id).map_or("?".into(), |n| plain(&n.name));
        let names = |ids: &[NodeId]| ids.iter().map(name).collect::<Vec<_>>().join(" ");
        match self {
            Edit::Add { kind, .. } => format!("add {}", kind.id()),
            Edit::Insert { kind, after } => format!("insert {} {}", kind.id(), name(after)),
            Edit::Stretch { after, mtf: [a, b, c] } => format!("stretch {} {a} {b} {c}", name(after)),
            Edit::Delete(id) => format!("delete {}", name(id)),
            Edit::DeleteAll(ids) => format!("delete {}", names(ids)),
            Edit::Shift { ids, by } => format!("shift {} {:.0} {:.0}", names(ids), by.x, by.y),
            Edit::Merge { ids, bake } => format!("{} {}", if *bake { "merge" } else { "subgraph" }, names(ids)),
            Edit::Unpack(id) => format!("unpack {}", name(id)),
            Edit::Thaw(id) => format!("unpack_as_subgraph {}", name(id)),
            Edit::Rerun(id) => format!("rerun {}", name(id)),
            Edit::Result { id, path, .. } => format!("result {} \"{}\"", name(id), path.display()),
            Edit::Duplicate(id) => format!("duplicate {}", name(id)),
            Edit::Move { id, pos } => format!("move {} {:.0} {:.0}", name(id), pos.x, pos.y),
            Edit::Set { id, param, value } => {
                let Some(n) = doc.nodes.get(id) else { return "set ?".into() };
                let p = n.param(*param);
                let row = if n.kind == Kind::Blend { format!("{}", param / 2 + 1) } else { String::new() };
                // Points dragged with the mouse have many digits that say nothing.
                let v = match value {
                    Value::Curve(c) => c.iter().map(|[x, y]| format!("{x:.3},{y:.3}")).collect::<Vec<_>>().join(" "),
                    v => p.show(v),
                };
                format!("set {}.{}{row} {v}", name(id), p.name)
            }
            Edit::SetAll { id, values } => {
                let of = |(i, v): &(usize, f32)| match doc.nodes.get(id) {
                    Some(n) if *i < n.params.len() => format!(" {} {v}", n.param(*i).name),
                    _ => String::new(),
                };
                format!("setall {}{}", name(id), values.iter().map(of).collect::<String>())
            }
            Edit::Mix { id, value } => format!("set {}.mix {value:.2}", name(id)),
            Edit::Connect { from, to, input } => format!("connect {} {}:{}", name(from), name(to), input + 1),
            Edit::Disconnect { to, input } => format!("disconnect {}:{}", name(to), input + 1),
            Edit::View(id) => format!("view {}", name(id)),
            Edit::Bypass(id) => format!("bypass {}", name(id)),
            Edit::Freeze(id) => format!("freeze {}", name(id)),
            Edit::Output(id) => format!("output {}", name(id)),
            Edit::Import(path) => format!("import \"{}\"", path.display()),
            Edit::AddRow(id) => format!("add_row {}", name(id)),
            Edit::RemoveRow { id, row } => format!("remove_row {} {}", name(id), row + 1),
        }
    }
}

/// Image and Mask convert to each other. An image used as a mask must be mono, which the cook checks.
pub fn accepts(output: Ty, socket: Ty) -> bool {
    let pixels = |t| matches!(t, Ty::Image | Ty::Mask);
    output == socket || pixels(output) && pixels(socket)
}

impl Doc {
    /// What a new project starts with. Images come in as subgraphs, and the first one is wired to Write.
    pub fn blank() -> Self {
        let mut d = Self::default();
        d.add(Kind::Write, pos2(384.0, 80.0));
        d
    }

    /// A name like this one that no node has yet.
    fn free_name(&self, base: &str) -> String {
        let taken = |s: &String| self.nodes.values().any(|n| plain(&n.name) == plain(s));
        let more = (2..).map(|i| format!("{base} {i}"));
        std::iter::once(base.to_owned()).chain(more).find(|s| !taken(s)).unwrap()
    }

    /// Paths to every node at every level that fits, outer ones first.
    pub fn find_all(&self, fits: &dyn Fn(&Node) -> bool) -> Vec<Vec<NodeId>> {
        let mut out = vec![];
        for (id, n) in &self.nodes {
            out.extend(fits(n).then(|| vec![*id]));
            let inner = n.group.as_ref().map_or(vec![], |g| g.doc.find_all(fits));
            out.extend(inner.into_iter().map(|p| [vec![*id], p].concat()));
        }
        out
    }

    /// One of each node, wired up. The view starts on Exposure. For the benchmark and the tests.
    pub fn starter() -> Self {
        let mut d = Self::default();
        for (kind, x, y) in [
            (Kind::Read, 0, 80),
            (Kind::Exposure, 1, 80),
            (Kind::Curves, 2, 80),
            (Kind::Blur, 3, 230),
            (Kind::Blend, 4, 80),
            (Kind::Write, 5, 80),
        ] {
            d.add(kind, pos2(24.0 + 360.0 * x as f32, y as f32));
        }
        for (from, to, input) in [(0, 1, 0), (1, 2, 0), (2, 3, 0), (2, 4, 0), (3, 4, 1), (4, 5, 0)] {
            d.node_mut(to).unwrap().inputs[input] = Some(from);
        }
        d.node_mut(4).unwrap().params = vec![Value::Choice(4), Value::Float(0.3)];
        d.viewed = Some(1);
        d
    }

    /// The starter graph plus branches of real nodes, 50 in all. Used to measure the canvas.
    pub fn fifty() -> Self {
        let mut d = Self::starter();
        let mut from = 0;
        for i in 0..44 {
            let (col, row) = (i % 11, i / 11);
            let kind = [Kind::Exposure, Kind::Curves, Kind::Blur][i % 3];
            let id = d.add(kind, pos2(384.0 + 360.0 * col as f32, 420.0 + 160.0 * row as f32));
            d.node_mut(id).unwrap().inputs[0] = Some(if col == 0 { 0 } else { from });
            from = id;
        }
        d
    }

    /// One long chain of working nodes, with a side branch and a blur in every ten. The last is viewed.
    pub fn long(count: usize) -> Self {
        let mut d = Self::default();
        let mut ids = vec![d.add(Kind::Read, pos2(24.0, 80.0))];
        for i in 0..count - 1 {
            let at = pos2(24.0 + 360.0 * ((i + 1) % 20) as f32, 80.0 + 160.0 * ((i + 1) / 20) as f32);
            let (kind, param, value) = match i % 10 {
                1 | 5 => (Kind::Curves, 1, Value::Curve(vec![[0.0, 0.0], [0.4, 0.41], [1.0, 1.0]])),
                2 => (Kind::Mtf, 1, Value::Float(0.49)),
                4 => (Kind::Blend, 1, Value::Float(0.3)),
                7 => (Kind::Blur, 0, Value::Float(2.0)),
                _ => (Kind::Exposure, 0, Value::Float(if i % 2 == 0 { 0.02 } else { -0.02 })),
            };
            let id = d.add(kind, at);
            let n = d.node_mut(id).unwrap();
            n.params[param] = value;
            n.mix = if i % 10 == 8 { 0.8 } else { 1.0 };
            n.inputs[0] = ids.last().copied();
            if kind == Kind::Blend {
                n.inputs[1] = Some(ids[i - 2]);
            }
            ids.push(id);
        }
        d.viewed = ids.last().copied();
        d
    }

    pub fn add(&mut self, kind: Kind, pos: Pos2) -> NodeId {
        let taken = |s: &str| self.nodes.values().any(|n| n.name == s);
        let name = (1..).map(|i| format!("{} {i}", kind.name())).find(|s| !taken(s)).unwrap();
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id, Arc::new(Node::new(kind, name, pos)));
        id
    }

    pub fn node_mut(&mut self, id: NodeId) -> Result<&mut Node, String> {
        self.nodes.get_mut(&id).map(Arc::make_mut).ok_or_else(|| "that node no longer exists".into())
    }

    /// A graph read from a file. Checks everything the commands would have checked.
    pub fn build(nodes: BTreeMap<NodeId, Arc<Node>>, viewed: Option<NodeId>) -> Result<Self, String> {
        let next_id =
            nodes.keys().next_back().map_or(Some(0), |i| i.checked_add(1)).ok_or("a node number is too large")?;
        let d = Self { nodes, viewed, next_id };
        if d.viewed.is_some_and(|v| !d.nodes.contains_key(&v)) {
            return Err("the viewed node does not exist".into());
        }
        for (id, n) in &d.nodes {
            let wrong = |what: &str| format!("{}: {what}", n.name);
            if (n.kind == Kind::Group) != n.group.is_some() || n.kind != Kind::StarNet && n.result.is_some() {
                return Err(wrong("its contents are missing or do not belong there"));
            }
            n.group.as_ref().map_or(Ok(()), |g| g.check()).map_err(|e| wrong(&e))?;
            if n.frozen.as_ref().is_some_and(|f| !f.doc.nodes.contains_key(&f.id)) {
                return Err(wrong("its snapshot does not contain it"));
            }
            let per = n.kind.params().len();
            let most = if n.kind == Kind::Blend { MAX_ROWS } else { 1 };
            let rows = (1..=most).any(|r| n.params.len() == r * per);
            // In a snapshot, an Input node is wired to what it passes on.
            let inputs = if n.kind == Kind::Input { n.inputs.len().min(1) } else { n.sockets().len() };
            if !rows || n.inputs.len() != inputs {
                return Err(wrong("wrong number of rows or inputs"));
            }
            for (i, v) in n.params.iter().enumerate() {
                n.param(i).check(v).map_err(|e| wrong(&e))?;
            }
            if !(0.0..=1.0).contains(&n.mix) || !n.pos.is_finite() {
                return Err(wrong("the mix or position is not valid"));
            }
            let sockets = if n.kind == Kind::Input { n.output().into_iter().collect() } else { n.sockets() };
            for (from, socket) in n.inputs.iter().zip(sockets) {
                let Some(from) = from else { continue };
                if !d.nodes.get(from).and_then(|f| f.output()).is_some_and(|o| accepts(o, socket)) {
                    return Err(wrong("an input comes from a node that cannot feed it"));
                }
                if d.is_upstream(*id, *from) {
                    return Err(wrong("the wires make a loop"));
                }
            }
        }
        Ok(d)
    }

    /// Whether both hold the very same nodes. Undo brings back the same ones. What is viewed does not count,
    /// nor does it in the subgraphs.
    pub fn same_nodes(&self, other: &Self) -> bool {
        let same = |a: &Arc<Node>, b: &Arc<Node>| {
            Arc::ptr_eq(a, b)
                || matches!((&a.group, &b.group), (Some(g), Some(h)) if (g.out, g.fixed) == (h.out, h.fixed)
                    && g.doc.same_nodes(&h.doc)
                    && Node { group: None, ..Node::clone(a) } == Node { group: None, ..Node::clone(b) })
        };
        let mut pairs = self.nodes.iter().zip(&other.nodes);
        self.nodes.len() == other.nodes.len() && pairs.all(|(a, b)| a.0 == b.0 && same(a.1, b.1))
    }

    /// Finds a node by its name in commands.
    pub fn find(&self, name: &str) -> Result<NodeId, String> {
        let name = plain(name);
        let found = self.nodes.iter().find(|(_, n)| plain(&n.name) == name);
        found.map(|(id, _)| *id).ok_or_else(|| format!("there is no node \"{name}\""))
    }

    /// The node and everything above it, following the first input up to the source.
    pub fn chain(&self, id: NodeId) -> Vec<NodeId> {
        std::iter::successors(Some(id), |i| self.nodes.get(i)?.inputs.first().copied().flatten())
            .filter(|i| self.nodes.contains_key(i))
            .collect()
    }

    /// What feeds a node's first input. A merged node that holds its own Read has no inputs at all.
    pub fn before(&self, id: NodeId) -> Option<NodeId> {
        self.chain(id).get(1).copied()
    }

    pub fn last_added(&self) -> Option<NodeId> {
        self.nodes.keys().next_back().copied()
    }

    /// Whether `id` is `of` or feeds it, through any path.
    pub fn is_upstream(&self, id: NodeId, of: NodeId) -> bool {
        let (mut seen, mut todo) = (std::collections::HashSet::new(), vec![of]);
        while let Some(n) = todo.pop() {
            if n == id {
                return true;
            }
            if seen.insert(n)
                && let Some(n) = self.nodes.get(&n)
            {
                todo.extend(n.inputs.iter().flatten());
            }
        }
        false
    }

    fn apply(&mut self, edit: &Edit) -> Result<(), String> {
        match edit {
            Edit::Add { kind: Kind::Group, .. } | Edit::Insert { kind: Kind::Group, .. } => {
                return Err("select nodes and merge them to make a subgraph".into());
            }
            Edit::Add { kind, pos } => {
                self.add(*kind, *pos);
            }
            Edit::Insert { kind, after } => {
                let from = self.nodes.get(after).ok_or("that node no longer exists")?.clone();
                let fresh = Node::new(*kind, String::new(), from.pos);
                let fits = |o: Option<Ty>, i: Option<&Ty>| o.zip(i).is_some_and(|(o, i)| accepts(o, *i));
                if !fits(from.output(), fresh.sockets().first()) {
                    return Err(format!("{} cannot follow {}", kind.name(), from.name));
                }
                let mut pos = from.pos + vec2(360.0, 0.0);
                // A mask or a list of stars cannot stand in for the image, so then the old wires stay.
                let takes_over =
                    matches!((from.output(), fresh.output()), (_, Some(Ty::Image)) | (Some(Ty::Mask), Some(Ty::Mask)));
                let fed: Vec<(NodeId, usize)> = (self.nodes.iter())
                    .flat_map(|(i, n)| (0..n.inputs.len()).filter(|k| n.inputs[*k] == Some(*after)).map(|k| (*i, k)))
                    .collect();
                // Make room if the place is taken.
                let near = |n: &Node, pos: Pos2| (n.pos.x - pos.x).abs() < 330.0 && (n.pos.y - pos.y).abs() < 130.0;
                let taken = |d: &Self, pos| d.nodes.iter().any(|(i, n)| i != after && near(n, pos));
                if takes_over && taken(self, pos) {
                    let below: Vec<_> =
                        self.nodes.keys().copied().filter(|i| i != after && self.is_upstream(*after, *i)).collect();
                    for i in below {
                        self.node_mut(i)?.pos.x += 360.0;
                    }
                }
                while taken(self, pos) {
                    pos.y += 150.0;
                }
                let new = self.add(*kind, pos);
                self.node_mut(new)?.inputs[0] = Some(*after);
                if takes_over {
                    for (i, k) in fed {
                        self.node_mut(i)?.inputs[k] = Some(new);
                    }
                    if self.viewed == Some(*after) {
                        self.viewed = Some(new);
                    }
                }
            }
            Edit::Stretch { after, mtf } => {
                self.apply(&Edit::Insert { kind: Kind::Mtf, after: *after })?;
                let id = self.last_added().unwrap();
                for (param, v) in mtf.iter().enumerate() {
                    self.apply(&Edit::Set { id, param, value: Value::Float(*v) })?;
                }
            }
            Edit::Delete(id) => {
                let gone = self.nodes.remove(id).ok_or("that node no longer exists")?;
                // Nodes fed by the deleted one take its first input, so a chain stays connected.
                let heir = gone.inputs.first().copied().flatten();
                let fed: Vec<NodeId> =
                    self.nodes.iter().filter(|(_, n)| n.inputs.contains(&Some(*id))).map(|(i, _)| *i).collect();
                let gives = heir.and_then(|h| self.nodes.get(&h)).and_then(|n| n.output());
                for i in fed {
                    let n = self.node_mut(i)?;
                    let sockets = n.sockets();
                    for (s, ty) in n.inputs.iter_mut().zip(sockets).filter(|(s, _)| **s == Some(*id)) {
                        *s = heir.filter(|_| gives.is_some_and(|o| accepts(o, ty)));
                    }
                }
                if self.viewed == Some(*id) {
                    self.viewed = heir;
                }
            }
            Edit::DeleteAll(ids) => ids.iter().try_for_each(|id| self.apply(&Edit::Delete(*id)))?,
            Edit::Shift { ids, by } => self.shift(ids, *by)?,
            Edit::Merge { ids, bake } => {
                let id = self.group(ids)?;
                if *bake {
                    self.freeze(id)?;
                }
            }
            Edit::Unpack(id) => self.unpack(*id)?,
            Edit::Thaw(id) | Edit::Rerun(id) => {
                let n = self.node_mut(*id)?;
                if n.group.is_none() || !n.is_merged() {
                    return Err(format!("{} is not merged", n.name));
                }
                n.frozen = None;
                if matches!(edit, Edit::Rerun(_)) {
                    self.freeze(*id)?;
                }
            }
            Edit::Result { id, path, key } => {
                let key = key.unwrap_or_else(|| self.flat().0.starnet_key(*id));
                let n = self.node_mut(*id)?;
                if n.kind != Kind::StarNet {
                    return Err(format!("{} is not a StarNet node", n.name));
                }
                n.result = Some(Baked { path: path.clone(), key });
            }
            Edit::Duplicate(id) => {
                let mut n = Node::clone(self.nodes.get(id).ok_or("that node no longer exists")?);
                let new = self.add(n.kind, n.pos + vec2(40.0, 140.0));
                let named = n.group.is_some() && !n.name.starts_with(Kind::Group.name());
                let fresh = &self.nodes[&new];
                (n.name, n.pos) = (if named { self.free_name(&n.name) } else { fresh.name.clone() }, fresh.pos);
                self.nodes.insert(new, Arc::new(n));
            }
            Edit::Move { id, pos } => self.node_mut(*id)?.pos = *pos,
            Edit::Set { id, param, value } => {
                let n = self.node_mut(*id)?;
                if *param >= n.params.len() {
                    return Err(format!("{} has no such parameter", n.name));
                }
                n.param(*param).check(value).map_err(|e| format!("{}: {e}", n.name))?;
                n.params[*param] = value.clone();
                if n.kind == Kind::Input {
                    self.drop_misfits();
                }
            }
            Edit::Output(id) => {
                let n = self.nodes.get(id).ok_or("that node no longer exists")?;
                if n.output().is_none() {
                    return Err(format!("{} puts nothing out", n.name));
                }
            }
            Edit::Import(path) => {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_uppercase();
                // Only what commands can name.
                let clean: String =
                    stem.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { ' ' }).collect();
                let name: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
                let name = self.free_name(if name.trim().is_empty() { "IMAGE" } else { name.trim() });
                let mut inner = Doc::default();
                let out = inner.add(Kind::Read, pos2(24.0, 80.0));
                inner.node_mut(out)?.params[0] = Value::Path(path.clone());
                // Images go below each other at the left.
                let near = |p: Pos2| {
                    self.nodes.values().any(|n| (n.pos.x - p.x).abs() < 330.0 && (n.pos.y - p.y).abs() < 130.0)
                };
                let pos = (0..).map(|k| pos2(24.0, 80.0 + 150.0 * k as f32)).find(|p| !near(*p)).unwrap();
                let id = self.add(Kind::Group, pos);
                let n = self.node_mut(id)?;
                (n.name, n.group) = (name, Some(Arc::new(Group { doc: Arc::new(inner), out, fixed: false })));
                let write = self.nodes.iter().find(|(_, n)| n.kind == Kind::Write && n.inputs[0].is_none());
                if let Some(w) = write.map(|(i, _)| *i) {
                    self.node_mut(w)?.inputs[0] = Some(id);
                }
                self.viewed = Some(id);
            }
            Edit::SetAll { id, values } => {
                for (param, v) in values {
                    self.apply(&Edit::Set { id: *id, param: *param, value: Value::Float(*v) })?;
                }
            }
            Edit::Mix { id, value } => self.node_mut(*id)?.mix = value.clamp(0.0, 1.0),
            Edit::Connect { from, to, input } => {
                let (a, b) = (self.nodes.get(from), self.nodes.get(to));
                let (a, b) = a.zip(b).ok_or("that node no longer exists")?;
                let socket = *b.sockets().get(*input).ok_or("that input does not exist")?;
                if !a.output().is_some_and(|o| accepts(o, socket)) {
                    return Err(format!("{} cannot feed this input of {}", a.name, b.name));
                }
                if self.is_upstream(*to, *from) {
                    return Err("that wire would make a loop".into());
                }
                self.node_mut(*to)?.inputs[*input] = Some(*from);
            }
            Edit::Disconnect { to, input } => {
                *self.node_mut(*to)?.inputs.get_mut(*input).ok_or("that input does not exist")? = None;
            }
            Edit::View(id) => {
                if !self.nodes.contains_key(id) {
                    return Err("that node no longer exists".into());
                }
                self.viewed = Some(*id);
            }
            Edit::Bypass(id) => {
                let n = self.node_mut(*id)?;
                if !n.can_bypass() {
                    return Err(format!("{} has nothing to bypass", n.name));
                }
                n.bypass ^= true;
            }
            Edit::Freeze(id) => {
                let n = self.node_mut(*id)?;
                if n.kind == Kind::Write {
                    return Err(format!("{} has no output to freeze", n.name));
                }
                if n.frozen.take().is_none() {
                    self.freeze(*id)?;
                }
            }
            Edit::AddRow(id) => {
                let n = self.node_mut(*id)?;
                if n.kind != Kind::Blend || n.rows() == MAX_ROWS {
                    return Err(format!("{} cannot take another row", n.name));
                }
                n.params.extend(Kind::Blend.params().iter().map(Param::default));
                n.inputs.extend([None, None]);
            }
            Edit::RemoveRow { id, row } => {
                let n = self.node_mut(*id)?;
                if n.rows() < 2 || *row >= n.rows() {
                    return Err(format!("{} needs at least one row", n.name));
                }
                n.params.drain(row * 2..row * 2 + 2);
                n.inputs.drain(row * 2 + 1..row * 2 + 3);
            }
        }
        Ok(())
    }
}

/// Follows freeze, bypass and Write to the node whose pixels are really wanted.
/// `None` when an input on the way is not connected.
pub fn resolve(mut doc: &Doc, mut id: NodeId) -> Option<(&Doc, NodeId, &Node)> {
    loop {
        let n = doc.nodes.get(&id)?;
        // A merged node can be switched off; other frozen nodes wait until they are unfrozen.
        if let Some(then) = n.frozen.as_ref().filter(|_| n.group.is_none() || !n.bypass) {
            (doc, id) = (&then.doc, then.id);
        } else if n.bypass || matches!(n.kind, Kind::Write | Kind::Input) {
            id = (*n.inputs.first()?)?;
        } else {
            return Some((doc, id, n));
        }
    }
}

/// Files read by everything upstream of a node.
pub fn sources(doc: &Doc, id: NodeId) -> Vec<PathBuf> {
    let (mut out, mut seen, mut todo) = (vec![], std::collections::HashSet::new(), vec![(doc, id)]);
    while let Some((doc, id)) = todo.pop() {
        let Some((doc, id, n)) = resolve(doc, id) else { continue };
        if !seen.insert((std::ptr::from_ref(doc), id)) {
            continue;
        }
        if n.kind == Kind::Read && !out.contains(&n.path().to_path_buf()) {
            out.push(n.path().to_path_buf());
        }
        todo.extend(n.inputs.iter().flatten().map(|i| (doc, *i)));
    }
    out
}

/// Cache keys: a hash of everything that decides a node's pixels, and nothing else.
pub struct Keys<'a> {
    memo: HashMap<(*const Doc, NodeId), u64>,
    /// Identifies a file's current content, for example from its size and time.
    stat: &'a dyn Fn(&Path) -> u64,
}

impl<'a> Keys<'a> {
    pub fn new(stat: &'a dyn Fn(&Path) -> u64) -> Self {
        Self { memo: HashMap::new(), stat }
    }

    /// Key that ignores file contents, so it never touches the disk.
    pub fn of(doc: &Doc, id: NodeId) -> u64 {
        Keys::new(&|_| 0).key(doc, id)
    }

    pub fn key(&mut self, doc: &Doc, id: NodeId) -> u64 {
        let Some((doc, id, n)) = resolve(doc, id) else { return 0 };
        if let Some(k) = self.memo.get(&(std::ptr::from_ref(doc), id)) {
            return *k;
        }
        let mut h = DefaultHasher::new();
        n.kind.hash(&mut h);
        for p in &n.params {
            match p {
                Value::Float(v) => v.to_bits().hash(&mut h),
                Value::Choice(v) => v.hash(&mut h),
                Value::Path(p) => (p, (self.stat)(p)).hash(&mut h),
                Value::Expr(s) => s.hash(&mut h),
                Value::Curve(c) => c.iter().flatten().for_each(|v| v.to_bits().hash(&mut h)),
            }
        }
        n.mix.to_bits().hash(&mut h);
        if let Some(r) = &n.result {
            (&r.path, (self.stat)(&r.path)).hash(&mut h);
        }
        for i in &n.inputs {
            i.map(|i| self.key(doc, i)).hash(&mut h);
        }
        let k = h.finish();
        self.memo.insert((std::ptr::from_ref(doc), id), k);
        k
    }
}

/// A node before and after. `None` where it does not exist.
type Change = (NodeId, Option<Arc<Node>>, Option<Arc<Node>>);

/// What one command changed: each touched node before and after.
struct Patch {
    nodes: Vec<Change>,
    viewed: [Option<NodeId>; 2],
}

impl Patch {
    fn between(a: &Doc, b: &Doc) -> Self {
        let ids: std::collections::BTreeSet<_> = a.nodes.keys().chain(b.nodes.keys()).collect();
        let nodes = ids
            .into_iter()
            .map(|i| (*i, a.nodes.get(i).cloned(), b.nodes.get(i).cloned()))
            .filter(|(_, x, y)| match (x, y) {
                (Some(x), Some(y)) => !Arc::ptr_eq(x, y) && x != y,
                _ => true,
            })
            .collect();
        Self { nodes, viewed: [a.viewed, b.viewed] }
    }

    fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.viewed[0] == self.viewed[1]
    }

    fn apply(&self, doc: &mut Doc, forward: bool) {
        for (id, before, after) in &self.nodes {
            match if forward { after } else { before } {
                Some(n) => doc.nodes.insert(*id, n.clone()),
                None => doc.nodes.remove(id),
            };
        }
        doc.viewed = self.viewed[forward as usize];
    }
}

struct Step {
    /// The level it happened at.
    path: Vec<NodeId>,
    edit: Edit,
    text: String,
    patch: Patch,
}

/// Runs graph commands and records how to undo them.
#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// A mouse gesture is in progress, so repeated edits of one value join into one step.
    joining: bool,
}

pub enum Ran {
    New(String),
    /// Continued the previous step; the text replaces it.
    Joined(String),
    Nothing,
}

impl History {
    /// Runs a command in the main graph.
    #[cfg(test)]
    pub fn run(&mut self, doc: &mut Doc, edit: Edit) -> Result<Ran, String> {
        self.run_at(doc, &[], edit)
    }

    /// Runs a command at some level of the graph. The node numbers in it are those of that level.
    pub fn run_at(&mut self, doc: &mut Doc, path: &[NodeId], mut edit: Edit) -> Result<Ran, String> {
        match (&edit, path) {
            (Edit::Add { kind: Kind::Write, .. } | Edit::Insert { kind: Kind::Write, .. }, [_, ..]) => {
                return Err("WRITE belongs in the main graph; press U to go there".into());
            }
            (Edit::Add { kind: Kind::Input, .. } | Edit::Insert { kind: Kind::Input, .. } | Edit::Output(_), []) => {
                return Err("only a subgraph has inputs and an output; open one with I".into());
            }
            (Edit::Import(_), [_, ..]) => return Err("images are imported into the main graph".into()),
            _ => {}
        }
        let gone = || "that subgraph no longer exists".to_owned();
        if let Edit::Result { id, key: key @ None, .. } = &mut edit {
            let (flat, places) = doc.opened(path).flat();
            *key = places.at.get(&[path, &[*id]].concat()).map(|i| flat.starnet_key(*i));
        }
        let before = doc.level(path).ok_or_else(gone)?.clone();
        let mut level = before.clone();
        level.apply(&edit)?;
        // Viewing the output means to follow it.
        if matches!(edit, Edit::View(v) if doc.group_at(path).is_some_and(|g| g.out == v)) {
            level.viewed = None;
        }
        let keep = match &edit {
            Edit::Merge { bake: true, .. } => level.last_added(),
            Edit::Freeze(id) | Edit::Rerun(id) => Some(*id).filter(|i| level.nodes[i].frozen.is_some()),
            _ => None,
        };
        let mut next = doc.clone();
        next.put(path, level, if let Edit::Output(id) = edit { Some(id) } else { None })?;
        // A snapshot needs what comes in from outside, too.
        if let Some(id) = keep.filter(|_| !path.is_empty()) {
            let now = next.snapshot(path, id)?;
            let mut level = next.level(path).ok_or_else(gone)?.clone();
            level.node_mut(id)?.frozen = Some(now);
            next.put(path, level, None)?;
        }
        let patch = Patch::between(doc, &next);
        if patch.is_empty() {
            return Ok(Ran::Nothing);
        }
        let text = edit.text(&before);
        *doc = next;
        self.redo.clear();
        let key = edit.gesture_key();
        if self.joining
            && key.is_some()
            && let Some(last) = self.undo.last_mut().filter(|s| s.path == path && s.edit.gesture_key() == key)
        {
            // Only the final states change. A node may also move for the first time now.
            for new in patch.nodes {
                match last.patch.nodes.iter_mut().find(|n| n.0 == new.0) {
                    Some(old) => old.2 = new.2,
                    None => last.patch.nodes.push(new),
                }
            }
            let edit = match (&last.edit, edit) {
                (Edit::Shift { by: before, .. }, Edit::Shift { ids, by }) => Edit::Shift { ids, by: *before + by },
                (_, e) => e,
            };
            let text = edit.text(&before);
            (last.edit, last.text) = (edit, text.clone());
            return Ok(Ran::Joined(text));
        }
        self.undo.push(Step { path: path.to_vec(), edit, text: text.clone(), patch });
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.joining = true;
        Ok(Ran::New(text))
    }

    /// Call when the mouse is up: the next edit starts a new undo step.
    pub fn end_gesture(&mut self) {
        self.joining = false;
    }

    /// Returns the text of the command that was undone, and the level it was made at.
    pub fn undo(&mut self, doc: &mut Doc) -> Option<(String, Vec<NodeId>)> {
        let s = self.undo.pop()?;
        s.patch.apply(doc, false);
        self.joining = false;
        let done = (s.text.clone(), s.path.clone());
        self.redo.push(s);
        Some(done)
    }

    pub fn redo(&mut self, doc: &mut Doc) -> Option<(String, Vec<NodeId>)> {
        let s = self.redo.pop()?;
        s.patch.apply(doc, true);
        self.joining = false;
        let done = (s.text.clone(), s.path.clone());
        self.undo.push(s);
        Some(done)
    }

    pub fn can(&self) -> [bool; 2] {
        [!self.undo.is_empty(), !self.redo.is_empty()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(d: &mut Doc, h: &mut History, e: Edit) {
        h.end_gesture();
        assert!(!matches!(h.run(d, e.clone()).unwrap(), Ran::Nothing), "{e:?} changed nothing");
    }

    #[test]
    fn every_command_undoes_and_redoes_exactly() {
        let edits = [
            Edit::Add { kind: Kind::Blur, pos: pos2(5.0, 6.0) },
            Edit::Connect { from: 2, to: 6, input: 1 },
            Edit::Move { id: 6, pos: pos2(50.0, 60.0) },
            Edit::Set { id: 1, param: 0, value: Value::Float(1.5) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.0, 0.1], [0.5, 0.7], [1.0, 1.0]]) },
            Edit::Mix { id: 3, value: 0.4 },
            Edit::SetAll { id: 1, values: vec![(1, 0.1), (2, 2.0)] },
            Edit::Bypass(2),
            Edit::Freeze(3),
            Edit::AddRow(4),
            Edit::Connect { from: 1, to: 4, input: 3 },
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::Duplicate(1),
            Edit::Disconnect { to: 5, input: 0 },
            Edit::View(6),
            Edit::Delete(6),
            Edit::Insert { kind: Kind::Math, after: 1 },
            Edit::Insert { kind: Kind::Write, after: 0 },
            Edit::Delete(2),
            Edit::Shift { ids: vec![1, 3], by: vec2(30.0, -20.0) },
            Edit::Merge { ids: vec![1, 8], bake: true },
            Edit::Set { id: 0, param: 0, value: Value::Path("y.tif".into()) },
            Edit::Rerun(10),
            Edit::Thaw(10),
            Edit::Unpack(10),
            Edit::Insert { kind: Kind::StarNet, after: 11 },
            Edit::Result { id: 13, path: "x.tif".into(), key: Some(7) },
            Edit::Unpack(13),
            Edit::Insert { kind: Kind::Stars, after: 0 },
            Edit::Insert { kind: Kind::StarMask, after: 14 },
            Edit::DeleteAll(vec![14, 0]),
            Edit::Stretch { after: 11, mtf: [0.01, 0.2, 0.9] },
        ];
        let (mut d, mut h) = (Doc::starter(), History::default());
        let mut states = vec![d.clone()];
        for e in &edits {
            run(&mut d, &mut h, e.clone());
            states.push(d.clone());
        }
        let same = |a: &Doc, b: &Doc| a.nodes == b.nodes && a.viewed == b.viewed;
        for (s, e) in states.iter().zip(&edits).rev() {
            h.undo(&mut d).unwrap();
            assert!(same(&d, s), "undo of {e:?}");
        }
        assert!(h.undo(&mut d).is_none());
        for (s, e) in states[1..].iter().zip(&edits) {
            h.redo(&mut d).unwrap();
            assert!(same(&d, s), "redo of {e:?}");
        }
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for i in 1..50 {
            h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(i as f32 * 0.1) }).unwrap();
        }
        h.end_gesture();
        h.run(&mut d, Edit::Set { id: 1, param: 0, value: Value::Float(9.0) }).unwrap();
        h.undo(&mut d);
        assert_eq!(d.nodes[&1].float(0), 4.9);
        h.undo(&mut d);
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn wires_of_other_types_are_kept_apart() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::Insert { kind: Kind::Stars, after: 0 });
        assert_eq!(d.nodes[&1].inputs[0], Some(0), "the image still goes to Exposure");
        run(&mut d, &mut h, Edit::Insert { kind: Kind::StarMask, after: 6 });
        for e in [
            Edit::Connect { from: 6, to: 1, input: 0 }, // stars are no image
            Edit::Connect { from: 0, to: 7, input: 0 }, // and the other way round
            Edit::Bypass(6),
            Edit::Bypass(7),
        ] {
            assert!(h.run(&mut d, e.clone()).is_err(), "{e:?} was accepted");
        }
        run(&mut d, &mut h, Edit::Connect { from: 7, to: 1, input: 1 });
        run(&mut d, &mut h, Edit::Delete(6));
        assert_eq!(d.nodes[&7].inputs[0], None, "an image cannot replace the stars");
    }

    #[test]
    fn viewing_a_node_is_no_change_to_save() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::View(3));
        let saved = d.clone();
        run(&mut d, &mut h, Edit::View(2));
        assert!(d.same_nodes(&saved));
    }

    #[test]
    fn inserted_nodes_cover_no_other() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        for (kind, after) in [
            (Kind::Stars, 0),
            (Kind::StarMask, 6),
            (Kind::Luma, 1),
            (Kind::Mtf, 0),
            (Kind::MaskRefine, 8),
            (Kind::Write, 2),
            (Kind::Blur, 2),
        ] {
            run(&mut d, &mut h, Edit::Insert { kind, after });
            for (i, a) in &d.nodes {
                for (_, b) in d.nodes.iter().filter(|(j, _)| *j > i) {
                    let by = (a.pos - b.pos).abs();
                    assert!(by.x >= 300.0 || by.y >= 108.0, "{} covers {} after {kind:?}", b.name, a.name);
                }
            }
        }
    }

    #[test]
    fn dragging_several_nodes_is_one_step() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for _ in 0..10 {
            h.run(&mut d, Edit::Shift { ids: vec![1, 2], by: vec2(3.0, -1.0) }).unwrap();
        }
        assert_eq!(d.nodes[&2].pos, before.nodes[&2].pos + vec2(30.0, -10.0));
        assert_eq!(h.undo(&mut d).unwrap().0, "shift exposure_1 curves_1 30 -10");
        assert_eq!(d.nodes, before.nodes);
    }

    #[test]
    fn bad_wires_and_values_are_refused() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let before = d.clone();
        for e in [
            Edit::Connect { from: 4, to: 1, input: 0 }, // loop
            Edit::Connect { from: 1, to: 1, input: 1 }, // onto itself
            Edit::Connect { from: 5, to: 1, input: 0 }, // Write has no output
            Edit::Connect { from: 0, to: 1, input: 7 },
            Edit::Set { id: 1, param: 0, value: Value::Float(f32::NAN) },
            Edit::Set { id: 1, param: 0, value: Value::Choice(0) },
            Edit::Set { id: 2, param: 1, value: Value::Curve(vec![[0.5, 0.0], [0.5, 1.0]]) },
            Edit::Bypass(0),
            Edit::Freeze(5),
            Edit::RemoveRow { id: 4, row: 0 },
            Edit::DeleteAll(vec![1, 99]),
            Edit::Delete(99),
            Edit::Insert { kind: Kind::Read, after: 1 },
            Edit::Insert { kind: Kind::Blur, after: 5 },
        ] {
            assert!(h.run(&mut d, e.clone()).is_err(), "{e:?} was accepted");
        }
        assert_eq!(d, before);
        assert!(h.undo(&mut d).is_none());
    }

    #[test]
    fn insert_goes_between_a_node_and_all_it_feeds() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        run(&mut d, &mut h, Edit::Insert { kind: Kind::Math, after: 2 });
        assert_eq!(d.nodes[&6].inputs[0], Some(2));
        assert_eq!((d.nodes[&3].inputs[0], d.nodes[&4].inputs[0]), (Some(6), Some(6)));
        assert_eq!(d.nodes[&4].inputs[1], Some(3), "other wires stay");
        let pos: Vec<_> = d.nodes.values().map(|n| n.pos).collect();
        for (i, a) in pos.iter().enumerate() {
            let apart = |b: &Pos2| (a.x - b.x).abs() >= 330.0 || (a.y - b.y).abs() >= 130.0;
            assert!(pos[i + 1..].iter().all(apart), "nodes overlap");
        }
        assert_eq!(d.chain(5), [5, 4, 6, 2, 1, 0]);
    }

    #[test]
    fn keys_change_only_when_pixels_can() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let key = |d: &Doc| Keys::of(d, 4);
        let first = key(&d);
        run(&mut d, &mut h, Edit::Move { id: 1, pos: pos2(0.0, 0.0) });
        run(&mut d, &mut h, Edit::View(5));
        assert_eq!(key(&d), first, "moving or viewing a node must not recook");
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(1.0) });
        assert_ne!(key(&d), first);
        h.undo(&mut d);
        assert_eq!(key(&d), first, "undo finds the cached result again");
        run(&mut d, &mut h, Edit::Freeze(2));
        let frozen = Keys::of(&d, 2);
        run(&mut d, &mut h, Edit::Set { id: 1, param: 0, value: Value::Float(2.0) });
        assert_eq!(Keys::of(&d, 2), frozen, "a frozen node ignores changes above it");
        assert_eq!(Keys::of(&d, 5), Keys::of(&d, 4), "Write passes its input through");
    }

    #[test]
    fn keys_of_a_deep_diamond_graph_are_fast() {
        let mut d = Doc::starter();
        let mut from = 0;
        for _ in 0..200 {
            let id = d.add(Kind::Exposure, Pos2::ZERO);
            d.node_mut(id).unwrap().inputs = vec![Some(from), Some(from)];
            from = id;
        }
        assert_ne!(Keys::of(&d, from), 0);
        assert_eq!(sources(&d, from).len(), 1);
    }
}
