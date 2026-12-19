"""Steam Deck and Steam shortcuts: detect the device, and put the launcher and its ports in Steam.

The shortcut file is Steam's binary VDF. It is read, changed and written only when the parser can
reproduce the file byte for byte; anything this launcher does not understand is left untouched.
"""

from __future__ import annotations

import os
import shutil
import struct
import subprocess
import sys
import zlib
from typing import Dict, List, Optional, Tuple

from .. import APP_ID
from . import paths, port_store, recipe_store, runners

# Binary VDF types Steam uses. 0x00 = object, 0x01 = string, 0x02 = int32, 0x07 = uint64.
_B_OBJ, _B_STR, _B_INT, _B_U64, _B_END = 0x00, 0x01, 0x02, 0x07, 0x08
_LABEL = "ViceLauncher"
_LAUNCHER_DESKTOP = f"{APP_ID}.desktop"
_LEGACY_LAUNCHER_DESKTOP = "vicelauncher.desktop"


# ----------------------------------------------------------------------------- device detection

def _os_release() -> Dict[str, str]:
    try:
        with open("/etc/os-release", encoding="utf-8") as handle:
            return dict(line.strip().split("=", 1) for line in handle if "=" in line)
    except OSError:
        return {}


def _product_name() -> str:
    try:
        with open("/sys/devices/virtual/dmi/id/product_name", encoding="utf-8") as handle:
            return handle.read().strip()
    except OSError:
        return ""


def is_deck() -> bool:
    """A Deck (or a Deck image on one): Steam sets SteamDeck=1, and the hardware names itself."""
    if os.environ.get("SteamDeck") == "1":
        return True
    if _product_name() in ("Jupiter", "Galileo"):
        return True
    return _os_release().get("ID", "").strip('"').lower() == "steamos"


def in_gaming_mode() -> bool:
    desktop = (os.environ.get("XDG_CURRENT_DESKTOP") or "").lower()
    return ("gamescope" in desktop or bool(os.environ.get("GAMESCOPE_WAYLAND_DISPLAY"))
            or bool(os.environ.get("SteamGamepadUI")))


def describe() -> str:
    if is_deck():
        return "Steam Deck · " + ("Gaming Mode" if in_gaming_mode() else "Desktop Mode")
    return "Desktop Linux"


# --------------------------------------------------------------------------------- Steam paths

def steam_roots() -> List[str]:
    home = os.path.expanduser("~")
    candidates = [
        os.environ.get("STEAM_BASE_FOLDER"),
        os.path.join(home, ".steam", "steam"),
        os.path.join(home, ".local", "share", "Steam"),
        os.path.join(home, ".var", "app", "com.valvesoftware.Steam", "data", "Steam"),
        os.path.join(home, "snap", "steam", "common", ".local", "share", "Steam"),
    ]
    seen: List[str] = []
    for root in candidates:
        if root and os.path.isdir(root) and os.path.realpath(root) not in seen:
            seen.append(os.path.realpath(root))
    return seen


def _shortcuts_files() -> List[str]:
    found: List[Tuple[float, str]] = []
    for root in steam_roots():
        userdata = os.path.join(root, "userdata")
        try:
            ids = [name for name in os.listdir(userdata) if name.isdigit()]
        except OSError:
            continue
        for uid in ids:
            path = os.path.join(userdata, uid, "config", "shortcuts.vdf")
            if os.path.isfile(path):
                found.append((os.path.getmtime(path), path))
    if found:
        return [path for _at, path in sorted(found, reverse=True)]
    # No file yet: writing one creates it for the newest account, once Steam has made the folder.
    for root in steam_roots():
        userdata = os.path.join(root, "userdata")
        try:
            ids = sorted((name for name in os.listdir(userdata) if name.isdigit()),
                         key=lambda n: os.path.getmtime(os.path.join(userdata, n)), reverse=True)
        except OSError:
            continue
        for uid in ids:
            config = os.path.join(userdata, uid, "config")
            if os.path.isdir(config):
                return [os.path.join(config, "shortcuts.vdf")]
    return []


def shortcut_files() -> List[str]:
    """The Steam shortcut files this launcher would edit, newest account first."""
    return _shortcuts_files()


