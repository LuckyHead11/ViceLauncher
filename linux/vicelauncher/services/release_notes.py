"""The launcher's own GitHub releases, for the Play screen's What's New list.

GitHub is asked once; the answer is kept on disk for half a day, so the card still fills on a bad
network. A draft or pre-release is not shown: this is about what users actually got.
"""

from __future__ import annotations

import html
import json
import os
import re
import time
import urllib.request
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from typing import List, Optional

from . import paths
from .update_checker import GitHubApi

REPO = "LuckyHead11/ViceLauncher"
URL = f"https://api.github.com/repos/{REPO}/releases?per_page=6"
ATOM_URL = f"https://github.com/{REPO}/releases.atom"
ALL_URL = f"https://github.com/{REPO}/releases"
CACHE_SECONDS = 6 * 3600

_HTML_LINK = re.compile(r'<a\s+[^>]*href="[^"]*"[^>]*>(.*?)</a>', re.I)
_HTML_TAG = re.compile(r"<[^>]+>", re.I)


def _plain(line: str) -> str:
    """The release notes carry a small HTML header (logo, links); show its text, not tags."""
    line = _HTML_LINK.sub(r"\1", line)
    line = _HTML_TAG.sub("", line)
    return html.unescape(line).strip()


@dataclass
class ReleaseNote:
    tag: str
    name: str
    published: Optional[str]
    body: str
    url: str

    @property
    def summary(self) -> str:
        for line in (self.body or "").splitlines():
            text = _plain(line.strip().lstrip("#-*> "))
            if not text or text.startswith("|") or text.startswith("!"):
                continue
            return text.replace("**", "").replace("`", "")[:180]
        return self.name

    @property
    def body_text(self) -> str:
        lines: List[str] = []
        for raw in (self.body or "").splitlines():
            line = _plain(raw.strip())
            if not line:
                if lines and lines[-1]:
                    lines.append("")
                continue
            if line.startswith("![") or line.startswith("|"):
                continue
            line = line.replace("**", "").replace("__", "").replace("`", "")
            line = line.lstrip("#").strip() if line.startswith("#") else line
            if line.lower() == "downloads":
                break
            if line.startswith(("- ", "* ")):
                line = "\u2022 " + line[2:]
            lines.append(line)
        text = "\n".join(lines).strip()
        return text if len(text) <= 1100 else text[:1097].rstrip() + "\u2026"


def _cache_file() -> str:
    return os.path.join(paths.local_root(), "cache", "releases.json")


def _parse(text: str) -> List[ReleaseNote]:
    notes: List[ReleaseNote] = []
    try:
        data = json.loads(text)
    except (ValueError, TypeError):
        return notes
    if not isinstance(data, list):
        return notes
    for item in data:
        if not isinstance(item, dict) or item.get("draft") or item.get("prerelease"):
            continue
        tag = item.get("tag_name") or ""
        if not tag:
            continue
        notes.append(ReleaseNote(tag, item.get("name") or tag, item.get("published_at"),
                                 item.get("body") or "", item.get("html_url") or ALL_URL))
    notes.sort(key=lambda n: n.published or "", reverse=True)
    return notes


def get() -> List[ReleaseNote]:
    """Newest stable releases, cached in memory and on disk. Never raises."""
    cached = _read_cache()
    text = GitHubApi.get(URL)
    if text:
        notes = _parse(text)
        if notes:
            _write_cache(text)
            return notes
    # GitHub's API allows 60 requests an hour per address; the release feed has no such limit.
    atom = _atom_notes()
    return atom or cached


def _atom_notes() -> List[ReleaseNote]:
    try:
        request = urllib.request.Request(ATOM_URL, headers={"User-Agent": "ViceLauncher/2.2"})
        with urllib.request.urlopen(request, timeout=15) as response:
            root = ET.fromstring(response.read())
    except Exception:  # noqa: BLE001 - offline, blocked or malformed: no notes is fine
        return []
    ns = {"a": "http://www.w3.org/2005/Atom"}
    notes: List[ReleaseNote] = []
    for entry in root.findall("a:entry", ns):
        title = (entry.findtext("a:title", "", ns) or "").strip()
        link = entry.find("a:link", ns)
        url = link.get("href") if link is not None else ALL_URL
        if not title:
            continue
        tag = url.rstrip("/").rsplit("/", 1)[-1] if "/releases/tag/" in url else title
        html_text = entry.findtext("a:content", "", ns) or ""
        html_text = re.sub(r"</p\s*>", "\n\n", html_text, flags=re.I)
        html_text = re.sub(r"<br\s*/?>", "\n", html_text, flags=re.I)
        html_text = re.sub(r"<li[^>]*>", "\n\u2022 ", html_text, flags=re.I)
        body = re.sub(r"<[^>]+>", "", html.unescape(html_text))
        body = "\n".join(line.strip() for line in body.splitlines() if line.strip())
        notes.append(ReleaseNote(tag, title, entry.findtext("a:updated", "", ns), body, url))
    return notes[:6]


def _read_cache() -> List[ReleaseNote]:
    try:
        path = _cache_file()
        if not os.path.isfile(path) or time.time() - os.path.getmtime(path) > CACHE_SECONDS * 4:
            return []
        with open(path, encoding="utf-8") as handle:
            return _parse(handle.read())
    except OSError:
        return []


def _write_cache(text: str) -> None:
    try:
        path = _cache_file()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        tmp = path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as handle:
            handle.write(text)
        os.replace(tmp, path)
    except OSError:
        pass
