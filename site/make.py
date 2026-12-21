#!/usr/bin/env python3
"""Makes the manual's web site.

    site/make.py [OUT] [--editor NPM]     OUT is site/out unless named

With --editor, the site carries NoteBrace itself for the live demo on the first page: NPM is the folder of
the npm package, packaging/web/npm, with the build of packaging/web/build.sh in its dist/. Without it, the
demo shows a picture and says that it is not in this build. The example the demo opens is site/demo.

It needs only Python 3.9 or newer. What the site says about settings, commands and keys comes from the files
the app is made from: crates/config/data/settings.jsonc and pages.jsonc, and site/data/app.json, which the
test crates/engine/tests/site.rs keeps in step with the engine. The guides are in site/pages, the pictures
in site/pictures. The search runs in the browser, with the word model of crates/meaning.

It fails when a link, a picture, a command or a setting that a page names does not exist, and when a code
listing is in a language it does not colour. It colours sh, js, html and json listings as the app does, in
the colours of crates/config/data/schemes.jsonc; ```text is for what is no code.
"""

import gzip
import html
import json
import pathlib
import re
import shutil
import sys

SITE = pathlib.Path(__file__).resolve().parent
REPO = SITE.parent
GITHUB = "https://github.com/eprojac/NoteBrace"
RELEASES = GITHUB + "/releases"

problems = []


def problem(text):
    problems.append(text)


def jsonc(text):
    """JSON with comments and commas before a closing bracket."""
    out, i, in_string = [], 0, False
    while i < len(text):
        c = text[i]
        if in_string:
            out.append(c)
            if c == "\\":
                out.append(text[i + 1])
                i += 2
                continue
            if c == '"':
                in_string = False
        elif c == '"':
            in_string = True
            out.append(c)
        elif text.startswith("//", i):
            while i < len(text) and text[i] != "\n":
                i += 1
            continue
        else:
            out.append(c)
        i += 1
    return json.loads(re.sub(r",(\s*[}\]])", r"\1", "".join(out)))


def comments_of_settings(text):
    """The comment above each setting in settings.jsonc, as one paragraph."""
    found, lines = {}, []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("//"):
            words = stripped[2:].strip()
            if words.startswith("---"):
                lines = []
            else:
                lines.append(words)
            continue
        named = re.match(r'"([a-z_]+)"\s*:', stripped)
        if named:
            found[named[1]] = " ".join(lines).strip()
            continue
        if not stripped:
            lines = []
    return found


APP = json.loads((SITE / "data/app.json").read_text())
PAGES = jsonc((REPO / "crates/config/data/pages.jsonc").read_text())
DEFAULTS_TEXT = (REPO / "crates/config/data/settings.jsonc").read_text()
DEFAULTS = jsonc(DEFAULTS_TEXT)
COMMENTS = comments_of_settings(DEFAULTS_TEXT)
COMMANDS = {c["id"]: c for c in APP["commands"]}
SETTING_PAGE = {r["setting"]: p for p in PAGES for g in p["groups"] for r in g["rows"] if "setting" in r}
SETTING_ROW = {r["setting"]: r for p in PAGES for g in p["groups"] for r in g["rows"] if "setting" in r}
SYSTEMS = ("mac", "windows", "linux")


def menu_items():
    """Every entry of the menus with its path: (path, item)."""
    out = []

    def walk(path, entries):
        for e in entries:
            if e == "-":
                continue
            if "entries" in e:
                walk(path + [e["label"]], e["entries"])
            else:
                out.append((path + [e["label"]], e))

    for m in APP["menus"]:
        walk([m["title"]], m["entries"])
    return out


MENU_ITEMS = menu_items()


def plain_label(label):
    return label.rstrip("…").strip()


def menu_place(command):
    for path, item in MENU_ITEMS:
        if item["command"] == command and item["args"] in ({}, None):
            return path
    return None


# ---------------------------------------------------------------- keys


def keys_html(keys):
    """Keys of the three systems, each shown when its system is chosen."""
    if not keys:
        return ""
    parts = []
    for system in SYSTEMS:
        key = keys.get(system)
        if key:
            parts.append(f'<kbd class="on-{system}">{html.escape(key)}</kbd>')
        else:
            parts.append(f'<span class="on-{system} none">no key</span>')
    return '<span class="keys">' + "".join(parts) + "</span>"


def keys_of_row(name):
    """The first keys of a row of the List of Keys of NoteBrace's own scheme, on each system."""
    scheme = next(s for s in APP["schemes"] if s["id"] == "notebrace")
    found = {}
    for system in SYSTEMS:
        for row in scheme["keys"][system]:
            if row["name"] == name and row["keys"]:
                found[system] = row["keys"][0]
    return found


def keys_of(command, args=None):
    args = args or {}
    for _, item in MENU_ITEMS:
        if item["command"] == command and item["args"] == args and item["keys"]:
            return item["keys"]
    if not args and command in COMMANDS:
        return COMMANDS[command]["keys"]
    return {}


# ---------------------------------------------------------------- Markdown


class Page:
    def __init__(self, path, title, description, tab, group, body="", source=None):
        self.path, self.title, self.description = path, title, description
        self.tab, self.group, self.body, self.source = tab, group, body, source
        self.toc = []
        self.sections = []

    @property
    def root(self):
        return "../" * self.path.count("/")


def slug(text):
    text = re.sub(r"<[^>]+>", "", text)
    text = re.sub(r"[^\w\s-]", "", text.lower())
    return re.sub(r"[\s_]+", "-", text).strip("-")


