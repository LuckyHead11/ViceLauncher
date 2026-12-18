"""buildwatch.online's build list, read from the data file its own page loads (builds.js).

It is the launcher's primary source: every build it carries comes from here with the site's
measured score, and a port that also appears in the tracker keeps these numbers, not the tracker's.
"""

from __future__ import annotations

import glob
import json
import os
import re
import time
import urllib.error
import urllib.request
from typing import Dict, List, Optional, Tuple

from .. import REPO_ROOT
from ..model import Effort
from . import debug_log, paths

URL = "https://buildwatch.online/builds.js"
FRESH = 10 * 60
SNAPSHOT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data",
                        "buildwatch-2026-12-17.json")

_by_repo: Optional[Dict[str, str]] = None


def cache_path() -> str:
    return os.path.join(paths.local_root(), "cache", "buildwatch.js")


def slug(name: str) -> str:
    text = "".join(c if c.isalnum() else "-" for c in (name or "").strip().lower())
    return "-".join(part for part in text.split("-") if part) or "buildwatch-port"


_SWEARING = re.compile(r"\b(?:bull)?shit\b|\bfuck\w*|\bcrap\b|\bdamn\b|\bbitch\w*", re.I)


def _tidy(line: str) -> str:
    """Build Watch's pros and cons are written by other people; the wording is cleaned before it
    reaches this launcher, so nobody's profanity ends up on the board."""
    def swap(match) -> str:
        word = match.group(0).lower()
        if word == "bullshit":
            return "nonsense"
        if word.startswith("fuck"):
            return "mess"
        if word == "crap":
            return "rubbish"
        if word == "damn":
            return "very"
        return "poor"
    return _SWEARING.sub(swap, line or "")


FORGES = ("github.com", "www.github.com", "git.gtahub.st", "git.larpcity.xyz", "gitlab.com", "codeberg.org")


def repo_of(url: str) -> str:
    """owner/name on GitHub; host/owner/name on another known forge (JAXE is on git.gtahub.st).

    A link that is not a repository (a forum thread, a status page) is not turned into one.
    """
    from urllib.parse import urlparse
    text = (url or "").strip()
    if not text:
        return ""
    if "://" not in text:
        text = "https://" + text.lstrip("/")
    parsed = urlparse(text)
    host = (parsed.hostname or "").lower()
    if host not in FORGES:
        return ""
    parts = [p for p in parsed.path.strip("/").split("/") if p]
    if len(parts) < 2:
        return ""
    name = f"{parts[0]}/{parts[1]}"
    return name if host in ("github.com", "www.github.com") else f"{host}/{name}"


def _repo_aliases(raw: str) -> List[str]:
    """Every key a repository URL can match by: its own form, the original GitHub pair for a
    git.gtahub.st github/<owner>--<name> mirror, and a bare owner/name."""
    key = (raw or "").strip().lower().rstrip("/")
    if "://" in key:
        key = key.split("://", 1)[1]
    if key.startswith("www."):
        key = key[4:]
    if not key:
        return []
    out = [key]
    if key.endswith(".git"):
        key = key[:-4]
        out.append(key)
    parts = key.split("/")
    if len(parts) == 2:
        out.append("github.com/" + key)
        return out
    if len(parts) != 3:
        return out
    host, owner, name = parts
    if host == "git.gtahub.st" and owner == "github" and "--" in name:
        left, right = name.split("--", 1)
        if left and right:
            out.extend([left + "/" + right, "github.com/" + left + "/" + right])
    if host in FORGES:
        out.append(owner + "/" + name)
        if host not in ("github.com", "www.github.com"):
            out.append("github.com/" + owner + "/" + name)
    return out


def _add_repo_aliases(mapping: Dict[str, str], url: str, rid: str) -> None:
    if not (url or "").strip() or not rid:
        return
    for alias in _repo_aliases(url):
        mapping[alias] = rid


def id_for_repo(repo: str) -> Optional[str]:
    """The recipe id that installs this repository, when the launcher ships one."""
    global _by_repo
    if not (repo or "").strip():
        return None
    if _by_repo is None:
        _by_repo = _build_repo_map()
    for alias in _repo_aliases(repo):
        if alias in _by_repo:
            return _by_repo[alias]
    return None


