//! What a file says about its image besides the pixels: camera, exposure and date as EXIF, the keywords of a FITS
//! header, and the color profile. It is read as a whole, shown as text, and written into files of another format.
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::application::io::{color, image_io};

/// What a Write node can do with it.
pub const METADATA: &[&str] = &["Keep", "Without location", "None"];

/// One value of EXIF, with its numbers in the byte order of this computer, as the TIFF encoder wants them.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    tag: u16,
    kind: u16,
    data: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// About the image, about the picture taken, and about the place.
    main: Vec<Entry>,
    exif: Vec<Entry>,
    place: Vec<Entry>,
    /// The lines of a FITS header that do not describe how the file is stored, each up to 80 characters.
    cards: Vec<String>,
    /// Whether the FITS rows go down. The place in the sky counts them.
    top_down: bool,
    pub icc: Option<Vec<u8>>,
}

const EXIF: u16 = 0x8769;
const PLACE: u16 = 0x8825;
const PROFILE: u16 = 0x8773;
/// The tags of the main directory that are about the picture. The others say how the file is stored.
const MAIN: &[u16] = &[
    0x010e, 0x010f, 0x0110, 0x011a, 0x011b, 0x0128, 0x0131, 0x0132, 0x013b, 0x8298, 0x9c9b, 0x9c9c, 0x9c9d, 0x9c9e,
    0x9c9f,
];
/// What only holds for the old file: maker notes point to places in it, and the size is that of its pixels.
const STALE: &[u16] = &[0x927c, 0xa001, 0xa002, 0xa003, 0xa005];
/// No single value is longer, except a profile. A JPG has room for 64 kB in all.
const LONGEST: u64 = 8192;

/// Bytes of one number of an EXIF type.
fn width(kind: u16) -> Option<usize> {
    Some(match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => return None,
    })
}

/// The tag of another directory, and where it is.
type Link = (u16, u64);

/// Reads the directories of a TIFF file, or of EXIF, which is one without pixels.
struct Tiff<'a, F> {
    f: &'a mut F,
    big: bool,
    /// Numbers with the high byte first.
    swap: bool,
}

impl<F: Read + Seek> Tiff<'_, F> {
    fn bytes(&mut self, n: u64) -> Option<Vec<u8>> {
        let mut out = vec![];
        self.f.by_ref().take(n).read_to_end(&mut out).ok()?;
        (out.len() as u64 == n).then_some(out)
    }
    fn number(&mut self, n: u64) -> Option<u64> {
        let b = self.bytes(n)?;
        let add = |all: u64, b: &u8| all << 8 | *b as u64;
        Some(if self.swap { b.iter().fold(0, add) } else { b.iter().rev().fold(0, add) })
    }
    fn go(&mut self, at: u64) -> Option<()> {
        self.f.seek(SeekFrom::Start(at)).ok().map(|_| ())
    }

    /// The entries of the directory at a place, and where other directories are.
    fn directory(&mut self, at: u64) -> Option<(Vec<Entry>, Vec<Link>)> {
        self.go(at)?;
        let count = self.number(if self.big { 8 } else { 2 })?;
        let (word, long) = if self.big { (8, 20) } else { (4, 12) };
        let start = at + if self.big { 8 } else { 2 };
        let (mut out, mut more) = (vec![], vec![]);
        for i in 0..count.min(1000) {
            self.go(start + i * long)?;
            let (tag, kind, n) = (self.number(2)? as u16, self.number(2)? as u16, self.number(word)?);
            let Some(one) = width(kind) else { continue };
            let size = n.saturating_mul(one as u64);
            if matches!(tag, EXIF | PLACE) {
                more.push((tag, self.number(word)?));
                continue;
            }
            if size == 0 || size > if tag == PROFILE { 16 << 20 } else { LONGEST } {
                continue;
            }
            if size > word {
                let to = self.number(word)?;
                self.go(to)?;
            }
            // A value that is cut short is left out, and the others stay.
            let Some(mut data) = self.bytes(size) else { continue };
            if self.swap {
                let part = if matches!(kind, 5 | 10) { 4 } else { one };
                data.chunks_exact_mut(part).for_each(|c| c.reverse());
            }
            out.push(Entry { tag, kind, data });
        }
        Some((out, more))
    }
}

