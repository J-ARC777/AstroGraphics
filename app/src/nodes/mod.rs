//! The nodes, one file each, in folders like the groups of the menu. [`prelude`] tells how to write one.
pub mod prelude;

pub mod io {
    pub mod dot;
    pub mod frame;
    pub mod group;
    pub mod input;
    pub mod output;
    pub mod read;
    pub mod sequence;
    pub mod switch;
    pub mod write;
}
pub mod adjust {
    pub mod background;
    pub mod bit_depth;
    pub mod black_white;
    pub mod calibrate;
    pub mod chromatic;
    pub mod clahe;
    pub mod color_balance;
    pub mod curves;
    pub mod dehaze;
    pub mod exposure;
    pub mod film;
    pub mod gradient_map;
    pub mod hdr;
    pub mod hsl;
    pub mod hue_curves;
    pub mod invert;
    pub mod lens;
    pub mod levels;
    pub mod local_contrast;
    pub mod lut;
    pub mod math;
    pub mod neutralize;
    pub mod relight;
    pub mod retouch;
    pub mod saturation;
    pub mod scnr;
    pub mod selective_color;
    pub mod shadows_highlights;
    pub mod threshold;
    pub mod unpurple;
    pub mod vignette;
    pub mod white_balance;
}
pub mod geometry {
    pub mod crop;
    pub mod resample;
    pub mod rotate;
    pub mod transform;
}
pub mod filter {
    pub mod blur;
    pub mod box_blur;
    pub mod convolve;
    pub mod deconvolve;
    pub mod glow;
    pub mod high_pass;
    pub mod lens_blur;
    pub mod maximum;
    pub mod minimum;
    pub mod motion_blur;
    pub mod normal_map;
    pub mod pixelate;
    pub mod radial_blur;
    pub mod spikes;
    pub mod star_reduction;
    pub mod starnet;
    pub mod surface_blur;
    pub mod synthetic_stars;
    pub mod unsharp;
    pub mod wavelets;
}
pub mod noise {
    pub mod add_noise;
    pub mod banding;
    pub mod cosmetic;
    pub mod denoise;
    pub mod film_grain;
    pub mod median;
}
pub mod stretch {
    pub mod asinh;
    pub mod ghs;
    pub mod masked_stretch;
    pub mod mtf;
}
pub mod channel {
    pub mod blend;
    pub mod combine;
    pub mod constant;
    pub mod extract;
    pub mod lum_insert;
    pub mod mixer;
    pub mod swizzle;
    pub mod to_luminance;
}
pub mod mask {
    pub mod color_range;
    pub mod linear_gradient;
    pub mod luma;
    pub mod mask_merge;
    pub mod mask_refine;
    pub mod radial_gradient;
    pub mod star_mask;
}
pub mod analysis {
    pub mod stars;
}
pub mod data {
    pub mod bool;
    pub mod color;
    pub mod curve;
    pub mod float;
    pub mod int;
    pub mod option;
    pub mod path;
    pub mod vector;
}

use crate::application::spec::Spec;

macro_rules! nodes {
    ($($kind:ident = $($file:ident)::+),* $(,)?) => {
        /// A kind of node.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Kind {
            $($kind,)*
            /// A subgraph or merged run. Made from other nodes, never added by itself.
            Group,
        }

        /// The kinds that can be added, in menu order.
        pub const KINDS: [Kind; [$(Kind::$kind),*].len()] = [$(Kind::$kind),*];

        /// What each kind declares, by its number.
        pub static SPECS: [Spec; KINDS.len() + 1] = [$($($file)::+::NODE,)* io::group::NODE];
    };
}

