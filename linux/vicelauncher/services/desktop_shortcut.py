"""A Desktop shortcut for one port: the same command the Steam entry uses, without the launcher window."""

from __future__ import annotations

import os
import re
from typing import Optional, Tuple

from . import install_engine, paths, port_store, recipe_store, runners, steam_deck


def desktop_dir() -> str:
    explicit = os.environ.get("XDG_DESKTOP_DIR")
    if explicit:
        return explicit
    config = os.path.join(os.path.expanduser("~"), ".config", "user-dirs.dirs")
    try:
        with open(config, encoding="utf-8") as handle:
            for line in handle:
                if line.strip().startswith("XDG_DESKTOP_DIR="):
                    value = line.split("=", 1)[1].strip().strip('"')
                    return value.replace("$HOME", os.path.expanduser("~"))
    except OSError:
        pass
    return os.path.join(os.path.expanduser("~"), "Desktop")


def create(settings, pid: str, name: Optional[str] = None) -> Tuple[bool, str]:
    """Writes the .desktop file. Returns (ok, path or the reason it could not)."""
    if not recipe_store.has_recipe(pid):
        return False, f"No recipe for '{pid}' in this build."
    recipe = recipe_store.load(pid)
    state = port_store.load_state(settings, pid)
    exe = state.exe or install_engine.resolve_path(settings, pid, recipe.run.exe)
    if not state.is_ready or not exe or not os.path.isfile(exe):
        return False, f"{pid} is not installed. Install it first."

    entry = runners.find(pid)
    label = (name or ("Play " + (entry.name if entry else pid))).strip()
    label = re.sub(r'[/\\:*?"<>|]', " ", label).strip() or ("ViceLauncher " + pid)

    folder = desktop_dir()
    try:
        os.makedirs(folder, exist_ok=True)
    except OSError as ex:
        return False, f"Could not create {folder}: {ex}"

    icon = steam_deck.launcher_icon()
    body = f"""[Desktop Entry]
Type=Application
Name={label}
Comment=Play {entry.name if entry else pid} through ViceLauncher
Exec="{paths.launcher_path()}" --run {pid}
Icon={icon if os.path.isfile(icon) else "applications-games"}
Terminal=false
Categories=Game;
"""
    path = os.path.join(folder, label + ".desktop")
    try:
        tmp = path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as handle:
            handle.write(body)
        os.chmod(tmp, 0o755)
        os.replace(tmp, path)
        return True, path
    except OSError as ex:
        return False, f"Could not write {path}: {ex}"
