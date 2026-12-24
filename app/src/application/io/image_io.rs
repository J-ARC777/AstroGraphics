//! Reads and writes TIFF and FITS files as float32 planes.
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};

use eframe::wgpu;

use crate::application::io::meta::Meta;
use crate::application::io::{color, dng};
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub median: f32,
    /// Median absolute deviation scaled to match a standard deviation.
    pub madn: f32,
    pub max: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Planes {
    pub size: [u32; 2],
    pub data: Vec<Vec<f32>>, // one per channel
    pub depth: &'static str,
}

/// Patterns of raw color sensors, by the colors of the first two rows' first two pixels.
pub const BAYER: &[&str] = &["Off", "RGGB", "BGGR", "GRBG", "GBRG"];

/// Colors from a raw one-channel sensor image: each pixel's missing colors are the mean of its neighbors that
/// have them (bilinear). Other images stay as they are.
pub fn debayer(p: Planes, pattern: usize) -> Planes {
    if pattern == 0 || p.data.len() != 1 {
        return p;
    }
    let order: [usize; 4] = match pattern {
        1 => [0, 1, 1, 2],
        2 => [2, 1, 1, 0],
        3 => [1, 0, 2, 1],
        _ => [1, 2, 0, 1],
    };
    let [w, h] = p.size.map(|v| v as usize);
    let src = &p.data[0];
    let mut out = vec![vec![0.0f32; w * h]; 3];
    let rows = |y0: usize, planes: &mut [&mut [f32]; 3]| {
        for (dy, y) in (y0..(y0 + planes[0].len() / w)).enumerate() {
            for x in 0..w {
                let mut sum = [0.0f32; 3];
                let mut n = [0u32; 3];
                for yy in y.saturating_sub(1)..(y + 2).min(h) {
                    for xx in x.saturating_sub(1)..(x + 2).min(w) {
                        let c = order[(yy % 2) * 2 + xx % 2];
                        sum[c] += src[yy * w + xx];
                        n[c] += 1;
                    }
                }
                let own = order[(y % 2) * 2 + x % 2];
                for c in 0..3 {
                    // A pixel keeps its own color as it is.
                    let v = if c == own { src[y * w + x] } else { sum[c] / n[c].max(1) as f32 };
                    planes[c][dy * w + x] = v;
                }
            }
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let band = h.div_ceil(threads).max(1) * w;
    let [r, g, b] = &mut out[..] else { unreachable!("three planes") };
    std::thread::scope(|s| {
        for (i, ((r, g), b)) in r.chunks_mut(band).zip(g.chunks_mut(band)).zip(b.chunks_mut(band)).enumerate() {
            let rows = &rows;
            s.spawn(move || rows(i * band / w, &mut [r, g, b]));
        }
    });
    Planes { size: p.size, data: out, depth: p.depth }
}

/// What the header of a file says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub size: [u32; 2],
    pub channels: u32,
    pub depth: &'static str,
    /// The middle value of some pixels from all over the image.
    pub middle: Option<f32>,
}

impl Info {
    /// Guesses whether the image is linear. Such images are nearly black, and 8 bits are too few for them.
    pub fn linear(&self) -> Option<bool> {
        Some(self.depth != "8" && self.middle? < 0.1)
    }
}

pub type Report<'a> = &'a dyn Fn(f32) -> Result<(), String>;

/// Copies one channel into mip level 0 of a texture.
pub fn upload(
    queue: &wgpu::Queue,
    device: &wgpu::Device,
    texture: &wgpu::Texture,
    layer: u32,
    plane: &[f32],
    submit: &dyn Fn(),
    report: Report,
) -> Result<(), String> {
    let (w, h) = (texture.width(), texture.height());
    // Small strips with a submit each, so staging memory is recycled and no frame waits for long.
    let rows = ((8 << 20) / (w * 4)).clamp(1, h);
    for y in (0..h).step_by(rows as usize) {
        let n = rows.min(h - y);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&plane[(y * w) as usize..((y + n) * w) as usize]),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: n, depth_or_array_layers: 1 },
        );
        submit();
        let _ = device.poll(wgpu::PollType::Poll);
        report((y + n) as f32 / h as f32)?;
    }
    Ok(())
}

/// Median and deviation of up to about a million evenly spaced pixels, and the maximum of all of them.
pub fn stats(plane: &[f32]) -> Stats {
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

/// The decoder, and what the file holds. The depth is empty for samples that cannot be read.
fn open_tiff(path: &Path) -> Result<(Decoder<BufReader<std::fs::File>>, Info), String> {
    let err = |e: tiff::TiffError| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = Decoder::new(std::io::BufReader::with_capacity(1 << 20, file)).map_err(err)?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = 4 << 30; // single-strip files hold the whole image in one chunk
    limits.intermediate_buffer_size = 4 << 30;
    dec = dec.with_limits(limits);

    let (w, h) = dec.dimensions().map_err(err)?;
    let color = dec.colortype().map_err(err)?;
    let float = dec.find_tag(Tag::SampleFormat).ok().flatten().and_then(|v| v.into_u16_vec().ok());
    let depth = match (color.bit_depth(), float.is_some_and(|f| f.first() == Some(&3))) {
        (8, false) => "8",
        (16, false) => "16",
        (32, false) => "32",
        (16, true) => "16F",
        (32, true) => "32F",
        (64, true) => "64F",
        _ => "",
    };
    // Grey, or the first three samples of RGB(A). Alpha has no use in the viewer yet.
    let channels = if color.num_samples() >= 3 { 3 } else { 1 };
    Ok((dec, Info { size: [w, h], channels, depth, middle: None }))
}

/// Some pixels of a TIFF: `height` rows of `width` pixels that start at `at`. Each pixel takes `stride`
/// numbers, which are its channels, or only the one of `plane`.
struct Chunk<'a> {
    values: &'a [f32],
    plane: Option<usize>,
    at: [usize; 2],
    width: usize,
    height: usize,
    stride: usize,
}

/// Hands out all chunks of a TIFF one after another.
fn tiff_chunks(path: &Path, report: Report, each: &mut dyn FnMut(Chunk)) -> Result<Info, String> {
    let err = |e: tiff::TiffError| format!("{}: {e}", path.display());
    let (mut dec, info) = open_tiff(path)?;
    let [w, h] = info.size;
    let samples = dec.colortype().map_err(err)?.num_samples() as usize;
    let planar = dec.find_tag_unsigned::<u16>(Tag::PlanarConfiguration).map_err(err)? == Some(2);
    let (cw, ch) = dec.chunk_dimensions();
    let across = w.div_ceil(cw);
    let per_plane = across * h.div_ceil(ch);
    let total = if planar { per_plane * info.channels } else { per_plane };
    let mut depth = "32F";
    for i in 0..total {
        let (dw, dh) = dec.chunk_data_dimensions(i);
        let (values, d) = to_f32(dec.read_chunk(i).map_err(err)?)?;
        depth = d;
        let (plane, idx) = if planar { (Some((i / per_plane) as usize), i % per_plane) } else { (None, i) };
        let at = [(idx % across * cw) as usize, (idx / across * ch) as usize];
        let (width, height, stride) = (dw as usize, dh as usize, if planar { 1 } else { samples });
        if values.len() < width * height * stride {
            return Err(format!("{}: chunk {i} is shorter than expected", path.display()));
        }
        each(Chunk { values: &values, plane, at, width, height, stride });
        report((i + 1) as f32 / total as f32)?;
    }
    Ok(Info { depth, ..info })
}