ICONS = {
    "book": '<path d="M4 5a2 2 0 0 1 2-2h12v16H6a2 2 0 0 0-2 2z"/><path d="M4 19V5"/>',
    "download": '<path d="M12 3v12"/><path d="m7 10 5 5 5-5"/><path d="M5 21h14"/>',
    "window": '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18"/><path d="M9 9v11"/>',
    "go": '<circle cx="12" cy="12" r="9"/><path d="m10 8 4 4-4 4"/>',
    "carets": '<path d="M7 4v16"/><path d="M12 4v16"/><path d="M17 4v16"/>',
    "find": '<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>',
    "braces": '<path d="M8 4c-2 0-3 1-3 3v2c0 1.5-1 3-2 3 1 0 2 1.5 2 3v2c0 2 1 3 3 3"/><path d="M16 4c2 0 3 1 3 3v2c0 1.5 1 3 2 3-1 0-2 1.5-2 3v2c0 2-1 3-3 3"/>',
    "type": '<path d="M4 7V5h16v2"/><path d="M12 5v14"/><path d="M9 19h6"/>',
    "big": '<path d="M4 4h16v16H4z"/><path d="M4 9h16"/><path d="M4 14h16"/><path d="M9 4v16"/>',
    "bytes": '<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M8 9h2v6H8z"/><path d="M14 9h2v6h-2z"/>',
    "file": '<path d="M14 3H6v18h12V7z"/><path d="M14 3v4h4"/>',
    "open": '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
    "git": '<circle cx="6" cy="6" r="2"/><circle cx="6" cy="18" r="2"/><circle cx="18" cy="9" r="2"/><path d="M6 8v8"/><path d="M18 11c0 4-6 3-11 6"/>',
    "lock": '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
    "panes": '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M12 4v16"/>',
    "build": '<path d="m14 6 4 4"/><path d="M4 20 16 8l-4-4L4 12z"/>',
    "terminal": '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="m7 9 3 3-3 3"/><path d="M13 15h4"/>',
    "keys": '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
    "settings": '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/>',
    "list": '<path d="M8 6h13M8 12h13M8 18h13"/><path d="M3 6h.01M3 12h.01M3 18h.01"/>',
    "heart": '<path d="M12 21s-7-4.5-9-9a5 5 0 0 1 9-3 5 5 0 0 1 9 3c-2 4.5-9 9-9 9z"/>',
    "github": '<path d="M9 19c-4 1.5-4-2-6-2m12 4v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12 12 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21"/>',
    "moon": '<path d="M20 14A8 8 0 0 1 10 4a8 8 0 1 0 10 10z"/>',
    "sun": '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
    "system": '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
    "menu": '<path d="M4 6h16M4 12h16M4 18h16"/>',
    "note": '<circle cx="12" cy="12" r="9"/><path d="M12 8h.01M11 12h1v4h1"/>',
    "tip": '<path d="M9 18h6M10 21h4"/><path d="M12 3a6 6 0 0 0-4 10.5c.7.7 1 1.5 1 2.5h6c0-1 .3-1.8 1-2.5A6 6 0 0 0 12 3z"/>',
    "warning": '<path d="M12 3 2 20h20z"/><path d="M12 10v4M12 17h.01"/>',
    "copy": '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
    "arrow": '<path d="M5 12h14M13 6l6 6-6 6"/>',
    "back": '<path d="M19 12H5M11 18l-6-6 6-6"/>',
    "meaning": '<path d="M12 3v3M12 18v3M3 12h3M18 12h3"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1.5"/>',
    "globe": '<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3a14 14 0 0 1 0 18a14 14 0 0 1 0-18"/>',
    "full": '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
}


def icon(name, size=18):
    return (f'<svg class="icon" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" '
            f'stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{ICONS[name]}</svg>')


# Code listings are coloured when the site is built, as the app colours code, with the colours of the schemes
# it starts with: Clay Light, and Clay Dark in dark mode.
SCHEMES = {s["id"]: s["colors"] for s in jsonc((REPO / "crates/config/data/schemes.jsonc").read_text())}
TOKENS = ("comment", "string", "keyword", "func", "type", "number", "tag")


def listing_colours():
    """The CSS for coloured listings: each kind of word in the colour the two schemes give it."""
    rules = []
    for selector, scheme in ((":root", "clay-light"), ('[data-theme="dark"]', "clay-dark")):
        rules.append(f"{selector} {{ " + " ".join(f"--t-{t}: {SCHEMES[scheme][t]};" for t in TOKENS) + " }")
    rules += [f"pre .t-{t} {{ color: var(--t-{t}); }}" for t in TOKENS]
    return ("\n/* Code listings, in the colours of Clay Light and Clay Dark: made by make.py from "
            "crates/config/data/schemes.jsonc. */\n" + "\n".join(rules) + "\n")


def pieces(text, pattern, kind_of):
    """`text` as (kind, part): what `pattern` matches, of the kind `kind_of` says, and the plain text between."""
    at = 0
    for found in pattern.finditer(text):
        if found.start() > at:
            yield None, text[at:found.start()]
        yield from kind_of(found)
        at = found.end()
    if at < len(text):
        yield None, text[at:]


JS = re.compile(r"""(?P<comment>//[^\n]*|/\*.*?\*/)
  | (?P<string>"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)
  | (?P<number>\b\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?\b)
  | (?P<word>[A-Za-z_$][\w$]*)(?P<call>(?=\s*\())?""", re.S | re.X)
JS_KEYWORDS = set("""async await break case catch class const continue default delete do else export extends finally for
  from function if import in instanceof let new of return static super switch this throw try typeof var void while yield""".split())
JS_CONSTANTS = {"true", "false", "null", "undefined", "NaN", "Infinity"}


def js(text):
    def kind_of(found):
        word = found["word"]
        if word is None:
            kind = found.lastgroup
        elif word in JS_KEYWORDS:
            kind = "keyword"
        elif word in JS_CONSTANTS:
            kind = "number"
        elif found["call"] is not None:
            kind = "func"
        else:
            kind = "type" if word[0].isupper() else None
        yield kind, found[0]
    return pieces(text, JS, kind_of)


JSON = re.compile(r"""(?P<string>"(?:\\.|[^"\\\n])*")(?P<key>(?=\s*:))?|(?P<number>-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|true|false|null)""")


def json_listing(text):
    return pieces(text, JSON, lambda found: [("tag" if found["key"] is not None else found.lastgroup if found["number"] else "string", found[0])])


HTML = re.compile(r"(?P<comment><!--.*?-->)|(?P<doctype><![^>]*>)|(?P<open></?)(?P<name>[\w-]+)(?P<attrs>[^>]*?)(?P<close>/?>)", re.S)
ATTRIBUTE = re.compile(r"""(?P<name>[^\s=/>"']+)(?:(?P<equals>\s*=\s*)(?P<value>"[^"]*"|'[^']*'|[^\s>]+))?""")


def html_listing(text):
    def kind_of(found):
        if found["name"] is None:
            yield ("keyword" if found["doctype"] else "comment"), found[0]
            return
        yield "tag", found["open"] + found["name"]
        for part in pieces(found["attrs"], ATTRIBUTE, lambda a: [("type", a["name"]), (None, a["equals"] or ""), ("string", a["value"] or "")]):
            yield part
        yield "tag", found["close"]
    return pieces(text, HTML, kind_of)


SH = re.compile(r"""(?P<comment>(?<![^\s;|&(])\#[^\n]*)
  | (?P<string>'[^']*'|"(?:\\.|[^"\\])*")
  | (?P<variable>\$\{?\w+\}?)
  | (?P<operator>&&|\|\||\$\(|[|;&()])
  | (?P<word>[^\s'"|;&()$\#][^\s'"|;&()$]*)""", re.X)
SH_KEYWORDS = set("if then else elif fi for while until do done case esac in function export local return".split())
# Words after which the next word is a command again.
SH_LEADERS = {"sudo", "env", "exec", "time", "xargs", "then", "do", "else", "export"}


def shell(text):
    out = []
    command = True
    for number, line in enumerate(text.split("\n")):
        if number:
            out.append((None, "\n"))
        for kind, part in pieces(line, SH, lambda found: [(found.lastgroup, found[0])]):
            if kind == "operator":
                command = True
                out.append((None, part))
            elif kind == "variable":
                out.append(("tag", part))
            elif kind != "word":
                out.append((kind, part))
            elif command and re.match(r"^\w+=", part):
                name, rest = part.split("=", 1)
                out += [("tag", name), (None, "=" + rest)]
            elif command:
                out.append(("keyword" if part in SH_KEYWORDS else "func", part))
                command = part in SH_LEADERS
            else:
                out.append(("type" if part.startswith("-") else None, part))
        # A line that ends in a backslash goes on; any other ends the command.
        command = command or not line.rstrip().endswith("\\")
    return out


