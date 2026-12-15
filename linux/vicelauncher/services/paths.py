"""PathService: where settings, caches and port workspaces live on Linux."""

from __future__ import annotations

import os
import sys
from typing import Optional

from .. import PRODUCT, REPO_ROOT
from ..model import Settings

LEGACY_FOLDERS = ("GTAVI Port Launcher", "VIPorts")
WORKSPACE_NAME = "ViceLauncher-ports"


def data_home() -> str:
    return os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")


def _portable_marker() -> Optional[str]:
    """portable.txt beside the launcher or the checkout: data then lives in ./data instead."""
    candidates = [os.environ.get("APPDIR"), REPO_ROOT, os.path.dirname(os.path.realpath(sys.argv[0]))]
    for base in candidates:
        if not base:
            continue
        marker = os.path.join(base, "portable.txt")
        if os.path.isfile(marker):
            return os.path.join(base, "data")
    return None


def local_root() -> str:
    portable = _portable_marker()
    if portable:
        return portable
    return os.path.join(data_home(), PRODUCT)


def tracker_cache() -> str:
    return os.path.join(local_root(), "cache", "tracker.json")


def settings_file() -> str:
    return os.path.join(local_root(), "settings.json")


def selftest_log() -> str:
    return os.path.join(local_root(), "selftest.log")


def migrate_local() -> None:
    """Renames an old data folder once, so an existing install keeps its settings and ports."""
    base = data_home()
    for legacy in LEGACY_FOLDERS:
        try:
            old = os.path.join(base, legacy)
            if os.path.isdir(old) and not os.path.exists(local_root()):
                os.rename(old, local_root())
        except OSError:
            pass


def existing_ancestor(path: str) -> Optional[str]:
    p = os.path.abspath(os.path.expanduser(path))
    while True:
        if os.path.exists(p):
            return p
        parent = os.path.dirname(p)
        if parent == p:
            return None
        p = parent


def device_of(path: str) -> Optional[int]:
    anc = existing_ancestor(path)
    if anc is None:
        return None
    try:
        return os.stat(anc).st_dev
    except OSError:
        return None


def same_filesystem(path_a: str, path_b: str) -> bool:
    """Hardlinks cannot cross filesystems: compare st_dev of the nearest existing ancestors."""
    a, b = device_of(path_a), device_of(path_b)
    return a is not None and a == b


def is_writable(path: str) -> bool:
    anc = existing_ancestor(path)
    return anc is not None and os.access(anc, os.W_OK | os.X_OK)


def mount_root(path: str) -> Optional[str]:
    """The top directory of the filesystem that holds path."""
    p = existing_ancestor(path)
    if p is None:
        return None
    try:
        dev = os.stat(p).st_dev
        while True:
            parent = os.path.dirname(p)
            if parent == p or os.stat(parent).st_dev != dev:
                return p
            p = parent
    except OSError:
        return None


def is_inside(child: str, parent: str) -> bool:
    c = os.path.abspath(child).rstrip(os.sep)
    p = os.path.abspath(parent).rstrip(os.sep)
    return c == p or c.startswith(p + os.sep)


def suggest_workspace(game_folder: Optional[str]) -> Optional[str]:
    """Beside the game folder, on its filesystem, and writable. None when no such place exists."""
    if not game_folder or not game_folder.strip():
        return None
    game = os.path.abspath(os.path.expanduser(game_folder.strip()))
    candidates = []
    parent = os.path.dirname(game.rstrip("/"))
    if parent and parent != game:
        candidates.append(os.path.join(parent, WORKSPACE_NAME))
    root = mount_root(game)
    if root and root != "/" and not is_inside(root, game):
        candidates.append(os.path.join(root, WORKSPACE_NAME))
    for c in candidates:
        if c in ("/", "/" + WORKSPACE_NAME) or is_inside(c, game):
            continue
        if is_writable(c) and same_filesystem(c, game):
            return c
    return None


def workspace(s: Settings) -> str:
    if s.workspace_root and s.workspace_root.strip():
        return s.workspace_root
    return suggest_workspace(s.game_folder) or os.path.join(local_root(), "ports")


def game_volume(game_folder: Optional[str]) -> Optional[str]:
    if not game_folder or not game_folder.strip():
        return None
    return mount_root(game_folder)


def port_dir(s: Settings, pid: str) -> str:
    return os.path.join(workspace(s), pid)


def app_dir(s: Settings, pid: str) -> str:
    return os.path.join(port_dir(s, pid), "app")


def game_dir(s: Settings, pid: str) -> str:
    return os.path.join(port_dir(s, pid), "game")


def archive_dir(s: Settings, pid: str) -> str:
    return os.path.join(port_dir(s, pid), "archive")


def logs_dir(s: Settings, pid: str) -> str:
    return os.path.join(port_dir(s, pid), "logs")


def prefs_file(s: Settings, pid: str) -> str:
    """PortPrefs, in the port folder like the Windows build, so both front ends read the same file."""
    return os.path.join(port_dir(s, pid), "prefs.json")


def output_root(s: Settings) -> str:
    """Where reports, diagnostics and save exports go (Settings → Output folder)."""
    folder = (s.output_folder or "").strip()
    return os.path.abspath(os.path.expanduser(folder)) if folder else os.path.join(local_root(), "output")


def default_cache_dir() -> str:
    """The Larp launcher's own cache folder: $XDG_CACHE_HOME/larp, else ~/.cache/larp."""
    return os.path.join(os.environ.get("XDG_CACHE_HOME") or os.path.expanduser("~/.cache"), "larp")


def cache_root(s: Settings) -> str:
    """Where ports keep their cache (Settings → Cache folder); empty keeps the port's default."""
    folder = (s.cache_folder or "").strip()
    return os.path.abspath(os.path.expanduser(folder)) if folder else default_cache_dir()


def reports_dir(s: Settings) -> str:
    return os.path.join(output_root(s), "reports")


def diagnostics_dir(s: Settings) -> str:
    return os.path.join(output_root(s), "diagnostics")


def exports_dir(s: Settings) -> str:
    return os.path.join(output_root(s), "exports")


def shared_saves_dir(s: Settings) -> str:
    return os.path.join(output_root(s), "shared-saves")


def compat_dir(s: Settings, pid: str) -> str:
    return os.path.join(port_dir(s, pid), "compatdata")


def ensure_port_dirs(s: Settings, pid: str) -> list:
    dirs = [app_dir(s, pid), game_dir(s, pid), archive_dir(s, pid), logs_dir(s, pid)]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    return dirs


def ensure_local() -> str:
    os.makedirs(os.path.dirname(settings_file()), exist_ok=True)
    os.makedirs(os.path.dirname(tracker_cache()), exist_ok=True)
    return local_root()


def launcher_path() -> str:
    """The executable a shortcut should run: the AppImage when packaged, else the checkout binary."""
    appimage = os.environ.get("APPIMAGE")
    if appimage:
        return appimage
    candidate = os.path.join(REPO_ROOT, "vicelauncher")
    if os.path.isfile(candidate):
        return candidate
    import shutil
    return shutil.which("vicelauncher") or os.path.realpath(sys.argv[0])


def normalize_rel(rel: str) -> str:
    """Recipes are written for Windows ("app\\target\\x.exe")."""
    return (rel or "").replace("\\", "/")
