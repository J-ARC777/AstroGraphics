//! Loads TIFF files into float32 planes, on a worker thread.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::wgpu;
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub median: f32,
    /// Median absolute deviation scaled to match a standard deviation.
    pub madn: f32,
    pub max: f32,
}

pub struct Planes {
    pub size: [u32; 2],
    pub data: Vec<Vec<f32>>, // one per channel
    pub depth: &'static str,
}

pub struct LoadedImage {
    pub name: String,
    pub size: [u32; 2],
    pub channels: u32,
    pub depth: &'static str,
    pub levels: u32,
    pub stats: Vec<Stats>,
    /// 256 bins from 0 to the data maximum (at least 1), all channels together.
    pub histogram: Vec<u32>,
    pub texture: wgpu::TextureView,
    pub folder: Vec<PathBuf>,
}

/// A load in progress.
pub struct LoadJob {
    pub path: PathBuf,
    pub started: Instant,
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<AtomicU32>, // per mille
    pub result: mpsc::Receiver<Result<LoadedImage, String>>,
}

impl LoadJob {
    pub fn start(path: PathBuf, device: wgpu::Device, queue: wgpu::Queue, ctx: egui::Context) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        let (tx, result) = mpsc::channel();
        let (p, c, pr) = (path.clone(), cancel.clone(), progress.clone());
        std::thread::spawn(move || {
            let report = |f: f32| {
                pr.store((f * 1000.0) as u32, Relaxed);
                ctx.request_repaint();
                if c.load(Relaxed) { Err("cancelled".to_owned()) } else { Ok(()) }
            };
            let _ = tx.send(load(&p, &device, &queue, &report));
            ctx.request_repaint();
        });
        Self { path, started: Instant::now(), cancel, progress, result }
    }
}

type Report<'a> = &'a dyn Fn(f32) -> Result<(), String>;

fn load(path: &Path, device: &wgpu::Device, queue: &wgpu::Queue, report: Report) -> Result<LoadedImage, String> {
    let planes = read_tiff(path, &|f| report(f * 0.6))?;
    let max_dim = device.limits().max_texture_dimension_2d;
    let [w, h] = planes.size;
    if w.max(h) > max_dim {
        return Err(format!("{w}x{h} is larger than this GPU's {max_dim} px texture limit"));
    }
    let channels = planes.data.len() as u32;
    let levels = w.max(h).ilog2() + 1;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("image"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: channels },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    let stats: Vec<Stats> = std::thread::scope(|s| {
        let jobs: Vec<_> = planes.data.iter().map(|p| s.spawn(|| stats(p))).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let top = stats.iter().fold(1.0f32, |a, s| a.max(s.max));
    let mut histogram = vec![0u32; 256];
    for v in planes.data.iter().flatten().filter(|v| v.is_finite()) {
        histogram[((v / top * 256.0).max(0.0) as usize).min(255)] += 1;
    }
    report(0.7)?;

    for (ch, plane) in planes.data.into_iter().enumerate() {
        let base = 0.7 + 0.3 * ch as f32 / channels as f32;
        let (mut plane, mut pw, mut ph) = (plane, w, h);
        for level in 0..levels {
            upload(queue, device, &texture, ch as u32, level, &plane, pw, ph, &|f| {
                if level == 0 { report(base + 0.25 * f / channels as f32) } else { Ok(()) }
            })?;
            if level + 1 < levels {
                (plane, pw, ph) = halve(&plane, pw, ph);
            }
        }
    }

    Ok(LoadedImage {
        name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        size: planes.size,
        channels,
        depth: planes.depth,
        levels,
        stats,
        histogram,
        texture: texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        }),
        folder: list_folder(path),
    })
}

#[expect(clippy::too_many_arguments)]
fn upload(
    queue: &wgpu::Queue,
    device: &wgpu::Device,
    texture: &wgpu::Texture,
    layer: u32,
    level: u32,
    plane: &[f32],
    w: u32,
    h: u32,
    report: Report,
) -> Result<(), String> {
    // Small strips with a submit each, so staging memory is recycled and no frame waits for long.
    let rows = ((8 << 20) / (w * 4)).clamp(1, h);
    for y in (0..h).step_by(rows as usize) {
        let n = rows.min(h - y);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: level,
                origin: wgpu::Origin3d { x: 0, y, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&plane[(y * w) as usize..((y + n) * w) as usize]),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: n, depth_or_array_layers: 1 },
        );
        if level == 0 {
            queue.submit([]);
            let _ = device.poll(wgpu::PollType::Poll);
        }
        report((y + n) as f32 / h as f32)?;
    }
    Ok(())
}

