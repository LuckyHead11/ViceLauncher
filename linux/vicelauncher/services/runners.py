"""RunnerCatalog: ports the tracker does not list.

Three layers, later ones winning: the copy shipped beside the launcher (`runners.json`), the cached
remote list, and the user's own additions in `~/.local/share/ViceLauncher/runners/index.json`.
That is the same order the Windows build merges them in. A cached entry updates a shipped one's
numbers and notes, but the shipped install recipe (source, prep, run) wins: a cache that is behind
the release must not put a port back on a source that no longer updates.
"""

from __future__ import annotations

import json
import os
import re
import time
from typing import List, Optional

from .. import REPO_ROOT
from ..model import Effort, Recipe, RunnerEntry
from . import http, paths
from .fs_util import write_atomic

REMOTE_URL = "https://raw.githubusercontent.com/LuckyHead11/ViceLauncher/main/runners.json"
SAFE_ID = re.compile(r"^[a-z0-9][a-z0-9._-]{0,40}$")
RESERVED = {"con", "prn", "aux", "nul", *(f"com{i}" for i in range(1, 10)), *(f"lpt{i}" for i in range(1, 10))}


def _read(path: str) -> List[RunnerEntry]:
    try:
        with open(path, encoding="utf-8-sig") as f:
            data = json.load(f)
    except (OSError, ValueError):
        return []
    # Older builds, and a hand-written file, can hold one entry without the list around it.
    if isinstance(data, dict):
        data = [data]
    if not isinstance(data, list):
        return []
    out: List[RunnerEntry] = []
    for item in data:
        if not isinstance(item, dict):
            continue
        entry = RunnerEntry.from_json(item)
        entry.id = (entry.id or "").strip().lower()
        if not SAFE_ID.match(entry.id) or entry.id in RESERVED:
            continue
        entry.recipe.id = entry.id
        if not entry.recipe.repo.strip():
            entry.recipe.repo = entry.repo
        if not entry.recipe.branch.strip():
            entry.recipe.branch = entry.branch or "main"
        out.append(entry)
    return out


def dir_path() -> str:
    return os.path.join(paths.local_root(), "runners")


def index_file() -> str:
    return os.path.join(dir_path(), "index.json")


def cache_file() -> str:
    return os.path.join(paths.local_root(), "cache", "runners.json")


def shipped_file() -> str:
    return os.path.join(REPO_ROOT, "runners.json")


def _cache_fresh() -> bool:
    """A cache downloaded after the shipped list may carry newer repository links."""
    try:
        return os.path.getmtime(cache_file()) > os.path.getmtime(shipped_file())
    except OSError:
        return False


def all_entries() -> List[RunnerEntry]:
    merged: dict = {}
    fresh_cache = _cache_fresh()
    for path in (shipped_file(), cache_file(), index_file()):
        for entry in _read(path):
            previous = merged.get(entry.id.lower())
            if previous is not None and path == cache_file():
                # The cached list may be behind this release. Keep the shipped install recipe so
                # a fix (Darner's release source, for one) survives it; the cache still updates the
                # numbers and notes. It must not rename a port this build ships either
                # (CNF-AMD became Larpcity AMD).
                if previous.name.strip():
                    entry.name = previous.name
                # Repository links move (Larpcity to git.larpcity.xyz, Vodka and Larp-AMD to
                # git.gtahub.st): a stale cached list must not put the old link back, while a
                # cache downloaded after this build can bring a newer link in.
                if fresh_cache:
                    if not entry.repo.strip():
                        entry.repo = previous.repo
                    if not entry.recipe.repo.strip():
                        entry.recipe.repo = previous.recipe.repo
                    if not entry.recipe.homepage.strip():
                        entry.recipe.homepage = previous.recipe.homepage
                else:
                    if previous.repo.strip():
                        entry.repo = previous.repo
                    if previous.recipe.repo.strip():
                        entry.recipe.repo = previous.recipe.repo
                    if previous.recipe.homepage.strip():
                        entry.recipe.homepage = previous.recipe.homepage
                if previous.recipe.links:
                    entry.recipe.links = previous.recipe.links
                if previous.recipe.notice.title or previous.recipe.notice.text or previous.recipe.notice.url:
                    entry.recipe.notice = previous.recipe.notice
                entry.recipe.source = previous.recipe.source
                entry.recipe.prep = previous.recipe.prep
                entry.recipe.run = previous.recipe.run
                if previous.recipe.files:
                    entry.recipe.files = previous.recipe.files
                if previous.recipe.setup_tools:
                    entry.recipe.setup_tools = previous.recipe.setup_tools
                if previous.recipe.setup_pkgconfig:
                    entry.recipe.setup_pkgconfig = previous.recipe.setup_pkgconfig
                if previous.recipe.writable:
                    entry.recipe.writable = previous.recipe.writable
                if previous.recipe.saves:
                    entry.recipe.saves = previous.recipe.saves
                if previous.recipe.shader_prep.is_configured:
                    entry.recipe.shader_prep = previous.recipe.shader_prep
                if previous.recipe.flags:
                    entry.recipe.flags = previous.recipe.flags
                if previous.platform and not entry.platform:
                    entry.platform = previous.platform
                if previous.linux_fit and not entry.linux_fit:
                    entry.linux_fit = previous.linux_fit
                if previous.gpu and not entry.gpu:
                    entry.gpu = previous.gpu
            merged[entry.id.lower()] = entry
    return list(merged.values())


