//! Color profiles of files. The app works with the colors of sRGB, and leaves the tones as the file has them: an image
//! with a linear profile stays linear, and any other comes in with the tone curve of sRGB. Nothing is clamped, so colors
//! outside sRGB survive as numbers below 0 or above 1.
use moxcms::{ColorProfile, DataColorSpace, LocalizableString, Matrix3d, ProfileText, ToneReprCurve};

use crate::application::io::image_io::Planes;

/// What a Write node can put into a file.
pub const PROFILES: &[&str] = &["sRGB", "Display P3", "Adobe RGB", "Linear sRGB", "None"];

/// From the numbers of a file to linear light, or back. Goes on below 0 and above 1.
type Tone = Box<dyn Fn(f32) -> f32 + Sync>;

/// `f` for the size of a number, with its sign.
fn both(f: impl Fn(f32) -> f32 + Sync + 'static) -> Tone {
    Box::new(move |v| f(v.abs()).copysign(v))
}

fn srgb_to_light(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn light_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// The tone curve of a profile, as the ICC specification describes it.
fn tone(curve: &ToneReprCurve) -> Option<Tone> {
    let gamma = |g: f32| if g == 1.0 { both(|v| v) } else { both(move |v| v.powf(g)) };
    Some(match curve {
        ToneReprCurve::Lut(t) if t.is_empty() => gamma(1.0),
        ToneReprCurve::Lut(t) if t.len() == 1 => gamma(t[0] as f32 / 256.0),
        ToneReprCurve::Lut(t) => {
            let t: Vec<f32> = t.iter().map(|v| *v as f32 / 65535.0).collect();
            let last = t.len() - 1;
            both(move |v| {
                // The last step goes on above 1.
                let i = ((v * last as f32) as usize).min(last - 1);
                t[i] + (t[i + 1] - t[i]) * (v * last as f32 - i as f32)
            })
        }
        ToneReprCurve::Parametric(p) => {
            let at = |i: usize| p.get(i).copied().unwrap_or(0.0);
            let (g, a, b, c, d) = (at(0), at(1), at(2), at(3), at(4));
            match p.len() {
                1 => gamma(g),
                3 => both(move |v| (a * v + b).max(0.0).powf(g)),
                4 => both(move |v| (a * v + b).max(0.0).powf(g) + c),
                5 => both(move |v| if v >= d { (a * v + b).max(0.0).powf(g) } else { c * v }),
                7 => {
                    let (e, f) = (at(5), at(6));
                    both(move |v| if v >= d { (a * v + b).max(0.0).powf(g) + e } else { c * v + f })
                }
                _ => return None,
            }
        }
    })
}

/// Whether two curves are the same, as far as anybody can see.
fn alike(a: &dyn Fn(f32) -> f32, b: &dyn Fn(f32) -> f32) -> bool {
    (0..=64).map(|i| i as f32 / 64.0).all(|v| (a(v) - b(v)).abs() < 2e-3)
}

/// Runs `f` on every pixel, on all cores.
fn each(planes: &mut Planes, f: &(dyn Fn([f32; 3]) -> [f32; 3] + Sync)) {
    let [r, g, b] = &mut planes.data[..] else { return };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let part = r.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for ((r, g), b) in r.chunks_mut(part).zip(g.chunks_mut(part)).zip(b.chunks_mut(part)) {
            s.spawn(move || {
                for ((r, g), b) in r.iter_mut().zip(g).zip(b) {
                    [*r, *g, *b] = f([*r, *g, *b]);
                }
            });
        }
    });
}

fn times(m: &Matrix3d, v: [f32; 3]) -> [f32; 3] {
    m.v.map(|row| row[0] as f32 * v[0] + row[1] as f32 * v[1] + row[2] as f32 * v[2])
}

/// The name that a profile has for itself.
pub fn name(icc: &[u8]) -> Option<String> {
    let text = match ColorProfile::new_from_slice(icc).ok()?.description? {
        ProfileText::PlainString(s) => s,
        ProfileText::Localizable(all) => all.into_iter().next()?.value,
        ProfileText::Description(d) if !d.ascii_string.is_empty() => d.ascii_string,
        ProfileText::Description(d) => d.unicode_string,
    };
    Some(text.trim_matches(['\0', ' ']).to_owned()).filter(|t| !t.is_empty())
}

/// Turns the colors of a file into those the app works with. Profiles that say nothing about red, green and blue, and
/// images with one channel, change nothing.
pub fn to_working(planes: &mut Planes, icc: &[u8]) {
    let Ok(from) = ColorProfile::new_from_slice(icc) else { return };
    if planes.data.len() != 3 || from.color_space != DataColorSpace::Rgb {
        return;
    }
    let curves = [&from.red_trc, &from.green_trc, &from.blue_trc].map(|c| c.as_ref().and_then(tone));
    let [Some(r), Some(g), Some(b)] = curves else {
        // Tables instead of curves, as scanners and printers have them.
        return tables(planes, &from);
    };
    let m = from.transform_matrix(&ColorProfile::new_srgb());
    let same = (0..3).all(|i| (0..3).all(|k| (m.v[i][k] - if i == k { 1.0 } else { 0.0 }).abs() < 2e-3));
    let every = |f: &dyn Fn(f32) -> f32| alike(&r, f) && alike(&g, f) && alike(&b, f);
    let linear = every(&|v| v);
    if same && (linear || every(&srgb_to_light)) {
        return; // every number stays as it is, to the last bit
    }
    each(planes, &|v| {
        let out = times(&m, [r(v[0]), g(v[1]), b(v[2])]);
        if linear { out } else { out.map(|v| light_to_srgb(v.abs()).copysign(v)) }
    });
}

