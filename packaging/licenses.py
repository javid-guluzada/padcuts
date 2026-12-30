"""Writes down the licences of all libraries that are in the program: licenses.py TARGET FILE"""
import json, pathlib, subprocess, sys

def cargo(*words): return subprocess.run(["cargo", *words, "--locked"], stdout=subprocess.PIPE, check=True).stdout.decode()
packages = {(p["name"], p["version"]): p for p in json.loads(cargo("metadata", "--format-version=1"))["packages"]}
used = {(line.split()[0], line.split()[1][1:]) for line in cargo("tree", "--workspace", "--edges=normal,no-proc-macro", "--prefix=none", "--target", sys.argv[1]).splitlines() if line}

texts = {}  # who has which text
for package in (packages[u] for u in sorted(used)):
    if package["source"] is None: continue  # our own
    folder = pathlib.Path(package["manifest_path"]).parent
    files = sorted(f for pattern in ("LICEN[SC]E*", "COPYING*", "NOTICE*", "UNLICENSE*", "LICENSES/*") for f in folder.glob(pattern) if f.is_file())
    gpl, mit = ([f for f in files if name in f.name.upper()] for name in ("GPL-3.0-ONLY", "MIT"))
    if " OR " in (package["license"] or ""): files = gpl or mit or files  # we may choose
    text = "\n\n".join(f.read_text("utf-8", "replace").strip() for f in files) or "By " + (", ".join(package["authors"]) or package["repository"] or "its authors") + ". The text is not in the library."
    texts.setdefault(text, []).append(f"{package['name']} {package['version']} ({package['license']})")

out = ["PadCuts is made with Rust (https://rust-lang.org, MIT OR Apache-2.0) and these libraries.\nEach list of names is followed by the licence of those libraries."]
for text, names in sorted(texts.items(), key=lambda t: t[1][0].lower()): out.append("=" * 80 + "\n" + "\n".join(names) + "\n" + "-" * 80 + "\n" + text)
pathlib.Path(sys.argv[2]).write_text("\n\n".join(out) + "\n", "utf-8")
