//! The HTML pages in `docs`: an index, a page for each group and one for each node, linked to each other. They are
//! made from the node definitions, and a test fails when they fall behind them.
use crate::application::graph::doc::Kind;
use std::path::PathBuf;

/// The `docs` folder: next to the program, or in the source folder while it is being built.
pub fn folder() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("docs")));
    beside
        .filter(|d| d.join("index.html").is_file())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs"))
}

/// The page of a node, as a file.
pub fn node_page(kind: Kind) -> PathBuf {
    folder().join("nodes").join(format!("{}.html", kind.id()))
}

/// Opens a page in the browser that the system uses for HTML files.
pub fn open(page: &std::path::Path) -> Result<(), String> {
    if !page.is_file() {
        return Err(format!("{} is missing", page.display()));
    }
    // explorer opens a file with its program, and needs no console window.
    std::process::Command::new("explorer.exe").arg(page).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod write {
    use crate::application::graph::doc::{KINDS, Kind};
    use crate::application::help::{inputs, listed, output, values};
    use crate::application::spec::GROUPS;

    /// Text made safe for HTML.
    pub fn esc(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    /// The file name of a group's page, in `nodes`.
    pub fn group_page(group: &str) -> String {
        format!("group-{}.html", group.to_lowercase().replace(" / ", "-").replace(' ', "-"))
    }

    /// Text with each node name in capitals made a link to its page, except the node's own.
    pub fn linked(text: &str, own: Option<Kind>, prefix: &str) -> String {
        let mut names: Vec<(String, Kind)> = KINDS.iter().map(|k| (k.spec().name.to_string(), *k)).collect();
        names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        let chars: Vec<char> = text.chars().collect();
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
        let (mut out, mut i) = (String::new(), 0);
        while i < chars.len() {
            let before = if i == 0 { None } else { chars.get(i - 1) };
            let hit = (!word(before))
                .then(|| {
                    names.iter().find(|(n, _)| {
                        let n: Vec<char> = n.chars().collect();
                        chars[i..].starts_with(&n) && !word(chars.get(i + n.len()))
                    })
                })
                .flatten();
            match hit {
                Some((n, k)) if Some(*k) != own && n.len() > 2 => {
                    out += &format!("<a href=\"{prefix}{}.html\">{}</a>", k.id(), esc(n));
                    i += n.chars().count();
                }
                _ => {
                    out += &esc(&chars[i].to_string());
                    i += 1;
                }
            }
        }
        out
    }

    fn head(title: &str, root: &str) -> String {
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{} · AstroGraphics</title>\n<link rel=\"stylesheet\" href=\"{root}style.css\">\n</head>\n<body>\n",
            esc(title)
        )
    }

    const FOOT: &str = "</body>\n</html>\n";

    fn kinds_of(group: &str) -> Vec<Kind> {
        KINDS.iter().copied().filter(|k| k.spec().group == group).collect()
    }

    /// The first sentence of a node's text.
    fn first(about: &str) -> &str {
        about.find(". ").map_or(about, |i| &about[..=i])
    }

    fn node(kind: Kind) -> String {
        let s = kind.spec();
        let group = kinds_of(s.group);
        let at = group.iter().position(|k| *k == kind).unwrap_or(0);
        let mut out = head(s.name, "../");
        out += &format!(
            "<nav><a href=\"../index.html\">All nodes</a> / <a href=\"{}\">{}</a></nav>\n",
            group_page(s.group),
            esc(s.group)
        );
        out += &format!("<h1>{}</h1>\n<p>{}</p>\n<dl>\n", esc(s.name), linked(s.about, Some(kind), ""));
        let mut row = |name: &str, value: String| out += &format!("<dt>{name}</dt><dd>{value}</dd>\n");
        row("Console name", format!("<code>{}</code>", kind.id()));
        row("In", linked(&inputs(kind), Some(kind), ""));
        row("Out", linked(&output(kind), Some(kind), ""));
        if s.only_color {
            row("Colors", "Works on colors: a mono image goes through unchanged.".into());
        }
        if s.rows {
            row("Rows", "The parameters repeat for every row; ADD ROW adds one.".into());
        }
        if !s.words.is_empty() {
            row("Search words", esc(s.words));
        }
        out += "</dl>\n";
        if !s.params.is_empty() {
            out += "<table>\n<tr><th>Parameter</th><th>Values</th></tr>\n";
            for (name, p) in listed(s.params) {
                let tip = if p.tip.is_empty() { String::new() } else { format!("<br>{}", esc(p.tip)) };
                out += &format!("<tr><td><code>{}</code></td><td>{}{tip}</td></tr>\n", esc(&name), esc(&values(p)));
            }
            out += "</table>\n";
        }
        out += "<nav class=\"steps\">";
        if at > 0 {
            let k = group[at - 1];
            out += &format!("<a href=\"{}.html\">← {}</a>", k.id(), esc(k.spec().name));
        }
        if let Some(k) = group.get(at + 1) {
            out += &format!("<a class=\"next\" href=\"{}.html\">{} →</a>", k.id(), esc(k.spec().name));
        }
        out += "</nav>\n";
        out + FOOT
    }

    fn group(g: &str) -> String {
        let mut out = head(g, "../");
        out +=
            &format!("<nav><a href=\"../index.html\">All nodes</a></nav>\n<h1>{}</h1>\n<ul class=\"nodes\">\n", esc(g));
        for k in kinds_of(g) {
            let s = k.spec();
            out += &format!(
                "<li><a href=\"{}.html\">{}</a> <span>{}</span></li>\n",
                k.id(),
                esc(s.name),
                linked(first(s.about), Some(k), "")
            );
        }
        out + "</ul>\n" + FOOT
    }

    fn index() -> String {
        let mut out = head("Nodes", "");
        out += "<h1>AstroGraphics</h1>\n<p>Every node, by group. These pages are made from the node definitions in \
                <code>src/nodes</code>; a test fails when they fall behind them, and <code>cargo test --release \
                --target-dir target/check write_docs -- --ignored</code> writes them again.</p>\n<p><a \
                href=\"guide.html\">Using AstroGraphics</a> · <a href=\"cli.html\">Console commands</a> · <a href=\"develop.html\">Making your own nodes</a> · <a href=\"licenses.html\">Licenses</a></p>\n<input \
                id=\"find\" type=\"search\" placeholder=\"Find a node\" hidden>\n";
        for g in GROUPS {
            let kinds = kinds_of(g);
            if kinds.is_empty() {
                continue;
            }
            out += &format!(
                "<section>\n<h2><a href=\"nodes/{}\">{}</a></h2>\n<ul class=\"nodes\">\n",
                group_page(g),
                esc(g)
            );
            for k in kinds {
                let s = k.spec();
                out += &format!(
                    "<li data-words=\"{} {}\"><a href=\"nodes/{}.html\">{}</a> <span>{}</span></li>\n",
                    esc(&s.name.to_lowercase()),
                    esc(s.words),
                    k.id(),
                    esc(s.name),
                    esc(first(s.about))
                );
            }
            out += "</ul>\n</section>\n";
        }
        out += SCRIPT;
        out + FOOT
    }

    /// The search box shows only with scripts on; the page works without them.
    const SCRIPT: &str = "<script>\nconst find = document.getElementById('find');\nfind.hidden = false;\nfind.addEventListener('input', () => {\n  const q = find.value.toLowerCase().trim();\n  for (const li of document.querySelectorAll('li[data-words]')) {\n    li.hidden = q !== '' && !li.dataset.words.includes(q);\n  }\n  for (const s of document.querySelectorAll('section')) {\n    s.hidden = !s.querySelector('li:not([hidden])');\n  }\n});\n</script>\n";

    /// System fonts only: the pages load no font file.
    pub const CSS: &str = ":root { color-scheme: dark; }
body { background: #040506; color: #f1f1f1; margin: 0 auto; max-width: 960px; padding: 24px 32px 64px;
  font: 14px/1.55 ui-monospace, \"Cascadia Mono\", \"SF Mono\", Menlo, Consolas, \"Roboto Mono\", monospace; }
h1 { font-size: 22px; margin: 18px 0 8px; letter-spacing: 0.02em; }
h2 { font-size: 15px; margin: 28px 0 6px; letter-spacing: 0.04em; }
a { color: #5aa9ff; text-decoration: none; }
a:hover { text-decoration: underline; }
nav { color: #a6a6a6; font-size: 13px; }
nav.steps { display: flex; margin-top: 28px; border-top: 1px solid #383e47; padding-top: 10px; }
nav.steps .next { margin-left: auto; }
code { background: #08090b; border: 1px solid #383e47; border-radius: 3px; padding: 0 4px; }
pre { background: #08090b; border: 1px solid #383e47; padding: 8px 12px; overflow-x: auto; }
pre code { border: 0; padding: 0; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px 18px; margin: 16px 0; }
dt { color: #a6a6a6; }
dd { margin: 0; }
table { border-collapse: collapse; width: 100%; margin: 12px 0; }
th, td { text-align: left; vertical-align: top; padding: 5px 10px; border-bottom: 1px solid #383e47; }
th { color: #a6a6a6; font-weight: normal; }
ul.nodes { list-style: none; padding: 0; margin: 0; }
ul.nodes li { padding: 3px 0; }
ul.nodes span { color: #a6a6a6; }
input[type=search] { background: #08090b; color: #f1f1f1; border: 1px solid #58606b; border-radius: 3px;
  font: inherit; padding: 5px 8px; width: 320px; margin: 8px 0; }
";

    /// All generated files, as (path in `docs`, text).
    pub fn pages() -> Vec<(String, String)> {
        let mut out = vec![("index.html".to_string(), index()), ("style.css".into(), CSS.into())];
        for g in GROUPS {
            if !kinds_of(g).is_empty() {
                out.push((format!("nodes/{}", group_page(g)), group(g)));
            }
        }
        for k in KINDS {
            out.push((format!("nodes/{}.html", k.id()), node(k)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::write::*;
    use super::*;

    fn docs() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs")
    }

    #[test]
    #[ignore = "writes the pages in docs"]
    fn write_docs() {
        std::fs::create_dir_all(docs().join("nodes")).unwrap();
        for (name, text) in pages() {
            std::fs::write(docs().join(name), text).unwrap();
        }
    }

    #[test]
    fn the_node_pages_are_current() {
        let made = pages();
        for (name, text) in &made {
            let have = std::fs::read_to_string(docs().join(name)).unwrap_or_default().replace("\r\n", "\n");
            assert!(have == *text, "docs/{name} is behind the nodes; run the ignored test write_docs");
        }
        // No page is left over from a node that is gone.
        for e in std::fs::read_dir(docs().join("nodes")).unwrap() {
            let name = format!("nodes/{}", e.unwrap().file_name().to_string_lossy());
            assert!(made.iter().any(|(n, _)| *n == name), "docs/{name} belongs to no node");
        }
    }

    /// Every link of every page leads to a page that exists.
    #[test]
    fn every_link_leads_somewhere() {
        let mut all = pages();
        for extra in ["guide.html", "cli.html", "licenses.html", "develop.html"] {
            all.push((extra.into(), std::fs::read_to_string(docs().join(extra)).unwrap()));
        }
        for (name, text) in &all {
            let here = docs().join(name);
            for part in text.split("href=\"").skip(1) {
                let target = &part[..part.find('"').unwrap()];
                if target.starts_with("http") || target.starts_with('#') {
                    continue;
                }
                let file = here.parent().unwrap().join(target.split('#').next().unwrap());
                assert!(file.is_file(), "{name} links to {target}, which is missing");
            }
        }
    }

    #[test]
    fn names_become_links_but_not_their_own() {
        let text = linked("Like STAR DETECT, unlike SCNR & co.", Some(Kind::Scnr), "");
        assert_eq!(text, "Like <a href=\"star_detect.html\">STAR DETECT</a>, unlike SCNR &amp; co.");
        assert!(
            node_page(Kind::Exposure).ends_with("nodes/exposure.html")
                || node_page(Kind::Exposure).ends_with("nodes\\exposure.html")
        );
    }

    #[test]
    fn every_command_is_in_the_cli_page() {
        let page = std::fs::read_to_string(docs().join("cli.html")).unwrap();
        let words = crate::application::cli::commands();
        let missing: Vec<_> = words.iter().filter(|w| !page.contains(&format!("<code>{w}"))).collect();
        assert!(missing.is_empty(), "docs/cli.html does not have {missing:?}");
    }
}