/// Reads EXIF, or all that a TIFF file says besides its pixels.
fn tiff(f: &mut (impl Read + Seek)) -> Option<Meta> {
    let mut t = Tiff { f, big: false, swap: false };
    t.go(0)?;
    t.swap = match &t.bytes(2)?[..] {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    t.big = match t.number(2)? {
        42 => false,
        43 => true,
        _ => return None,
    };
    if t.big {
        t.number(4)?;
    }
    let at = t.number(if t.big { 8 } else { 4 })?;
    let (all, more) = t.directory(at)?;
    let mut m = Meta { icc: all.iter().find(|e| e.tag == PROFILE).map(|e| e.data.clone()), ..Default::default() };
    m.main = all.into_iter().filter(|e| MAIN.contains(&e.tag)).collect();
    for (tag, at) in more {
        let Some((mut found, _)) = t.directory(at) else { continue };
        found.retain(|e| !STALE.contains(&e.tag));
        *(if tag == EXIF { &mut m.exif } else { &mut m.place }) = found;
    }
    Some(m)
}

/// Whether a FITS keyword says how the file is stored, or holds only for its own pixels.
fn stored(key: &str) -> bool {
    const KEYS: &[&str] = &[
        "SIMPLE", "BITPIX", "EXTEND", "BZERO", "BSCALE", "BLANK", "ROWORDER", "DATAMIN", "DATAMAX", "CHECKSUM",
        "DATASUM", "PCOUNT", "GCOUNT", "GROUPS", "XTENSION", "EXTNAME", "EXTVER", "BAYERPAT", "XBAYROFF", "YBAYROFF",
        "COLORTYP", "END", "",
    ];
    KEYS.contains(&key) || key.starts_with("NAXIS")
}

/// Whether a FITS keyword says which pixel shows which place in the sky.
fn sky(key: &str) -> bool {
    const STARTS: &[&str] = &["CTYPE", "CRPIX", "CRVAL", "CDELT", "CROTA", "CUNIT", "LONPOLE", "LATPOLE", "WCSAXES"];
    let numbered = |start: &str| {
        let rest = key.strip_prefix(start);
        rest.is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit() || c == '_'))
    };
    STARTS.iter().any(|s| key.starts_with(s))
        || ["CD", "PC", "PV", "A_", "B_", "AP_", "BP_"].iter().any(|s| numbered(s))
        || ["A_ORDER", "B_ORDER", "AP_ORDER", "BP_ORDER", "A_DMAX", "B_DMAX"].contains(&key)
}

/// Whether a FITS keyword says where the telescope stood.
fn place(key: &str) -> bool {
    const KEYS: &[&str] = &[
        "SITELAT", "SITELONG", "SITELON", "SITEELEV", "LAT-OBS", "LONG-OBS", "ALT-OBS", "GEOLAT", "GEOLON", "LATITUDE",
        "LONGITUD", "OBSLAT", "OBSLONG", "OBS-LAT", "OBS-LONG", "SITENAME", "OBSERVAT",
    ];
    KEYS.contains(&key) || key.starts_with("OBSGEO")
}

fn key(card: &str) -> &str {
    card.get(..8).unwrap_or(card).trim()
}

/// The value of a FITS line, without quotes and comment.
fn value(card: &str) -> &str {
    let Some(v) = card.get(8..) else { return "" };
    let Some(v) = v.strip_prefix("= ") else { return v.trim() }; // a comment
    let v = v.trim();
    match v.strip_prefix('\'') {
        Some(text) => text.split('\'').next().unwrap_or("").trim(),
        None => v.split('/').next().unwrap_or("").trim(),
    }
}

/// A FITS line with a text or a number.
fn card(key: &str, text: &str, number: bool) -> String {
    // FITS knows plain ASCII only.
    let plain: String = text.chars().map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' }).collect();
    if number {
        return format!("{key:<8}= {plain:>20}");
    }
    let plain: String = plain.chars().take(66).collect();
    format!("{key:<8}= '{:<8}'", plain.replace('\'', "''")).chars().take(80).collect()
}