LISTINGS = {"js": js, "javascript": js, "ts": js, "typescript": js, "json": json_listing, "html": html_listing,
            "xml": html_listing, "sh": shell, "bash": shell, "shell": shell}


def listing(text, language):
    """A code listing as HTML, its words coloured as the app colours them. A language the manual cannot colour
    is a mistake, so that no listing stays grey unnoticed: `text` is for what is no code."""
    if language in ("", "text"):
        return html.escape(text)
    if language not in LISTINGS:
        problem(f"a listing in {language!r}, which the manual does not colour: label it text, or teach make.py the language")
        return html.escape(text)
    return "".join(f'<span class="t-{kind}">{html.escape(part)}</span>' if kind else html.escape(part)
                   for kind, part in LISTINGS[language](text) if part)


def link_target(page, target):
    """A link of a page as the browser needs it: pages are named from the root of the site."""
    if re.match(r"^(https?:|mailto:|#)", target):
        return target
    if target.startswith("repo:"):
        return f"{GITHUB}/blob/main/{target[5:]}"
    links.append((page, target))
    return page.root + target


links = []


class Inline:
    """What stands inside a paragraph, a cell or an item."""

    def __init__(self, page):
        self.page = page

    def __call__(self, text):
        page = self.page
        if "```" in text:
            problem(f"{page.path}: a listing that runs into the text around it: give its ``` a line of its own")
        codes = []

        def keep(value):
            codes.append(value)
            return f"\x00{len(codes) - 1}\x00"

        text = re.sub(r"(`+)(.+?)\1", lambda m: keep(f"<code>{html.escape(m[2].strip() if len(m[1]) > 1 else m[2])}</code>"), text)
        # A directive may end in JSON arguments, whose own } comes before the two that close it.
        text = re.sub(r"\{\{(\w+:[\w.]+ \{.*?\}|.+?)\}\}", lambda m: keep(self.directive(m[1].strip())), text)
        text = html.escape(text, quote=False)
        text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: keep(f'<a href="{html.escape(link_target(page, m[2]))}">{self(m[1])}</a>'), text)
        text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
        text = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<em>\1</em>", text)
        text = text.replace(" -- ", " – ")
        while "\x00" in text:
            text = re.sub(r"\x00(\d+)\x00", lambda m: codes[int(m[1])], text)
        return text

    def directive(self, words):
        """{{Menu > Entry}}, {{keys:command}}, {{row:name in the List of Keys}}, {{setting:name}}, {{command:id}}."""
        if words.startswith("row:"):
            found = keys_of_row(words[4:])
            if not found:
                problem(f"{self.page.path}: no row {words[4:]} in the List of Keys")
            return keys_html(found)
        if words.startswith("keys:"):
            command, _, args = words[5:].partition(" ")
            args = json.loads(args) if args else {}
            found = keys_of(command, args)
            if not found:
                problem(f"{self.page.path}: no keys for {words}")
            return keys_html(found)
        if words.startswith("setting:"):
            name = words[8:]
            if name not in SETTING_PAGE:
                problem(f"{self.page.path}: no setting {name}")
                return html.escape(name)
            target = link_target(self.page, f"settings/{SETTING_PAGE[name]['id']}.html#{name}")
            return f'<a class="setting-link" href="{target}">{html.escape(SETTING_ROW[name]["title"])}</a>'
        if words.startswith("command:"):
            command = words[8:]
            if command not in COMMANDS:
                problem(f"{self.page.path}: no command {command}")
            target = link_target(self.page, f"reference/commands.html#{command}")
            return f'<a href="{target}"><code>{html.escape(command)}</code></a>'
        if ">" in words:
            path = [p.strip() for p in words.split(">")]
            found = None
            for place, item in MENU_ITEMS:
                if [plain_label(p) for p in place] == path:
                    found = item
            if found is None and not words.startswith("Settings > Settings") and path[0] not in ("System Settings",):
                if not any([plain_label(p) for p in place][: len(path)] == path for place, _ in MENU_ITEMS):
                    problem(f"{self.page.path}: no menu entry {words}")
            shown = '<span class="sep">›</span>'.join(html.escape(p) for p in path)
            keys = keys_html(found["keys"]) if found and found["keys"] else ""
            return f'<span class="menu">{shown}</span>{keys}'
        problem(f"{self.page.path}: unknown {{{{{words}}}}}")
        return html.escape(words)


def picture(page, name, caption, wide=False):
    for variant in ("dark", "light"):
        if not picture_file(f"{name}-{variant}"):
            problem(f"{page.path}: no picture {name}-{variant}")
    dark, light = picture_file(f"{name}-dark") or "", picture_file(f"{name}-light") or ""
    alt = html.escape(re.sub(r"\{\{(?:[a-z]+:)?([^}]+)\}\}", r"\1", re.sub(r"[*`]", "", caption)).replace(" > ", " › "))
    cls = "shot wide" if wide else "shot"
    return (f'<figure class="{cls}"><div class="frame"><div class="bar"><i></i><i></i><i></i></div>'
            f'<button class="zoom" aria-label="Show larger">'
            f'<img class="only-dark" src="{page.root}pictures/{dark}" alt="{alt}" loading="lazy" width="1920" height="1200">'
            f'<img class="only-light" src="{page.root}pictures/{light}" alt="{alt}" loading="lazy" width="1920" height="1200">'
            f"</button></div><figcaption>{Inline(page)(caption)}</figcaption></figure>")


def picture_file(stem):
    for ext in (".webp", ".png", ".jpg"):
        if (PICTURES / (stem + ext)).exists():
            return stem + ext
    return None


PICTURES = SITE / "pictures"
DEMO = SITE / "demo"
# Where the example is in the page's files, and the file it starts with.
DEMO_ROOT, DEMO_START = "/bakery", "src/main.rs"
# How many bytes the editor is to download, compressed as GitHub Pages sends it, and how many it has
# unpacked, which is what a page counts while it comes: when it is in the site.
EDITOR_BYTES = EDITOR_UNPACKED = None


def demo_files():
    """The example's files by their names in it, in the order the side bar shows them."""
    return sorted((p.relative_to(DEMO).as_posix() for p in DEMO.rglob("*") if p.is_file()), key=lambda n: (n.count("/") == 0, n))


