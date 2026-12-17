"""PortStore: settings.json, state.json, options.json and flags.json, written atomically."""

from __future__ import annotations

import datetime as _dt
import hashlib
import json
import os
from typing import Dict, List, Optional

from ..model import FlagOption, PortState, Settings
from . import paths
from .fs_util import write_atomic

# The per-port runtime override lives in options.json next to the flags; "@" cannot start a flag key.
RUNTIME_KEY = "@runtime"
RUNTIME_MODES = ("auto", "proton", "native")


def _crash_note(path: str, ex: Exception) -> None:
    try:
        paths.ensure_local()
        with open(os.path.join(paths.local_root(), "crash.log"), "a", encoding="utf-8") as f:
            f.write(f"{_dt.datetime.now()} could not read {path}: {ex}\n")
    except OSError:
        pass


def _read_json(path: str):
    try:
        if not os.path.exists(path):
            return None
        with open(path, encoding="utf-8-sig") as f:
            value = json.load(f)
        if value is None:
            raise ValueError("empty or null")
        return value
    except Exception as ex:  # noqa: BLE001 - any unreadable file is reported and skipped
        _crash_note(path, ex)
        return None


def _dump(obj) -> str:
    return json.dumps(obj, indent=2, ensure_ascii=False)


def load_settings() -> Settings:
    # A bad read used to return defaults, which the next save then wrote over the real settings.
    data = _read_json(paths.settings_file())
    if isinstance(data, dict):
        return Settings.from_json(data)
    backup = _read_json(paths.settings_file() + ".bak")
    return Settings.from_json(backup) if isinstance(backup, dict) else Settings()


def save_settings(s: Settings) -> None:
    paths.ensure_local()
    write_atomic(paths.settings_file(), _dump(s.to_json()))


def notice_key(kind: str, title: str, detail: str) -> str:
    """A warning card's identity: its kind and words, so an edited warning shows again."""
    raw = f"{kind or ''}\n{title or ''}\n{detail or ''}".encode("utf-8")
    return hashlib.sha256(raw).hexdigest()[:16]


def notice_dismissed(s: Settings, pid: str, kind: str, title: str, detail: str) -> bool:
    groups = getattr(s, "dismissed_notices", None)
    if not isinstance(groups, dict):
        return False
    keys = groups.get(pid)
    return isinstance(keys, list) and notice_key(kind, title, detail) in keys


def dismiss_notice(s: Settings, pid: str, kind: str, title: str, detail: str) -> None:
    if not isinstance(getattr(s, "dismissed_notices", None), dict):
        s.dismissed_notices = {}
    keys = s.dismissed_notices.get(pid)
    if not isinstance(keys, list):
        keys = []
        s.dismissed_notices[pid] = keys
    key = notice_key(kind, title, detail)
    if key not in keys:
        keys.append(key)


def load_state(s: Settings, pid: str) -> PortState:
    data = _read_json(os.path.join(paths.port_dir(s, pid), "state.json"))
    return PortState.from_json(data) if isinstance(data, dict) else PortState()


def save_state(s: Settings, pid: str, state: PortState) -> None:
    d = paths.port_dir(s, pid)
    os.makedirs(d, exist_ok=True)
    write_atomic(os.path.join(d, "state.json"), _dump(state.to_json()))


def load_options(s: Settings, pid: str) -> Dict[str, str]:
    data = _read_json(os.path.join(paths.port_dir(s, pid), "options.json"))
    if not isinstance(data, dict):
        return {}
    return {str(k): ("" if v is None else str(v)) for k, v in data.items()}


def save_options(s: Settings, pid: str, options: Dict[str, str]) -> None:
    d = paths.port_dir(s, pid)
    os.makedirs(d, exist_ok=True)
    write_atomic(os.path.join(d, "options.json"), _dump(options))


def runtime_mode(options: Dict[str, str]) -> str:
    mode = (options.get(RUNTIME_KEY) or "auto").lower()
    return mode if mode in RUNTIME_MODES else "auto"


def load_flag_cache(s: Settings, pid: str) -> List[FlagOption]:
    data = _read_json(os.path.join(paths.port_dir(s, pid), "flags.json"))
    if not isinstance(data, list):
        return []
    return [FlagOption.from_json(x) for x in data if isinstance(x, dict)]


def save_flag_cache(s: Settings, pid: str, flags: List[FlagOption]) -> None:
    d = paths.port_dir(s, pid)
    os.makedirs(d, exist_ok=True)
    write_atomic(os.path.join(d, "flags.json"), _dump([f.to_json() for f in flags]))


def flag_cache_exists(s: Settings, pid: str) -> bool:
    return os.path.isfile(os.path.join(paths.port_dir(s, pid), "flags.json"))


def port_exists(s: Settings, pid: str) -> bool:
    return os.path.isdir(paths.port_dir(s, pid))


def installed_at_or_none(state: PortState) -> Optional[_dt.datetime]:
    return state.installed_at_dt()