/// A number without zeros at its end.
fn short(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// An exposure, as photographers write it.
fn seconds(v: f64) -> String {
    if v < 0.4 { format!("1/{} s", short((1.0 / v).round())) } else { format!("{} s", short(v)) }
}

/// All that a file says about its image. Nothing if it cannot be read.
pub fn read(path: &Path) -> Meta {
    let open = || std::fs::File::open(path).ok().map(std::io::BufReader::new);
    match image_io::Format::of(path) {
        Some(image_io::Format::Fits) => image_io::fits_cards(path).map_or(Meta::default(), |(cards, top_down)| {
            let cards = cards.into_iter().filter(|c| !stored(key(c))).collect();
            Meta { cards, top_down, ..Default::default() }
        }),
        Some(image_io::Format::Tiff) => open().and_then(|mut f| tiff(&mut f)).unwrap_or_default(),
        // Its colors are those of sRGB once it is developed.
        None if image_io::is_raw(path) => {
            Meta { icc: None, ..open().and_then(|mut f| tiff(&mut f)).unwrap_or_default() }
        }
        Some(_) => {
            let (exif, icc) = image_io::photo_extras(path);
            let found = exif.and_then(|b| {
                // Some writers leave the mark of a JPG segment in front.
                let b = b.strip_prefix(b"Exif\0\0").unwrap_or(&b).to_vec();
                tiff(&mut Cursor::new(b))
            });
            Meta { icc, ..found.unwrap_or_default() }
        }
        None => Meta::default(),
    }
}

impl Meta {
    /// For a file that a Write node makes. `moved` is whether the pixels are no longer where they were in the source.
    pub fn for_export(mut self, choice: usize, moved: bool) -> Option<Self> {
        if METADATA[choice] == "None" {
            return None;
        }
        if METADATA[choice] == "Without location" {
            self.place.clear();
            self.cards.retain(|c| !place(key(c)));
        }
        if moved || self.top_down {
            self.cards.retain(|c| !sky(key(c)));
        }
        self.icc = None;
        Some(self)
    }

    fn text(&self, tag: u16) -> Option<String> {
        let e = self.main.iter().chain(&self.exif).find(|e| e.tag == tag && e.kind == 2)?;
        let text = String::from_utf8_lossy(&e.data);
        Some(text.trim_matches(['\0', ' ']).to_owned()).filter(|t| !t.is_empty())
    }

    /// The first number, and that below it in a fraction.
    fn fraction(&self, tag: u16) -> Option<(f64, f64)> {
        let e = self.exif.iter().find(|e| e.tag == tag)?;
        let int = |at: usize| e.data.get(at..at + 4).map(|b| u32::from_ne_bytes(b.try_into().unwrap()));
        Some(match e.kind {
            3 => (u16::from_ne_bytes(e.data.get(..2)?.try_into().ok()?) as f64, 1.0),
            4 => (int(0)? as f64, 1.0),
            5 => (int(0)? as f64, int(4)? as f64),
            10 => (int(0)? as i32 as f64, int(4)? as i32 as f64),
            _ => return None,
        })
        .filter(|(_, b)| *b != 0.0)
    }
    fn number(&self, tag: u16) -> Option<f64> {
        self.fraction(tag).map(|(a, b)| a / b)
    }

    fn card(&self, name: &str) -> Option<&str> {
        self.cards.iter().find(|c| key(c) == name).map(|c| value(c)).filter(|v| !v.is_empty())
    }

    /// The camera, with its maker unless its name begins with that.
    fn camera(&self) -> Option<String> {
        let model = self.text(0x0110)?;
        let maker = self.text(0x010f).unwrap_or_default();
        let first = maker.split(' ').next().unwrap_or("").to_lowercase();
        Some(if maker.is_empty() || model.to_lowercase().starts_with(&first) {
            model
        } else {
            format!("{maker} {model}")
        })
    }

    /// What it says, for people to read.
    pub fn list(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = vec![];
        let mut add = |name: &str, v: Option<String>| out.extend(v.map(|v| (name.to_owned(), v)));
        add("Profile", self.icc.as_ref().map(|i| color::name(i).unwrap_or("without a name".into())));
        add("Camera", self.camera());
        add("Lens", self.text(0xa434));
        add("Exposure", self.number(0x829a).filter(|v| *v > 0.0).map(seconds));
        add("Aperture", self.number(0x829d).filter(|v| *v > 0.0).map(|v| format!("f/{}", short(v))));
        add("ISO", self.number(0x8827).map(short));
        add("Focal", self.number(0x920a).filter(|v| *v > 0.0).map(|v| format!("{} mm", short(v))));
        add("Taken", self.text(0x9003).or(self.text(0x0132)));
        add("About", self.text(0x010e));
        add("Artist", self.text(0x013b));
        add("Rights", self.text(0x8298));
        add("Software", self.text(0x0131));
        add("Location", (!self.place.is_empty()).then(|| "in the file".into()));
        out.extend(self.cards.iter().map(|c| (key(c).to_owned(), value(c).to_owned())).filter(|c| !c.1.is_empty()));
        out
    }

    /// The same in EXIF for an image from a FITS file, as far as EXIF has words for it.
    fn with_exif(&self) -> Self {
        let mut m = self.clone();
        if !(m.main.is_empty() && m.exif.is_empty()) {
            return m;
        }
        let text = |tag: u16, s: &str| Entry { tag, kind: 2, data: [s.as_bytes(), b"\0"].concat() };
        let part = |tag: u16, v: f64| {
            // Fine enough for short exposures, and without an overflow for long ones.
            let below = if v < 4000.0 { 1_000_000u32 } else { 1000 };
            let above = (v * below as f64).round().min(u32::MAX as f64) as u32;
            Entry { tag, kind: 5, data: [above.to_ne_bytes(), below.to_ne_bytes()].concat() }
        };
        let get = |names: &[&str]| names.iter().find_map(|n| self.card(n));
        let number = |names: &[&str]| get(names)?.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite());
        m.main.extend(get(&["OBJECT"]).map(|v| text(0x010e, v)));
        m.main.extend(get(&["INSTRUME"]).map(|v| text(0x0110, v)));
        m.main.extend(get(&["OBSERVER"]).map(|v| text(0x013b, v)));
        m.exif.extend(number(&["EXPTIME", "EXPOSURE"]).map(|v| part(0x829a, v)));
        m.exif.extend(number(&["FOCRATIO"]).map(|v| part(0x829d, v)));
        m.exif.extend(number(&["FOCALLEN"]).map(|v| part(0x920a, v)));
        m.exif.extend(get(&["TELESCOP"]).map(|v| text(0xa434, v)));
        // 2026-12-22T03:04:05.678 becomes 2026:12:22 03:04:05.
        if let Some(d) = get(&["DATE-OBS"]).and_then(|d| d.get(..19)).filter(|d| d.is_ascii()) {
            m.exif.push(text(0x9003, &format!("{} {}", d[..10].replace('-', ":"), &d[11..])));
            m.exif.push(text(0x9011, "+00:00")); // FITS has the time of Greenwich
        }
        m
    }

    /// FITS lines for an image from a camera.
    pub fn for_fits(&self) -> Vec<String> {
        if !self.cards.is_empty() {
            return self.cards.clone();
        }
        let mut out = vec![];
        let mut text = |k: &str, v: Option<String>| out.extend(v.map(|v| card(k, &v, false)));
        text("OBJECT", self.text(0x010e));
        text("INSTRUME", self.camera());
        text("TELESCOP", self.text(0xa434));
        text("OBSERVER", self.text(0x013b));
        // The clock of a camera shows its own time, which FITS keeps apart from that of Greenwich.
        let taken = self.text(0x9003).filter(|d| d.len() == 19 && d.is_ascii());
        text("DATE-LOC", taken.map(|d| format!("{}T{}", d[..10].replace(':', "-"), &d[11..])));
        let mut number = |k: &str, v: Option<f64>| out.extend(v.map(|v| card(k, &format!("{v:?}"), true)));
        number("EXPTIME", self.number(0x829a));
        number("FOCRATIO", self.number(0x829d));
        number("FOCALLEN", self.number(0x920a));
        number("ISOSPEED", self.number(0x8827));
        out
    }

    /// The directories to write. `srgb` is whether the colors of the new file are those of sRGB.
    fn directories(&self, srgb: bool) -> [Vec<Entry>; 3] {
        let m = self.with_exif();
        let mut exif = m.exif;
        if !(exif.is_empty() && m.main.is_empty()) {
            exif.retain(|e| e.tag != 0x9000);
            exif.push(Entry { tag: 0x9000, kind: 7, data: b"0232".to_vec() });
            let space: u16 = if srgb { 1 } else { 0xffff };
            exif.push(Entry { tag: 0xa001, kind: 3, data: space.to_ne_bytes().to_vec() });
        }
        let mut all = [m.main, exif, m.place];
        all.iter_mut().for_each(|d| d.sort_by_key(|e| e.tag));
        all
    }

    /// Writes the directories about the picture and the place into a TIFF, and returns what goes into the main one.
    pub fn write_tiff<W: std::io::Write + Seek>(
        &self,
        enc: &mut tiff::encoder::TiffEncoder<W>,
        srgb: bool,
    ) -> tiff::TiffResult<tiff::Directory> {
        use tiff::tags::{Tag, Type};
        let [main, exif, place] = self.directories(srgb);
        let mut out = tiff::Directory::empty();
        fn fill<W: std::io::Write + Seek>(
            d: &mut tiff::encoder::DirectoryEncoder<W, tiff::encoder::TiffKindStandard>,
            all: &[Entry],
        ) -> tiff::TiffResult<tiff::Directory> {
            let mut dir = tiff::Directory::empty();
            for e in all {
                if let Some(kind) = Type::from_u16(e.kind) {
                    dir.extend([(Tag::from_u16_exhaustive(e.tag), d.write_entry_bytes(kind, &e.data)?)]);
                }
            }
            Ok(dir)
        }
        for (tag, all) in [(EXIF, exif), (PLACE, place)] {
            if all.is_empty() {
                continue;
            }
            let mut d = enc.extra_directory()?;
            let dir = fill(&mut d, &all)?;
            d.extend_from(&dir);
            let at = d.finish_with_offsets()?.pointer.0 as u32;
            let mut d = enc.extra_directory()?;
            out.extend([(Tag::from_u16_exhaustive(tag), d.write_entry(at)?)]);
        }
        let mut d = enc.extra_directory()?;
        let dir = fill(&mut d, &main)?;
        out.extend(dir.iter().map(|(t, e)| (t, e.clone())));
        Ok(out)
    }

    /// EXIF for a PNG or JPG. Nothing if there is nothing to say.
    pub fn blob(&self, srgb: bool) -> Option<Vec<u8>> {
        let [mut main, exif, place] = self.directories(srgb);
        if main.is_empty() && exif.is_empty() && place.is_empty() {
            return None;
        }
        let size = |d: &[Entry]| {
            let long = d.iter().map(|e| e.data.len()).filter(|n| *n > 4).map(|n| n.next_multiple_of(2)).sum::<usize>();
            2 + 12 * d.len() + 4 + long
        };
        let link = |tag: u16, at: usize| Entry { tag, kind: 4, data: (at as u32).to_ne_bytes().to_vec() };
        let pointers = !exif.is_empty() as usize + !place.is_empty() as usize;
        let exif_at = 8 + size(&main) + 12 * pointers;
        if !exif.is_empty() {
            main.push(link(EXIF, exif_at));
        }
        if !place.is_empty() {
            main.push(link(PLACE, exif_at + if exif.is_empty() { 0 } else { size(&exif) }));
        }
        main.sort_by_key(|e| e.tag);
        let mut out = if cfg!(target_endian = "little") { b"II".to_vec() } else { b"MM".to_vec() };
        out.extend(42u16.to_ne_bytes());
        out.extend(8u32.to_ne_bytes());
        for d in [main, exif, place].iter().filter(|d| !d.is_empty()) {
            let after = out.len() + 2 + 12 * d.len() + 4;
            let mut long: Vec<u8> = vec![];
            out.extend((d.len() as u16).to_ne_bytes());
            for e in d {
                out.extend(e.tag.to_ne_bytes());
                out.extend(e.kind.to_ne_bytes());
                out.extend(((e.data.len() / width(e.kind).unwrap_or(1)) as u32).to_ne_bytes());
                if e.data.len() <= 4 {
                    let mut short = e.data.clone();
                    short.resize(4, 0);
                    out.extend(short);
                } else {
                    out.extend(((after + long.len()) as u32).to_ne_bytes());
                    long.extend(&e.data);
                    long.resize(long.len().next_multiple_of(2), 0);
                }
            }
            out.extend(0u32.to_ne_bytes());
            out.extend(long);
        }
        // A JPG has no room for more.
        (out.len() < 60_000).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::io::image_io::{COMPRESSIONS, Planes, Save};

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("astrographics-meta-{}-{name}", std::process::id()))
    }

    fn sample() -> Meta {
        let text = |tag, s: &str| Entry { tag, kind: 2, data: format!("{s}\0").into_bytes() };
        let part = |tag, a: u32, b: u32| Entry { tag, kind: 5, data: [a.to_ne_bytes(), b.to_ne_bytes()].concat() };
        Meta {
            main: vec![text(0x010f, "Canon"), text(0x0110, "Canon EOS Ra"), text(0x010e, "M42")],
            exif: vec![
                part(0x829a, 1, 250),
                part(0x829d, 28, 10),
                Entry { tag: 0x8827, kind: 3, data: 1600u16.to_ne_bytes().to_vec() },
                text(0x9003, "2026:12:22 21:30:05"),
                part(0x920a, 135, 1),
            ],
            place: vec![text(1, "N"), part(2, 47, 1)],
            ..Default::default()
        }
    }

    fn image(channels: usize) -> Planes {
        let plane = |c: usize| (0..64 * 48).map(|i| ((i * 7 + c * 31) % 255) as f32 / 255.0).collect();
        Planes { size: [64, 48], data: (0..channels).map(plane).collect(), depth: "32F" }
    }

    fn said(m: &Meta, name: &str) -> Option<String> {
        m.list().into_iter().find(|l| l.0 == name).map(|l| l.1)
    }

    #[test]
    fn it_survives_every_format() {
        let meta = sample();
        let want = [
            ("Camera", "Canon EOS Ra"),
            ("Exposure", "1/250 s"),
            ("Aperture", "f/2.8"),
            ("ISO", "1600"),
            ("Focal", "135 mm"),
            ("Taken", "2026:12:22 21:30:05"),
            ("About", "M42"),
            ("Location", "in the file"),
        ];
        for (name, value) in want {
            assert_eq!(said(&meta, name).as_deref(), Some(value));
        }
        for channels in [1, 3] {
            for end in ["tif", "png", "jpg"] {
                let mut img = image(channels);
                let profile = color::to_file(&mut img, 1);
                let to = temp(&format!("{channels}.{end}"));
                let how = Save { meta: Some(&meta), profile, srgb: false, ..Save::plain("16") };
                image_io::save(&to, &img, &how, &|_| Ok(())).unwrap();
                let back = read(&to);
                let pixels = image_io::read(&to, &|_| Ok(())).unwrap();
                std::fs::remove_file(&to).unwrap();
                assert_eq!(pixels.size, [64, 48]);
                for (name, value) in want {
                    assert_eq!(said(&back, name).as_deref(), Some(value), "{name} in {channels} {end}");
                }
                let profile = said(&back, "Profile");
                assert_eq!(profile.as_deref(), (channels == 3).then_some("Display P3"), "{end}");
            }
        }
    }

    #[test]
    fn fits_lines_come_through_and_change_into_exif() {
        let cards = [
            card("INSTRUME", "ASI2600MM", false),
            card("OBJECT", "NGC 7000", false),
            card("EXPTIME", "300.0", true),
            card("DATE-OBS", "2026-12-22T21:30:05.123", false),
            card("CRPIX1", "32.0", true),
            card("CD1_1", "-0.0003", true),
            card("SITELAT", "47.1", true),
            "HISTORY calibrated".into(),
        ];
        let meta = Meta { cards: cards.to_vec(), ..Default::default() };
        let to = temp("a.fits");
        let how = Save { meta: Some(&meta), ..Save::plain("32F") };
        image_io::save(&to, &image(3), &how, &|_| Ok(())).unwrap();
        let back = read(&to);
        assert_eq!(image_io::read(&to, &|_| Ok(())).unwrap().data, image(3).data);
        std::fs::remove_file(&to).unwrap();
        assert_eq!(back.cards, cards);

        let keys = |m: Option<Meta>| m.unwrap().cards.iter().map(|c| key(c).to_owned()).collect::<Vec<_>>();
        assert_eq!(keys(back.clone().for_export(0, false)).len(), 8);
        assert!(!keys(back.clone().for_export(0, true)).iter().any(|k| k == "CRPIX1" || k == "CD1_1"));
        assert!(!keys(back.clone().for_export(1, false)).contains(&"SITELAT".into()));
        assert!(back.clone().for_export(2, false).is_none());

        let blob = back.blob(true).unwrap();
        let exif = tiff(&mut Cursor::new(blob)).unwrap();
        assert_eq!(said(&exif, "Camera").as_deref(), Some("ASI2600MM"));
        assert_eq!(said(&exif, "Exposure").as_deref(), Some("300 s"));
        assert_eq!(said(&exif, "Taken").as_deref(), Some("2026:12:22 21:30:05"));
        // And from a camera into FITS.
        let lines = sample().for_fits();
        assert!(lines.iter().all(|l| l.len() <= 80), "{lines:?}");
        assert!(lines.contains(&card("INSTRUME", "Canon EOS Ra", false)));
        assert!(lines.contains(&card("DATE-LOC", "2026-12-22T21:30:05", false)));
    }

    #[test]
    fn broken_files_say_nothing() {
        let blob = sample().blob(true).unwrap();
        for n in 0..blob.len() {
            let _ = tiff(&mut Cursor::new(&blob[..n])).map(|m| m.list());
            let mut bad = blob.clone();
            bad[n] ^= 0xff;
            let _ = tiff(&mut Cursor::new(&bad)).map(|m| (m.list(), m.for_fits(), m.blob(true)));
        }
        assert!(read(Path::new("no such file.tif")).list().is_empty());
    }

    #[test]
    fn every_option_makes_a_file_that_reads_back() {
        let near = |a: &Planes, b: &Planes, by: f32| {
            let pairs = a.data.iter().flatten().zip(b.data.iter().flatten());
            a.size == b.size && a.data.len() == b.data.len() && pairs.into_iter().all(|(a, b)| (a - b).abs() <= by)
        };
        for channels in [1, 3] {
            let img = image(channels);
            for (i, name) in COMPRESSIONS.iter().enumerate() {
                for (depth, by) in [("32F", 0.0), ("16", 1e-5), ("8", 0.003)] {
                    let to = temp(&format!("{channels}-{i}-{depth}.tif"));
                    image_io::save(&to, &img, &Save { compression: i, ..Save::plain(depth) }, &|_| Ok(())).unwrap();
                    let back = image_io::read(&to, &|_| Ok(())).unwrap();
                    std::fs::remove_file(&to).unwrap();
                    assert!(back.depth == depth && near(&back, &img, by), "{channels} {name} {depth}");
                }
            }
            let to = temp(&format!("{channels}-32.fits"));
            image_io::save(&to, &img, &Save::plain("32"), &|_| Ok(())).unwrap();
            let back = image_io::read(&to, &|_| Ok(())).unwrap();
            std::fs::remove_file(&to).unwrap();
            assert!(back.depth == "32" && near(&back, &img, 1e-6), "{channels} FITS 32");

            let solid: Vec<f32> = (0..64 * 48).map(|i| (i % 64) as f32 / 63.0).collect();
            for depth in ["8", "16"] {
                let to = temp(&format!("{channels}-{depth}.png"));
                image_io::save(&to, &img, &Save { alpha: Some(solid.clone()), ..Save::plain(depth) }, &|_| Ok(()))
                    .unwrap();
                let back = image_io::read(&to, &|_| Ok(())).unwrap();
                let (size, alpha) = image_io::alpha(&to).unwrap();
                std::fs::remove_file(&to).unwrap();
                assert!(near(&back, &img, 0.003) && size == [64, 48], "{channels} PNG {depth}");
                assert!(alpha.iter().zip(&solid).all(|(a, b)| (a - b).abs() < 0.003));
            }
            let size = |quality| {
                let to = temp(&format!("{channels}-{quality}.jpg"));
                image_io::save(&to, &img, &Save { quality, ..Save::plain("8") }, &|_| Ok(())).unwrap();
                let n = std::fs::metadata(&to).unwrap().len();
                std::fs::remove_file(&to).unwrap();
                n
            };
            assert!(size(20) < size(95), "less quality makes a smaller file");
        }
    }
}