def demo(page):
    """The live editor: a picture of it until it runs, the example's files to choose, and what to try."""
    names = [n for n in demo_files() if not n.startswith(".")]
    if DEMO_START not in names:
        problem(f"site/demo has no {DEMO_START}, which the demo starts with")
    chips = "".join(f'<button type="button" data-path="{DEMO_ROOT}/{html.escape(n)}" aria-pressed="{str(n == DEMO_START).lower()}">'
                    f"{html.escape(n)}</button>" for n in names)
    dark, light = picture_file("overview-dark") or "", picture_file("overview-light") or ""
    size = f' data-download="{EDITOR_BYTES}" data-unpacked="{EDITOR_UNPACKED}"' if EDITOR_BYTES else ""
    return f"""<section class="demo" aria-label="NoteBrace in this page" data-root="{DEMO_ROOT}" data-start="{DEMO_ROOT}/{DEMO_START}"{size}>
<div class="demo-files" role="toolbar" aria-label="Files of the example">{chips}</div>
<div class="demo-box">
  <div class="demo-wait">
    <img class="only-dark" src="{page.root}pictures/{dark}" alt="" width="1920" height="1200">
    <img class="only-light" src="{page.root}pictures/{light}" alt="" width="1920" height="1200">
    <div class="demo-state"><button type="button" class="demo-start">{icon("window", 16)} Start the editor here</button><span class="demo-progress" role="status"></span></div>
  </div>
</div>
<div class="demo-actions">
  <button type="button" data-do="beautify" disabled>{icon("braces", 15)} Beautify</button>
  <button type="button" data-do="find" disabled>{icon("find", 15)} Find in files</button>
  <button type="button" data-do="folder" disabled>{icon("open", 15)} Open a folder of yours</button>
  <button type="button" data-do="full" disabled>{icon("full", 15)} Full screen</button>
</div>
<p class="demo-note">This is NoteBrace itself, built for the browser: the same editor, in a page. The files stay in the page; a folder of yours is read
and written only on this computer. <a href="{link_target(page, "web.html")}">What works in a browser, and how to put it into your own pages</a>.</p>
</section>
<script type="module" src="{page.root}demo.js"></script>"""


def markdown(page, text):
    """The pages' Markdown: headings, paragraphs, lists, tables, code, notes, cards and pictures."""
    inline = Inline(page)
    lines = text.split("\n")
    out = []
    i = 0

    def paragraph_end(j):
        line = lines[j]
        return (not line.strip() or line.startswith(("#", "```", "|", "> ", ":::", "<", "![")) or re.match(r"^\s*([-*]|\d+\.)\s", line))

    while i < len(lines):
        line = lines[i]
        if not line.strip():
            i += 1
            continue
        if line.startswith("```"):
            lang = line[3:].strip()
            j = i + 1
            while j < len(lines) and not lines[j].startswith("```"):
                j += 1
            code = listing("\n".join(lines[i + 1:j]), lang)
            out.append(f'<div class="code"><button class="copy" aria-label="Copy">{icon("copy", 15)}</button>'
                       f'<pre><code class="lang-{html.escape(lang or "text")}">{code}</code></pre></div>')
            i = j + 1
            continue
        heading = re.match(r"^(#{2,4})\s+(.*)$", line)
        if heading:
            level = len(heading[1])
            title, _, anchor = heading[2].partition(" {#")
            anchor = anchor.rstrip("}") or slug(title)
            shown = inline(title)
            if level <= 3:
                page.toc.append((level, anchor, re.sub(r"<[^>]+>", "", shown)))
            out.append(f'<h{level} id="{anchor}"><a class="anchor" href="#{anchor}" aria-hidden="true">#</a>{shown}</h{level}>')
            i += 1
            continue
        if line.startswith("::: cards"):
            j = i + 1
            cards = []
            while not lines[j].startswith(":::"):
                if lines[j].strip():
                    name, title, target, words = [p.strip() for p in lines[j].lstrip("- ").split("|", 3)]
                    cards.append(f'<a class="card" href="{html.escape(link_target(page, target))}"><span class="card-icon">{icon(name, 20)}</span>'
                                 f"<strong>{inline(title)}</strong><span>{inline(words)}</span></a>")
                j += 1
            out.append('<div class="cards">' + "".join(cards) + "</div>")
            i = j + 1
            continue
        if line.startswith("::: schemes"):
            out.append(schemes_gallery(page))
            i += 1
            continue
        if line.startswith("::: demo"):
            out.append(demo(page))
            i += 1
            continue
        if line.startswith("> "):
            j = i
            quoted = []
            while j < len(lines) and lines[j].startswith(">"):
                quoted.append(lines[j][1:].strip())
                j += 1
            kind = "note"
            first = re.match(r"^\[!(NOTE|TIP|WARNING)\]\s*(.*)$", quoted[0])
            if first:
                kind = first[1].lower()
                quoted[0] = first[2]
            body = markdown_blocks(page, "\n".join(quoted))
            out.append(f'<div class="hint {kind}"><span class="hint-icon">{icon(kind, 18)}</span><div>{body}</div></div>')
            i = j
            continue
        if line.startswith("|") and i + 1 < len(lines) and re.match(r"^\|[\s:|-]+\|$", lines[i + 1].strip()):
            def cells(row):
                inner = row.strip()[1:-1].replace("\\|", "\x01")
                return [c.strip().replace("\x01", "|") for c in inner.split("|")]
            head = cells(line)
            j = i + 2
            rows = []
            while j < len(lines) and lines[j].startswith("|"):
                rows.append(cells(lines[j]))
                j += 1
            table = "<thead><tr>" + "".join(f"<th>{inline(c)}</th>" for c in head) + "</tr></thead><tbody>"
            table += "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in r) + "</tr>" for r in rows) + "</tbody>"
            out.append(f'<div class="table"><table>{table}</table></div>')
            i = j
            continue
        shot = re.match(r"^!\[(.*)\]\(shot:([a-z0-9-]+)\)(\s*wide)?\s*$", line)
        if shot:
            out.append(picture(page, shot[2], shot[1], bool(shot[3])))
            i += 1
            continue
        if line.startswith("<"):
            j = i
            while j < len(lines) and lines[j].strip():
                j += 1
            out.append("\n".join(lines[i:j]))
            i = j
            continue
        if re.match(r"^\s*([-*]|\d+\.)\s", line):
            j = i
            while j < len(lines) and (lines[j].strip() == "" and j + 1 < len(lines) and re.match(r"^(\s+|\s*([-*]|\d+\.)\s)", lines[j + 1])
                                      or re.match(r"^(\s+\S|\s*([-*]|\d+\.)\s)", lines[j])):
                j += 1
            out.append(list_html(page, lines[i:j]))
            i = j
            continue
        j = i
        words = []
        while j < len(lines) and (j == i or not paragraph_end(j)):
            words.append(lines[j].strip())
            j += 1
        out.append(f"<p>{inline(' '.join(words))}</p>")
        i = j
    return "\n".join(out)


def markdown_blocks(page, text):
    return markdown(page, text)