def _build_repo_map() -> Dict[str, str]:
    mapping: Dict[str, str] = {}
    for path in sorted(glob.glob(os.path.join(REPO_ROOT, "Recipes", "*.json"))):
        name = os.path.basename(path)[:-5]
        if name.startswith("_"):
            continue
        try:
            data = json.load(open(path, encoding="utf-8"))
        except (OSError, ValueError):
            continue
        rid = data.get("id") or name
        _add_repo_aliases(mapping, data.get("repo") or "", rid)
        _add_repo_aliases(mapping, data.get("homepage") or "", rid)

    try:
        from . import runners
        for entry in runners.all_entries():
            repo = (entry.recipe.repo if entry.recipe else "") or entry.repo or ""
            _add_repo_aliases(mapping, repo, entry.id)
            if entry.recipe:
                _add_repo_aliases(mapping, entry.recipe.homepage or "", entry.id)
    except Exception:  # noqa: BLE001 - the recipe map is still useful without the runner list
        pass
    return mapping


def _text(value) -> str:
    return value.strip() if isinstance(value, str) else ""


def _strings(value) -> List[str]:
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [item for item in value if isinstance(item, str)]
    return []


def _number(text: str) -> float:
    digits = "".join(c for c in str(text) if c.isdigit() or c == ".")
    try:
        return float(digits) if digits else 0.0
    except ValueError:
        return 0.0


def parse(text: str) -> List[Effort]:
    start, end = text.find("{"), text.rfind("}")
    if start < 0 or end <= start:
        return []
    try:
        data = json.loads(text[start:end + 1])
    except ValueError:
        return []

    ports: List[Effort] = []
    for project in data.get("projects") or []:
        if not isinstance(project, dict):
            continue
        try:
            name = _text(project.get("name"))
            if not name:
                continue
            # A build with no repository is kept: the merge looks for a recipe that installs it from
            # somewhere else (Whiplash is hosted by the board itself).
            repo = repo_of(_text(project.get("url")))
            vendors = [v.lower() for v in _strings(project.get("vendor"))]
            score = _number(project.get("score"))
            metrics = project.get("metrics") or {}
            if not isinstance(metrics, dict):
                metrics = {}

            effort = Effort(
            id=slug(name),
            name=name,
            repo=repo,
            summary=_text(project.get("desc")),
            approach=_text(project.get("status")),
            gpu=[label for key, label in (("amd", "AMD"), ("nvidia", "NVIDIA"), ("intel", "Intel"))
                 if key in vendors],
            highlights=[_tidy(line) for line in (project.get("pros") or []) if isinstance(line, str)],
            blockers=[_tidy(line) for line in (project.get("cons") or []) if isinstance(line, str)],
            fps=_number(metrics.get("fps", "")),
            story=_number(metrics.get("story", "")) / 100.0,
            render=_number(metrics.get("graphics", "")) / 100.0,
            stability=_number(metrics.get("stability", "")) / 100.0,
            from_buildwatch=True,
            verified=bool(project.get("verified")),
            manual_score=score if score > 0 else None,
            percent=score,
                loads=1, boots=1, menu=1, world=1, playable=1,
            )
            ports.append(effort)
        except Exception:  # noqa: BLE001 - one entry the site changed shape of must not hide the rest
            continue

    ports.sort(key=lambda e: -e.percent)
    return ports


def load_snapshot() -> List[Effort]:
    """The Build Watch list as it stood on 2026-12-17, saved with this version."""
    try:
        return parse(open(SNAPSHOT, encoding="utf-8").read())
    except OSError:
        return []


def load(force: bool = False) -> Tuple[List[Effort], bool, Optional[str]]:
    """Returns (ports, offline, error). A fresh cached copy is reused for ten minutes."""
    paths.ensure_local()
    cache = cache_path()
    fresh = os.path.exists(cache) and (time.time() - os.path.getmtime(cache)) < FRESH

    if not force and fresh:
        try:
            cached = parse(open(cache, encoding="utf-8").read())
            if cached:
                return cached, False, None
        except OSError:
            pass

    try:
        request = urllib.request.Request(
            URL, headers={"User-Agent": "ViceLauncher/1.2 (Linux; +desktop launcher)"})
        with urllib.request.urlopen(request, timeout=20) as res:
            text = res.read().decode("utf-8", "replace")
        ports = parse(text)
        if not ports:
            raise ValueError("the list carried no usable builds")
        os.makedirs(os.path.dirname(cache), exist_ok=True)
        with open(cache, "w", encoding="utf-8") as out:
            out.write(text)
        return ports, False, None
    except Exception as ex:  # noqa: BLE001
        debug_log.write("buildwatch", f"read failed: {ex}")
        try:
            cached = parse(open(cache, encoding="utf-8").read())
        except OSError:
            cached = []
        return cached, not cached, str(ex)
