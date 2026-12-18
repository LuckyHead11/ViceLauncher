"""Star counts for the repositories the ports come from.

Build Watch does not publish them and the tracker carries them only for the ports it lists, so
they are read from GitHub once a day and kept in a cache beside the other data. A failure is not
an error: the row simply says nothing.
"""

from __future__ import annotations

import json
import os
import time
import urllib.error
import urllib.request
from typing import Iterable

from ..model import Effort
from . import debug_log, paths

FRESH = 24 * 3600
BUDGET = 4.0          # seconds a refresh may take before the list is shown without the rest


def cache_path() -> str:
    return os.path.join(paths.local_root(), "cache", "stars.json")


def _load() -> dict:
    try:
        with open(cache_path(), encoding="utf-8") as f:
            data = json.load(f)
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def _save(cache: dict) -> None:
    try:
        paths.ensure_local()
        os.makedirs(os.path.dirname(cache_path()), exist_ok=True)
        with open(cache_path(), "w", encoding="utf-8") as f:
            json.dump(cache, f)
    except OSError:
        pass


def _stars(repo: str, timeout: float = 5.0) -> int | None:
    """The repository's star count, or None when it cannot be read."""
    request = urllib.request.Request(
        f"https://api.github.com/repos/{repo}",
        headers={
            "User-Agent": "ViceLauncher/1.2 (Linux; +desktop launcher)",
            "Accept": "application/vnd.github+json",
        })
    with urllib.request.urlopen(request, timeout=timeout) as res:
        data = json.loads(res.read().decode("utf-8", "replace"))
    value = data.get("stargazers_count")
    return int(value) if isinstance(value, int) else None


def api_repo(repo: str) -> str:
    """owner/name out of a pair, a github.com URL, or a Gitea/GitLab/Codeberg URL."""
    text = (repo or "").strip()
    if "://" in text:
        text = text.split("://", 1)[1]
    parts = [part for part in text.strip("/").split("/") if part]
    if not parts:
        return ""
    if len(parts) >= 3 and "." in parts[0]:
        if parts[1].lower() == "github" and "--" in parts[2]:
            left, right = parts[2].split("--", 1)
            owner, name = left, right
        else:
            owner, name = parts[1], parts[2]
    elif len(parts) >= 2:
        owner, name = parts[0], parts[1]
    else:
        return ""
    if name.lower().endswith(".git"):
        name = name[:-4]
    return f"{owner}/{name}" if owner and name else ""


def apply(efforts: Iterable[Effort]) -> None:
    """Fills every effort's stars from the cache, refreshing only what has gone stale."""
    items = [(e, api_repo(e.repo)) for e in efforts]
    items = [(e, api) for e, api in items if api]
    if not items:
        return

    cache = _load()
    now = int(time.time())
    stale: list[str] = []

    for effort, api in items:
        entry = cache.get(api)
        if entry:
            count = entry.get("n") or 0
            if count:
                effort.stars = int(count)
            if now - int(entry.get("at") or 0) > FRESH:
                stale.append(api)
        else:
            stale.append(api)

    if not stale:
        return

    started = time.time()
    changed = False
    for repo in dict.fromkeys(stale):
        if time.time() - started > BUDGET:
            break
        try:
            count = _stars(repo)
        except urllib.error.HTTPError as ex:
            if ex.code in (403, 429):   # out of quota: try again tomorrow
                break
            continue
        except Exception as ex:  # noqa: BLE001 - no network, or the repository is gone
            debug_log.write("stars", f"{repo}: {ex}")
            continue
        if count is None:
            continue
        cache[repo] = {"n": count, "at": now}
        changed = True
        for effort, api in items:
            if api == repo:
                effort.stars = count

    if changed:
        _save(cache)
