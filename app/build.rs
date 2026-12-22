//! Puts the logo and the version into the program file, so that Explorer shows them. They become a resource file, which
//! the linker takes as it is: nothing else needs to be installed.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    if !windows || std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env != "msvc") {
        return;
    }
    let ico = std::fs::read("assets/logo.ico").expect("assets/logo.ico is missing");
    let res = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("logo.res");
    let mut out = resources(&ico);
    out.extend(entry(16, 1, &version(&std::env::var("CARGO_PKG_VERSION").unwrap())));
    std::fs::write(&res, out).unwrap();
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

/// An icon file as resources: each picture for itself, and the group that lists them.
fn resources(ico: &[u8]) -> Vec<u8> {
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let long = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap());
    let count = word(4) as usize;
    let mut out = entry(0, 0, &[]); // a resource file begins with an empty one
    let mut group = [0u16.to_le_bytes(), 1u16.to_le_bytes(), (count as u16).to_le_bytes()].concat();
    for i in 0..count {
        let at = 6 + 16 * i;
        let (size, start) = (long(at + 8) as usize, long(at + 12) as usize);
        out.extend(entry(3, i as u16 + 1, &ico[start..start + size]));
        // The same as in the icon file, with the number of the resource in place of where the picture starts.
        group.extend(&ico[at..at + 12]);
        group.extend((i as u16 + 1).to_le_bytes());
    }
    out.extend(entry(14, 1, &group));
    out
}

/// What Explorer shows under Properties > Details.
fn version(number: &str) -> Vec<u8> {
    let part = |i: usize| number.split(['.', '-', '+']).nth(i).and_then(|p| p.parse::<u16>().ok()).unwrap_or(0) as u32;
    let (high, low) = (part(0) << 16 | part(1), part(2) << 16);
    // Signature, version of this structure, file and product version, flags and their mask, Windows, a program.
    let fixed = [0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    let texts = [
        ("CompanyName", "J-ARC777"),
        ("FileDescription", "AstroGraphics node-based image processor"),
        ("FileVersion", number),
        ("InternalName", "astrographics"),
        ("LegalCopyright", "Copyright (c) 2026 J-ARC777, MIT license"),
        ("OriginalFilename", "astrographics.exe"),
        ("ProductName", "AstroGraphics"),
        ("ProductVersion", number),
    ];
    let texts = texts.map(|(name, text)| {
        let value = wide(text);
        block(name, 1, value.len() / 2, &value, &[])
    });
    // 0409 is US English and 04b0 (1200) is Unicode.
    let strings = block("StringFileInfo", 1, 0, &[], &[block("040904b0", 1, 0, &[], &texts)]);
    let language: Vec<u8> = [0x0409u16, 1200].iter().flat_map(|v| v.to_le_bytes()).collect();
    let languages = block("VarFileInfo", 1, 0, &[], &[block("Translation", 0, 4, &language, &[])]);
    block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &[strings, languages])
}

/// A block of the version: its size, the size of its value, its kind (1 is text), its name, its value and the blocks in
/// it. The value and each block begin at a multiple of four bytes. The size of a text counts characters.
fn block(name: &str, kind: u16, size: usize, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend((size as u16).to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(wide(name));
    for part in std::iter::once(value).chain(inner.iter().map(|b| b.as_slice())).filter(|p| !p.is_empty()) {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(part);
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

/// A text as UTF-16 with a zero at its end.
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()
}

/// One resource with numbers for its type and its name.
fn entry(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // the size of this header
    out.extend([0xffffu16, kind, 0xffff, name].iter().flat_map(|w| w.to_le_bytes()));
    out.extend(0u32.to_le_bytes()); // data version
    out.extend((if kind == 0 { 0u16 } else { 0x1010 }).to_le_bytes()); // movable, discardable
    out.extend((if kind == 0 { 0u16 } else { 0x0409 }).to_le_bytes()); // language
    out.extend([0u8; 8]); // version and characteristics
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}
