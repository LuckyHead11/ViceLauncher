"""Saves: where a port keeps them, export/import as a zip or a folder, and a backup before import.

The rules match PortTools on Windows: an export is a zip of the port's save folder, an import backs
the current saves up first, and an import never writes outside the save folder (no `..`, no absolute
paths in the archive).
"""

from __future__ import annotations

import datetime as _dt
import os
import re
import shutil
import zipfile
from typing import Callable, List, Optional

from ..model import Recipe, Settings
from . import fs_util, paths


def expand_save_pattern(s: Settings, pid: str, pattern: str) -> str:
    r"""Resolve %LOCALAPPDATA%\darner\data and friends inside the port's Proton prefix.

    Most Windows ports keep saves in the user profile. Under Proton that profile is inside the
    port's own prefix, so one pattern works on both platforms. A native Linux port can name ~.
    """
    raw = (pattern or "").strip().replace("\\", "/")
    had_xdg = "$XDG_DATA_HOME" in raw or "${XDG_DATA_HOME}" in raw
    if had_xdg:
        raw = raw.replace("${XDG_DATA_HOME}", paths.data_home()).replace("$XDG_DATA_HOME", paths.data_home())
    if raw.startswith("~") or had_xdg:
        return os.path.normpath(os.path.expanduser(raw))

    user = os.path.join(paths.port_dir(s, pid), "compatdata", "pfx", "drive_c", "users", "steamuser")
    tokens = {
        "%LOCALAPPDATA%": os.path.join(user, "AppData", "Local"),
        "%APPDATA%": os.path.join(user, "AppData", "Roaming"),
        "%USERPROFILE%": user,
        "%DOCUMENTS%": os.path.join(user, "Documents"),
    }
    out = raw
    for token, value in tokens.items():
        out = re.sub(re.escape(token), value.replace("\\", "/"), out, flags=re.IGNORECASE)
    if "%" in out:
        return ""
    return os.path.normpath(out)


def local_saves_root(s: Settings, pid: str, recipe: Optional[Recipe]) -> str:
    """This port's own save folder, even when shared saving is on (shared is copied in/out)."""
    chosen = ((getattr(s, "save_overrides", None) or {}).get(pid) or "").strip()
    if chosen:
        return os.path.normpath(os.path.expanduser(chosen))

    rel = ((recipe.saves if recipe else "") or "").strip().replace("\\", "/")
    base = paths.port_dir(s, pid)
    if "%" in rel or "$" in rel or rel.startswith("~"):
        resolved = expand_save_pattern(s, pid, rel)
        return resolved or os.path.join(base, "saves")
    root = os.path.normpath(os.path.join(base, rel)) if rel else os.path.join(base, "saves")
    # A recipe must not point the save folder outside the port.
    if not paths.is_inside(root, base):
        return os.path.join(base, "saves")
    return root


def saves_root(s: Settings, pid: str, recipe: Optional[Recipe]) -> str:
    """One shared folder for every port when the setting is on, else this port's own."""
    if s.shared_saves:
        return paths.shared_saves_dir(s)
    return local_saves_root(s, pid, recipe)


def save_root_owners(s: Settings, pid: str, recipe: Optional[Recipe]) -> List[str]:
    """Other port ids whose local save folder resolves to the same directory."""
    target = os.path.normcase(os.path.abspath(local_saves_root(s, pid, recipe)))
    owners = []
    seen = {(pid or "").lower()}
    try:
        from . import recipe_store, runners
        ids = list(recipe_store.all_ids()) + [e.id for e in runners.all_entries()]
        for other in ids:
            oid = (other or "").strip()
            if not oid or oid.lower() in seen:
                continue
            seen.add(oid.lower())
            try:
                if recipe_store.has_recipe(oid):
                    other_recipe = recipe_store.load(oid)
                elif oid.lower() == (pid or "").lower():
                    other_recipe = recipe
                else:
                    continue
                root = local_saves_root(s, oid, other_recipe)
                if os.path.normcase(os.path.abspath(root)) == target:
                    owners.append(oid)
            except Exception:  # noqa: BLE001 - a broken recipe cannot share saves
                continue
    except Exception:  # noqa: BLE001
        pass
    return sorted(set(owners))


