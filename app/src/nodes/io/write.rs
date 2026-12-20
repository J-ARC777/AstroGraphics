//! Where the result goes.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WRITE",
    group: "BUFFER / IO",
    about: "Saves its input as TIFF, FITS, PNG or JPG in a folder when you press EXPORT. It never writes over a file.",
    words: "save export output file",
    class: Class::Buffer,
    inputs: &[Ty::Image],
    output: None,
    params: &[param("folder", ParamKind::Folder), param("name", ParamKind::Name), choice("depth", DEPTHS)],
    work: Work::Write,
    old: Some((2, old)),
    ..OP
};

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
