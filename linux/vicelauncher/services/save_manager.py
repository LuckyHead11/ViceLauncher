"""The save library: named saves per port, pre-made saves that ship with a port, and restore.

A slot is a zip of the port's save folder, so restoring is the same operation as importing. The
library lives with the launcher, not in the port folder, so uninstalling a port keeps the saves.
The Windows app has the same model in Services/SaveManager.cs; keep the two in step.
"""

from __future__ import annotations

import datetime as _dt
import json
import os
import shutil
import zipfile
from dataclasses import asdict, dataclass
from typing import Callable, List, Optional

from ..model import Recipe, Settings
from . import paths, saves


@dataclass
class SaveSlot:
    id: str = ""
    name: str = ""
    note: str = ""
    created: str = ""
    archive: str = ""
    bytes: int = 0

    @property
    def created_at(self) -> _dt.datetime:
        try:
            return _dt.datetime.fromisoformat(self.created)
        except ValueError:
            return _dt.datetime.min

    @property
    def created_text(self) -> str:
        return self.created_at.strftime("%d %b %Y, %H:%M") if self.created else ""

    @property
    def size_text(self) -> str:
        return size_text(self.bytes)

    @property
    def detail(self) -> str:
        parts = [self.created_text, self.size_text]
        if (self.note or "").strip():
            parts.append(self.note.strip())
        return " · ".join(part for part in parts if part)


@dataclass
class PremadeSave:
    name: str = ""
    path: str = ""
    bytes: int = 0
    made: str = ""

    @property
    def made_text(self) -> str:
        try:
            return _dt.datetime.fromisoformat(self.made).strftime("%d %b %Y")
        except ValueError:
            return ""

    @property
    def detail(self) -> str:
        size = size_text(self.bytes)
        return f"Made {self.made_text} · {size}" if self.made_text else size


def size_text(n: int) -> str:
    if n >= 1 << 30:
        return f"{n / (1 << 30):.1f} GB"
    if n >= 1 << 20:
        return f"{n / (1 << 20):.1f} MB"
    if n >= 1 << 10:
        return f"{max(1, n // 1024)} KB"
    return f"{n} B"


def root(settings: Settings, pid: str) -> str:
    return os.path.join(paths.local_root(), "saves", pid)


def save_folder(settings: Settings, pid: str, recipe: Optional[Recipe]) -> str:
    return saves.saves_root(settings, pid, recipe)


def slots(settings: Settings, pid: str) -> List[SaveSlot]:
    folder = root(settings, pid)
    items = _read(folder)

    # Slots imported before the credit was dropped carry its note; keep the note, drop the name.
    changed = False
    for slot in items:
        if "AmericasLauncher" in (slot.note or ""):
            slot.note = slot.note.replace("Pre-made save by AmericasLauncher.", "Pre-made save.")
            changed = True
    if changed:
        _write(folder, items)

    # A slot whose archive was deleted elsewhere must not stay on the list.
    kept = [slot for slot in items if os.path.isfile(os.path.join(folder, slot.archive))]
    if len(kept) != len(items):
        _write(folder, kept)

    return sorted(kept, key=lambda slot: slot.created_at, reverse=True)


def capture(settings: Settings, pid: str, recipe: Optional[Recipe], name: str,
            note: str = "") -> SaveSlot:
    folder = save_folder(settings, pid, recipe)
    files = [f for _base, _dirs, names in os.walk(folder) for f in names] if os.path.isdir(folder) else []
    if not files:
        raise RuntimeError("This port has no saves to keep yet.")

    slot = _new(settings, pid, name, note)
    target = os.path.join(root(settings, pid), slot.archive)
    _zip_folder(folder, target)
    slot.bytes = os.path.getsize(target)
    _add(settings, pid, slot)
    return slot


def import_source(settings: Settings, pid: str, source: str, name: str, note: str = "") -> SaveSlot:
    slot = _new(settings, pid, name, note)
    target = os.path.join(root(settings, pid), slot.archive)

    if os.path.isdir(source):
        _zip_folder(_save_base(source), target)
    elif os.path.isfile(source):
        if not zipfile.is_zipfile(source):
            raise RuntimeError("That is not a zip archive.")
        _write_normalized(source, target)
    else:
        raise RuntimeError("That file or folder is not there.")

    slot.bytes = os.path.getsize(target)
    _add(settings, pid, slot)
    return slot


def apply(settings: Settings, pid: str, recipe: Optional[Recipe], slot: SaveSlot,
          log: Callable[[str], None] = lambda _l: None) -> int:
    archive = os.path.join(root(settings, pid), slot.archive)
    if not os.path.isfile(archive):
        raise RuntimeError("That save's archive is missing from the library.")
    return saves.import_zip(settings, pid, slot.name, archive, recipe, log)


def export(settings: Settings, pid: str, slot: SaveSlot, target: str) -> None:
    archive = os.path.join(root(settings, pid), slot.archive)
    if not os.path.isfile(archive):
        raise RuntimeError("That save's archive is missing from the library.")
    shutil.copyfile(archive, target)


def rename(settings: Settings, pid: str, slot: SaveSlot, name: str, note: str) -> None:
    folder = root(settings, pid)
    items = _read(folder)
    for item in items:
        if item.id == slot.id:
            item.name = (name or "").strip() or item.name
            item.note = (note or "").strip()
            slot.name, slot.note = item.name, item.note
            break
    _write(folder, items)


