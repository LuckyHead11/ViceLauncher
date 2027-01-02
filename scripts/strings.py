"""Writes Languages/en.json and site/lang/en.json: every text the launcher and the Vice Board show,
grouped by the file it comes from.

Run it from the repository after the texts changed: python scripts/strings.py
"""

import json
import re
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCES = ["rust/crates/vicelauncher/src/ui", "rust/crates/vl-services/src", "rust/crates/vl-core/src"]
TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|r(?:#"(.*?)"#|"[^"]*")|"((?:[^"\\]|\\.)*)"|\'(?:[^\'\\]|\\.)\'', re.S)
# Self checks, font names, and answers for programs instead of players.
SKIPPED = {"selftest", "fonts", "language", "mcp", "debug_log"}
# Text for developers, and calls that take a name instead of a text.
NOT_SHOWN = re.compile(
    r'(expect|panic!|assert\w*!|unreachable!|env|var|var_os|set|header|get|join|id|starts_with|ends_with'
    r'|contains|contains_ci|strip_prefix|strip_suffix|split_once|find|arg|args|Command::new)\(\s*$'
)


def unescape(text):
    text = re.sub(r"\\\r?\n\s*", "", text)
    text = re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m[1], 16)), text)
    for code, char in (("\\n", "\n"), ("\\r", "\r"), ("\\t", "\t"), ('\\"', '"'), ("\\\\", "\\")):
        text = text.replace(code, char)
    return text


def shown(text):
    if not re.search(r"[A-Za-z]{2}", text) or re.match(r"https?://|SOFTWARE|SYSTEM|HK", text):
        return False
    if re.search(r"[\\<>|=]|\.(exe|dll|json|rs|svg|png|zip)$", text):
        return False
    if " " in text.strip():
        return bool(re.search(r"[A-Za-z]{3}", re.sub(r"\{.*?\}", "", text)))
    return bool(re.fullmatch(r"[A-Z][a-z]+[.…!?:]?|[A-Z]{4,}", text))


def texts(source):
    source = re.split(r"#\[cfg\(test\)\]\s*mod ", source)[0]
    for match in TOKEN.finditer(source):
        raw = match[1] if match[1] is not None else match[2]
        if raw is None or NOT_SHOWN.search(source[max(0, match.start() - 40) : match.start()]):
            continue
        text = raw if match[1] is not None else unescape(raw)
        if shown(text):
            yield text
    for noun in re.findall(r'count_text\((?:[^"();]|\([^()]*\))*"([^"]+)"', source):
        yield from ("{} " + noun, "{} " + noun + "s")


class Page(HTMLParser):
    """The texts of one page of the site, in the pieces a browser shows them in."""

    def __init__(self):
        super().__init__()
        self.found, self.hidden = [], 0

    def handle_starttag(self, tag, attrs):
        self.hidden += tag in ("script", "style")
        self.found += [value for name, value in attrs if name in ("title", "aria-label", "placeholder", "alt") and value]

    def handle_endtag(self, tag):
        self.hidden -= tag in ("script", "style")

    def handle_data(self, data):
        if not self.hidden:
            self.found.append(data)


JS_TOKEN = re.compile(r'/\*.*?\*/|(?<!:)//[^\n]*|"((?:[^"\\\n]|\\.)*)"|`((?:[^`\\]|\\.)*)`', re.S)
# Class names, addresses and drawing instructions.
JS_CODE = re.compile(
    r'(\bel\((?:"\w+"|[^",()]*(?:\? "\w+" : "\w+")?),|class:|\bd:|(?:querySelector(?:All)?|get|closest|\$|matches|svg|classList\.\w+|setAttribute|getAttribute|addEventListener|setItem|getItem|warn|Error|createElement)\()\s*$'
)


