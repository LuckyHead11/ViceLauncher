"""The last Play screen, kept so a cold start shows it while the trackers are read."""

from __future__ import annotations

import json
import os
from typing import Optional

from . import paths

FILE = "play.json"


def _path() -> str:
    return os.path.join(paths.local_root(), "cache", FILE)


def load() -> Optional[dict]:
    try:
        with open(_path(), encoding="utf-8") as f:
            data = json.load(f)
        return data if isinstance(data, dict) and data.get("title") else None
    except (OSError, ValueError):
        return None


def save(snapshot: dict) -> None:
    try:
        path = _path()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        part = path + ".part"
        with open(part, "w", encoding="utf-8") as f:
            json.dump(snapshot, f, separators=(",", ":"))
        os.replace(part, path)
    except OSError:
        # a cache is a convenience; it must never break the screen
        pass
