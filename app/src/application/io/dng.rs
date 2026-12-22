//! Camera raw as DNG, developed to linear sRGB colors with the white balance of the camera. Other raw formats are
//! those of their makers, and the app does not read them.
use std::path::Path;

use irradiance::{ErrorKind, color, develop, ifd::Container, plane};

use crate::application::io::image_io::{Planes, Report};

pub const DNG: &[&str] = &["dng"];
/// The raw formats of camera makers.
const RAW: &[&str] = &[
    "3fr", "ari", "arw", "bay", "cr2", "cr3", "crw", "dcr", "erf", "fff", "gpr", "iiq", "k25", "kdc", "mef", "mos",
    "mrw", "nef", "nrw", "orf", "pef", "raf", "raw", "rw2", "rwl", "sr2", "srf", "srw", "x3f",
];
const CONVERTER: &str = "Adobe DNG Converter, which is free,";
/// More pixels than any camera has. A broken file must not ask for all memory.
const MOST: usize = 400_000_000;

/// What to tell somebody who opens the raw file of a camera maker.
pub fn advice(path: &Path) -> Option<String> {
    let ending = path.extension()?.to_str()?.to_lowercase();
    RAW.contains(&&ending[..]).then(|| {
        let name = path.file_name().unwrap_or_default().display();
        format!("{name}: raw files of camera makers (.{ending}) are not supported. {CONVERTER} turns them into DNG, which opens here")
    })
}

fn explain(path: &Path, e: irradiance::Error) -> String {
    let what = match e.kind() {
        ErrorKind::Unsupported => {
            "this kind of DNG is not supported. The app reads losslessly stored Bayer and monochrome sensor data, and not \
             that of Fuji X-Trans, nor DNGs that are lossy or already demosaiced"
        }
        _ => "this DNG is broken",
    };
    format!("{}: {what} ({e})", path.display())
}

/// The size of the developed image, and how many channels it has.
pub fn shape(path: &Path) -> Result<([u32; 2], u32), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let look = || {
        let file = Container::parse(&bytes)?;
        let sensor = file.sensor()?;
        plane::validate(&sensor, file.byte_order(), &bytes, MOST)?;
        let (w, h) = develop::output_dimensions(&sensor)?;
        Ok(([w, h], if sensor.photometric == CFA { 3 } else { 1 }))
    };
    look().map_err(|e| explain(path, e))
}
/// The pixels have a color filter each.
const CFA: u32 = 32803;

/// Cameras that store fewer levels, such as most of Nikon, give what each of them stands for. The decoder does not
/// apply such a table. What lies above its end counts as its last level.
fn linearize(raw: &mut [u16], table: &[u16]) {
    let Some(last) = table.last() else { return };
    raw.iter_mut().for_each(|v| *v = *table.get(*v as usize).unwrap_or(last));
}

