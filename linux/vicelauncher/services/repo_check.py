"""RepoCheck: is a port's repository still there?

A gone repository does not break an install: the port is marked NUKED, its download is refused, and
what is already on disk keeps running. Results are cached for a day.
"""

from __future__ import annotations

import json
import os
import time
import urllib.error
import urllib.request
from typing import Iterable, List, Optional

from . import paths

TTL = 24 * 3600
TIMEOUT = 8


def _file() -> str:
    return os.path.join(paths.local_root(), "cache", "repos.json")


def _load() -> dict:
    try:
        with open(_file(), encoding="utf-8") as f:
            data = json.load(f)
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def _save(store: dict) -> None:
    try:
        paths.ensure_local()
        os.makedirs(os.path.dirname(_file()), exist_ok=True)
        with open(_file(), "w", encoding="utf-8") as f:
            json.dump(store, f)
    except OSError:
        pass


def _url(repo: str) -> Optional[str]:
    repo = (repo or "").strip()
    if not repo:
        return None
    if "://" in repo:
        return repo
    parts = repo.split("/")
    if len(parts) >= 3 and "." in parts[0]:
        return "https://" + repo
    if len(parts) != 2:
        return None
    return "https://github.com/" + repo


def _probe(url: str) -> Optional[bool]:
    try:
        request = urllib.request.Request(url, method="HEAD",
                                         headers={"User-Agent": "ViceLauncher/2"})
        with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
            return False if response.status < 400 else None
    except urllib.error.HTTPError as ex:
        if ex.code in (404, 410, 451):
            return True
        return None
    except Exception:  # noqa: BLE001 - offline is not "gone"
        return None


def check_all(efforts: Iterable) -> List[str]:
    """Ids whose repository is gone. Safe to call from a worker thread."""
    store = _load()
    now = time.time()
    gone_ids: List[str] = []
    for effort in efforts:
        url = _url(getattr(effort, "repo", ""))
        if url is None:
            continue
        known = store.get(effort.repo)
        if isinstance(known, dict) and now - float(known.get("at") or 0) < TTL:
            if known.get("gone"):
                gone_ids.append(effort.id)
            continue
        gone = _probe(url)
        if gone is None:
            continue
        store[effort.repo] = {"at": now, "gone": bool(gone)}
        if gone:
            gone_ids.append(effort.id)
    _save(store)
    return gone_ids
