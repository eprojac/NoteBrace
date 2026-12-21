#!/usr/bin/env python3
"""The licences of all the code of others that is compiled into NoteBrace. Run it in the repository.

packaging/licences.py TARGET    prints the texts for a target such as aarch64-apple-darwin, equal ones once;
                                wasm32-unknown-unknown is the editor for web pages
packaging/licences.py --list    writes the list of packages in THIRD-PARTY.md anew
packaging/licences.py --check   fails when that list is out of date
"""

import json
import re
import subprocess
import sys
from pathlib import Path

APPS = {"notebrace", "notebrace-cli"}
# The editor for web pages is a program of its own, with other packages.
WEB = "wasm32-unknown-unknown"
WEB_APPS = {"notebrace-web"}
NAMES = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense)", re.IGNORECASE)
# What has such a name and is no licence text, and where the texts are not about what is built.
CODE = {".rs", ".toml", ".py"}
SYSTEMS = {"macOS": "aarch64-apple-darwin", "Linux": "x86_64-unknown-linux-gnu", "Windows": "x86_64-pc-windows-gnu", "the web": WEB}
START, END = "<!-- packages -->", "<!-- end of packages -->"
NOT_BUILT = {"tests", "benches", "examples", "assets", "docs", "target"}
# The licence files of packages that come without one, from their repositories: see its README.md.
KEPT = Path(__file__).resolve().parent / "licence-texts"


def top(folder: Path):
    """The licence files of a crate. One from a bigger repository may have them further up."""
    for at in [folder, *list(folder.parents)[:3]]:
        found = sorted(p for p in at.iterdir() if p.is_file() and NAMES.match(p.name))
        if found:
            return found
        if (at / ".git").exists() or (at / "Cargo.lock").exists() and at != folder:
            break
    return []


def inner(folder: Path):
    """Licence files deeper in a crate: those of code it took over from others."""
    for path in sorted(folder.rglob("*")):
        *above, name = path.relative_to(folder).parts
        if above and NAMES.match(name) and path.suffix not in CODE and path.is_file() and not NOT_BUILT & set(above):
            yield path


def texts(folder: Path, licence: str):
    files = [*top(folder), *inner(folder)]
    if "OR GPL" in licence:  # self_cell: NoteBrace takes the other one
        files = [p for p in files if "GPL" not in p.name.upper()]
    return [p.read_text(encoding="utf-8", errors="replace").strip() for p in files]


def kept(package):
    """The licence files kept in KEPT for a package without one, by the repository it names."""
    found = re.match(r"https?://[^/]+/([^/]+)/([^/]+?)(?:\.git)?/?$", package["repository"] or "")
    folder = KEPT / found[1] / found[2] if found else None
    return sorted(p for p in folder.iterdir() if p.is_file()) if folder and folder.is_dir() else []


def compiled_in(data, target):
    """The packages the programs contain: what they depend on, without what only builds or tests them."""
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    apps = WEB_APPS if target == WEB else APPS
    todo = [i for i, p in packages.items() if p["name"] in apps]
    used = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            if dep["pkg"] not in used and any(k["kind"] is None for k in dep["dep_kinds"]):
                used.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((packages[i] for i in used if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))


def metadata(target: str):
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    return json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)


def print_texts(target: str):
    # Names of people need it, and Windows would take another encoding by itself.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    by_text, without = {}, []
    for package in compiled_in(metadata(target), target):
        licence = package["license"] or "see below"
        name = f"{package['name']} {package['version']} ({licence})"
        found = texts(Path(package["manifest_path"]).parent, licence)
        makers = ", ".join(package["authors"]) or "its contributors"
        if not found and kept(package):
            # The texts come from its repository, and some of them name nobody: the authors are the holders then.
            name = f"{name}, by {makers}, from {package['repository']}"
            found = [p.read_text(encoding="utf-8", errors="replace").strip() for p in kept(package)]
        if not found:
            without.append(f"{name}, by {makers}, {package['repository']}")
        for text in found:
            by_text.setdefault(re.sub(r"\s+", " ", text), (text, []))[1].append(name)

    print("NoteBrace contains the following software of others, under these licences.")
    print("A notice that belongs to a whole collection of libraries, such as craft-libs, also names parts")
    print("that NoteBrace does not contain.\n")
    for text, names in by_text.values():
        print("=" * 80, *names, "", text, "", sep="\n")
    if without:
        print("=" * 80, "These carry no licence text of their own. The texts are in LICENSE-MIT and LICENSE-APACHE", sep="\n")
        print("beside this file; that of BSL-1.0 is printed above, at error-code or xxhash-rust:", *without, sep="\n")


def with_list(page: str) -> str:
    """THIRD-PARTY.md with the packages of all systems between its two marks."""
    systems = {}
    for system, target in SYSTEMS.items():
        for package in compiled_in(metadata(target), target):
            if package["source"].startswith("registry+"):
                key = (package["name"], package["version"], (package["license"] or "").replace("/", " OR "))
                systems.setdefault(key, []).append(system)
    rows = ["| Package | Version | Licence | Part of the app for |", "|---|---|---|---|"]
    for (name, version, licence), on in sorted(systems.items()):
        rows.append(f"| [{name}](https://crates.io/crates/{name}/{version}) | {version} | {licence} | {'all' if len(on) == len(SYSTEMS) else ', '.join(on)} |")
    before, after = page.split(START)[0], page.split(END)[1]
    return before + START + "\n".join(["", "", *rows, "", ""]) + END + after


def main():
    if sys.argv[1] not in ("--list", "--check"):
        return print_texts(sys.argv[1])
    path = Path("THIRD-PARTY.md")
    old = path.read_text(encoding="utf-8")
    new = with_list(old)
    if sys.argv[1] == "--list":
        path.write_bytes(new.encode())
    elif old != new:
        sys.exit("THIRD-PARTY.md does not list the packages of Cargo.lock: run packaging/licences.py --list")
    else:
        missing = sorted({
            f"{package['name']} {package['version']}, {package['repository']}"
            for target in SYSTEMS.values()
            for package in compiled_in(metadata(target), target)
            if not texts(Path(package["manifest_path"]).parent, package["license"] or "") and not kept(package)
        })
        if missing:
            sys.exit("These packages have no licence text: put the files of their repositories into "
                     "packaging/licence-texts, as its README.md says.\n" + "\n".join(missing))


main()
