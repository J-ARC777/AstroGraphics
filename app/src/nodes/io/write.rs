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
            The bit depth is that of the source, as far as the format can hold it; BIT DEPTH before this node changes it. \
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
        choice("format", FORMATS),
        choice("compress", COMPRESSIONS),
        float("quality", 1.0, 100.0, 95.0, 0),
        choice("alpha", &["Drop", "Keep"]),
        choice("profile", PROFILES),
        choice("metadata", METADATA),
    ],
    work: Work::Write,
    offers: Some(offers),
    settle: Some(settle),
    old: Some((11, old)),
    ..OP
};

/// What makes sense for the format.
fn offers(n: &Node, param: usize, option: Option<usize>) -> bool {
    let format = n.format();
    match (param, option) {
        (3, None) => format == Format::Tiff,
        (4, None) => format == Format::Jpg,
        (5, None) => format == Format::Png,
        (6, None) => format != Format::Fits,
        _ => true,
    }
}

/// Which of the formats a file with this name has.
fn by_name(name: &str) -> Option<usize> {
    let format = Format::of(std::path::Path::new(name.trim()))?;
    Format::ALL.iter().position(|f| *f == format)
}

/// An ending in a new name chooses the format.
fn settle(n: &mut Node, changed: usize) {
    let format = match (changed, &n.params[changed]) {
        (0, Value::Path(p)) => by_name(&p.to_string_lossy()),
        (1, Value::Expr(s)) => by_name(s),
        _ => None,
    };
    if let Some(i) = format {
        n.params[2] = Value::Choice(i);
    }
}

fn old(p: Vec<String>) -> Vec<String> {
    let mut p = if p.len() == 2 { one_path(p) } else { p };
    // Until version 11 the ending of the name chose the format, unless a node said otherwise.
    if p.len() >= 3 && p.get(3).is_none_or(|f| f.to_lowercase().replace('_', " ") == "by name") {
        let of = |s: &String| by_name(s.trim_matches('"'));
        let format = FORMATS[of(&p[0]).or(of(&p[1])).unwrap_or(0)].to_lowercase();
        if p.len() == 3 {
            p.push(format);
        } else {
            p[3] = format;
        }
    }
    // Until then it had a depth of its own, too.
    if p.len() > 2 {
        p.remove(2);
    }
    p
}

/// Until version 2 there was one path for the folder and the name.
fn one_path(p: Vec<String>) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Doc, Edit, History, target};

    #[test]
    fn older_projects_keep_the_format_of_their_names() {
        let text = |p: &[&str]| old(p.iter().map(|s| s.to_string()).collect());
        assert_eq!(text(&["\"out\"", "\"m42.png\"", "16"])[2], "png");
        assert_eq!(text(&["\"out\"", "\"m42\"", "16"])[2], "tiff");
        assert_eq!(text(&["\"out/a.fits\"", "16"])[2], "fits");
        assert_eq!(text(&["\"out/a.jpg\"", "\"\"", "16"])[2], "jpg", "a whole path in place of the folder");
        let new = text(&["\"out\"", "\"m42.jpg\"", "16", "by name", "lzw", "80"]);
        assert_eq!((&new[2][..], &new[3][..], new.len()), ("jpg", "lzw", 5));
        assert_eq!(text(&["\"out\"", "\"m42.jpg\"", "16", "png"])[2], "png");
    }

    #[test]
    fn it_is_tiff_until_a_name_or_the_user_says_otherwise() {
        let (mut d, mut h) = (Doc::starter(), History::default());
        let mut set = |param, value| {
            h.run(&mut d, Edit::Set { id: 5, param, value }).unwrap();
            target(&d, 5).map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        };
        set(0, Value::Path(std::env::temp_dir()));
        let name = |s: &str| Value::Expr(s.into());
        assert_eq!(set(1, name("a")).unwrap(), "a.tif");
        assert_eq!(set(1, name("a.tiff")).unwrap(), "a.tiff");
        assert_eq!(set(1, name("a.png")).unwrap(), "a.png");
        assert_eq!(set(2, Value::Choice(3)).unwrap(), "a.jpg");
        assert_eq!(set(1, name("b.2")).unwrap(), "b.2.jpg", "the format stays");
    }
}
