"""FlagScanner: finds the options a build documents, from the recipe and the project's README.

Running the executable with --help is deliberately not done: it would start a GUI build for real.
"""

from __future__ import annotations

import re
from typing import Iterable, List, Optional

from ..model import FlagOption, Recipe
from . import http

IGNORED = {s.lower() for s in (
    "--release", "--locked", "--features", "--workspace", "--bins", "--all",
    "--profile", "--manifest-path", "--target", "--jobs", "--verbose", "--quiet",
    "--version", "--help", "--no-default-features", "--color", "--offline", "--frozen")}

FLAG_RX = re.compile(r"(?<![\w-])--[A-Za-z][A-Za-z0-9_-]*")
PREFIX_RX = re.compile(r"^[\s|\-*`#>(\[]*$")

# A README documents its build tooling next to its runtime flags. These lines are the tooling.
DEV_TOOLING = ("python", "cargo ", "npm ", "scripts/", "build_native", ".venv", "target\\release",
               "inspect ", " boot ", "pip ")


def from_readme(text: str) -> List[FlagOption]:
    found: List[FlagOption] = []
    seen = set()
    for raw in text.split("\n"):
        line = raw.strip()
        if not line:
            continue
        low = line.lower()
        if any(w in low for w in DEV_TOOLING):
            continue
        for m in FLAG_RX.finditer(line):
            key = m.group(0)
            if key.lower() in IGNORED or key.lower() in seen:
                continue
            seen.add(key.lower())
            if len(found) >= 16:
                break
            # Only a flag that leads the line or a table cell reads as "this is an option".
            if not PREFIX_RX.match(line[:m.start()]):
                continue
            after = line[m.end():]
            found.append(FlagOption(key=key, label=key, desc=_clean(after),
                                    kind="Value" if _takes_value(after) else "Switch"))
    return found


def merge(*sets: Iterable[FlagOption]) -> List[FlagOption]:
    merged: List[FlagOption] = []
    seen = set()
    for s in sets:
        for flag in s:
            k = (flag.key or "").strip()
            if not k or k.lower() in seen:
                continue
            seen.add(k.lower())
            merged.append(flag)
    return merged


def fetch_readme(recipe: Recipe) -> Optional[str]:
    if not recipe.repo.strip():
        return None
    url = recipe.readme_url
    if not url:
        return None
    try:
        text = http.get_text(url, timeout=15)
        return text[:200_000]
    except Exception:  # noqa: BLE001
        return None


def scan(recipe: Recipe, readme_text: Optional[str]) -> List[FlagOption]:
    sets = [recipe.flags]
    if readme_text and readme_text.strip():
        sets.append(from_readme(readme_text))
    return merge(*sets)


def _takes_value(after: str) -> bool:
    t = after.lstrip()
    return t.startswith("<") or t.startswith("(") or bool(re.match(r"^\s+[A-Z][A-Z_]{2,}", after))


def _clean(line: str) -> str:
    s = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", line)
    s = re.sub(r"!\[[^\]]*\]\([^)]*\)", "", s)
    s = s.replace("**", "").replace("__", "").replace("`", "").replace("|", " ")
    s = re.sub(r"^[\-*\d.)>\s]+", "", s)
    s = re.sub(r"\s+", " ", s).strip()
    return s if len(s) <= 130 else s[:129].rstrip() + "…"