pub fn read_tiff(path: &Path, report: Report) -> Result<Planes, String> {
    let (_, Info { size, channels, .. }) = open_tiff(path)?;
    let w = size[0] as usize;
    let mut data = vec![vec![0f32; w * size[1] as usize]; channels as usize];
    let info = tiff_chunks(path, report, &mut |c| {
        for y in 0..c.height {
            let row = &c.values[y * c.width * c.stride..][..c.width * c.stride];
            let at = (c.at[1] + y) * w + c.at[0];
            if c.stride == 1 {
                data[c.plane.unwrap_or(0)][at..at + c.width].copy_from_slice(row);
            } else {
                for (c_, plane) in data.iter_mut().enumerate() {
                    for (out, px) in plane[at..at + c.width].iter_mut().zip(row.chunks_exact(c.stride)) {
                        *out = px[c_];
                    }
                }
            }
        }
    })?;
    Ok(Planes { size, data, depth: info.depth })
}

/// Averages blocks of pixels as they come in, so that a large file needs little memory.
struct Shrink {
    step: usize,
    size: [usize; 2],
    sums: Vec<Vec<[f32; 2]>>,
}

impl Shrink {
    fn new(size: [u32; 2], channels: u32, most: u32) -> Self {
        let step = size[0].max(size[1]).div_ceil(most).max(1) as usize;
        let size = size.map(|v| (v as usize).div_ceil(step));
        Self { step, size, sums: vec![vec![[0.0; 2]; size[0] * size[1]]; channels as usize] }
    }

    fn add(&mut self, channel: usize, [x, y]: [usize; 2], row: impl Iterator<Item = f32>) {
        let at = y / self.step * self.size[0];
        let sums = &mut self.sums[channel][at..at + self.size[0]];
        for (i, v) in row.enumerate().filter(|(_, v)| v.is_finite()) {
            let s = &mut sums[(x + i) / self.step];
            *s = [s[0] + v, s[1] + 1.0];
        }
    }

    fn done(self, depth: &'static str) -> Planes {
        let mean = |p: Vec<[f32; 2]>| p.into_iter().map(|[sum, n]| if n > 0.0 { sum / n } else { 0.0 }).collect();
        Planes { size: self.size.map(|v| v as u32), data: self.sums.into_iter().map(mean).collect(), depth }
    }
}

impl Planes {
    /// Smaller, until no side has more than `most` pixels.
    pub fn shrunk(&self, most: u32) -> Self {
        let mut small = Shrink::new(self.size, self.data.len() as u32, most);
        for (c, plane) in self.data.iter().enumerate() {
            let rows = plane.chunks_exact(self.size[0] as usize).enumerate();
            rows.for_each(|(y, row)| small.add(c, [0, y], row.iter().copied()));
        }
        small.done(self.depth)
    }

    /// With its longer side this long, unless it is smaller. Each pixel is the mean of the area that it stands for.
    pub fn fitted(&self, side: u32) -> Self {
        let [w, h] = self.size;
        let most = w.max(h);
        if most <= side {
            return self.clone();
        }
        let size = [w, h].map(|v| ((v as f64 * side as f64 / most as f64).round() as u32).max(1));
        // For each new place: the first old one, and how much each counts.
        let shares = |old: u32, new: u32| -> Vec<(usize, Vec<f32>)> {
            let step = old as f64 / new as f64;
            let one = |i: u32| {
                let (a, b) = (i as f64 * step, ((i + 1) as f64 * step).min(old as f64));
                let part = |k: u32| (((k + 1) as f64).min(b) - (k as f64).max(a)).max(0.0) / (b - a);
                (a as usize, (a as u32..(b.ceil() as u32).min(old)).map(|k| part(k) as f32).collect())
            };
            (0..new).map(one).collect()
        };
        let (across, down) = (shares(w, size[0]), shares(h, size[1]));
        let plane = |p: &Vec<f32>| {
            let row = |y: usize| {
                let old = &p[y * w as usize..(y + 1) * w as usize];
                across.iter().map(|(x, s)| s.iter().zip(&old[*x..]).map(|(s, v)| s * v).sum()).collect::<Vec<f32>>()
            };
            let mut out = Vec::with_capacity((size[0] * size[1]) as usize);
            for (y, s) in &down {
                let mut sum = vec![0.0f32; size[0] as usize];
                for (k, s) in s.iter().enumerate() {
                    sum.iter_mut().zip(row(y + k)).for_each(|(a, v)| *a += s * v);
                }
                out.extend(sum);
            }
            out
        };
        Planes { size, data: self.data.iter().map(plane).collect(), depth: self.depth }
    }

    /// Guesses as [`Info::linear`] does.
    pub fn linear(&self) -> Option<bool> {
        let all = (0..self.data[0].len()).map(|i| brightness(&self.data, i)).collect();
        Info { size: self.size, channels: self.data.len() as u32, depth: self.depth, middle: middle(all) }.linear()
    }
}

/// An image whose longest side has at most `most` pixels, each the mean of those that it stands for.
pub fn small(path: &Path, most: u32) -> Result<Planes, String> {
    let mut planes = small_as_stored(path, most)?;
    if let Some(icc) = crate::application::io::meta::read(path).icc {
        color::to_working(&mut planes, &icc);
    }
    Ok(planes)
}

fn small_as_stored(path: &Path, most: u32) -> Result<Planes, String> {
    let go = |_: f32| Ok(());
    if has_extension(path, FITS) {
        let (_, info, _) = open_fits(path)?;
        let mut small = Shrink::new(info.size, info.channels, most);
        fits_rows(path, &go, &mut |c, y, row| small.add(c, [0, y], row))?;
        return Ok(small.done(info.depth));
    }
    if has_extension(path, TIFF) {
        let (_, info) = open_tiff(path)?;
        let mut small = Shrink::new(info.size, info.channels, most);
        let info = tiff_chunks(path, &go, &mut |c| {
            for (y, row) in c.values.chunks_exact((c.width * c.stride).max(1)).take(c.height).enumerate() {
                let at = [c.at[0], c.at[1] + y];
                match c.plane {
                    Some(plane) => small.add(plane, at, row.iter().copied()),
                    None => (0..info.channels as usize)
                        .for_each(|k| small.add(k, at, row.iter().skip(k).step_by(c.stride).copied())),
                }
            }
        })?;
        return Ok(small.done(info.depth));
    }
    Ok(read(path, &go)?.shrunk(most))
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

fn has_extension(p: &Path, list: &[&str]) -> bool {
    p.extension().is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}
pub const TIFF: &[&str] = &["tif", "tiff"];
pub const FITS: &[&str] = &["fits", "fit", "fts"];

pub const PNG: &[&str] = &["png"];
pub const JPG: &[&str] = &["jpg", "jpeg"];

/// The kinds of files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Tiff,
    Fits,
    Png,
    Jpg,
}