def list_html(page, lines):
    """A list, and the lists inside its items."""
    inline = Inline(page)
    ordered = bool(re.match(r"^\s*\d+\.", lines[0]))
    base = len(lines[0]) - len(lines[0].lstrip())
    items = []
    for line in lines:
        if not line.strip():
            continue
        indent = len(line) - len(line.lstrip())
        marker = re.match(r"^\s*([-*]|\d+\.)\s+(.*)$", line)
        if marker and indent == base:
            items.append([marker[2], []])
        else:
            items[-1][1].append(line)
    out = []
    for first, rest in items:
        # A listing in an item, and what follows it there, are blocks of their own, set back to the item's margin.
        fence = next((k for k, r in enumerate(rest) if r.lstrip().startswith("```")), None)
        blocks = []
        if fence is not None:
            rest, blocks = rest[:fence], rest[fence:]
        nested = [r for r in rest if re.match(r"^\s*([-*]|\d+\.)\s", r)]
        text_lines = [first]
        for r in rest:
            if nested and r is nested[0]:
                break
            text_lines.append(r.strip())
        inner = inline(" ".join(text_lines))
        if nested:
            start = rest.index(nested[0])
            inner += list_html(page, rest[start:])
        if blocks:
            margin = len(blocks[0]) - len(blocks[0].lstrip())
            inner += markdown(page, "\n".join(r[margin:] if r[:margin].isspace() else r.lstrip() for r in blocks))
        out.append(f"<li>{inner}</li>")
    tag = "ol" if ordered else "ul"
    return f"<{tag}>" + "".join(out) + f"</{tag}>"


def front_matter(text):
    meta = {}
    if text.startswith("---\n"):
        head, _, text = text[4:].partition("\n---\n")
        for line in head.splitlines():
            key, _, value = line.partition(":")
            meta[key.strip()] = value.strip()
    return meta, text


# ---------------------------------------------------------------- the pages


def guide(path, tab, group):
    """A page written in site/pages, with its title and summary at the top."""
    source = SITE / "pages" / path.replace(".html", ".md")
    meta, text = front_matter(source.read_text())
    page = Page(path, meta["title"], meta.get("description", ""), tab, group, source=source.relative_to(REPO))
    page.body = markdown(page, text)
    return page


def value_text(name, value):
    if isinstance(value, bool):
        return "on" if value else "off"
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if isinstance(value, int) and value >= 1_000_000:
            if value % (1 << 20) == 0:
                return f"{value:,} ({value >> 20} MB)"
            if value % 1_000_000 == 0:
                return f"{value:,} ({value // 1_000_000} MB)"
        return f"{value:g}" if isinstance(value, float) else str(value)
    if value in ("", [], {}):
        return "empty"
    return json.dumps(value, ensure_ascii=False)


def choice_text(row, value):
    for choice, label in row.get("choices", []):
        if choice == value:
            return label
    return None


def settings_page(spec):
    path = f"settings/{spec['id']}.html"
    page = Page(path, spec["title"], spec["detail"], "Settings", "Pages of the settings window")
    inline = Inline(page)
    extra = SITE / "pages" / "settings" / f"{spec['id']}.md"
    parts = [picture(page, f"settings-{spec['id']}", f"The page {spec['title']} of {{{{Settings > Settings}}}}.")]
    if extra.exists():
        meta, text = front_matter(extra.read_text())
        parts.append(markdown(page, text))
    for group in spec["groups"]:
        title = group["title"] or spec["title"]
        anchor = "group-" + slug(title)
        page.toc.append((2, anchor, title))
        parts.append(f'<h2 id="{anchor}"><a class="anchor" href="#{anchor}" aria-hidden="true">#</a>{html.escape(title)}</h2>')
        for row in group["rows"]:
            if "setting" in row:
                parts.append(setting_html(page, inline, row))
            else:
                command = row["run"]
                if command not in COMMANDS:
                    problem(f"{path}: no command {command}")
                anchor = command
                keys = keys_html(keys_of(command))
                parts.append(f'<div class="setting" id="{anchor}"><div class="setting-head"><h3>{html.escape(row["title"])}</h3>'
                             f'<span class="pill">a button</span></div><p>{inline(row["detail"])}</p>'
                             f'<dl><dt>Runs</dt><dd><a href="{page.root}reference/commands.html#{command}"><code>{command}</code></a> '
                             f"{html.escape(plain_label(COMMANDS[command]['label']))} {keys}</dd></dl></div>")
    page.body = "\n".join(parts)
    page.source = pathlib.Path("crates/config/data/pages.jsonc")
    return page


def setting_html(page, inline, row):
    name = row["setting"]
    if name not in DEFAULTS:
        problem(f"settings: {name} has no default")
    value = DEFAULTS.get(name)
    shown = choice_text(row, value)
    facts = [("In the file", f"<code>{name}</code>")]
    default = html.escape(value_text(name, value))
    facts.append(("Default", f"{html.escape(shown)} <code>{default}</code>" if shown else f"<code>{default}</code>"))
    if row.get("choices"):
        labels = ", ".join(f"{html.escape(label)} <code>{html.escape(json.dumps(c))}</code>" for c, label in row["choices"])
        facts.append(("Choices", labels))
    if row.get("unit"):
        facts.append(("Unit", html.escape(row["unit"]) + (f", the file holds {row['scale']} of it" if row.get("scale") else "")))
    if row.get("needs"):
        need, _, want = row["needs"].partition("=")
        title = SETTING_ROW.get(need, {}).get("title", need)
        target = f"{page.root}settings/{SETTING_PAGE[need]['id']}.html#{need}" if need in SETTING_PAGE else "#"
        facts.append(("Needs", f'<a href="{target}">{html.escape(title)}</a>' + (f" set to <code>{html.escape(want)}</code>" if want else " on")))
    if row.get("only") == "window menu":
        facts.append(("Where", "Windows and Linux; a Mac keeps its menus at the top of the screen"))
    more = COMMENTS.get(name, "")
    words = row.get("words", "")
    body = f"<p>{inline(row['detail'])}</p>"
    if more and more.rstrip(".") not in row["detail"]:
        body += f'<p class="more">{inline(more)}</p>'
    dl = "".join(f"<dt>{k}</dt><dd>{v}</dd>" for k, v in facts)
    found = f'<p class="words"><span>Also found by</span> {html.escape(words)}</p>' if words else ""
    page.sections.append({"t": row["title"], "d": row["detail"], "w": [w.strip() for w in words.split(",") if w.strip()],
                          "a": name, "k": "setting"})
    return (f'<div class="setting" id="{name}"><div class="setting-head"><h3>{html.escape(row["title"])}</h3></div>'
            f"{body}<dl>{dl}</dl>{found}</div>")


def schemes_gallery(page):
    names = ["Clay Dark", "Clay Light", "Harbor Night", "Lemon Grove", "Dragonfruit", "Blue Paper"]
    tiles = []
    for name in names:
        file = picture_file("scheme-" + name.lower().replace(" ", "-"))
        if not file:
            problem(f"{page.path}: no picture of the scheme {name}")
            continue
        tiles.append(f'<figure><img src="{page.root}pictures/{file}" alt="A Rust file in the colour scheme {html.escape(name)}" loading="lazy" width="1120" height="680">'
                     f"<figcaption>{html.escape(name)}</figcaption></figure>")
    return '<div class="gallery">' + "".join(tiles) + "</div>"