def steam_running() -> bool:
    """Steam rewrites its shortcut list when it exits, so a write while it runs can vanish."""
    try:
        for pid in os.listdir("/proc"):
            if not pid.isdigit():
                continue
            try:
                with open(f"/proc/{pid}/comm", encoding="utf-8") as handle:
                    if handle.read().strip() in ("steam", "steamwebhelper"):
                        return True
            except OSError:
                continue
    except OSError:
        pass
    return False


def applications_dir() -> str:
    data = os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")
    return os.path.join(data, "applications")


def _write_desktop(settings, ids: List[str], include_launcher: bool = True) -> List[str]:
    """An entry per port and one for the launcher, for Steam's Add a Non-Steam Game picker."""
    folder = applications_dir()
    try:
        os.makedirs(folder, exist_ok=True)
    except OSError:
        return []
    launcher = _launcher()
    icon = launcher_icon()
    written: List[str] = []

    def put(filename: str, name: str, comment: str, args: str) -> None:
        path = os.path.join(folder, filename)
        body = (
            "[Desktop Entry]\n"
            "Type=Application\n"
            f"Name={name}\n"
            f"Comment={comment}\n"
            f'Exec="{launcher}"{(" " + args) if args else ""}\n'
            f"Icon={icon or 'applications-games'}\n"
            "Terminal=false\n"
            "Categories=Game;\n"
            f"StartupWMClass={APP_ID}\n"
        )
        try:
            tmp = path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as handle:
                handle.write(body)
            os.chmod(tmp, 0o755)
            os.replace(tmp, path)
            written.append(path)
        except OSError:
            pass

    if include_launcher:
        put(_LAUNCHER_DESKTOP, _LABEL, "The ports, at a glance", "")
    for pid in ids:
        entry = runners.find(pid)
        name = entry.name if entry else pid
        put(f"vicelauncher-{pid}.desktop", f"{name} (ViceLauncher)", "Play " + name, "--run " + pid)
    return written


# ------------------------------------------------------------------------------ binary VDF

def _read_cstr(data: bytes, at: int) -> Tuple[str, int]:
    end = data.find(b"\x00", at)
    if end < 0:
        raise ValueError("truncated string")
    return data[at:end].decode("utf-8", "surrogateescape"), end + 1


def _write_cstr(text: str) -> bytes:
    return text.encode("utf-8", "surrogateescape") + b"\x00"


def parse_shortcuts(data: bytes) -> Dict[str, Tuple[str, object]]:
    at = 0

    def read_dict() -> Dict[str, Tuple[str, object]]:
        nonlocal at
        out: Dict[str, Tuple[str, object]] = {}
        while True:
            if at >= len(data):
                raise ValueError("truncated object")
            kind = data[at]
            at += 1
            if kind == _B_END:
                return out
            key, at = _read_cstr(data, at)
            if kind == _B_OBJ:
                out[key] = ("dict", read_dict())
            elif kind == _B_STR:
                value, at = _read_cstr(data, at)
                out[key] = ("str", value)
            elif kind == _B_INT:
                out[key] = ("int", struct.unpack_from("<i", data, at)[0])
                at += 4
            elif kind == _B_U64:
                out[key] = ("u64", struct.unpack_from("<Q", data, at)[0])
                at += 8
            else:
                # Anything else is not a shortcuts.vdf this launcher may rewrite.
                raise ValueError(f"unsupported VDF type 0x{kind:02x}")

    if not data:
        return {}
    if data[0] != _B_OBJ:
        raise ValueError("not a binary VDF object")
    at = 1
    _root, at = _read_cstr(data, at)
    return read_dict()


def serialize_shortcuts(root: Dict[str, Tuple[str, object]]) -> bytes:
    def write_dict(entries: Dict[str, Tuple[str, object]]) -> bytes:
        out = bytearray()
        for key, (kind, value) in entries.items():
            if kind == "dict":
                out += bytes([_B_OBJ]) + _write_cstr(key) + write_dict(value)  # type: ignore[arg-type]
            elif kind == "str":
                out += bytes([_B_STR]) + _write_cstr(key) + _write_cstr(value)  # type: ignore[arg-type]
            elif kind == "int":
                out += bytes([_B_INT]) + _write_cstr(key) + struct.pack("<i", int(value))
            elif kind == "u64":
                out += bytes([_B_U64]) + _write_cstr(key) + struct.pack("<Q", int(value))
            else:
                raise ValueError(f"cannot write VDF type {kind}")
        out += bytes([_B_END])
        return bytes(out)

    return bytes([_B_OBJ]) + _write_cstr("") + write_dict(root)