/// What a Write node offers.
pub const FORMATS: &[&str] = &["TIFF", "FITS", "PNG", "JPG"];

impl Format {
    pub fn of(path: &Path) -> Option<Self> {
        let all = [(TIFF, Self::Tiff), (FITS, Self::Fits), (PNG, Self::Png), (JPG, Self::Jpg)];
        all.into_iter().find(|(e, _)| has_extension(path, e)).map(|(_, f)| f)
    }
    /// In the order of [`FORMATS`].
    pub const ALL: [Self; 4] = [Self::Tiff, Self::Fits, Self::Png, Self::Jpg];
    pub fn ending(self) -> &'static str {
        match self {
            Self::Tiff => "tif",
            Self::Fits => "fits",
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }
    /// The depth a file gets when this one is wanted. PNG has no floats, and JPG has 8 bits only. Large
    /// integers are for FITS.
    pub fn holds(self, depth: &'static str) -> &'static str {
        match (self, depth) {
            (Self::Jpg, _) | (_, "8") => "8",
            (Self::Png, _) => "16",
            (Self::Fits, d) => d,
            (_, "32") => "32F",
            (_, d) => d,
        }
    }
}

/// How TIFF files get smaller, without a loss.
pub const COMPRESSIONS: &[&str] = &["None", "LZW", "Deflate"];

/// How to write a file.
pub struct Save<'a> {
    /// "32F", "32", "16" or "8". The format makes the best of it, see [`Format::holds`].
    pub depth: &'static str,
    /// One of [`COMPRESSIONS`].
    pub compression: usize,
    /// Of a JPG, from 1 to 100.
    pub quality: u8,
    /// Which parts of a PNG are solid.
    pub alpha: Option<Vec<f32>>,
    pub profile: Option<Vec<u8>>,
    /// Whether the colors are those of sRGB.
    pub srgb: bool,
    pub meta: Option<&'a Meta>,
}

impl Save<'_> {
    pub fn plain(depth: &'static str) -> Self {
        Save { depth, compression: 0, quality: 95, alpha: None, profile: None, srgb: true, meta: None }
    }
}

/// Endings of all files that open.
pub fn endings() -> Vec<&'static str> {
    [TIFF, FITS, PNG, JPG, dng::DNG].concat()
}

pub fn is_image(p: &Path) -> bool {
    has_extension(p, &endings())
}

/// Camera raw. The app reads it, and does not write it.
pub fn is_raw(p: &Path) -> bool {
    has_extension(p, dng::DNG)
}

/// The depth that a file with this name gets, see [`Format::holds`].
pub fn holds(path: &Path, depth: &'static str) -> &'static str {
    Format::of(path).map_or(depth, |f| f.holds(depth))
}

pub fn read(path: &Path, report: Report) -> Result<Planes, String> {
    if has_extension(path, FITS) {
        read_fits(path, report)
    } else if has_extension(path, TIFF) {
        read_tiff(path, report)
    } else if is_raw(path) {
        dng::read(path, report)
    } else if let Some(advice) = dng::advice(path) {
        Err(advice)
    } else {
        read_photo(path, report)
    }
}

/// The decoder of a PNG or JPG, how the camera was held, and what the file holds.
fn open_photo(path: &Path) -> Result<(impl image::ImageDecoder, image::metadata::Orientation, Info), String> {
    use image::ImageDecoder;
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut reader = image::ImageReader::open(path).map_err(|e| err(&e))?.with_guessed_format().map_err(|e| err(&e))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(4 << 30);
    reader.limits(limits);
    let mut dec = reader.into_decoder().map_err(|e| err(&e))?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let (mut w, mut h) = dec.dimensions();
    if turn.to_exif() > 4 {
        (w, h) = (h, w);
    }
    let color = dec.color_type();
    let channels = if color.has_color() { 3 } else { 1 };
    let depth = if color.bytes_per_pixel() / color.channel_count() > 1 { "16" } else { "8" };
    Ok((dec, turn, Info { size: [w, h], channels, depth, middle: None }))
}

/// EXIF and the color profile of a PNG or JPG, as they are in the file.
pub fn photo_extras(path: &Path) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    use image::ImageDecoder;
    let Ok((mut dec, ..)) = open_photo(path) else { return (None, None) };
    (dec.exif_metadata().ok().flatten(), dec.icc_profile().ok().flatten())
}

/// The fourth channel of a file, which says how solid each pixel is.
pub fn alpha(path: &Path) -> Option<([u32; 2], Vec<f32>)> {
    if has_extension(path, TIFF) {
        let (mut dec, info) = open_tiff(path).ok()?;
        let samples = dec.colortype().ok()?.num_samples() as usize;
        let planar = dec.find_tag_unsigned::<u16>(Tag::PlanarConfiguration).ok()? == Some(2);
        if planar || !matches!(samples, 2 | 4) {
            return None;
        }
        let w = info.size[0] as usize;
        let mut out = vec![1.0; w * info.size[1] as usize];
        tiff_chunks(path, &|_| Ok(()), &mut |c| {
            for (y, row) in c.values.chunks_exact(c.width * c.stride).take(c.height).enumerate() {
                let at = (c.at[1] + y) * w + c.at[0];
                let alpha = row.iter().skip(samples - 1).step_by(c.stride);
                out[at..at + c.width].iter_mut().zip(alpha).for_each(|(o, v)| *o = *v);
            }
        })
        .ok()?;
        return Some((info.size, out));
    }
    if !has_extension(path, PNG) {
        return None;
    }
    let (dec, turn, info) = open_photo(path).ok()?;
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    if !img.color().has_alpha() {
        return None;
    }
    img.apply_orientation(turn);
    let all = img.into_rgba16();
    Some((info.size, all.pixels().map(|p| p.0[3] as f32 / 65535.0).collect()))
}

/// Reads a file with the colors that the app works with, unless its profile is to be left alone.
pub fn read_colors(path: &Path, keep: bool, report: Report) -> Result<Planes, String> {
    let mut planes = read(path, report)?;
    if !keep && let Some(icc) = crate::application::io::meta::read(path).icc {
        color::to_working(&mut planes, &icc);
    }
    Ok(planes)
}