/// 2x2 box average. Odd edges drop their last row or column, like GPU mip sizes do.
fn halve(src: &[f32], w: u32, h: u32) -> (Vec<f32>, u32, u32) {
    let (w, h) = (w as usize, h as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        let a = &src[(y * 2) * w..][..w];
        let b = &src[(y * 2 + 1).min(h - 1) * w..][..w];
        for x in 0..nw {
            let (x0, x1) = (x * 2, (x * 2 + 1).min(w - 1));
            out.push((a[x0] + a[x1] + b[x0] + b[x1]) * 0.25);
        }
    }
    (out, nw as u32, nh as u32)
}

/// Exact median and deviation of up to about a million evenly spaced pixels; exact maximum.
fn stats(plane: &[f32]) -> Stats {
    // An odd stride avoids sampling the same columns in every row.
    let step = (plane.len() / 1_000_000).max(1) | 1;
    let mut v: Vec<f32> = plane.iter().copied().step_by(step).filter(|v| v.is_finite()).collect();
    if v.is_empty() {
        return Stats::default();
    }
    let mid = v.len() / 2;
    let median = *v.select_nth_unstable_by(mid, f32::total_cmp).1;
    v.iter_mut().for_each(|x| *x = (*x - median).abs());
    let mad = *v.select_nth_unstable_by(mid, f32::total_cmp).1;
    let max = plane.iter().copied().filter(|v| v.is_finite()).fold(f32::MIN, f32::max);
    Stats { median, madn: mad * 1.4826, max }
}

pub fn read_tiff(path: &Path, report: Report) -> Result<Planes, String> {
    let err = |e: tiff::TiffError| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = Decoder::new(std::io::BufReader::with_capacity(1 << 20, file)).map_err(err)?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = 4 << 30; // single-strip files hold the whole image in one chunk
    limits.intermediate_buffer_size = 4 << 30;
    dec = dec.with_limits(limits);

    let (w, h) = dec.dimensions().map_err(err)?;
    let samples = dec.colortype().map_err(err)?.num_samples() as usize;
    let planar = dec.find_tag_unsigned::<u16>(Tag::PlanarConfiguration).map_err(err)? == Some(2);
    // Grey, or the first three samples of RGB(A). Alpha has no use in the viewer yet.
    let channels = if samples >= 3 { 3 } else { 1 };
    let (cw, ch) = dec.chunk_dimensions();
    let across = w.div_ceil(cw);
    let per_plane = across * h.div_ceil(ch);
    let total = if planar { per_plane * channels as u32 } else { per_plane };

    let mut data = vec![vec![0f32; w as usize * h as usize]; channels];
    let mut depth = "32F";
    for i in 0..total {
        let (dw, dh) = dec.chunk_data_dimensions(i);
        let (values, d) = to_f32(dec.read_chunk(i).map_err(err)?)?;
        depth = d;
        let (plane0, idx) = if planar { ((i / per_plane) as usize, i % per_plane) } else { (0, i) };
        let (x0, y0) = ((idx % across * cw) as usize, (idx / across * ch) as usize);
        let (dw, stride) = (dw as usize, if planar { 1 } else { samples });
        if values.len() < dw * dh as usize * stride {
            return Err(format!("{}: chunk {i} is shorter than expected", path.display()));
        }
        for y in 0..dh as usize {
            let row = &values[y * dw * stride..][..dw * stride];
            let at = (y0 + y) * w as usize + x0;
            if stride == 1 {
                data[plane0][at..at + dw].copy_from_slice(row);
            } else {
                for (c, plane) in data.iter_mut().enumerate() {
                    for (out, px) in plane[at..at + dw].iter_mut().zip(row.chunks_exact(stride)) {
                        *out = px[c];
                    }
                }
            }
        }
        report((i + 1) as f32 / total as f32)?;
    }
    Ok(Planes { size: [w, h], data, depth })
}

/// Floats pass through untouched. Integers map to 0..1.
fn to_f32(r: DecodingResult) -> Result<(Vec<f32>, &'static str), String> {
    Ok(match r {
        DecodingResult::F32(v) => (v, "32F"),
        DecodingResult::F64(v) => (v.into_iter().map(|x| x as f32).collect(), "64F"),
        DecodingResult::F16(v) => (v.into_iter().map(|x| x.to_f32()).collect(), "16F"),
        DecodingResult::U8(v) => (v.into_iter().map(|x| x as f32 / 255.0).collect(), "8"),
        DecodingResult::U16(v) => (v.into_iter().map(|x| x as f32 / 65535.0).collect(), "16"),
        DecodingResult::U32(v) => (v.into_iter().map(|x| (x as f64 / u32::MAX as f64) as f32).collect(), "32"),
        _ => return Err("unsupported TIFF sample type".into()),
    })
}