pub fn read(path: &Path, report: Report) -> Result<Planes, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let fail = |e| explain(path, e);
    report(0.1)?;
    let file = Container::parse(&bytes).map_err(fail)?;
    let mut sensor = file.sensor().map_err(fail)?;
    let table = sensor.linearization_table.take();
    let n = plane::validate(&sensor, file.byte_order(), &bytes, MOST).map_err(fail)?;
    let mut raw = vec![0u16; n];
    plane::unpack_into(&sensor, file.byte_order(), &bytes, &mut raw).map_err(fail)?;
    if let Some(table) = table {
        linearize(&mut raw, &table);
    }
    report(0.4)?;
    let (w, h) = develop::output_dimensions(&sensor).map_err(fail)?;
    let size = w as usize * h as usize;
    let data = if sensor.photometric == CFA {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let mut all = vec![0f32; size * 3];
        color::develop_color_f32_into_threaded(&sensor, &raw, &mut all, threads).map_err(fail)?;
        report(0.8)?;
        (0..3).map(|c| all.iter().skip(c).step_by(3).copied().collect()).collect()
    } else {
        let mut all = vec![0u16; size];
        develop::develop_into(&sensor, &raw, &mut all).map_err(fail)?;
        vec![all.into_iter().map(|v| v as f32 / 65535.0).collect()]
    };
    report(1.0)?;
    Ok(Planes { size: [w, h], data, depth: "32F" })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A DNG with one color all over, 16 bits, whose camera sees the colors of sRGB.
    pub fn sample(size: [u32; 2], color: [f32; 3], cfa: bool) -> Vec<u8> {
        make(size, color, cfa, false)
    }

    /// Packed: with a sixteenth of the levels, and a table of what they stand for.
    fn make(size: [u32; 2], color: [f32; 3], cfa: bool, packed: bool) -> Vec<u8> {
        let [w, h] = size;
        let short = |v: &[u16]| (3u16, v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        let long = |v: &[u32]| (4u16, v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        let part = |v: &[i32]| {
            let bytes = v.iter().flat_map(|v| [v.to_le_bytes(), 10000i32.to_le_bytes()].concat()).collect::<Vec<_>>();
            (10u16, v.len(), bytes)
        };
        let text = |s: &str| (2u16, s.len() + 1, [s.as_bytes(), b"\0"].concat());
        let byte = |v: &[u8]| (1u16, v.len(), v.to_vec());
        let mut tags = vec![
            (254u16, long(&[0])),
            (256, long(&[w])),
            (257, long(&[h])),
            (258, short(&[16])),
            (259, short(&[1])),
            (262, short(&[if cfa { 32803 } else { 34892 }])),
            (271, text("Test")),
            (272, text("Test Camera")),
            (273, long(&[8])),
            (274, short(&[1])),
            (277, short(&[1])),
            (278, long(&[h])),
            (279, long(&[w * h * 2])),
            (50706, byte(&[1, 4, 0, 0])),
            (50714, short(&[1000])),
            (50717, long(&[61000])),
        ];
        if cfa {
            let mut neutral = part(&[10000; 3]);
            neutral.0 = 5;
            tags.extend([
                (33421, short(&[2, 2])),
                (33422, byte(&[0, 1, 1, 2])),
                // From XYZ to linear sRGB, for daylight of 6500 K.
                (50721, part(&[32405, -15371, -4985, -9693, 18760, 416, 556, -2040, 10572])),
                (50728, neutral),
                (50778, short(&[21])),
            ]);
        }
        if packed {
            tags.push((50712, short(&(0..=61000 / 16).map(|i| i * 16).collect::<Vec<_>>())));
        }
        tags.sort_by_key(|t| t.0);
        let pixels = (0..w * h).flat_map(|i| {
            let c = if cfa { [0, 1, 1, 2][((i / w % 2) * 2 + i % w % 2) as usize] } else { 0 };
            let level = (1000.0 + color[c] * 60000.0).round() as u16;
            (if packed { level / 16 } else { level }).to_le_bytes()
        });
        let mut out = [b"II".to_vec(), 42u16.to_le_bytes().to_vec(), (8 + w * h * 2).to_le_bytes().to_vec()].concat();
        out.extend(pixels);
        let mut after = out.len() + 2 + tags.len() * 12 + 4;
        let mut long = vec![];
        out.extend((tags.len() as u16).to_le_bytes());
        for (tag, (kind, count, mut data)) in tags {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend((count as u32).to_le_bytes());
            if data.len() <= 4 {
                data.resize(4, 0);
                out.extend(data);
            } else {
                out.extend((after as u32).to_le_bytes());
                data.resize(data.len().next_multiple_of(2), 0);
                after += data.len();
                long.extend(data);
            }
        }
        out.extend([0; 4]);
        out.extend(long);
        out
    }

    #[test]
    fn a_dng_opens_with_the_colors_of_its_camera() {
        use crate::application::io::{image_io, meta};
        let to = std::env::temp_dir().join(format!("astrographics-{}.dng", std::process::id()));
        let color = [0.5, 0.25, 0.1];
        for (cfa, packed) in [(true, false), (true, true), (false, false), (false, true)] {
            let want = &color[..if cfa { 3 } else { 1 }];
            std::fs::write(&to, make([64, 48], color, cfa, packed)).unwrap();
            let img = image_io::read_colors(&to, false, &|_| Ok(())).unwrap();
            assert_eq!((img.size, img.data.len()), ([64, 48], want.len()));
            for (plane, want) in img.data.iter().zip(want) {
                assert!(plane.iter().all(|v| (v - want).abs() < 0.01), "{} for {want}", plane[1000]);
            }
            let info = image_io::info(&to).unwrap();
            assert_eq!((info.size, info.channels as usize, info.linear()), (img.size, want.len(), Some(true)));
            assert_eq!(image_io::small(&to, 16).unwrap().size, [16, 12]);
            assert!(meta::read(&to).list().contains(&("Camera".into(), "Test Camera".into())));
        }
        // Cut short, it says so.
        let bytes = sample([64, 48], [0.5; 3], true);
        for n in [0, 7, 100, bytes.len() / 2, bytes.len() - 30] {
            std::fs::write(&to, &bytes[..n]).unwrap();
            assert!(read(&to, &|_| Ok(())).is_err());
        }
        std::fs::remove_file(&to).unwrap();
    }

    #[test]
    fn levels_above_the_table_count_as_its_last() {
        let mut raw = [0, 1, 2, 9];
        linearize(&mut raw, &[5, 7, 40]);
        assert_eq!(raw, [5, 7, 40, 40]);
    }

    #[test]
    fn other_raw_files_get_advice() {
        let text = crate::application::io::image_io::read(Path::new("IMG_1.CR3"), &|_| Ok(())).err().unwrap();
        assert!(text.contains(".cr3") && text.contains("Adobe DNG Converter"), "{text}");
        assert!(advice(Path::new("a.tif")).is_none() && advice(Path::new("a.dng")).is_none());
    }
}