def _stamp() -> str:
    return _dt.datetime.now().strftime("%Y%m%d-%H%M%S")


def _copy_newer(source: str, target: str) -> None:
    """Copies files the target does not have or has older, as PortTools does on Windows."""
    for base, _dirs, files in os.walk(source):
        for name in files:
            full = os.path.join(base, name)
            if not os.path.isfile(full) or os.path.islink(full):
                continue
            rel = os.path.relpath(full, source)
            dest = os.path.join(target, rel)
            if os.path.isfile(dest) and os.path.getmtime(dest) >= os.path.getmtime(full):
                continue
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            shutil.copy2(full, dest)


def pull_shared(s: Settings, pid: str, recipe: Optional[Recipe],
                log: Callable[[str], None] = lambda _l: None) -> None:
    """With one save folder for every port on, brings its files into this port before a run.

    Windows has done this in PortTools.PullSharedSaves since shared saves existed; on Linux the
    switch only changed where the Saves window looked, so a port that wrote into its own prefix
    never reached the shared folder (#192).
    """
    if not s.shared_saves:
        return
    shared = paths.shared_saves_dir(s)
    if not os.path.isdir(shared):
        return
    try:
        _copy_newer(shared, local_saves_root(s, pid, recipe))
        log("Shared saves copied in.")
    except OSError as ex:
        log("Could not copy shared saves in: " + str(ex))


def push_shared(s: Settings, pid: str, recipe: Optional[Recipe],
                log: Callable[[str], None] = lambda _l: None) -> None:
    """Writes the port's saves back into the shared folder after a run."""
    if not s.shared_saves:
        return
    local = local_saves_root(s, pid, recipe)
    if not os.path.isdir(local):
        return
    try:
        shared = paths.shared_saves_dir(s)
        os.makedirs(shared, exist_ok=True)
        _copy_newer(local, shared)
        log("Shared saves updated.")
    except OSError as ex:
        log("Could not copy shared saves back: " + str(ex))


def export_zip(s: Settings, pid: str, name: str, recipe: Optional[Recipe],
               log: Callable[[str], None] = lambda _l: None) -> str:
    """Zips the port's saves and returns the archive path."""
    root = local_saves_root(s, pid, recipe)
    out_dir = paths.exports_dir(s)
    os.makedirs(out_dir, exist_ok=True)
    safe = "".join(c if c.isalnum() or c in "-_" else "-" for c in name) or pid
    archive = os.path.join(out_dir, f"{safe}-saves-{_stamp()}.zip")
    count = 0
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for base, _dirs, files in os.walk(root):
            for f in files:
                full = os.path.join(base, f)
                if not os.path.isfile(full) or os.path.islink(full):
                    continue
                rel = os.path.relpath(full, root).replace(os.sep, "/")
                z.write(full, rel)
                count += 1
    log(f"Exported {count} save file(s) to {archive}")
    return archive


def _backup(s: Settings, pid: str, name: str, recipe: Optional[Recipe], log) -> Optional[str]:
    root = local_saves_root(s, pid, recipe)
    if not os.path.isdir(root) or not os.listdir(root):
        return None
    out_dir = os.path.join(paths.exports_dir(s), "backups")
    os.makedirs(out_dir, exist_ok=True)
    safe = "".join(c if c.isalnum() or c in "-_" else "-" for c in name) or pid
    archive = os.path.join(out_dir, f"{safe}-before-import-{_stamp()}.zip")
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for base, _dirs, files in os.walk(root):
            for f in files:
                full = os.path.join(base, f)
                if os.path.isfile(full) and not os.path.islink(full):
                    z.write(full, os.path.relpath(full, root).replace(os.sep, "/"))
    log("Previous saves backed up to " + archive)
    return archive


def _safe_member(name: str) -> bool:
    norm = name.replace("\\", "/")
    if norm.startswith("/") or ":" in norm.split("/")[0]:
        return False
    return not any(part == ".." for part in norm.split("/"))


