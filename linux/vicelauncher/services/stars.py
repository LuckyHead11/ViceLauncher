"""Star counts for the repositories the ports come from.

Build Watch does not publish them and the tracker carries them only for the ports it lists, so
they are read from GitHub once a day and kept in a cache beside the other data. A failure is not
an error: the row simply says nothing.
"""

from __future__ import annotations

import json
import os
import threading
import time
import urllib.error
import urllib.request
from typing import Iterable

from ..model import Effort
from . import debug_log, paths

FRESH = 24 * 3600
BUDGET = 4.0          # seconds a refresh may take before the list is shown without the rest
GITHUB_HOSTS = {"github.com", "www.github.com", "git.gtahub.st"}
_lock = threading.Lock()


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


def lookup_repo(repo: str) -> str:
    """owner/name for repositories GitHub can answer for; empty for other forges."""
    text = (repo or "").strip()
    if not text:
        return ""
    plain = text.split("://", 1)[1] if "://" in text else text
    parts = [part for part in plain.strip("/").split("/") if part]
    if len(parts) < 2:
        return ""
    if len(parts) >= 3 and "." in parts[0] and parts[0].lower() not in GITHUB_HOSTS:
        return ""
    return api_repo(text)


def _items(efforts: Iterable[Effort]) -> list[tuple[Effort, str]]:
    items = [(e, lookup_repo(e.repo)) for e in efforts]
    return [(e, api) for e, api in items if api]


def apply_cached(efforts: Iterable[Effort]) -> None:
    """Fills star counts from the cache only; no request touches the UI thread."""
    items = _items(efforts)
    if not items:
        return
    cache = _load()
    for effort, api in items:
        entry = cache.get(api)
        count = int((entry or {}).get("n") or 0)
        if count:
            effort.stars = count


def fetch(efforts: Iterable[Effort], budget: float = BUDGET) -> dict:
    """Fetches stale or missing star counts in the background and returns api -> count."""
    items = _items(efforts)
    if not items:
        return {}
    with _lock:
        cache = _load()
        now = int(time.time())
        stale: list[str] = []
        for _effort, api in items:
            entry = cache.get(api)
            if not entry or now - int(entry.get("at") or 0) > FRESH:
                if api not in stale:
                    stale.append(api)
        changed = False
        started = time.time()
        for repo in stale:
            if time.time() - started > budget:
                break
            try:
                count = _stars(repo)
            except urllib.error.HTTPError as ex:
                if ex.code in (403, 429):   # out of quota: try again tomorrow
                    break
                debug_log.write("stars", f"{repo}: {ex}")
                count = None
            except Exception as ex:  # noqa: BLE001 - no network, or the repository is gone
                debug_log.write("stars", f"{repo}: {ex}")
                count = None
            # Cache a failed lookup too, so a missing repository is not retried on every start.
            cache[repo] = {"n": int(count) if count is not None else 0, "at": now}
            changed = True
        if changed:
            _save(cache)
        return {api: int((cache.get(api) or {}).get("n") or 0)
                for _effort, api in items if cache.get(api)}