def find(pid: str) -> Optional[RunnerEntry]:
    key = (pid or "").lower()
    return next((e for e in all_entries() if e.id.lower() == key), None)


def has(pid: str) -> bool:
    return find(pid) is not None


def recipe(pid: str) -> Optional[Recipe]:
    entry = find(pid)
    if entry is None:
        return None
    recipe = entry.recipe
    recipe.id = entry.id
    if not recipe.repo.strip():
        recipe.repo = entry.repo
    return recipe


def to_effort(entry: RunnerEntry) -> Effort:
    """Build the port row for a runner: shipped and user runners stay first-class ports."""
    from . import score as _score
    effort = Effort(
        id=entry.id, name=entry.name or entry.id,
        repo=(entry.recipe.repo if entry.recipe else "") or entry.repo or "",
        platform=entry.platform or "", linux_fit=int(entry.linux_fit or 0),
        approach=entry.approach or "", summary=entry.notes or "",
        gpu=list(entry.gpu or []), verified=bool(entry.verified),
        fps=float(entry.fps or 0), render=float(entry.render or 0),
        story=float(entry.story or 0), stability=float(entry.stability or 0),
        loads=1.0 if (entry.fps or 0) > 0 else 0.0,
        boots=1.0 if (entry.fps or 0) > 0 else 0.0,
        menu=1.0 if (entry.fps or 0) > 0 else 0.0,
        world=1.0 if (entry.fps or 0) > 0 else 0.0,
        playable=1.0 if (entry.fps or 0) > 0 else 0.0,
    )
    effort.percent = float(entry.percent or 0) or _score.percent(effort)
    return effort


def is_user_entry(pid: str) -> bool:
    return any(e.id.lower() == (pid or "").lower() for e in _read(index_file()))


def merge_into(ordered: List[Effort], entries: Optional[List[RunnerEntry]] = None) -> None:
    """Appends every shipped/user runner not already represented by id or repository."""
    from . import portwatch
    existing_ids = {(e.id or "").lower() for e in ordered}
    existing_repos = {portwatch.repo_key(e.repo) for e in ordered if e.repo}
    for entry in (entries if entries is not None else all_entries()):
        if not entry.id or entry.id.lower() in existing_ids:
            continue
        effort = to_effort(entry)
        rk = portwatch.repo_key(effort.repo)
        if rk and rk in existing_repos:
            continue
        ordered.append(effort)
        existing_ids.add(effort.id.lower())
        if rk:
            existing_repos.add(rk)


def _user_entries() -> List[RunnerEntry]:
    return _read(index_file())


def save_user_entry(entry: RunnerEntry) -> None:
    entry.id = (entry.id or "").strip().lower()
    if not SAFE_ID.match(entry.id) or entry.id in RESERVED:
        raise RuntimeError("That id is not usable: use lower-case letters, digits, dots or dashes.")
    entries = [e for e in _user_entries() if e.id != entry.id]
    entries.append(entry)
    os.makedirs(dir_path(), exist_ok=True)
    write_atomic(index_file(), json.dumps([e.to_json() for e in entries], indent=2, ensure_ascii=False))


def remove_user_entry(pid: str) -> None:
    entries = [e for e in _user_entries() if e.id.lower() != (pid or "").lower()]
    os.makedirs(dir_path(), exist_ok=True)
    write_atomic(index_file(), json.dumps([e.to_json() for e in entries], indent=2, ensure_ascii=False))


def refresh() -> bool:
    """Downloads the maintained list; failure keeps whatever is cached or shipped."""
    try:
        status, _h, body = http.request(REMOTE_URL + f"?v={int(time.time())}", timeout=20)
        if status != 200:
            return False
        data = json.loads(body.decode("utf-8", errors="replace"))
        if not isinstance(data, list):
            return False
        os.makedirs(os.path.dirname(cache_file()), exist_ok=True)
        write_atomic(cache_file(), json.dumps(data, indent=2, ensure_ascii=False))
        return True
    except Exception:  # noqa: BLE001 - the shipped copy is the fallback
        return False