// The order here is the order in the menus.
nodes! {
    Read = io::read,
    Sequence = io::sequence,
    Input = io::input,
    Output = io::output,
    Write = io::write,
    Switch = io::switch,
    Dot = io::dot,
    Frame = io::frame,
    Exposure = adjust::exposure,
    Curves = adjust::curves,
    Math = adjust::math,
    Levels = adjust::levels,
    ShadowsHighlights = adjust::shadows_highlights,
    LocalContrast = adjust::local_contrast,
    Clahe = adjust::clahe,
    Hdr = adjust::hdr,
    Dehaze = adjust::dehaze,
    WhiteBalance = adjust::white_balance,
    Saturation = adjust::saturation,
    Hsl = adjust::hsl,
    HueCurves = adjust::hue_curves,
    ColorBalance = adjust::color_balance,
    Scnr = adjust::scnr,
    SelectiveColor = adjust::selective_color,
    Unpurple = adjust::unpurple,
    Calibrate = adjust::calibrate,
    Transform = geometry::transform,
    StarReduction = filter::star_reduction,
    Banding = noise::banding,
    Cosmetic = noise::cosmetic,
    MaskedStretch = stretch::masked_stretch,
    Constant = channel::constant,
    BlackWhite = adjust::black_white,
    Invert = adjust::invert,
    GradientMap = adjust::gradient_map,
    Lut = adjust::lut,
    Film = adjust::film,
    Background = adjust::background,
    Neutralize = adjust::neutralize,
    Vignette = adjust::vignette,
    Crop = geometry::crop,
    Rotate = geometry::rotate,
    Resample = geometry::resample,
    LensProfile = adjust::lens,
    Chromatic = adjust::chromatic,
    Retouch = adjust::retouch,
    BitDepth = adjust::bit_depth,
    Threshold = adjust::threshold,
    Relight = adjust::relight,
    Blur = filter::blur,
    StarNet = filter::starnet,
    BoxBlur = filter::box_blur,
    MotionBlur = filter::motion_blur,
    RadialBlur = filter::radial_blur,
    LensBlur = filter::lens_blur,
    SurfaceBlur = filter::surface_blur,
    Minimum = filter::minimum,
    Maximum = filter::maximum,
    Unsharp = filter::unsharp,
    HighPass = filter::high_pass,
    Wavelets = filter::wavelets,
    Deconvolve = filter::deconvolve,
    Glow = filter::glow,
    Convolve = filter::convolve,
    NormalMap = filter::normal_map,
    Pixelate = filter::pixelate,
    SyntheticStars = filter::synthetic_stars,
    Spikes = filter::spikes,
    Denoise = noise::denoise,
    Median = noise::median,
    AddNoise = noise::add_noise,
    FilmGrain = noise::film_grain,
    Mtf = stretch::mtf,
    Ghs = stretch::ghs,
    Asinh = stretch::asinh,
    Blend = channel::blend,
    Extract = channel::extract,
    ToLuminance = channel::to_luminance,
    Combine = channel::combine,
    Swizzle = channel::swizzle,
    Mixer = channel::mixer,
    LumInsert = channel::lum_insert,
    Luma = mask::luma,
    StarMask = mask::star_mask,
    MaskMerge = mask::mask_merge,
    MaskRefine = mask::mask_refine,
    LinearGradient = mask::linear_gradient,
    RadialGradient = mask::radial_gradient,
    ColorRange = mask::color_range,
    Stars = analysis::stars,
    Float = data::float,
    Int = data::int,
    Bool = data::bool,
    Color = data::color,
    Enum = data::option,
    Vector = data::vector,
    Curve = data::curve,
    Path = data::path,
}

#[cfg(test)]
mod tests {
    use super::prelude::*;
    use super::{KINDS, SPECS};
    use crate::application::params::Param;

    #[test]
    fn names_and_groups_are_in_order() {
        let mut ids: Vec<String> = KINDS.iter().map(|k| k.id()).collect();
        assert!(KINDS.iter().all(|k| Kind::from_id(&k.id()) == Some(*k) && GROUPS.contains(&k.group())));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len(), "two nodes have the same name");
        for s in &SPECS {
            assert!(!s.about.is_empty() && !s.words.is_empty(), "{}", s.name);
            let defaults_fit = |p: &Param| p.check(&p.default()).is_ok();
            assert!(s.params.iter().all(defaults_fit), "{}", s.name);
        }
    }

    #[test]
    fn every_extreme_gives_usable_numbers() {
        let m = Measured {
            median: vec![0.1; 3],
            noise: vec![0.01; 3],
            small: Planes { size: [8, 6], data: vec![vec![0.1; 48]; 3], depth: "32F" },
        };
        for kind in KINDS {
            let ends = |p: &Param| match p.kind {
                ParamKind::Float { min, max, .. } => vec![Value::Float(min), Value::Float(max)],
                ParamKind::Choice(o) => (0..o.len()).map(Value::Choice).collect(),
                _ => vec![],
            };
            let all = kind.params().iter().enumerate().flat_map(|(i, p)| ends(p).into_iter().map(move |v| (i, v)));
            for change in std::iter::once(None).chain(all.map(Some)) {
                let mut n = Node::new(kind, "X".into(), Default::default());
                change.iter().for_each(|(i, v)| n.params[*i] = v.clone());
                for scale in [1.0, 4.0, 64.0] {
                    let at = At { scale, full: [640, 480], look: Some(&m) };
                    let numbers: Vec<f32> = match kind.spec().work {
                        Work::Pixel(p) | Work::StarNet(p) => (p.args)(&n, &at).unwrap_or_default(),
                        Work::Layers(_, f) => f(&n).into_iter().flat_map(|l| l.args).collect(),
                        Work::Measured(_, f) => f(&n, &m).0,
                        Work::Passes(f) => {
                            let mut c = Chain::default();
                            f(&n, &at, &mut c);
                            c.passes.into_iter().flat_map(|p| p.args).collect()
                        }
                        Work::Geometry(f) => {
                            let w = f(&n, [640, 480]);
                            assert!(w.size.iter().all(|v| *v >= 1));
                            w.m.into_iter().flatten().chain(w.t).collect()
                        }
                        _ => vec![],
                    };
                    let name = kind.name();
                    assert!(numbers.iter().all(|v| v.is_finite()), "{name} {change:?} at {scale}: {numbers:?}");
                }
            }
        }
    }
}
