//! Which files make a sequence, and in what order.
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::application::graph::doc::{Kind, Node, Value};
use crate::application::io::image_io::is_image;

/// The folder of a sequence, and what the names in it must have.
pub type Roll = (PathBuf, String);

/// `None` for other nodes, and as long as no image is chosen.
pub fn roll(n: &Node) -> Option<Roll> {
    let only = match n.params.get(2) {
        Some(Value::Expr(s)) if n.kind == Kind::Sequence => s.clone(),
        _ => return None,
    };
    let folder = n.path().parent()?; // an empty path has none
    Some((folder.to_path_buf(), only))
}

/// Whether a file belongs to the sequence: every word of `only` is in its name.
pub fn fits(only: &str, file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    only.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

/// The images of a sequence as they are on the disk now.
pub fn files((folder, only): &Roll) -> Vec<PathBuf> {
    let mut all = images(folder);
    all.retain(|p| fits(only, p));
    all
}

/// The images in a folder, in the order that people count: 2 before 10.
pub fn images(folder: &Path) -> Vec<PathBuf> {
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let read = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = read.map(|e| e.path()).filter(|p| is_image(p)).collect();
    all.sort_by_cached_key(|p| Counted(p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()));
    all
}

/// A name whose numbers sort by their value.
#[derive(PartialEq, Eq)]
struct Counted(String);

impl Ord for Counted {
    fn cmp(&self, other: &Self) -> Ordering {
        let (mut a, mut b) = (self.0.as_str(), other.0.as_str());
        // The digits at the start without zeros before them, and what follows.
        let number = |s: &str| {
            let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let digits = s[..end].trim_start_matches('0').to_owned();
            (end, digits)
        };
        while let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) {
            let (order, skip) = if x.is_ascii_digit() && y.is_ascii_digit() {
                let ((i, m), (j, n)) = (number(a), number(b));
                (m.len().cmp(&n.len()).then_with(|| m.cmp(&n)), (i, j))
            } else {
                (x.cmp(&y), (x.len_utf8(), y.len_utf8()))
            };
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[skip.0..], &b[skip.1..]);
        }
        a.len().cmp(&b.len()).then_with(|| self.0.cmp(&other.0)) // 01 and 1 are not the same name
    }
}

impl PartialOrd for Counted {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The path of image `number` of `count`, when all of them would have the same name.
pub fn numbered(path: &Path, number: usize, count: usize) -> PathBuf {
    let digits = count.to_string().len().max(3);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let end = path.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    path.with_file_name(format!("{stem}_{number:0digits$}{end}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_people_count() {
        let mut v: Vec<_> = ["l_10.tif", "l_2.tif", "l_1.tif", "dark.tif", "l_002.tif", "l_2b.tif", "l_9.tif"]
            .map(|s| Counted(s.into()))
            .into();
        v.sort();
        let names: Vec<_> = v.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["dark.tif", "l_1.tif", "l_002.tif", "l_2.tif", "l_2b.tif", "l_9.tif", "l_10.tif"]);
    }

    #[test]
    fn every_word_must_be_in_the_name() {
        let file = Path::new("D:/x/M42_Ha_001.fits");
        assert!(["", "ha", "HA m42", " .fits "].iter().all(|o| fits(o, file)));
        assert!(!fits("ha oiii", file) && !fits("x", Path::new("D:/x/a.tif")), "only the name counts");
    }

    #[test]
    fn numbers_have_room() {
        assert_eq!(numbered(Path::new("out/m42.tif"), 7, 24), Path::new("out/m42_007.tif"));
        assert_eq!(numbered(Path::new("m42.tif"), 7, 12000), Path::new("m42_00007.tif"));
    }
}
