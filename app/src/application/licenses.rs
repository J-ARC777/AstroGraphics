//! Checks on the licenses of what goes into the program. `tools/licenses.py` writes their texts into
//! `docs/licenses.html`.

/// Licenses that may go into the program: permissive ones, and the font's.
#[cfg(test)]
const ALLOWED: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Zlib",
    "ISC",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "CC0-1.0",
    "0BSD",
    "BSL-1.0",
    "OFL-1.1",
];

/// Whether a license expression such as `(MIT OR Apache-2.0) AND Unicode-3.0` can be met with allowed licenses
/// only. An OR needs one side, an AND both.
#[cfg(test)]
pub fn allowed(expression: &str) -> bool {
    let tokens: Vec<String> = expression
        .replace('/', " OR ")
        .replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    fn any(t: &[String], i: &mut usize) -> bool {
        let mut ok = all(t, i);
        while t.get(*i).is_some_and(|w| w == "OR") {
            *i += 1;
            ok |= all(t, i);
        }
        ok
    }
    fn all(t: &[String], i: &mut usize) -> bool {
        let mut ok = one(t, i);
        while t.get(*i).is_some_and(|w| w == "AND") {
            *i += 1;
            ok &= one(t, i);
        }
        ok
    }
    fn one(t: &[String], i: &mut usize) -> bool {
        let Some(w) = t.get(*i) else { return false };
        *i += 1;
        if w == "(" {
            let ok = any(t, i);
            *i += 1; // the closing bracket
            return ok;
        }
        ALLOWED.contains(&w.as_str())
    }
    let mut i = 0;
    let ok = any(&tokens, &mut i);
    ok && i == tokens.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_are_read_right() {
        assert!(allowed("MIT OR Apache-2.0"));
        assert!(allowed("MIT/Apache-2.0"));
        assert!(allowed("(MIT OR Apache-2.0) AND Unicode-3.0"));
        assert!(allowed("Apache-2.0 OR GPL-2.0-only"), "a choice of a permissive side is fine");
        assert!(!allowed("GPL-3.0-only"));
        assert!(!allowed("MIT AND GPL-2.0-or-later"));
        assert!(!allowed("(MIT OR GPL-2.0-only) AND LGPL-2.1-only"));
        assert!(!allowed(""));
    }

    /// Every crate that goes into the program has an allowed license, and the licenses page has its texts.
    #[test]
    fn every_crate_is_listed_and_allowed() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let dir = env!("CARGO_MANIFEST_DIR");
        let args = ["tree", "-e", "normal", "--target", "x86_64-pc-windows-msvc", "--prefix", "none", "-f", "{p}|{l}"];
        let out = std::process::Command::new(cargo).args(args).arg("--offline").current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let page = std::fs::read_to_string(std::path::Path::new(dir).join("docs").join("licenses.html")).unwrap();
        let mut seen = 0;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some((p, license)) = line.split_once('|') else { continue };
            let mut parts = p.split_whitespace();
            let (name, version) = (parts.next().unwrap(), parts.next().unwrap().trim_start_matches('v'));
            if name == "astrographics" {
                continue;
            }
            let license = license.replace("(*)", "");
            assert!(
                allowed(license.trim()),
                "{name} {version} has the license \"{}\", which is not allowed",
                license.trim()
            );
            let anchor = format!("id=\"{}-{}\"", name, version).replace('.', "-");
            assert!(
                page.contains(&anchor),
                "{name} {version} is not in docs/licenses.html: run python tools/licenses.py"
            );
            seen += 1;
        }
        assert!(seen > 50, "cargo tree listed only {seen} crates");
    }
}
