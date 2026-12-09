"""The notes of the release an automatic update installed, kept across the restart it needs."""

from __future__ import annotations

import json
import os
from dataclasses import dataclass
from typing import Optional

from .. import VERSION
from . import app_updater, paths


@dataclass
class PendingNotes:
    tag: str = ""
    name: str = ""
    notes: str = ""
    url: str = ""


def _file() -> str:
    return os.path.join(paths.local_root(), "update-notes.json")


def save(release: app_updater.AppRelease) -> None:
    """Written before an automatic update takes effect; the next start reads it once."""
    try:
        os.makedirs(paths.local_root(), exist_ok=True)
        with open(_file(), "w", encoding="utf-8") as f:
            json.dump({"tag": release.tag, "name": release.name,
                       "notes": release.notes, "url": release.html_url}, f)
    except OSError:
        # A missing popup is not a reason to keep the update from installing.
        pass


def _same(tag: str, current: str) -> bool:
    def parts(value: str) -> list:
        out = []
        for piece in value.strip().lstrip("vV").split("."):
            try:
                out.append(int(piece))
            except ValueError:
                out.append(0)
        return (out + [0, 0, 0])[:3]

    return parts(tag) == parts(current)


def take() -> Optional[PendingNotes]:
    """The notes, when the update actually landed; otherwise the marker is discarded."""
    try:
        path = _file()
        if not os.path.exists(path):
            return None
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        os.remove(path)
        if not isinstance(data, dict):
            return None
        notes = PendingNotes(str(data.get("tag") or ""), str(data.get("name") or ""),
                             str(data.get("notes") or ""), str(data.get("url") or ""))
        return notes if _same(notes.tag, VERSION) else None
    except (OSError, ValueError):
        return None