def _load(path: str) -> Tuple[Dict[str, Tuple[str, object]], bytes]:
    if not os.path.isfile(path):
        return {}, b""
    with open(path, "rb") as handle:
        raw = handle.read()
    shortcuts = parse_shortcuts(raw)
    if raw and serialize_shortcuts(shortcuts) != raw:
        raise ValueError("Steam's shortcut file is not one this launcher can rewrite safely; it was left as it is")
    return shortcuts, raw


def _save(path: str, shortcuts: Dict[str, Tuple[str, object]], raw: bytes) -> None:
    if raw and not os.path.exists(path + ".vicelauncher.bak"):
        try:
            shutil.copy2(path, path + ".vicelauncher.bak")
        except OSError:
            pass
    data = serialize_shortcuts(shortcuts)
    if parse_shortcuts(data) != shortcuts:
        raise ValueError("the shortcut file did not round-trip; nothing was written")
    tmp = path + ".vicelauncher.tmp"
    with open(tmp, "wb") as handle:
        handle.write(data)
    os.replace(tmp, path)


# --------------------------------------------------------------------------------- shortcuts

def _launcher() -> str:
    return paths.launcher_path()


def launcher_icon() -> str:
    from .. import resource
    source = resource("logo.png")
    target = os.path.join(paths.local_root(), "vice-launcher.png")
    try:
        if os.path.isfile(source) and (not os.path.isfile(target)
                                       or os.path.getmtime(source) > os.path.getmtime(target)):
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy2(source, target)
        if os.path.isfile(target):
            return target
    except OSError:
        pass
    return source if os.path.isfile(source) else ""


def _signed_appid(exe: str, name: str) -> int:
    """What Steam uses to name a shortcut's compatdata: crc32 of the unquoted exe and its name."""
    value = (zlib.crc32((exe + name).encode("utf-8")) & 0xFFFFFFFF) | 0x80000000
    return value - 0x100000000 if value >= 0x80000000 else value


def _entry(name: str, exe: str, start_dir: str, options: str, icon: str) -> Dict[str, Tuple[str, object]]:
    return {
        "appid": ("int", _signed_appid(exe, name)),
        "AppName": ("str", name),
        "Exe": ("str", '"' + exe + '"'),
        "StartDir": ("str", '"' + start_dir + '"'),
        "icon": ("str", icon),
        "ShortcutPath": ("str", ""),
        "LaunchOptions": ("str", options),
        "IsHidden": ("int", 0),
        "AllowDesktopConfig": ("int", 1),
        "AllowOverlay": ("int", 1),
        "OpenVR": ("int", 0),
        "Devkit": ("int", 0),
        "DevkitGameID": ("str", ""),
        "LastPlayTime": ("int", 0),
    }


def _is_ours(app: Dict[str, Tuple[str, object]]) -> bool:
    options = app.get("LaunchOptions", ("str", ""))[1]
    exe = str(app.get("Exe", ("str", ""))[1]).strip('"')
    name = app.get("AppName", ("str", ""))[1]
    return name == _LABEL or (str(options).startswith("--run ") and os.path.basename(exe) ==
                              os.path.basename(_launcher()))


def _apply(shortcuts: Dict[str, Tuple[str, object]],
           entries: List[Dict[str, Tuple[str, object]]]) -> int:
    apps = {key: value for key, value in shortcuts.items()
            if value[0] == "dict" and str(key).isdigit()}
    others = {key: value for key, value in shortcuts.items() if key not in apps}
    added = 0
    for entry in entries:
        name = entry["AppName"][1]
        existing = next((key for key, value in apps.items()
                         if value[0] == "dict" and value[1].get("AppName", ("str", ""))[1] == name), None)
        if existing is not None:
            apps[existing] = ("dict", entry)
        else:
            index = max((int(key) for key in apps if str(key).isdigit()), default=-1) + 1
            apps[str(index)] = ("dict", entry)
            added += 1
    shortcuts.clear()
    shortcuts.update(others)
    shortcuts.update(apps)
    return added


def _remove(shortcuts: Dict[str, Tuple[str, object]], names: Optional[List[str]] = None) -> int:
    removed = 0
    for key in list(shortcuts.keys()):
        value = shortcuts[key]
        if value[0] != "dict":
            continue
        app = value[1]
        name = app.get("AppName", ("str", ""))[1]
        if (names is not None and name in names) or (names is None and _is_ours(app)):
            del shortcuts[key]
            removed += 1
    return removed