def commands_page():
    page = Page("reference/commands.html", "Commands", "Every command of the app: its name in the menus, its id, its arguments and its keys.",
                "Reference", "Reference")
    inline = Inline(page)
    parts = [markdown(page, (SITE / "pages/reference/commands.md").read_text())]
    in_menus = set()

    def rows(path, entries, depth):
        out = []
        for e in entries:
            if e == "-":
                continue
            if "entries" in e:
                inner = [x for x in e["entries"] if x != "-"]
                if len(inner) > 14:
                    names = ", ".join(html.escape(plain_label(x["label"])) for x in inner if "label" in x)
                    commands = sorted({x["command"] for x in inner if "command" in x})
                    in_menus.update(commands)
                    out.append(f'<tr><td colspan="3"><details><summary><span class="menu">{html.escape(e["label"])}</span> '
                               f'<span class="muted">{len(inner)} entries, by <code>{", ".join(commands)}</code></span></summary>'
                               f'<p class="muted small">{names}</p></details></td></tr>')
                    continue
                out.append(f'<tr class="sub"><td colspan="3"><span class="menu">{html.escape(e["label"])}</span></td></tr>')
                out.extend(rows(path + [e["label"]], e["entries"], depth + 1))
                continue
            in_menus.add(e["command"])
            args = "" if e["args"] in ({}, None) else f' <code class="args">{html.escape(json.dumps(e["args"], ensure_ascii=False))}</code>'
            anchor = e["command"] if e["args"] in ({}, None) else ""
            id_attr = f' id="{anchor}"' if anchor and anchor not in seen else ""
            seen.add(anchor)
            out.append(f'<tr{id_attr} class="d{depth}"><td>{html.escape(plain_label(e["label"]))}</td>'
                       f'<td><code>{html.escape(e["command"])}</code>{args}</td><td>{keys_html(e["keys"])}</td></tr>')
        return out

    seen = set()
    for m in APP["menus"]:
        anchor = "menu-" + slug(m["title"])
        page.toc.append((2, anchor, m["title"]))
        body = "".join(rows([m["title"]], m["entries"], 0))
        parts.append(f'<h2 id="{anchor}"><a class="anchor" href="#{anchor}" aria-hidden="true">#</a>The menu {html.escape(m["title"])}</h2>'
                     f'<div class="table"><table class="commands"><thead><tr><th>Entry</th><th>Command</th><th>Keys</th></tr></thead><tbody>{body}</tbody></table></div>')
    rest = [c for c in APP["commands"] if c["id"] not in in_menus]
    page.toc.append((2, "elsewhere", "Not in a menu"))
    parts.append('<h2 id="elsewhere"><a class="anchor" href="#elsewhere" aria-hidden="true">#</a>Not in a menu</h2>'
                 "<p>These run from a key, from the list of commands when they are listed there, from a macro, or from a terminal. "
                 "Many of them take arguments, which a key file or a macro gives them.</p>")
    areas = {}
    for c in rest:
        areas.setdefault(c["area"] or "Other", []).append(c)
    for area in sorted(areas):
        body = ""
        for c in sorted(areas[area], key=lambda c: c["id"]):
            params = "" if c["params"] in ("{}", "") else f'<div class="params"><code>{html.escape(c["params"])}</code></div>'
            listed = "" if c["listed"] else ' <span class="pill">not listed</span>'
            id_attr = f' id="{c["id"]}"' if c["id"] not in seen else ""
            seen.add(c["id"])
            body += (f'<tr{id_attr}><td>{html.escape(plain_label(c["label"]))}{listed}</td><td><code>{html.escape(c["id"])}</code>{params}</td>'
                     f"<td>{keys_html(c['keys'])}</td></tr>")
        parts.append(f'<h3 id="area-{slug(area)}">{html.escape(area)}</h3><div class="table"><table class="commands"><thead><tr><th>Name</th>'
                     f"<th>Command</th><th>Keys</th></tr></thead><tbody>{body}</tbody></table></div>")
    for c in APP["commands"]:
        place = menu_place(c["id"])
        page.sections.append({"t": plain_label(c["label"]), "d": " › ".join(plain_label(p) for p in place) if place else c["area"],
                              "w": [re.sub(r"([a-z])([A-Z])", r"\1 \2", c["id"]).replace(".", " ").lower()], "a": c["id"], "k": "command"})
    page.body = "\n".join(parts)
    page.source = pathlib.Path("crates/engine/src/cmd")
    return page


def keys_page():
    page = Page("reference/keys.html", "Keys of every scheme", "All keys of NoteBrace's own scheme and of the other three, on each system, as Help › List of Keys shows them.",
                "Reference", "Reference")
    parts = [markdown(page, (SITE / "pages/reference/keys.md").read_text())]
    buttons = "".join(f'<button role="tab" data-scheme="{s["id"]}" aria-selected="{"true" if i == 0 else "false"}">{html.escape(s["title"])}</button>'
                      for i, s in enumerate(APP["schemes"]))
    parts.append(f'<div class="scheme-tabs" role="tablist" aria-label="Key scheme">{buttons}</div>')
    for s in APP["schemes"]:
        for system in SYSTEMS:
            body, area = "", None
            for row in s["keys"][system]:
                if row["area"] != area:
                    area = row["area"]
                    body += f'<tr class="area"><th colspan="2">{html.escape(area)}</th></tr>'
                keys = "".join(f"<kbd>{html.escape(k)}</kbd>" for k in row["keys"])
                body += f"<tr><td class=\"k\">{keys}</td><td>{html.escape(row['name'])}</td></tr>"
            hidden = "" if (s["id"], system) == ("notebrace", "mac") else " hidden"
            parts.append(f'<div class="scheme-keys on-{system}" data-scheme="{s["id"]}"{hidden}><div class="table"><table class="keytable">'
                         f"<tbody>{body}</tbody></table></div></div>")
    for area in sorted({r["area"] for r in APP["schemes"][0]["keys"]["mac"]}, key=lambda a: [r["area"] for r in APP["schemes"][0]["keys"]["mac"]].index(a)):
        names = [r["name"] for r in APP["schemes"][0]["keys"]["mac"] if r["area"] == area]
        page.sections.append({"t": f"Keys: {area}", "d": ", ".join(names[:6]), "w": names, "a": "", "k": "keys"})
    page.body = "\n".join(parts)
    page.source = pathlib.Path("crates/config/data/keys")
    return page


def building_page():
    page = Page("reference/building.html", "Building it yourself", "Rust on your own computer, or Docker for the packages of Linux and Windows.",
                "Reference", "Reference")
    text = (REPO / "docs/building.md").read_text()
    text = text.split("\n", 1)[1]
    text = re.sub(r"\]\((?!https?:|#)([^)]+)\)", lambda m: f"](repo:{pathlib.PurePosixPath('docs', m[1]).as_posix().replace('docs/../', '')})", text)
    page.body = markdown(page, text)
    page.source = pathlib.Path("docs/building.md")
    return page


MANUAL = [
    ("Get started", [("index.html", "book"), ("install.html", "download"), ("first-steps.html", "window"), ("web.html", "globe")]),
    ("Writing and moving", [("going-places.html", "go"), ("definitions.html", "go"), ("carets.html", "carets"), ("finding.html", "find"),
                            ("beautify.html", "braces"), ("typing.html", "type")]),
    ("Files", [("large-files.html", "big"), ("bytes.html", "bytes"), ("files.html", "file"), ("file-types.html", "open"), ("changes.html", "git")]),
    ("Working", [("secrets.html", "lock"), ("panes.html", "panes"), ("builds.html", "build"), ("terminal.html", "terminal")]),
    ("Keys", [("key-schemes.html", "keys"), ("modal.html", "keys")]),
]