/// PNG and JPG, turned the way the camera was held.
fn read_photo(path: &Path, report: Report) -> Result<Planes, String> {
    let (dec, turn, Info { size, channels, depth, .. }) = open_photo(path)?;
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| format!("{}: {e}", path.display()))?;
    img.apply_orientation(turn);
    report(0.5)?;
    let split = |n: usize, v: &[f32]| -> Vec<Vec<f32>> {
        (0..n).map(|c| v.iter().skip(c).step_by(n).copied().collect()).collect()
    };
    // The same numbers as in a TIFF.
    let bytes = |v: Vec<u8>| v.into_iter().map(|x| x as f32 / 255.0).collect::<Vec<_>>();
    let words = |v: Vec<u16>| v.into_iter().map(|x| x as f32 / 65535.0).collect::<Vec<_>>();
    let all = match (channels, depth) {
        (1, "8") => bytes(img.into_luma8().into_raw()),
        (1, _) => words(img.into_luma16().into_raw()),
        (_, "8") => bytes(img.into_rgb8().into_raw()),
        _ => words(img.into_rgb16().into_raw()),
    };
    Ok(Planes { size, data: split(channels as usize, &all), depth })
}

/// Looks at the header and at a few pixels.
pub fn info(path: &Path) -> Result<Info, String> {
    if has_extension(path, FITS) {
        let (mut f, info, stored) = open_fits(path)?;
        return Ok(Info { middle: stored.some(&mut f, &info).and_then(middle), ..info });
    }
    if is_raw(path) {
        let (size, channels) = dng::shape(path)?;
        // Sensors count light, so this is linear however bright it is.
        return Ok(Info { size, channels, depth: "32F", middle: Some(0.0) });
    }
    if !has_extension(path, TIFF) {
        let (_, _, info) = open_photo(path)?;
        // With 8 bits it cannot be linear anyway, so only the others are worth the time.
        if info.depth == "8" {
            return Ok(info);
        }
        let img = read_photo(path, &|_| Ok(()))?;
        let step = img.data[0].len() / 20_000 + 1;
        let some = (0..img.data[0].len()).step_by(step | 1).map(|i| brightness(&img.data, i)).collect();
        return Ok(Info { middle: middle(some), ..info });
    }
    let (mut dec, info) = open_tiff(path)?;
    let planar = dec.find_tag_unsigned::<u16>(Tag::PlanarConfiguration).ok().flatten() == Some(2);
    let samples = if planar { 1 } else { dec.colortype().map_or(1, |c| c.num_samples() as usize) };
    let (w, h) = dec.chunk_dimensions();
    let count = match &info.size {
        // A file in one piece would have to be read whole.
        _ if w as u64 * h as u64 > 8 << 20 => 0,
        [x, y] => x.div_ceil(w) * y.div_ceil(h),
    };
    let mut some = vec![];
    for i in 0..count.min(9) {
        let Ok((v, _)) = dec
            .read_chunk((2 * i + 1) * count / (2 * count.min(9)))
            .map_err(|_| ())
            .and_then(|c| to_f32(c).map_err(|_| ()))
        else {
            continue;
        };
        let step = v.len() / samples / 2000 + 1;
        some.extend(v.chunks_exact(samples).step_by(step | 1).map(luminance));
    }
    Ok(Info { middle: middle(some), ..info })
}

/// The brightness of a pixel: of its first three numbers, or of the only one.
fn luminance(v: &[f32]) -> f32 {
    if let [r, g, b, ..] = v { 0.2126 * r + 0.7152 * g + 0.0722 * b } else { v[0] }
}
fn brightness(planes: &[Vec<f32>], i: usize) -> f32 {
    if let [r, g, b] = planes { luminance(&[r[i], g[i], b[i]]) } else { planes[0][i] }
}

fn middle(mut v: Vec<f32>) -> Option<f32> {
    v.retain(|v| v.is_finite());
    // A black border, as alignment leaves it, says nothing about the image.
    if v.iter().filter(|v| **v != 0.0).count() > v.len() / 10 {
        v.retain(|v| *v != 0.0);
    }
    let at = v.len() / 2;
    (!v.is_empty()).then(|| *v.select_nth_unstable_by(at, f32::total_cmp).1)
}

/// This path, or one with a number if there is such a file already.
pub fn free(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let end = path.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    let more = (2..).map(|i| path.with_file_name(format!("{stem}_{i}{end}")));
    std::iter::once(path.to_path_buf()).chain(more).find(|p| !p.exists()).unwrap()
}

/// The images beside a file, for the filmstrip.
pub fn list_folder(path: &Path) -> Vec<PathBuf> {
    let mut v = path.parent().map(crate::application::sequence::images).unwrap_or_default();
    v.truncate(5000);
    v
}

const BLOCK: usize = 2880; // FITS files are made of blocks this long

/// Keywords and values.
type Cards = Vec<(String, String)>;

/// One FITS header: its keywords and values, as text, and all its lines as they are.
fn fits_header(f: &mut impl Read) -> Result<(Cards, Vec<String>), String> {
    let (mut cards, mut lines) = (vec![], vec![]);
    loop {
        let mut block = [0u8; BLOCK];
        f.read_exact(&mut block).map_err(|_| "the FITS header is cut short or has no image")?;
        for card in block.as_chunks::<80>().0 {
            let card = String::from_utf8_lossy(card);
            let key = card.get(..8).unwrap_or("").trim().to_owned();
            if key == "END" {
                return Ok((cards, lines));
            }
            lines.push(card.trim_end().to_owned());
            if let Some(v) = card.get(8..).and_then(|c| c.strip_prefix("= ")) {
                let v = v.trim();
                let v = match v.strip_prefix('\'') {
                    Some(text) => text.split('\'').next().unwrap_or(""),
                    None => v.split('/').next().unwrap_or(""),
                };
                cards.push((key, v.trim().to_owned()));
            }
        }
        if lines.len() > 100_000 {
            return Err("the FITS header never ends".into());
        }
    }
}

/// How the numbers of a FITS image are stored.
struct Stored {
    bitpix: i32,
    zero: f64,
    scale: f64,
    /// FITS counts rows from the bottom unless the file says otherwise.
    top_down: bool,
    /// The lines of the header.
    lines: Vec<String>,
}

/// The lines of a FITS header, those that hold for the whole file first, and whether the rows go down.
pub fn fits_cards(path: &Path) -> Option<(Vec<String>, bool)> {
    open_fits(path).ok().map(|(_, _, s)| (s.lines, s.top_down))
}