def register(settings, port_ids: Optional[List[str]] = None, include_launcher: bool = True) -> str:
    """Add the launcher and/or ports to Steam's shortcuts. Returns a line for the UI."""
    ids = list(port_ids or [])
    _write_desktop(settings, ids, include_launcher)

    if steam_running():
        # Steam keeps this list in memory and writes it again on exit, so a file written now can vanish.
        return ("Steam is running, so its shortcut file was left alone. The entries are in Steam's "
                "Add a Non-Steam Game picker: Library → Add a Non-Steam Game → ViceLauncher, or the port's "
                "name. Close Steam and press this again to add them without the picker.")

    launcher = _launcher()
    icon = launcher_icon()
    entries: List[Dict[str, Tuple[str, object]]] = []
    if include_launcher:
        entries.append(_entry(_LABEL, launcher, os.path.expanduser("~"), "", icon))
    for pid in ids:
        entry = runners.find(pid)
        name = entry.name if entry else pid
        entries.append(_entry(name, launcher, paths.port_dir(settings, pid), "--run " + pid, icon))

    files = _shortcuts_files()
    if not files:
        raise RuntimeError("Steam was not found. Start Steam once, then try again.")
    added = 0
    for index, path in enumerate(files):
        if index > 0 and not os.path.isfile(path):
            continue
        shortcuts, raw = _load(path)
        added += _apply(shortcuts, entries)
        _save(path, shortcuts, raw)
    return (f"Added {added} shortcut{'s' if added != 1 else ''} to Steam. "
            "Restart Steam, or switch to Gaming Mode, to see them.")


def unregister(port_ids: Optional[List[str]] = None) -> str:
    """Remove the shortcuts this launcher made, or only the given ports."""
    ids = list(port_ids or [])
    names = [((runners.find(pid).name if runners.find(pid) else pid)) for pid in ids] if ids else None

    folder = applications_dir()
    for filename in os.listdir(folder) if os.path.isdir(folder) else []:
        if not filename.endswith(".desktop"):
            continue
        mine = filename in (_LAUNCHER_DESKTOP, _LEGACY_LAUNCHER_DESKTOP) or filename.startswith("vicelauncher-")
        if not mine:
            continue
        if ids and not (filename in (_LAUNCHER_DESKTOP, _LEGACY_LAUNCHER_DESKTOP) or
                        any(filename == f"vicelauncher-{pid}.desktop" for pid in ids)):
            continue
        try:
            os.remove(os.path.join(folder, filename))
        except OSError:
            pass

    files = _shortcuts_files()
    if not files:
        raise RuntimeError("Steam was not found. Start Steam once, then try again.")
    removed = 0
    for index, path in enumerate(files):
        if index > 0 and not os.path.isfile(path):
            continue
        shortcuts, raw = _load(path)
        removed += _remove(shortcuts, names)
        _save(path, shortcuts, raw)
    return f"Removed {removed} shortcut{'s' if removed != 1 else ''} from Steam. Restart Steam to update the list."


def installed_ids(settings) -> List[str]:
    ids: List[str] = []
    seen = set()
    for name in os.listdir(recipe_store.recipes_dir()) if os.path.isdir(recipe_store.recipes_dir()) else []:
        if not name.endswith(".json"):
            continue
        pid = name[:-5]
        if pid not in seen and port_store.port_exists(settings, pid):
            ids.append(pid)
            seen.add(pid)
    for entry in runners.all_entries():
        if entry.id not in seen and port_store.port_exists(settings, entry.id):
            ids.append(entry.id)
            seen.add(entry.id)
    return ids


def restart_hint() -> str:
    return ("Steam reads its shortcut list at start. Close Steam (or switch to Gaming Mode) and open it again; "
            "the entry then appears under Library → Non-Steam.")


def open_gaming_mode() -> bool:
    """Ask Steam to open Big Picture / Gaming Mode. Returns False when that cannot be started."""
    try:
        if shutil.which("xdg-open"):
            subprocess.Popen(["xdg-open", "steam://open/bigpicture"],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            return True
        if shutil.which("steam"):
            subprocess.Popen(["steam", "steam://open/bigpicture"],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            return True
    except OSError:
        pass
    return False