def all_pages():
    pages = []
    for group, entries in MANUAL:
        for path, _ in entries:
            pages.append(guide(path, "Manual", group))
    pages.append(guide("settings/index.html", "Settings", "Settings"))
    for spec in PAGES:
        pages.append(settings_page(spec))
    pages.append(commands_page())
    pages.append(keys_page())
    pages.append(guide("reference/command-line.html", "Reference", "Reference"))
    pages.append(building_page())
    pages.append(guide("reference/licence.html", "Reference", "Reference"))
    return pages


# ---------------------------------------------------------------- the frame around a page

TABS = [("Manual", "index.html", "book"), ("Settings", "settings/index.html", "settings"), ("Reference", "reference/commands.html", "list")]


def sidebar(page, pages):
    by_tab = [p for p in pages if p.tab == page.tab]
    groups = []
    for p in by_tab:
        if not groups or groups[-1][0] != p.group:
            groups.append((p.group, []))
        groups[-1][1].append(p)
    out = []
    for group, members in groups:
        on = ' aria-current="page" class="on"'
        items = "".join(f'<li><a href="{page.root}{p.path}"{on if p is page else ""}>{html.escape(p.title)}</a></li>' for p in members)
        out.append(f'<div class="nav-group"><p class="nav-title">{html.escape(group)}</p><ul>{items}</ul></div>')
    return "".join(out)


def toc_html(page):
    if len(page.toc) < 2:
        return ""
    items = "".join(f'<li class="t{level}"><a href="#{anchor}">{html.escape(text)}</a></li>' for level, anchor, text in page.toc)
    return f'<nav class="toc" aria-label="On this page"><p>{icon("list", 15)} On this page</p><ul>{items}</ul></nav>'


# GitHub shows 404.html at whatever address was not found, so its links start at the top of the site: the first
# folder of the address on github.io, where the site of a repository lives, and the root anywhere else.
BASE = """
<script>
(function () {
  var parts = location.pathname.split('/'), base = document.createElement('base');
  base.href = /\\.github\\.io$/.test(location.hostname) && parts.length > 2 ? '/' + parts[1] + '/' : '/';
  document.head.appendChild(base);
})();
</script>"""


def not_found():
    page = Page("404.html", "Page not found", "This page is not in the manual, or not any more.", "Manual", "Get started")
    page.body = (
        '<p>Search for it with the search at the left: it understands what you mean, also in other words than the '
        'manual uses. Or start again at the <a href="index.html">introduction</a>.</p>'
    )
    return page


def frame(page, pages):
    root = page.root
    on = ' class="on"'
    tabs = "".join(f'<a href="{root}{target}"{on if name == page.tab else ""}>{icon(ic, 16)}{name}</a>' for name, target, ic in TABS)
    at = pages.index(page) if page in pages else None
    before = pages[at - 1] if at else None
    after = pages[at + 1] if at is not None and at + 1 < len(pages) else None
    neighbours = ""
    if before:
        neighbours += f'<a class="prev" href="{root}{before.path}"><span>{icon("back", 14)} Before</span><strong>{html.escape(before.title)}</strong></a>'
    if after:
        neighbours += f'<a class="next" href="{root}{after.path}"><span>Next {icon("arrow", 14)}</span><strong>{html.escape(after.title)}</strong></a>'
    edit = ""
    if page.source:
        kind = "blob" if (REPO / page.source).is_file() else "tree"
        edit = f'<a href="{GITHUB}/{kind}/main/{page.source.as_posix()}">{icon("github", 15)} Edit this page on GitHub</a>'
    description = html.escape(page.description)
    title = "NoteBrace Manual" if page.path == "index.html" else f"{page.title} · NoteBrace Manual"
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">{BASE if page.path == "404.html" else ""}
<title>{html.escape(title)}</title>
<meta name="description" content="{description}">
<meta property="og:title" content="{html.escape(page.title)}">
<meta property="og:description" content="{description}">
<meta property="og:image" content="{root}pictures/{picture_file('overview-dark')}">
<link rel="icon" href="{root}logo.svg" type="image/svg+xml">
<link rel="stylesheet" href="{root}style.css">
<script>
(function () {{
  var d = document.documentElement, t = localStorage.getItem('nb-theme') || 'system', s = localStorage.getItem('nb-system');
  if (!s) s = /Mac|iPhone|iPad/.test(navigator.platform) ? 'mac' : /Linux|X11/.test(navigator.userAgent) ? 'linux' : 'windows';
  d.dataset.choice = t; d.dataset.system = s;
  d.dataset.theme = t === 'system' ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') : t;
}})();
</script>
<script src="{root}site.js" defer></script>
</head>
<body data-root="{root}">
<a class="skip" href="#content">Skip to the text</a>
<header class="top">
  <button class="menu-button" aria-label="Pages" aria-expanded="false">{icon("menu", 20)}</button>
  <a class="brand" href="{root}index.html"><img src="{root}logo.svg" alt="" width="28" height="28"><span>NoteBrace</span><em>Manual</em></a>
  <nav class="tabs" aria-label="Parts of the manual">{tabs}</nav>
  <div class="top-right">
    <div class="systems" role="radiogroup" aria-label="Keys for">
      <button data-system="mac" role="radio">Mac</button><button data-system="windows" role="radio">Windows</button><button data-system="linux" role="radio">Linux</button>
    </div>
    <button class="icon-link top-search" aria-label="Search the manual">{icon("find", 19)}</button>
    <a class="icon-link" href="{GITHUB}" aria-label="NoteBrace on GitHub">{icon("github", 19)}</a>
    <a class="download" href="{RELEASES}">Download</a>
  </div>
</header>
<div class="layout">
<aside class="side" aria-label="Pages">
  <button class="search-button" aria-label="Search the manual">{icon("find", 16)}<span>Search…</span><kbd class="on-mac">⌘K</kbd><kbd class="on-windows">Ctrl K</kbd><kbd class="on-linux">Ctrl K</kbd></button>
  <nav class="nav">{sidebar(page, pages)}</nav>
  <div class="side-foot">
  <div class="systems side-systems" role="radiogroup" aria-label="Keys for">
    <button data-system="mac" role="radio">Mac</button><button data-system="windows" role="radio">Windows</button><button data-system="linux" role="radio">Linux</button>
  </div>
  <div class="themes" role="radiogroup" aria-label="Colours">
    <button data-choice="system" role="radio" aria-label="Like the system">{icon("system", 15)}</button><button data-choice="light" role="radio" aria-label="Light">{icon("sun", 15)}</button><button data-choice="dark" role="radio" aria-label="Dark">{icon("moon", 15)}</button>
  </div>
  </div>