def site_texts(source):
    """Numbers and names become {0}, {1}. A text glued to a value gets a place for that value."""
    for match in JS_TOKEN.finditer(source):
        raw = match[1] if match[1] is not None else match[2]
        if raw is None or JS_CODE.search(source[max(0, match.start() - 90) : match.start()]):
            continue
        count = iter(range(9))
        text = unescape(re.sub(r"\$\{(?:[^{}]|\{[^{}]*\})*\}", lambda _: "{%d}" % next(count), raw))
        text = re.sub(r"^[.,:] ", "", text)
        if match[1] is not None and text[:1] in (" ", "%"):
            text = "{%d}" % next(count) + text
        if text[-1:] == " ":
            text += "{%d}" % next(count)
        words = re.sub(r"\{\d\}", "", text)
        if not re.search(r"[A-Za-z]{2}|\bh\b", words) or re.search(r"[<>=#/?_$]|^num|\}\{|\.\w|\w-\w+$|strict|px", text.replace("1% ", "")):
            continue
        if " " in text.strip() or re.fullmatch(r"[A-Z][a-z]+", text):
            yield text
    for word in re.findall(r'plural\([^"]*"([a-z ]+)"', source.replace('"more"', "")):
        yield from ("{0} " + word, "{0} " + word + "s")


# Single words, and texts the scripts put together from pieces.
GLUED = {
    "board.js": ["reviews", "downloads"],
    "compare.js": ["best"],
    "download.js": ["Installer"],
    "hardware.js": [  # From board/server.py.
        "{0} reports the best verdict so far: {1} of 5 over {2} reviews.",
        "{0} reports the highest frame rate so far: {1} fps across {2} reviews.",
        "{0} reports the highest frame rate so far: {1} fps.",
        "On {0}, {1} reports {2} fps against {3} for {4}.",
    ],
    "lib.js": ["yesterday", "{0} h {1} min", "No play counts",
               "The board did not record who was in a port at this time."],
    "mods.js": ["{0} mods."],
    "port.js": [
        "verdict", "progress", "No review from {0} yet.", "For {0} and {1}",
        "For NVIDIA", "For AMD", "For Intel",
        "Reflections", "Shadows", "Vegetation", "Textures", "Water", "Characters", "Sky", "Vehicles",
    ],
    "reviews.js": ["{0} reviews, {1} of 5 on average, {2} fps", "{0} reviews of {1}, {2} of 5 on average, {3} fps"],
    "sessions.js": ["played"],
}


def site():
    groups, seen = {}, set()
    for path in sorted((ROOT / "site").glob("*.html")) + sorted((ROOT / "site/assets").glob("*.js")):
        source = path.read_text(encoding="utf-8")
        if path.suffix == ".html":
            page = Page()
            page.feed(source)
            found = [t for t in page.found if re.search("[A-Za-z]{2}", t)]
        elif path.stem in ("views", "language"):
            continue
        else:
            found = [*site_texts(source), *GLUED.get(path.name, [])]
        found = {t: t for t in (" ".join(t.split()) for t in found) if t not in seen}
        seen.update(found)
        if found:
            groups[path.stem if path.suffix == ".html" else path.name] = found
    write(groups, ROOT / "site" / "lang" / "en.json")


def check(path, groups):
    """Says what a translation still lacks, and stops when a place for a value was lost."""
    english = {text for group in groups.values() for text in group}
    done = {k: v for group in json.loads(path.read_text(encoding="utf-8")).values() for k, v in group.items()}
    broken = [k for k, v in done.items() if sorted(re.findall(r"\{.*?\}", k)) != sorted(re.findall(r"\{.*?\}", v))]
    print(f"{path.name}: {len(english - done.keys())} not translated, {len(done.keys() - english)} no longer used")
    if broken:
        raise SystemExit(f"{path.name}: the curly brackets differ in {broken}")


def write(groups, out):
    out.parent.mkdir(exist_ok=True)
    out.write_text(json.dumps(groups, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    for path in sorted(out.parent.glob("*.json")):
        if path != out:
            check(path, groups)
    print(f"{out.relative_to(ROOT).as_posix()}: {sum(map(len, groups.values()))} texts in {len(groups)} groups")


def main():
    site()
    groups, seen = {}, set()
    for folder in SOURCES:
        for path in sorted((ROOT / folder).rglob("*.rs")):
            if path.stem in SKIPPED:
                continue
            found = {t: t for t in texts(path.read_text(encoding="utf-8")) if t not in seen}
            seen.update(found)
            if found:
                # The same name can be in both folders, such as onboarding.
                groups.setdefault(path.relative_to(ROOT / folder).with_suffix("").as_posix(), {}).update(found)
    write(groups, ROOT / "Languages" / "en.json")


if __name__ == "__main__":
    main()
