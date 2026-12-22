//! Where the result goes.
use crate::application::io::{
    color::PROFILES,
    image_io::{COMPRESSIONS, FORMATS, Format},
    meta::METADATA,
};
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WRITE",
    group: "BUFFER / IO",
    about: "Saves its input as TIFF, FITS, PNG or JPG in a folder when you press EXPORT. It never writes over a file. \
            The options are those of the format. Profile turns the colors into those of sRGB, Display P3 or Adobe RGB, \
            and puts the profile into the file; Linear sRGB marks data that was not stretched. Metadata comes from \
            the image that this one was made from.",
    words: "save export output file jpeg quality compression lzw deflate alpha icc color profile exif metadata",
    class: Class::Buffer,
    inputs: &[Ty::Image],
    output: None,
    params: &[
        param("folder", ParamKind::Folder),
        param("name", ParamKind::Name),
        choice("depth", DEPTHS),
        choice("format", FORMATS),
        choice("compress", COMPRESSIONS),
        float("quality", 1.0, 100.0, 95.0, 0),
        choice("alpha", &["Drop", "Keep"]),
        choice("profile", PROFILES),
        choice("metadata", METADATA),
    ],
    work: Work::Write,
    offers: Some(offers),
    old: Some((2, old)),
    ..OP
};

/// What makes sense for the format.
fn offers(n: &Node, param: usize, option: Option<usize>) -> bool {
    let name = if let Value::Expr(s) = &n.params[1] { s.trim() } else { "" };
    let format = n.format(std::path::Path::new(name));
    match (param, option) {
        (2, None) => format != Format::Jpg,
        // The first is that of the source.
        (2, Some(i)) => i == 0 || format.holds(DEPTHS[i]) == DEPTHS[i],
        (4, None) => format == Format::Tiff,
        (5, None) => format == Format::Jpg,
        (6, None) => format == Format::Png,
        (7, None) => format != Format::Fits,
        _ => true,
    }
}

/// Until version 2 there was one path for the folder and the name.
fn old(p: Vec<String>) -> Vec<String> {
    let [file, depth] = &p[..] else { return p };
    let path = std::path::Path::new(file.trim_matches('"'));
    let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let folder = match path.parent() {
        Some(f) if f.as_os_str().is_empty() => ".".into(), // next to the project
        Some(f) => f.display().to_string(),
        None => String::new(),
    };
    vec![format!("\"{folder}\""), format!("\"{name}\""), depth.clone()]
}