</aside>
<main class="panel" id="content">
  <div class="page">
    <article class="text">
      <p class="crumb">{html.escape(page.group)}</p>
      <h1>{html.escape(page.title)}</h1>
      <p class="lead">{Inline(page)(page.description)}</p>
      {page.body}
      <nav class="neighbours" aria-label="Pages before and after">{neighbours}</nav>
      <footer class="foot">{edit}<span>NoteBrace is free and open source, under the MIT licence or the Apache License 2.0.</span></footer>
    </article>
    {toc_html(page)}
  </div>
</main>
</div>
<div class="search" hidden>
  <div class="search-box" role="dialog" aria-modal="true" aria-label="Search">
    <label class="search-field">{icon("find", 18)}<input type="search" placeholder="Search in your own words, such as: my eyes hurt at night" aria-label="Search" autocomplete="off" spellcheck="false"><kbd>Esc</kbd></label>
    <div class="search-results" role="listbox"></div>
    <div class="search-foot"><span>{icon("meaning", 14)} Finds by meaning, on this device: nothing you type leaves the page.</span><span><kbd>↑</kbd><kbd>↓</kbd> to choose <kbd>↵</kbd> to open</span></div>
  </div>
</div>
<div class="lightbox" hidden><img alt=""></div>
<script src="{root}search.js" defer></script>
</body>
</html>
"""


# ---------------------------------------------------------------- the search


def text_of(fragment):
    fragment = re.sub(r"<(script|style|pre)[\s\S]*?</\1>", " ", fragment)
    fragment = re.sub(r'<span class="keys">[\s\S]*?</span></span>', " ", fragment)
    fragment = re.sub(r"<[^>]+>", " ", fragment)
    return re.sub(r"\s+", " ", html.unescape(fragment)).strip()


def sentences(text):
    return [s.strip() for s in re.split(r"(?<=[.!?:;])\s+(?=[A-Z`\"(])", text) if len(s.strip()) > 2]


def search_entries(pages):
    entries = []
    for page in pages:
        place = page.title if page.tab == "Manual" else f"{page.tab} › {page.title}"
        if page.sections:
            for s in page.sections:
                entries.append({"title": s["t"], "detail": s["d"], "place": place, "words": s["w"],
                                "url": page.path + (f"#{s['a']}" if s["a"] else ""), "kind": s["k"]})
            if page.tab != "Reference":
                entries.append({"title": page.title, "detail": page.description, "place": page.tab, "words": [], "url": page.path, "kind": "page"})
            continue
        parts = re.split(r'(<h2 id="[^"]+">)', page.body)
        intro = text_of(parts[0])
        said = sentences(intro)
        entries.append({"title": page.title, "detail": page.description, "place": page.tab if page.tab != "Manual" else page.group,
                        "words": said[:24], "url": page.path, "kind": "page"})
        for i in range(1, len(parts), 2):
            anchor = re.search(r'id="([^"]+)"', parts[i])[1]
            section = parts[i + 1]
            heading = text_of(re.match(r"[\s\S]*?</h2>", section)[0]).lstrip("#").strip()
            said = sentences(text_of(section[section.find("</h2>") + 5:]))
            entries.append({"title": heading, "detail": said[0] if said else "", "place": place, "words": said[1:25],
                            "url": f"{page.path}#{anchor}", "kind": "section"})
    return entries


# ---------------------------------------------------------------- checks and output


def check_links(out, pages):
    anchors = {}
    for page in pages:
        text = (out / page.path).read_text()
        anchors[page.path] = set(re.findall(r'\sid="([^"]+)"', text))
    for page, target in links:
        path, _, anchor = target.partition("#")
        path = path or page.path
        if path not in anchors and not (out / path).exists():
            problem(f"{page.path}: the link {target} leads nowhere")
        elif anchor and path in anchors and anchor not in anchors[path]:
            problem(f"{page.path}: the link {target} has no place {anchor}")
    for page in pages:
        text = (out / page.path).read_text()
        body = re.sub(r"<(pre|code|script|kbd)[\s\S]*?</\1>", "", text)
        for left in ("**", "](", "{{", "}}", "```"):
            if left in body:
                problem(f"{page.path}: {left} is left in the text")


def copy_editor(npm, out):
    """The npm package's files that the demo loads, into editor/ of the site."""
    if not (npm / "dist" / "notebrace_web_bg.wasm").is_file():
        sys.exit(f"{npm} has no dist/notebrace_web_bg.wasm: run packaging/web/build.sh first")
    (out / "editor").mkdir()
    for name in ("index.js", "element.js", "worker.js", "package.json", "README.md"):
        shutil.copy(npm / name, out / "editor" / name)
    shutil.copytree(npm / "dist", out / "editor" / "dist", ignore=shutil.ignore_patterns("*.d.ts"))


def main():
    args = sys.argv[1:]
    npm = None
    if "--editor" in args:
        at = args.index("--editor")
        if at + 1 >= len(args):
            sys.exit("--editor needs the folder of the npm package, such as packaging/web/npm")
        npm = pathlib.Path(args[at + 1]).resolve()
        del args[at:at + 2]
        wasm = npm / "dist" / "notebrace_web_bg.wasm"
        if wasm.is_file():
            global EDITOR_BYTES, EDITOR_UNPACKED
            EDITOR_UNPACKED = wasm.stat().st_size
            EDITOR_BYTES = len(gzip.compress(wasm.read_bytes(), 6))
    out = pathlib.Path(args[0]) if args else SITE / "out"
    if out.exists() and any(out.iterdir()):
        # Only a manual built before is deleted, never a folder named by mistake.
        if not (out / "search" / "entries.json").is_file():
            sys.exit(f"{out} is not empty and holds no manual built before: name another folder")
        shutil.rmtree(out)
    out.mkdir(parents=True, exist_ok=True)
    pages = all_pages()
    for page in pages:
        target = out / page.path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(frame(page, pages))
    for name in ("site.js", "search.js"):
        shutil.copy(SITE / "assets" / name, out / name)
    (out / "style.css").write_text((SITE / "assets/style.css").read_text() + listing_colours())
    shutil.copy(REPO / "assets/app-icon/icon.svg", out / "logo.svg")
    shutil.copytree(PICTURES, out / "pictures")
    shutil.copy(SITE / "assets" / "demo.js", out / "demo.js")
    (out / "demo").mkdir()
    files = {f"{DEMO_ROOT}/{name}": (DEMO / name).read_text() for name in demo_files()}
    (out / "demo" / "files.json").write_text(json.dumps(files, ensure_ascii=False, separators=(",", ":")))
    if npm:
        copy_editor(npm, out)
    (out / "search").mkdir()
    for name in ("words.bin", "words.txt"):
        shutil.copy(REPO / "crates/meaning/data" / name, out / "search" / name)
    entries = search_entries(pages)
    (out / "search" / "entries.json").write_text(json.dumps(entries, ensure_ascii=False, separators=(",", ":")))
    (out / ".nojekyll").write_text("")
    (out / "404.html").write_text(frame(not_found(), pages))
    check_links(out, pages)
    print(f"{len(pages)} pages, {len(entries)} entries to search, in {out}")
    if problems:
        print("\n".join(sorted(set(problems))), file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