impl Stored {
    /// One number of the file. Integers map to 0..1 like TIFF; floats pass through untouched.
    fn value(&self, b: &[u8]) -> f32 {
        let (range, raw) = match self.bitpix {
            8 => (255.0, b[0] as f64),
            16 => (65535.0, i16::from_be_bytes([b[0], b[1]]) as f64),
            32 => (u32::MAX as f64, i32::from_be_bytes(b.try_into().unwrap()) as f64),
            -32 => {
                let v = f32::from_be_bytes(b.try_into().unwrap());
                if self.zero == 0.0 && self.scale == 1.0 {
                    return v;
                }
                (1.0, v as f64)
            }
            _ => (1.0, f64::from_be_bytes(b.try_into().unwrap())),
        };
        ((self.zero + self.scale * raw) / range) as f32
    }

    /// The brightness of pixels from a few rows.
    fn some(&self, f: &mut BufReader<std::fs::File>, info: &Info) -> Option<Vec<f32>> {
        let [w, h] = info.size;
        let bytes = self.bitpix.unsigned_abs() as usize / 8;
        let at = f.stream_position().ok()?;
        let mut row = vec![0u8; w as usize * bytes];
        let mut all = vec![];
        for i in 0..9u64 {
            let y = (2 * i + 1) * h as u64 / 18;
            let mut planes: Vec<Vec<f32>> = vec![];
            for c in 0..info.channels as u64 {
                f.seek(std::io::SeekFrom::Start(at + (c * h as u64 + y) * row.len() as u64)).ok()?;
                f.read_exact(&mut row).ok()?;
                planes.push(row.chunks_exact(bytes).step_by(w as usize / 2000 + 1).map(|b| self.value(b)).collect());
            }
            all.extend((0..planes[0].len()).map(|i| brightness(&planes, i)));
        }
        Some(all)
    }
}

/// The file at the start of its first image.
fn open_fits(path: &Path) -> Result<(BufReader<std::fs::File>, Info, Stored), String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut f = BufReader::with_capacity(1 << 20, std::fs::File::open(path).map_err(|e| err(&e))?);
    let mut lines: Vec<String> = vec![];
    for hdu in 0.. {
        let (cards, more) = fits_header(&mut f).map_err(|e| err(&e))?;
        // Those of an image count more than what the file says before it. Tables in between are about themselves.
        let first = hdu == 0;
        let text = |k: &str| cards.iter().find(|c| c.0 == k).map(|c| c.1.as_str());
        // Old writers use D for the exponent.
        let num = |k: &str, or: f64| text(k).map_or(Some(or), |v| v.replace('D', "E").parse::<f64>().ok());
        if hdu == 0 && text("SIMPLE") != Some("T") {
            return Err(err(&"not a FITS file"));
        }
        let bitpix = num("BITPIX", 0.0).unwrap_or(0.0) as i32;
        let axes: Vec<u64> = (1..=num("NAXIS", 0.0).unwrap_or(0.0) as u32)
            .map(|i| num(&format!("NAXIS{i}"), 0.0).unwrap_or(0.0) as u64)
            .collect();
        let bytes = bitpix.unsigned_abs() as u64 / 8;
        let table = text("XTENSION").is_some_and(|x| x != "IMAGE");
        if table && text("ZIMAGE") == Some("T") {
            return Err(err(&"compressed FITS is not supported yet"));
        }
        if axes.len() < 2 || table {
            if first {
                lines = more;
            }
            let count = if axes.is_empty() { 0 } else { axes.iter().product::<u64>() };
            let size = (count + num("PCOUNT", 0.0).unwrap_or(0.0) as u64) * bytes;
            f.seek_relative(size.next_multiple_of(BLOCK as u64) as i64).map_err(|e| err(&e))?;
            continue;
        }
        if !matches!(bitpix, 8 | 16 | 32 | -32 | -64) {
            return Err(err(&format!("unsupported FITS sample type (BITPIX {bitpix})")));
        }
        let (w, h) = (axes[0] as usize, axes[1] as usize);
        if w == 0 || h == 0 || axes[0].max(axes[1]) > 1 << 20 {
            return Err(err(&"the image size is not usable"));
        }
        let channels = if axes.get(2).is_some_and(|n| *n >= 3) { 3 } else { 1 };
        // Do not trust the header's size before allocating.
        let at = f.stream_position().map_err(|e| err(&e))?;
        let need = (w * h * channels) as u64 * bytes;
        if f.get_ref().metadata().map_err(|e| err(&e))?.len() < at + need {
            return Err(err(&"the file is shorter than its header says"));
        }
        let (Some(zero), Some(scale)) = (num("BZERO", 0.0), num("BSCALE", 1.0)) else {
            return Err(err(&"BZERO or BSCALE is not a number"));
        };
        let depth = match bitpix {
            8 => "8",
            16 => "16",
            32 => "32",
            -32 => "32F",
            _ => "64F",
        };
        let named =
            |l: &String| l.get(..8).filter(|k| l.get(8..10) == Some("= ") && !k.trim().is_empty()).map(str::to_owned);
        let new: std::collections::HashSet<_> = more.iter().filter_map(named).collect();
        lines.retain(|l| named(l).is_none_or(|k| !new.contains(&k)));
        lines.extend(more);
        let top_down = text("ROWORDER").is_some_and(|v| v.eq_ignore_ascii_case("TOP-DOWN"));
        let info = Info { size: [w as u32, h as u32], channels: channels as u32, depth, middle: None };
        return Ok((f, info, Stored { bitpix, zero, scale, top_down, lines }));
    }
    unreachable!()
}

/// Hands out the rows of the first image: the channel, the row from the top, and its numbers.
fn fits_rows(
    path: &Path,
    report: Report,
    each: &mut dyn FnMut(usize, usize, &mut dyn Iterator<Item = f32>),
) -> Result<Info, String> {
    let (mut f, info, stored) = open_fits(path)?;
    let ([w, h], channels) = (info.size.map(|v| v as usize), info.channels as usize);
    let bytes = stored.bitpix.unsigned_abs() as usize / 8;
    let mut row = vec![0u8; w * bytes];
    for c in 0..channels {
        for y in 0..h {
            f.read_exact(&mut row).map_err(|e| format!("{}: {e}", path.display()))?;
            let from_top = if stored.top_down { y } else { h - 1 - y };
            each(c, from_top, &mut row.chunks_exact(bytes).map(|b| stored.value(b)));
            if y % 64 == 0 {
                report((c * h + y) as f32 / (channels * h) as f32)?;
            }
        }
    }
    Ok(info)
}

/// Reads the first image. Integers map to 0..1 like TIFF; floats pass through untouched.
pub fn read_fits(path: &Path, report: Report) -> Result<Planes, String> {
    let (_, Info { size, channels, depth, .. }, _) = open_fits(path)?;
    let w = size[0] as usize;
    let mut data = vec![vec![0f32; w * size[1] as usize]; channels as usize];
    fits_rows(path, report, &mut |c, y, row| data[c][y * w..][..w].iter_mut().zip(row).for_each(|(o, v)| *o = v))?;
    Ok(Planes { size, data, depth })
}

