//! Puts the logo into the program file, so that Explorer shows it. The icon file becomes a resource file, which the
//! linker takes as it is: nothing else needs to be installed.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    if !windows || std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env != "msvc") {
        return;
    }
    let ico = std::fs::read("assets/logo.ico").expect("assets/logo.ico is missing");
    let res = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("logo.res");
    std::fs::write(&res, resources(&ico)).unwrap();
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
