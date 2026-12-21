//! LUT: colors looked up in a .cube file.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LUT",
    group: "ADJUST",
    about: "Changes colors as a lookup table in a .cube file says, 1D or 3D, such as a film look.",
    words: "cube lookup table look film grade color",
    params: &[param("file", ParamKind::Open), float("strength", 0.0, 1.0, 1.0, 2)],
    work: Work::Measured(Pixel::of(CODE), numbers),
    ..OP
};

/// A table from a file.
#[derive(Debug, PartialEq)]
pub struct Cube {
    /// 1 or 3.
    pub dims: usize,
    pub size: usize,
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// Red, green and blue of each entry, red changing fastest.
    pub data: Vec<f32>,
}

/// Reads the text of a .cube file (Adobe and Resolve).
pub fn parse(text: &str) -> Result<Cube, String> {
    let (mut dims, mut size, mut low, mut high, mut data) = (0usize, 0usize, [0.0; 3], [1.0; 3], vec![]);
    let three = |w: &[&str]| -> Result<[f32; 3], String> {
        let v: Vec<f32> = w
            .iter()
            .map(|s| s.parse::<f32>().map_err(|_| format!("\"{s}\" is not a number")))
            .collect::<Result<_, _>>()?;
        <[f32; 3]>::try_from(v).map_err(|_| "a line needs three numbers".to_string())
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[0] {
            "TITLE" | "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {}
            "LUT_1D_SIZE" | "LUT_3D_SIZE" => {
                dims = if words[0] == "LUT_1D_SIZE" { 1 } else { 3 };
                size = words.get(1).and_then(|s| s.parse().ok()).ok_or("the size is not a number")?;
            }
            "DOMAIN_MIN" => low = three(&words[1..])?,
            "DOMAIN_MAX" => high = three(&words[1..])?,
            _ => data.extend(three(&words)?),
        }
    }
    let most = if dims == 1 { 65536 } else { 65 };
    if dims == 0 || !(2..=most).contains(&size) {
        return Err(format!("the file gives no size, or one outside 2 to {most}"));
    }
    if data.len() != size.pow(dims as u32) * 3 {
        return Err(format!("{} entries where the size asks for {}", data.len() / 3, size.pow(dims as u32)));
    }
    if (0..3).any(|c| high[c] <= low[c]) {
        return Err("the domain is empty".into());
    }
    Ok(Cube { dims, size, low, high, data })
}

type Read = Result<Arc<Cube>, String>;
/// A file's size and time.
type Stamp = Option<(u64, std::time::SystemTime)>;

/// The last file read, with its size and time, so that a slider does not read it again.
static LAST: Mutex<Option<(PathBuf, Stamp, Read)>> = Mutex::new(None);

fn read(path: &Path) -> Read {
    let stamp = std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)));
    let mut last = LAST.lock().unwrap();
    if let Some((p, s, cube)) = last.as_ref()
        && p == path
        && *s == stamp
    {
        return cube.clone();
    }
    let cube = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| parse(&t)).map(Arc::new);
    *last = Some((path.to_path_buf(), stamp, cube.clone()));
    cube
}

/// Strength, dimensions (0: nothing to do), size, domain, then the table.
fn numbers(n: &Node, _: &Measured) -> (Vec<f32>, Option<String>) {
    let mut args = vec![n.float(1), 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    if n.path().as_os_str().is_empty() {
        return (args, Some("choose a .cube file".into()));
    }
    match read(n.path()) {
        Ok(c) => {
            args[1..9].copy_from_slice(&[
                c.dims as f32,
                c.size as f32,
                c.low[0],
                c.low[1],
                c.low[2],
                c.high[0],
                c.high[1],
                c.high[2],
            ]);
            args.extend(&c.data);
            let s = c.size;
            (args, Some(if c.dims == 1 { format!("1D table of {s}") } else { format!("3D table of {s} × {s} × {s}") }))
        }
        Err(e) => (args, Some(format!("cannot use the file: {e}"))),
    }
}

const CODE: &str = r"
fn lut_at(i: u32) -> vec3f {
    let a = 9u + i * 3u;
    return vec3f(arg(a), arg(a + 1u), arg(a + 2u));
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let dims = arg(1u);
    if (dims == 0.0 || arg(0u) == 0.0) { return v; }
    let n = u32(arg(2u));
    let low = vec3f(arg(3u), arg(4u), arg(5u));
    let high = vec3f(arg(6u), arg(7u), arg(8u));
    // A table holds what lies between its ends, and nothing more.
    let x = clamp((v - low) / (high - low), vec3f(0.0), vec3f(1.0)) * f32(n - 1u);
    let b = min(vec3u(x), vec3u(n - 2u));
    let f = x - vec3f(b);
    var o: vec3f;
    if (dims == 1.0) {
        o = vec3f(mix(lut_at(b.x).x, lut_at(b.x + 1u).x, f.x), mix(lut_at(b.y).y, lut_at(b.y + 1u).y, f.y),
                  mix(lut_at(b.z).z, lut_at(b.z + 1u).z, f.z));
    } else {
        let i = b.x + b.y * n + b.z * n * n;
        let dy = n;
        let dz = n * n;
        let c00 = mix(lut_at(i), lut_at(i + 1u), f.x);
        let c10 = mix(lut_at(i + dy), lut_at(i + dy + 1u), f.x);
        let c01 = mix(lut_at(i + dz), lut_at(i + dz + 1u), f.x);
        let c11 = mix(lut_at(i + dy + dz), lut_at(i + dy + dz + 1u), f.x);
        o = mix(mix(c00, c10, f.y), mix(c01, c11, f.y), f.z);
    }
    return mix(v, o, arg(0u));
}
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_files_are_read() {
        let c = parse("TITLE \"x\"\n# note\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        assert_eq!((c.dims, c.size, c.data.len()), (3, 2, 24));
        assert!(parse("LUT_3D_SIZE 2\n0 0 0\n").unwrap_err().contains("entries"));
        assert!(parse("LUT_1D_SIZE 1\n0 0 0\n").is_err());
        assert!(parse("0 0 x\n").is_err());
    }
}