/// Writes TIFF, FITS, PNG or JPG, by extension, with nothing but the pixels. See [`save`].
pub fn write(path: &Path, img: &Planes, depth: &'static str, report: Report) -> Result<(), String> {
    save(path, img, &Save::plain(depth), report)
}

/// Writes TIFF, FITS, PNG or JPG, by extension. Integers clamp and round;
/// floats are written as they are. The file appears under its name only once it is complete.
pub fn save(path: &Path, img: &Planes, how: &Save, report: Report) -> Result<(), String> {
    let Some(format) = Format::of(path) else {
        return Err(format!("{}: use a .tif, .fits, .png or .jpg file name", path.display()));
    };
    let part = path.with_added_extension(format!("{}.part", std::process::id()));
    let result = match format {
        Format::Fits => write_fits(&part, img, how, report),
        Format::Tiff => write_tiff(&part, img, how, report),
        _ => write_photo(&part, img, format == Format::Png, how, report),
    };
    let result = result.and_then(|_| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map_err(|e| if e == "cancelled" { e } else { format!("{}: {e}", path.display()) })
}

fn quantize(v: f32, max: f32) -> f32 {
    (v.clamp(0.0, 1.0) * max).round() // NaN becomes 0 in the integer cast
}

fn write_tiff(path: &Path, img: &Planes, how: &Save, report: Report) -> Result<(), String> {
    use tiff::encoder::{Compression, DeflateLevel, Predictor, TiffEncoder, colortype as ct};
    let depth = Format::Tiff.holds(how.depth);
    let mut file = BufWriter::with_capacity(1 << 20, std::fs::File::create(path).map_err(|e| e.to_string())?);
    let mut enc = TiffEncoder::new(&mut file).map_err(|e| e.to_string())?;
    // Steps between neighbors pack better than the numbers do. The encoder knows them for integers only.
    let steps = if depth == "32F" || how.compression == 0 { Predictor::None } else { Predictor::Horizontal };
    enc = enc.with_predictor(steps).with_compression(match COMPRESSIONS[how.compression] {
        "LZW" => Compression::Lzw,
        "Deflate" => Compression::Deflate(DeflateLevel::Balanced),
        _ => Compression::Uncompressed,
    });
    let extras = how.meta.map(|m| m.write_tiff(&mut enc, how.srgb)).transpose().map_err(|e| e.to_string())?;
    let [w, h] = img.size;
    let mono = img.data.len() == 1;
    macro_rules! save {
        ($color:ty, $convert:expr) => {{
            let convert = $convert;
            let mut out = enc.new_image::<$color>(w, h).map_err(|e| e.to_string())?;
            if let Some(d) = &extras {
                out.encoder().extend_from(d);
            }
            if let Some(icc) = &how.profile {
                let dir = out.encoder();
                let entry = dir.write_entry_bytes(tiff::tags::Type::UNDEFINED, icc).map_err(|e| e.to_string())?;
                let mut d = tiff::Directory::empty();
                d.extend([(Tag::IccProfile, entry)]);
                dir.extend_from(&d);
            }
            let c = img.data.len();
            let total = c * img.data[0].len();
            // The encoder compresses only what it gets in one piece. Strips of their own would be stored as they
            // are, in a file that says otherwise.
            if how.compression != 0 {
                let mut all = Vec::with_capacity(total);
                for (at, row) in (0..total).step_by(w as usize * c).enumerate() {
                    all.extend((row..row + w as usize * c).map(|i| convert(img.data[i % c][i / c])));
                    if at % 64 == 0 {
                        report(row as f32 / total as f32 * 0.5)?;
                    }
                }
                report(0.5)?;
                out.write_data(&all).map_err(|e| e.to_string())
            } else {
                let mut done = 0;
                loop {
                    let n = out.next_strip_sample_count() as usize;
                    if n == 0 {
                        break;
                    }
                    let strip: Vec<_> = (done..done + n).map(|i| convert(img.data[i % c][i / c])).collect();
                    out.write_strip(&strip).map_err(|e| e.to_string())?;
                    done += n;
                    report(done as f32 / total as f32)?;
                }
                out.finish().map_err(|e| e.to_string())
            }
        }};
    }
    let saved: Result<(), String> = match (depth, mono) {
        ("32F", true) => save!(ct::Gray32Float, |v: f32| v),
        ("32F", false) => save!(ct::RGB32Float, |v: f32| v),
        ("16", true) => save!(ct::Gray16, |v| quantize(v, 65535.0) as u16),
        ("16", false) => save!(ct::RGB16, |v| quantize(v, 65535.0) as u16),
        (_, true) => save!(ct::Gray8, |v| quantize(v, 255.0) as u8),
        (_, false) => save!(ct::RGB8, |v| quantize(v, 255.0) as u8),
    };
    saved?;
    file.flush().map_err(|e| e.to_string()) // a full disk shows up here
}

fn write_photo(path: &Path, img: &Planes, png: bool, how: &Save, report: Report) -> Result<(), String> {
    use image::{ExtendedColorType as Color, ImageEncoder, codecs};
    /// Puts the profile and EXIF in, and then the pixels.
    fn finish(mut enc: impl ImageEncoder, how: &Save, px: &[u8], size: [u32; 2], color: Color) -> Result<(), String> {
        if let Some(icc) = &how.profile {
            enc.set_icc_profile(icc.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(exif) = how.meta.and_then(|m| m.blob(how.srgb)) {
            enc.set_exif_metadata(exif).map_err(|e| e.to_string())?;
        }
        enc.write_image(px, size[0], size[1], color).map_err(|e| e.to_string())
    }
    let depth = how.depth;
    let [w, h] = img.size;
    let mono = img.data.len() == 1;
    let alpha = how.alpha.as_ref().filter(|a| png && a.len() == img.data[0].len());
    let values = || (0..img.data[0].len()).flat_map(|i| img.data.iter().chain(alpha).map(move |p| p[i]));
    let mut file = BufWriter::with_capacity(1 << 20, std::fs::File::create(path).map_err(|e| e.to_string())?);
    if !png && w.max(h) > 65535 {
        return Err("a JPG cannot have more than 65535 pixels along a side".into());
    }
    if png && depth != "8" {
        // The encoder takes words in the order of this computer.
        let words: Vec<u16> = values().map(|v| quantize(v, 65535.0) as u16).collect();
        report(0.3)?;
        let color = match (mono, alpha.is_some()) {
            (true, false) => Color::L16,
            (true, true) => Color::La16,
            (false, false) => Color::Rgb16,
            (false, true) => Color::Rgba16,
        };
        finish(codecs::png::PngEncoder::new(&mut file), how, bytemuck::cast_slice(&words), [w, h], color)?;
    } else {
        let bytes: Vec<u8> = values().map(|v| quantize(v, 255.0) as u8).collect();
        report(0.3)?;
        let color = match (mono, alpha.is_some()) {
            (true, false) => Color::L8,
            (true, true) => Color::La8,
            (false, false) => Color::Rgb8,
            (false, true) => Color::Rgba8,
        };
        if png {
            finish(codecs::png::PngEncoder::new(&mut file), how, &bytes, [w, h], color)?;
        } else {
            let enc = codecs::jpeg::JpegEncoder::new_with_quality(&mut file, how.quality);
            finish(enc, how, &bytes, [w, h], color)?;
        }
    }
    report(1.0)?;
    file.flush().map_err(|e| e.to_string())
}

fn write_fits(path: &Path, img: &Planes, how: &Save, report: Report) -> Result<(), String> {
    let depth = how.depth;
    let mut f = BufWriter::with_capacity(1 << 20, std::fs::File::create(path).map_err(|e| e.to_string())?);
    let [w, h] = img.size.map(|v| v as usize);
    let n = img.data.len();
    let mut cards: Vec<(&str, String)> = vec![("SIMPLE", "T".into())];
    cards.push(("BITPIX", (if depth == "32F" { "-32" } else { depth }).into()));
    cards.push(("NAXIS", (if n == 1 { "2" } else { "3" }).into()));
    cards.extend([("NAXIS1", w.to_string()), ("NAXIS2", h.to_string())]);
    if n > 1 {
        cards.push(("NAXIS3", n.to_string()));
    }
    if depth == "16" {
        cards.extend([("BZERO", "32768".into()), ("BSCALE", "1".into())]); // unsigned 16-bit
    }
    if depth == "32" {
        cards.extend([("BZERO", "2147483648".into()), ("BSCALE", "1".into())]);
    }
    let mut header: String = cards.iter().map(|(k, v)| format!("{:<80}", format!("{k:<8}= {v:>20}"))).collect();
    header += &format!("{:<80}", "ROWORDER= 'BOTTOM-UP'");
    let lines = how.meta.map(|m| m.for_fits()).unwrap_or_default();
    lines.iter().filter(|l| l.is_ascii() && l.len() <= 80).for_each(|l| header += &format!("{l:<80}"));
    header += &format!("{:<80}", "END");
    let size = header.len().next_multiple_of(BLOCK);
    let mut write = |b: &[u8]| f.write_all(b).map_err(|e| e.to_string());
    write(format!("{header:<size$}").as_bytes())?;
    let mut total = 0;
    for (c, plane) in img.data.iter().enumerate() {
        for (y, row) in plane.chunks_exact(w).rev().enumerate() {
            let bytes: Vec<u8> = match depth {
                "32F" => row.iter().flat_map(|v| v.to_be_bytes()).collect(),
                "16" => row
                    .iter()
                    .flat_map(|v| ((quantize(*v, 65535.0) as u16) ^ 0x8000).to_be_bytes()) // minus BZERO
                    .collect(),
                "32" => {
                    let whole = |v: f32| (v.clamp(0.0, 1.0) as f64 * u32::MAX as f64).round() as u32;
                    row.iter().flat_map(|v| (whole(*v) ^ 0x8000_0000).to_be_bytes()).collect()
                }
                _ => row.iter().map(|v| quantize(*v, 255.0) as u8).collect(),
            };
            write(&bytes)?;
            total += bytes.len();
            if y % 64 == 0 {
                report((c * h + y) as f32 / (n * h) as f32)?;
            }
        }
    }
    write(&vec![0; total.next_multiple_of(BLOCK) - total])?;
    f.flush().map_err(|e| e.to_string())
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

    /// Every format and depth, mono and color, with an odd size and out-of-range values.
    #[test]
    fn files_round_trip() {
        let ok: Report = &|_| Ok(());
        for (ext, channels) in [("tif", 1), ("tif", 3), ("fits", 1), ("fits", 3)] {
            let data = (0..channels)
                .map(|c| (0..33 * 7).map(|i| (i * 31 % 231) as f32 / 200.0 - 0.05 * (c + 1) as f32).collect())
                .collect();
            let img = Planes { size: [33, 7], data, depth: "32F" };
            for (depth, max) in [("32F", 0.0), ("16", 65535.0), ("8", 255.0)] {
                let path = temp(&format!("trip{channels}{depth}")).with_extension(ext);
                write(&path, &img, depth, ok).unwrap();
                let got = read(&path, ok).unwrap();
                assert!(std::fs::metadata(&path).unwrap().len().is_multiple_of(2880) || ext == "tif");
                std::fs::remove_file(&path).unwrap();
                assert_eq!((got.size, got.data.len(), got.depth), (img.size, channels, depth), "{ext}");
                for (a, b) in img.data.iter().flatten().zip(got.data.iter().flatten()) {
                    let want = if max == 0.0 { *a } else { (a.clamp(0.0, 1.0) * max).round() / max };
                    assert!((want - b).abs() <= if max == 0.0 { 0.0 } else { 1e-7 }, "{ext} {depth}: {want} {b}");
                }
            }
        }
    }

    fn fits(cards: &[&str], data: &[u8]) -> Vec<u8> {
        let mut h: String = cards.iter().chain(&["END"]).map(|c| format!("{c:<80}")).collect();
        h = format!("{h:<width$}", width = h.len().next_multiple_of(BLOCK));
        let mut v = h.into_bytes();
        v.extend(data);
        v.resize(v.len().next_multiple_of(BLOCK), 0);
        v
    }

    #[test]
    fn fits_rows_start_at_the_bottom_unless_marked() {
        let data: Vec<u8> = [1f32, 2.0, 3.0, 4.0].iter().flat_map(|v| v.to_be_bytes()).collect();
        let base = ["SIMPLE  = T / ok", "BITPIX  = -32", "NAXIS   = 2", "NAXIS1  = 2", "NAXIS2  = 2"];
        let path = temp("rows").with_extension("fits");
        for (order, want) in [(None, [3.0, 4.0, 1.0, 2.0]), (Some("ROWORDER= 'TOP-DOWN'"), [1.0, 2.0, 3.0, 4.0])] {
            let cards: Vec<&str> = base.iter().copied().chain(order).collect();
            std::fs::write(&path, fits(&cards, &data)).unwrap();
            assert_eq!(read(&path, &|_| Ok(())).unwrap().data[0], want);
        }
        // An image in the first extension, behind an empty primary header.
        let mut file = fits(&["SIMPLE  = T", "BITPIX  = 8", "NAXIS   = 0"], &[]);
        let ext: Vec<&str> = ["XTENSION= 'IMAGE   '"].into_iter().chain(base[1..].iter().copied()).collect();
        file.extend(fits(&ext, &data));
        std::fs::write(&path, file).unwrap();
        assert_eq!(read(&path, &|_| Ok(())).unwrap().data[0], [3.0, 4.0, 1.0, 2.0]);
        // Broken files give an error and never a panic or a huge allocation.
        let big = ["SIMPLE  = T", "BITPIX  = -32", "NAXIS   = 2", "NAXIS1  = 900000", "NAXIS2  = 900000"];
        for bad in [fits(&big, &data), b"hello".to_vec(), vec![b' '; BLOCK * 2]] {
            std::fs::write(&path, bad).unwrap();
            assert!(read(&path, &|_| Ok(())).is_err());
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_cancelled_write_leaves_the_old_file_alone() {
        let path = temp("keep");
        std::fs::write(&path, "old").unwrap();
        let img = Planes { size: [8, 8], data: vec![vec![0.5; 64]], depth: "32F" };
        assert_eq!(write(&path, &img, "16", &|_| Err("cancelled".into())), Err("cancelled".into()));
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn stats_ignore_non_finite() {
        let s = stats(&[1.0, 2.0, 3.0, f32::NAN, f32::INFINITY]);
        assert_eq!((s.median, s.max), (2.0, 3.0));
    }

    #[test]
    fn png_and_jpg_go_out_and_come_back() {
        for channels in [1, 3] {
            let data: Vec<Vec<f32>> =
                (0..channels).map(|c| (0..60 * 40).map(|i| (i + c * 500) as f32 / 4000.0).collect()).collect();
            let img = Planes { size: [60, 40], data, depth: "32F" };
            for (ext, depth, want, off) in
                [("png", "32F", "16", 1.0 / 65535.0), ("png", "8", "8", 1.0 / 255.0), ("jpg", "16", "8", 0.03)]
            {
                let path = std::env::temp_dir().join(format!("photo-{}-{channels}-{depth}.{ext}", std::process::id()));
                write(&path, &img, depth, &|_| Ok(())).unwrap();
                let (i, got) = (info(&path), read(&path, &|_| Ok(())));
                std::fs::remove_file(&path).unwrap();
                let (i, got) = (i.unwrap(), got.unwrap());
                assert_eq!((i.size, i.channels, i.depth), ([60, 40], channels as u32, want));
                assert_eq!(
                    (got.size, got.data.len(), got.depth, holds(&path, "32F")),
                    ([60, 40], channels, want, if ext == "png" { "16" } else { "8" })
                );
                for (a, b) in img.data.iter().flatten().zip(got.data.iter().flatten()) {
                    assert!((a - b).abs() <= off, "{ext} {depth}: {a} {b}");
                }
                assert_eq!(i.linear(), Some(false));
            }
        }
    }

    #[test]
    fn small_images_are_means_of_blocks() {
        let data: Vec<Vec<f32>> =
            (0..3).map(|c| (0..700 * 300).map(|i| ((i * 7 + c * 13) % 101) as f32 / 101.0).collect()).collect();
        let img = Planes { size: [700, 300], data, depth: "32F" };
        for ext in ["tif", "fits", "png"] {
            let path = std::env::temp_dir().join(format!("small-{}.{ext}", std::process::id()));
            write(&path, &img, "32F", &|_| Ok(())).unwrap();
            let got = small(&path, 100);
            std::fs::remove_file(&path).unwrap();
            let got = got.unwrap();
            assert_eq!((got.size, got.data.len()), ([100, 43], 3), "{ext}");
            for (c, x, y) in [(0, 0, 0), (1, 99, 20), (2, 50, 42)] {
                let rows = (y * 7..(y * 7 + 7).min(300)).flat_map(|r| (x * 7..x * 7 + 7).map(move |q| r * 700 + q));
                let all: Vec<f32> = rows.map(|i| img.data[c][i]).collect();
                let mean = all.iter().sum::<f32>() / all.len() as f32;
                assert!((got.data[c][y * 100 + x] - mean).abs() < 1e-4, "{ext} {c} {x} {y}");
            }
        }
    }

    #[test]
    fn a_black_border_and_a_single_color_do_not_fool_the_guess() {
        // Bright, but half of it is an empty border. Then one with nothing but blue, which is dark to the eye.
        let border = vec![(0..40_000).map(|i| if i % 200 < 120 { 0.0 } else { 0.4 }).collect(); 3];
        let blue = vec![vec![0.01; 40_000], vec![0.01; 40_000], vec![0.6; 40_000]];
        for (data, linear) in [(border, false), (blue, true)] {
            for ext in ["tif", "fits"] {
                let path = std::env::temp_dir().join(format!("border-{}-{linear}.{ext}", std::process::id()));
                write(&path, &Planes { size: [200, 200], data: data.clone(), depth: "32F" }, "32F", &|_| Ok(()))
                    .unwrap();
                let i = info(&path);
                std::fs::remove_file(&path).unwrap();
                assert_eq!(i.unwrap().linear(), Some(linear), "{ext}");
            }
        }
    }

    #[test]
    fn linear_images_are_guessed_from_a_few_pixels() {
        for ext in ["tif", "fits"] {
            for (level, depth, linear) in [(0.01, "16", true), (0.4, "32F", false), (0.01, "8", false)] {
                let path = std::env::temp_dir().join(format!("guess-{}-{depth}-{level}.{ext}", std::process::id()));
                let data = vec![(0..90_000).map(|i| level * (1.0 + (i % 7) as f32 * 0.01)).collect(); 3];
                write(&path, &Planes { size: [300, 300], data, depth: "32F" }, depth, &|_| Ok(())).unwrap();
                let i = info(&path);
                let next = free(&path);
                std::fs::remove_file(&path).unwrap();
                let i = i.unwrap();
                assert!((i.middle.unwrap() - level * 1.03).abs() < 0.003, "{ext} {depth}: {i:?}");
                assert_eq!(i.linear(), Some(linear), "{ext} {depth}");
                assert!(next.to_string_lossy().ends_with(&format!("_2.{ext}")) && free(&path) == path);
            }
        }
    }
}

#[cfg(test)]
mod bayer_tests {
    use super::*;

    /// A grey scene through an RGGB sensor with colors of their own comes out in those colors everywhere.
    #[test]
    fn debayer_gives_each_pixel_all_three() {
        let [w, h] = [9usize, 7];
        let color = [0.6f32, 0.3, 0.1];
        let order = [0, 1, 1, 2];
        let raw = (0..w * h).map(|i| color[order[(i / w % 2) * 2 + i % w % 2]]).collect();
        let out = debayer(Planes { size: [w as u32, h as u32], data: vec![raw], depth: "16" }, 1);
        assert_eq!(out.data.len(), 3);
        for (c, plane) in out.data.iter().enumerate() {
            assert!(plane.iter().all(|v| (v - color[c]).abs() < 1e-6), "channel {c}");
        }
        let same = debayer(Planes { size: [2, 2], data: vec![vec![0.5; 4]; 3], depth: "8" }, 1);
        assert_eq!(same.data.len(), 3);
    }
}
