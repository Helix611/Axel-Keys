"""third_party.py: write THIRD-PARTY.txt, the licences of the libraries inside the program."""
import json, os, re, subprocess

target = "x86_64-pc-windows-msvc"
tree = subprocess.run(["cargo", "tree", "-p", "axelkeys", "-p", "axelkeys-setup", "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}"],
                      capture_output=True, text=True, check=True).stdout
used = {tuple(l.split()[:2]) for l in tree.splitlines() if l.strip()}
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], capture_output=True, check=True).stdout)
texts, names, missing = {}, [], []
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    if (p["name"], "v" + p["version"]) not in used or not p["source"]: continue
    names.append(f"{p['name']} {p['version']}: {p['license'] or 'see its text'}  {p['repository'] or ''}".rstrip())
    root = os.path.dirname(p["manifest_path"]); found = 0
    for f in sorted(os.listdir(root)):
        if re.match(r"(?i)(licen[sc]e|copying|copyright|notice|unlicense)", f) and os.path.isfile(os.path.join(root, f)):
            t = open(os.path.join(root, f), encoding="utf-8", errors="replace").read().strip().replace("\r\n", "\n")
            texts.setdefault(t, []).append(p["name"]); found = 1
    if not found: missing.append(p["name"])
line = "\n" + "=" * 80 + "\n"
fluent = """MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
sounds = "Key sounds (CC0, OpenGameArt.org): Keyboard Soundpack #1 by unicaegames, 87 Clickety Clips, Typewriter sounds by Cassie-OrbitGames, Pop sounds by EZduzziteh.\n\n"
icons = "Icons of the newer sections: Fluent UI System Icons 1.1, Copyright (c) 2020 Microsoft Corporation, MIT License, https://github.com/microsoft/fluentui-system-icons\n\n"
with open("THIRD-PARTY.txt", "w", encoding="utf-8", newline="\n") as o:
    o.write(sounds)
    o.write(icons)
    o.write("Axel Keys includes the libraries below. They belong to their authors and keep their own licences.\n\n"
            "The lists of word forms were compiled with the help of the Hunspell dictionaries ru_RU and en_US;\n"
            "the rights to those dictionaries belong to their authors.\n\n" + "\n".join(names) + "\n")
    for t, n in texts.items(): o.write(f"{line}{', '.join(sorted(set(n)))}\n\n{t}\n")
    o.write(f"{line}Fluent UI System Icons\n\n{fluent}\n")
print(len(names), "libraries,", len(texts), "texts; without a text file:", ", ".join(missing) or "none")