fn tables(planes: &mut Planes, from: &ColorProfile) {
    use moxcms::{Layout, TransformOptions};
    let to = ColorProfile::new_srgb();
    let Ok(turn) = from.create_transform_f32(Layout::Rgb, &to, Layout::Rgb, TransformOptions::default()) else {
        return;
    };
    let [r, g, b] = &mut planes.data[..] else { return };
    const PART: usize = 4096;
    for ((r, g), b) in r.chunks_mut(PART).zip(g.chunks_mut(PART)).zip(b.chunks_mut(PART)) {
        let from: Vec<f32> = (0..r.len()).flat_map(|i| [r[i], g[i], b[i]]).collect();
        let mut to = vec![0.0; from.len()];
        if turn.transform(&from, &mut to).is_err() {
            return;
        }
        for (i, v) in to.as_chunks::<3>().0.iter().enumerate() {
            [r[i], g[i], b[i]] = *v;
        }
    }
}

/// Turns the app's colors into those of one of [`PROFILES`], and returns the profile to put into the file. Images with
/// one channel stay as they are and get none.
pub fn to_file(planes: &mut Planes, profile: usize) -> Option<Vec<u8>> {
    if planes.data.len() != 3 {
        return None;
    }
    let srgb = ColorProfile::new_srgb();
    let mut to = match PROFILES[profile] {
        "sRGB" => srgb,
        "Display P3" => ColorProfile::new_display_p3(),
        "Adobe RGB" => ColorProfile::new_adobe_rgb(),
        "Linear sRGB" => {
            // The numbers are linear already, and this says so.
            let mut p = srgb;
            let none = Some(ToneReprCurve::Lut(vec![]));
            (p.red_trc, p.green_trc, p.blue_trc) = (none.clone(), none.clone(), none);
            let name = LocalizableString::new("en".into(), "US".into(), "Linear sRGB".into());
            p.description = Some(ProfileText::Localizable(vec![name]));
            p
        }
        _ => return None,
    };
    if matches!(PROFILES[profile], "Display P3" | "Adobe RGB") {
        let m = ColorProfile::new_srgb().transform_matrix(&to);
        let adobe = PROFILES[profile] == "Adobe RGB";
        let back = |v: f32| if adobe { v.powf(256.0 / 563.0) } else { light_to_srgb(v) };
        each(planes, &|v| {
            let light = v.map(|v| srgb_to_light(v.abs()).copysign(v));
            times(&m, light).map(|v| back(v.abs()).copysign(v))
        });
    }
    // The curves and colors say it all. A second description could only disagree.
    to.cicp = None;
    let mut icc = to.encode().ok()?;
    // The library writes the time of now, and then the same export would not give the same file.
    icc.get_mut(24..36)?.copy_from_slice(&[2026u16, 1, 1, 0, 0, 0].map(u16::to_be_bytes).concat());
    Some(icc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(px: &[[f32; 3]]) -> Planes {
        let data = (0..3).map(|c| px.iter().map(|p| p[c]).collect()).collect();
        Planes { size: [px.len() as u32, 1], data, depth: "32F" }
    }

    #[test]
    fn colors_survive_the_way_out_and_back() {
        let px = [[0.2, 0.5, 0.9], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0], [-0.05, 0.3, 1.4], [0.0; 3]];
        for (i, name_) in PROFILES.iter().enumerate() {
            let mut p = image(&px);
            let icc = to_file(&mut p, i);
            assert_eq!(icc.is_none(), *name_ == "None");
            let changed = p != image(&px);
            assert_eq!(changed, matches!(*name_, "Display P3" | "Adobe RGB"), "{name_}");
            let Some(icc) = icc else { continue };
            assert!(name(&icc).unwrap().contains(name_), "{name_}: {:?}", name(&icc));
            to_working(&mut p, &icc);
            for (c, plane) in p.data.iter().enumerate() {
                for (i, v) in plane.iter().enumerate() {
                    assert!((v - px[i][c]).abs() < 2e-3, "{name_} {i} {c}: {v} and not {}", px[i][c]);
                }
            }
        }
    }

    #[test]
    fn known_colors_come_out_right() {
        // The red of sRGB in Display P3, and white, which is white in all of them.
        let mut p = image(&[[1.0, 0.0, 0.0], [1.0, 1.0, 1.0]]);
        to_file(&mut p, 1);
        for (c, want) in [0.9175, 0.2003, 0.1386].into_iter().enumerate() {
            assert!((p.data[c][0] - want).abs() < 2e-3, "{:?}", p.data);
            assert!((p.data[c][1] - 1.0).abs() < 2e-3);
        }
    }

    #[test]
    fn a_profile_does_not_tell_the_time() {
        for (i, name) in PROFILES[..PROFILES.len() - 1].iter().enumerate() {
            let icc = to_file(&mut image(&[[0.1, 0.2, 0.3]]), i).unwrap();
            assert_eq!(icc[24..36], [7, 234, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0], "{name}");
            assert!(ColorProfile::new_from_slice(&icc).is_ok());
        }
    }

    #[test]
    fn nonsense_changes_nothing() {
        let mut p = image(&[[0.1, 0.2, 0.3]]);
        to_working(&mut p, b"this is no profile");
        to_working(&mut p, &ColorProfile::new_gray_with_gamma(2.2).encode().unwrap());
        assert_eq!(p, image(&[[0.1, 0.2, 0.3]]));
    }
}