def _clear_saves(root: str) -> None:
    """An import replaces the saves it backs up; it does not merge into them."""
    for name in os.listdir(root):
        full = os.path.join(root, name)
        if os.path.isdir(full) and not os.path.islink(full):
            fs_util.delete_tree(full)
            continue
        try:
            os.remove(full)
        except OSError:
            pass


def import_zip(s: Settings, pid: str, name: str, archive: str, recipe: Optional[Recipe],
               log: Callable[[str], None] = lambda _l: None) -> int:
    if not os.path.isfile(archive):
        raise RuntimeError("That file is not there.")
    if not zipfile.is_zipfile(archive):
        raise RuntimeError("That is not a zip archive.")
    _backup(s, pid, name, recipe, log)
    root = local_saves_root(s, pid, recipe)
    os.makedirs(root, exist_ok=True)
    _clear_saves(root)
    count = 0
    with zipfile.ZipFile(archive) as z:
        # A shared archive wraps the saves in one "saves" folder; the port's save folder must not
        # gain that folder as a level. Capture zips have no wrapper and are written as they are.
        names = [n.replace("\\", "/") for n in z.namelist() if not n.endswith("/")]
        # A shared archive wraps the saves in one "saves" folder; strip that level only when the
        # destination is itself a saves folder. A profile folder (saves + storage) keeps it.
        dest_is_saves = os.path.basename(os.path.normpath(root)).lower() == "saves"
        prefix = ("saves/" if dest_is_saves and names
                  and all(n.lower().startswith("saves/") for n in names) else "")
        for member in z.namelist():
            if member.endswith("/"):
                continue
            if not _safe_member(member):
                log("Skipped an unsafe path in the archive: " + member)
                continue
            rel = member.replace("\\", "/")
            if prefix and rel.lower().startswith(prefix):
                rel = rel[len(prefix):]
            target = os.path.normpath(os.path.join(root, rel))
            if not rel or not paths.is_inside(target, root):
                continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            if os.path.lexists(target):
                fs_util.delete_tree(target)
            with z.open(member) as src, open(target, "wb") as dst:
                shutil.copyfileobj(src, dst)
            count += 1
    log(f"Imported {count} save file(s).")
    return count


def import_folder(s: Settings, pid: str, name: str, folder: str, recipe: Optional[Recipe],
                  log: Callable[[str], None] = lambda _l: None) -> int:
    if not os.path.isdir(folder):
        raise RuntimeError("That folder is not there.")
    _backup(s, pid, name, recipe, log)
    root = local_saves_root(s, pid, recipe)
    os.makedirs(root, exist_ok=True)
    _clear_saves(root)
    count = 0
    for base, _dirs, files in os.walk(folder):
        for f in files:
            full = os.path.join(base, f)
            if not os.path.isfile(full):
                continue
            rel = os.path.relpath(full, folder)
            target = os.path.normpath(os.path.join(root, rel))
            if not paths.is_inside(target, root):
                continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            if os.path.lexists(target):
                fs_util.delete_tree(target)
            shutil.copy2(full, target)
            count += 1
    log(f"Imported {count} save file(s).")
    return count


def migrate_shared_saves(old_root: str, new_root: str) -> None:
    """Carries output/shared-saves over when the output folder changes (like Windows)."""
    try:
        from_dir = os.path.join(old_root, "shared-saves")
        to_dir = os.path.join(new_root, "shared-saves")
        if os.path.normcase(os.path.abspath(from_dir)) == os.path.normcase(os.path.abspath(to_dir)):
            return
        if not os.path.isdir(from_dir) or os.path.exists(to_dir):
            return
        os.makedirs(os.path.dirname(to_dir) or ".", exist_ok=True)
        try:
            os.rename(from_dir, to_dir)
        except OSError:
            shutil.move(from_dir, to_dir)
    except OSError:
        pass


def list_exports(s: Settings) -> List[str]:
    out = paths.exports_dir(s)
    if not os.path.isdir(out):
        return []
    return sorted((os.path.join(out, n) for n in os.listdir(out) if n.endswith(".zip")),
                  key=os.path.getmtime, reverse=True)
