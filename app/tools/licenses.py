"""Writes docs/licenses.html: AstroGraphics' own license, Roboto Mono's, and the license texts and copyright lines
of every crate that goes into the program. Run from the app folder: python tools/licenses.py

It needs only the crates that cargo has already downloaded. The test `licenses::every_crate_is_listed_and_allowed`
fails when a crate is missing from the page or brings a license that is not allowed.
"""
import html, os, re, subprocess, sys

TARGET = "x86_64-pc-windows-msvc"
home = os.environ.get("CARGO_HOME") or os.path.expanduser("~/.cargo")
registry = os.path.join(home, "registry", "src")
e = html.escape

tree = subprocess.run(
    ["cargo", "tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}|{l}", "--offline"],
    capture_output=True, text=True, check=True).stdout
crates = {}
for line in tree.splitlines():
    if "|" not in line:
        continue
    p, lic = line.split("|", 1)
    parts = p.split()
    name, version = parts[0], parts[1].lstrip("v")
    if name == "astrographics":
        continue
    crates[(name, version)] = lic.replace("(*)", "").strip()

def folder(name, version):
    for idx in os.listdir(registry):
        d = os.path.join(registry, idx, f"{name}-{version}")
        if os.path.isdir(d):
            return d
    sys.exit(f"{name} {version} is not downloaded")

def authors(d):
    t = open(os.path.join(d, "Cargo.toml"), encoding="utf8").read()
    m = re.search(r"^authors\s*=\s*\[(.*?)\]", t, re.S | re.M)
    if not m:
        return []
    return [re.sub(r"\s*<[^>]*>", "", a) for a in re.findall(r'"([^"]*)"', m.group(1))]

FILES = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)
standard = {}
rows, texts = [], {}
for (name, version), lic in sorted(crates.items()):
    d = folder(name, version)
    files = sorted(f for f in os.listdir(d) if FILES.match(f) and os.path.isfile(os.path.join(d, f)))
    who = authors(d)
    found = []
    for f in files:
        t = open(os.path.join(d, f), encoding="utf8", errors="replace").read().strip().replace("\r\n", "\n")
        found.append((f, t))
        if f.lower().startswith("license-apache") and "Apache-2.0" not in standard:
            standard["Apache-2.0"] = t
    rows.append((name, version, lic, who, found))

def anchor(name, version):
    return f"{name}-{version}".replace(".", "-")

o = ['<!DOCTYPE html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n<meta name="viewport" content="width=device-width, initial-scale=1">\n<title>Licenses · AstroGraphics</title>\n<link rel="stylesheet" href="style.css">\n</head>\n<body>\n<nav><a href="index.html">All nodes</a></nav>',
     '<h1>Licenses</h1>',
     '<p>AstroGraphics is open source under the MIT license, below. It is built from the work of others: the Roboto Mono font and the Rust libraries listed here, each under its own license. Where a library offers a choice, AstroGraphics takes a permissive one: MIT, Apache-2.0, BSD, Zlib, ISC or Unicode-3.0. None of them is GPL.</p>',
     '<p>Made by <code>tools/licenses.py</code> from the libraries that go into the program; a test fails when one is missing here or brings a license that is not allowed.</p>',
     '<h2 id="astrographics">AstroGraphics</h2>',
     '<pre><code>' + e(open(os.path.join("..", "LICENSE"), encoding="utf8").read().strip()) + '</code></pre>',
     '<h2 id="starnet">StarNet++</h2>',
     '<p><strong>Supports StarNet++ CLI Integration:</strong> the STARNET node removes stars with StarNet++ (StarNet2), run as a separate command-line program. StarNet++ is not included: download and install it from its official site, <a href="https://starnetastro.com/">starnetastro.com</a>. Installed in its default folder it is found by itself; otherwise the first run asks for <code>starnet2.exe</code>, and Edit &gt; Preferences &gt; STARNET changes it later. See the <a href="nodes/starnet.html">STARNET</a> node.</p>',
     '<p>StarNet++ is made by Nikita Misiura. AstroGraphics is not affiliated with or endorsed by StarNet++ or its author. StarNet++ is used under its own license, which comes with it.</p>',
     '<h2 id="roboto-mono">Roboto Mono</h2>',
     '<p>The interface font, built into the program, under the SIL Open Font License 1.1:</p>',
     '<pre><code>' + e(open("assets/RobotoMono-OFL.txt", encoding="utf8").read().strip()) + '</code></pre>',
     f'<h2 id="libraries">Rust libraries</h2>\n<p>{len(rows)} libraries. Their license texts follow the table.</p>',
     '<table>', '<tr><th>Library</th><th>Version</th><th>License</th></tr>']
for name, version, lic, who, found in rows:
    o.append(f'<tr><td><a href="#{anchor(name, version)}">{e(name)}</a></td><td>{e(version)}</td><td>{e(lic)}</td></tr>')
o.append('</table>')
for name, version, lic, who, found in rows:
    o.append(f'<h3 id="{anchor(name, version)}">{e(name)} {e(version)}</h3>')
    o.append(f'<p>{e(lic)}' + (f' · by {e(", ".join(who))}' if who else '') + '</p>')
    if not found:
        o.append('<p>Its package holds no license file: the texts of its licenses are under <a href="#standard">Standard texts</a>, with the copyright of its authors above.</p>')
    for f, t in found:
        o.append(f'<details><summary>{e(f)}</summary><pre><code>{e(t)}</code></pre></details>')
o.append('<h2 id="standard">Standard texts</h2>')
o.append('<p>For the libraries whose packages hold no license file. MIT: copyright the authors named with each library.</p>')
mit = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
o.append('<details><summary>MIT</summary><pre><code>' + e(mit) + '</code></pre></details>')
o.append('<details><summary>Apache-2.0</summary><pre><code>' + e(standard["Apache-2.0"]) + '</code></pre></details>')
o.append('</body>\n</html>\n')
open("docs/licenses.html", "w", encoding="utf8", newline="\n").write("\n".join(o))
missing = [f"{n} {v}" for n, v, l, w, f in rows if not f]
print(len(rows), "libraries;", len(missing), "without a license file:", ", ".join(missing))