pub fn is_image(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

fn list_folder(path: &Path) -> Vec<PathBuf> {
    let Some(dir) = path.parent() else { return vec![] };
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| is_image(p)).take(200).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Writes a synthetic linear deep-sky frame: faint nebula, stars, sky background and noise.
pub fn write_sample(path: &Path, w: u32, h: u32) -> Result<(), String> {
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let (wf, hf) = (w as f32, h as f32);
    let mut px = vec![0f32; w as usize * h as usize * 3];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 - wf * 0.5) / hf, (y as f32 - hf * 0.5) / hf);
            let swirl = (u * 9.0 + (v * 7.0).sin() * 1.6).sin() * (v * 11.0 + (u * 6.0).cos() * 1.9).cos();
            let fine = (u * 41.0 + swirl * 3.0).sin() * (v * 37.0 - swirl * 2.0).sin();
            let glow = (-(u * u * 5.0 + v * v * 8.0)).exp() * (0.65 + 0.3 * swirl + 0.1 * fine);
            let core = (-((u + 0.08).powi(2) + (v - 0.03).powi(2)) * 90.0).exp();
            let noise = (rnd() + rnd() + rnd() - 1.5) * 0.0016;
            let i = (y as usize * w as usize + x as usize) * 3;
            px[i] = 0.0105 + 0.030 * glow + 0.16 * core + noise;
            px[i + 1] = 0.0100 + 0.011 * glow + 0.13 * core + noise * 0.8;
            px[i + 2] = 0.0110 + 0.017 * glow * (0.7 - u) + 0.15 * core + noise * 1.1;
        }
    }
    for _ in 0..(w as u64 * h as u64 / 9000) {
        let (cx, cy) = (rnd() * wf, rnd() * hf);
        let flux = rnd().powi(9) * 1.2 + 0.015;
        let (s, warm) = (1.1 + rnd() * 0.5 + flux * 1.2, rnd());
        let r = (s * 4.5).ceil() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let d2 = (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2);
                let a = flux * (-d2 / (2.0 * s * s)).exp();
                let i = (y as usize * w as usize + x as usize) * 3;
                px[i] = (px[i] + a * (0.7 + 0.3 * warm)).min(1.0);
                px[i + 1] = (px[i + 1] + a * 0.85).min(1.0);
                px[i + 2] = (px[i + 2] + a * (1.0 - 0.3 * warm)).min(1.0);
            }
        }
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    tiff::encoder::TiffEncoder::new(file)
        .and_then(|mut e| e.write_image::<tiff::encoder::colortype::RGB32Float>(w, h, &px))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("node-editor-{}-{name}.tif", std::process::id()))
    }

    #[test]
    fn float_tiff_is_read_bit_exact() {
        let path = temp("exact");
        // Out-of-range values must survive: no clamping on import.
        let px: Vec<f32> = (0..37 * 301 * 3).map(|i| i as f32 * 0.001 - 0.5).collect();
        let f = std::fs::File::create(&path).unwrap();
        tiff::encoder::TiffEncoder::new(f)
            .unwrap()
            .write_image::<tiff::encoder::colortype::RGB32Float>(37, 301, &px)
            .unwrap();
        let got = read_tiff(&path, &|_| Ok(())).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((got.size, got.data.len(), got.depth), ([37, 301], 3, "32F"));
        for (i, v) in px.iter().enumerate() {
            assert_eq!(got.data[i % 3][i / 3], *v);
        }
    }

    #[test]
    fn u16_grey_maps_to_unit_range() {
        let path = temp("u16");
        let f = std::fs::File::create(&path).unwrap();
        tiff::encoder::TiffEncoder::new(f)
            .unwrap()
            .write_image::<tiff::encoder::colortype::Gray16>(2, 1, &[0, 65535])
            .unwrap();
        let got = read_tiff(&path, &|_| Ok(())).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((got.data[0].as_slice(), got.depth), (&[0.0, 1.0][..], "16"));
    }

    #[test]
    fn cancel_stops_the_read() {
        let path = temp("cancel");
        write_sample(&path, 64, 64).unwrap();
        assert_eq!(read_tiff(&path, &|_| Err("cancelled".into())).err().unwrap(), "cancelled");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn halving_averages_and_keeps_odd_sizes_valid() {
        assert_eq!(halve(&[0.0, 2.0, 4.0, 6.0], 2, 2), (vec![3.0], 1, 1));
        assert_eq!(halve(&[1.0, 3.0, 9.0], 3, 1), (vec![2.0], 1, 1));
    }

    #[test]
    fn stats_ignore_non_finite() {
        let s = stats(&[1.0, 2.0, 3.0, f32::NAN, f32::INFINITY]);
        assert_eq!((s.median, s.max), (2.0, 3.0));
    }
}
