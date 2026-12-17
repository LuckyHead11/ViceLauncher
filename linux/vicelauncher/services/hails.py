"""vi.hails.app's port ladder, read from the plain-text file the site publishes for tools.

The page needs scripts to render the table, and the site's own text asks tools to read this file
rather than fetch the page; its JSON API is deliberately not used. The ladder only changes every
ten minutes and the site asks for at most one fetch in that time, so a copy younger than that is
reused.
"""

from __future__ import annotations

import os
import re
import time
from typing import List, Optional, Tuple

from ..model import Effort
from . import http, paths

URL = "https://vi.hails.app/llms.txt"
SOURCE = "https://vi.hails.app/#overview"
TAKE = 15
FRESH_SECONDS = 600

# "| 4 | [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | 63% | 9 of 25 | ... |"
ROW = re.compile(r"^\|\s*(\d+)\s*\|\s*\[(.+?)\]\((https?://[^)\s]+)\)\s*\|"
                 r"\s*(\d+(?:\.\d+)?)%\s*\|\s*(\d+)\s+of\s+(\d+)\s*\|")

WARNING = f"From {SOURCE} — listed there, not tested to work by this launcher."


def cache_path() -> str:
    return os.path.join(paths.local_root(), "cache", "hails.txt")


def repo_from_url(url: str) -> str:
    """'https://github.com/Owner/Repo.git' as 'Owner/Repo'; Gitea mirrors named
    github/Owner--Repo keep the GitHub pair, and a bare host prefix is dropped."""
    text = (url or "").strip()
    at = text.find("://")
    if at >= 0:
        slash = text.find("/", at + 3)
        if slash < 0:
            return ""
        text = text[slash + 1:]
    else:
        slash = text.find("/")
        first = text[:slash] if slash > 0 else text
        if "." in first or ":" in first:
            text = "" if slash < 0 else text[slash + 1:]
    text = text.strip("/")
    if text.lower().endswith(".git"):
        text = text[:-4]
    parts = [p for p in text.split("/") if p]
    if len(parts) < 2:
        return ""
    if parts[0].lower() == "github" and "--" in parts[1]:
        left, right = parts[1].split("--", 1)
        if left and right:
            return left + "/" + right
    return parts[0] + "/" + parts[1]


def repo_key(repo: str) -> str:
    return repo_from_url(repo).lower()


def id_from_repo(repo: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", (repo or "").lower())
    slug = re.sub(r"-{2,}", "-", slug).strip("-")
    return slug or "hails-port"


def parse(text: str) -> List[Effort]:
    """The table as efforts, best first, capped at TAKE. Rows without a repository are dropped."""
    found: List[Effort] = []
    for line in (text or "").split("\n"):
        m = ROW.match(line.strip())
        if not m:
            continue
        repo = repo_from_url(m.group(3))
        if not repo:
            continue
        percent = float(m.group(4))
        milestones = int(m.group(5))
        total = int(m.group(6))
        found.append(Effort(
            id=id_from_repo(repo),
            name=m.group(2).strip(),
            repo=repo,
            # The ladder is reported on NVIDIA cards; that is the card a reader should assume.
            gpu=["NVIDIA"],
            percent=percent,
            # The milestones the site counts are the only completeness figure it publishes.
            render=(milestones / total) if total else 0,
            rank=int(m.group(1)),
            summary=(f"Listed by vi.hails.app at {percent:g}% "
                     f"({milestones} of {total} milestones)."),
            from_hails=True,
        ))
    found.sort(key=lambda e: e.rank)
    return found[:TAKE]


def load(force: bool = False) -> Tuple[List[Effort], bool, Optional[str]]:
    """(ports, offline, error). A stale copy is better than no rows when the download fails."""
    cache = cache_path()
    try:
        fresh = os.path.isfile(cache) and time.time() - os.path.getmtime(cache) < FRESH_SECONDS
    except OSError:
        fresh = False

    if not force and fresh:
        ports = _parse_file(cache)
        if ports:
            return ports, False, None

    try:
        text = http.get_text(URL, timeout=20)
        ports = parse(text)
        if not ports:
            raise RuntimeError("the ladder carried no usable ports")
        try:
            os.makedirs(os.path.dirname(cache), exist_ok=True)
            with open(cache, "w", encoding="utf-8") as f:
                f.write(text)
        except OSError:
            pass
        return ports, False, None
    except Exception as ex:  # noqa: BLE001
        return _parse_file(cache), True, str(ex)


def _parse_file(path: str) -> List[Effort]:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return parse(f.read())
    except OSError:
        return []