def delete(settings: Settings, pid: str, slot: SaveSlot) -> None:
    folder = root(settings, pid)
    items = [item for item in _read(folder) if item.id != slot.id]
    _write(folder, items)
    try:
        os.remove(os.path.join(folder, slot.archive))
    except OSError:
        pass


def premade_dirs(pid: str) -> List[str]:
    """The port's own saves, then the ones that work with every port."""
    here = os.path.dirname(os.path.abspath(__file__))          # …/linux/vicelauncher/services
    package = os.path.dirname(os.path.dirname(here))           # …/linux
    app_root = os.path.dirname(package)                        # the folder holding linux/ and Saves/
    out: List[str] = []
    for base in (app_root, package):
        for folder in (os.path.join(base, "Saves", pid), os.path.join(base, "Saves", "common")):
            if os.path.isdir(folder) and folder not in out:
                out.append(folder)
    return out


def premades(pid: str) -> List[PremadeSave]:
    out: List[PremadeSave] = []
    seen = set()
    for folder in premade_dirs(pid):
        for name in os.listdir(folder):
            if not name.lower().endswith(".zip"):
                continue
            if name.lower() in seen:
                continue
            path = os.path.join(folder, name)
            if not os.path.isfile(path):
                continue
            seen.add(name.lower())
            out.append(PremadeSave(name=os.path.splitext(name)[0], path=path,
                                   bytes=os.path.getsize(path), made=_newest_entry(path)))
    return sorted(out, key=lambda save: save.name.lower())


# ----------------------------------------------------------------------------- helpers

def _read(folder: str) -> List[SaveSlot]:
    try:
        with open(os.path.join(folder, "slots.json"), encoding="utf-8") as f:
            data = json.load(f)
        return [SaveSlot(**item) for item in data.get("slots") or [] if isinstance(item, dict)]
    except (OSError, ValueError, TypeError):
        return []


def _write(folder: str, items: List[SaveSlot]) -> None:
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "slots.json"), "w", encoding="utf-8") as f:
        json.dump({"slots": [asdict(item) for item in items]}, f, ensure_ascii=False, indent=2)


def _new(settings: Settings, pid: str, name: str, note: str) -> SaveSlot:
    now = _dt.datetime.now()
    folder = root(settings, pid)
    os.makedirs(folder, exist_ok=True)

    stamp = now.strftime("%Y%m%d-%H%M%S")
    archive = stamp + ".zip"
    n = 2
    while os.path.exists(os.path.join(folder, archive)):
        archive = f"{stamp}-{n}.zip"
        n += 1

    return SaveSlot(id=os.path.splitext(archive)[0],
                    name=(name or "").strip() or "Save " + now.strftime("%d %b %H:%M"),
                    note=(note or "").strip(),
                    created=now.isoformat(timespec="seconds"),
                    archive=archive)


def _add(settings: Settings, pid: str, slot: SaveSlot) -> None:
    folder = root(settings, pid)
    items = _read(folder)
    items.append(slot)
    _write(folder, items)


def _zip_folder(folder: str, target: str) -> None:
    root_path = os.path.abspath(folder)
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as z:
        for base, _dirs, files in os.walk(root_path):
            for name in files:
                full = os.path.join(base, name)
                if not os.path.isfile(full) or os.path.islink(full):
                    continue
                z.write(full, os.path.relpath(full, root_path).replace(os.sep, "/"))


def _save_base(folder: str) -> str:
    """The folder to zip: the folder itself, or its single "saves" child."""
    if os.path.basename(os.path.normpath(folder)).lower() == "saves":
        return folder
    entries = [os.path.join(folder, name) for name in os.listdir(folder)]
    if len(entries) == 1 and os.path.isdir(entries[0]) and os.path.basename(entries[0]).lower() == "saves":
        return entries[0]
    return folder


def _write_normalized(source: str, target: str) -> None:
    """Rewrites an archive with its one "saves" folder removed, and no traversal paths."""
    with zipfile.ZipFile(source) as z:
        members = [info for info in z.infolist() if not info.filename.endswith("/")]
        if not members:
            raise RuntimeError("That archive is empty.")
        names = [info.filename.replace("\\", "/") for info in members]
        prefix = "saves/" if all(name.lower().startswith("saves/") for name in names) else ""

        with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as out:
            for info in members:
                name = info.filename.replace("\\", "/")
                if prefix:
                    name = name[len(prefix):]
                name = name.lstrip("/")
                if not name or not _safe(name):
                    continue
                out.writestr(name, z.read(info))


def _safe(name: str) -> bool:
    return not name.startswith("/") and not (len(name) > 1 and name[1] == ":") \
        and ".." not in name.split("/")


def _newest_entry(archive: str) -> str:
    try:
        with zipfile.ZipFile(archive) as z:
            dates = [info.date_time for info in z.infolist() if not info.filename.endswith("/")]
        if dates:
            return _dt.datetime(*max(dates)).isoformat(timespec="seconds")
    except (OSError, ValueError, zipfile.BadZipFile):
        pass
    return _dt.datetime.fromtimestamp(os.path.getmtime(archive)).isoformat(timespec="seconds")
