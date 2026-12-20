"""MCP tool implementations for the Linux client. Runs on the GTK main thread."""

from __future__ import annotations

import json
import os
import shutil
from typing import Any, Dict, List, Optional

from .. import VERSION
from . import debug_log, hardlinker, install_engine, paths, port_store, proxy, recipe_store


def _dump(data: Any) -> str:
    return json.dumps(data, indent=2, ensure_ascii=False, default=str)


def _bool(value: Any) -> bool:
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return bool(value)
    text = str(value).strip().lower()
    if text in ("true", "1", "yes", "on"):
        return True
    if text in ("false", "0", "no", "off", ""):
        return False
    raise ValueError("Expected a boolean value.")


def _int(value: Any) -> int:
    return int(str(value).strip())


def _row(window, port_id: str):
    wanted = str(port_id or "").strip().lower()
    if not wanted:
        raise ValueError("port_id is required.")
    for row in window.rows:
        if row.effort.id.lower() == wanted or row.name.lower() == wanted:
            return row
    for row in window.rows:
        if row.effort.id.lower().startswith(wanted):
            return row
    raise ValueError(f"Unknown port '{port_id}'. Use list_ports to see the ids.")


def _select(window, row) -> None:
    was = window.restoring
    window.restoring = True
    try:
        window.port_list.select_row(row.row)
    finally:
        window.restoring = was
    if window.effort is not row.effort:
        window._select(row)


def _state_doc(window, pid: str) -> Dict[str, Any]:
    state = port_store.load_state(window.settings, pid)
    try:
        recipe = recipe_store.load(pid)
    except Exception:  # noqa: BLE001
        recipe = None
    exe = state.exe or ""
    logs_dir = paths.logs_dir(window.settings, pid)
    log_files: List[str] = []
    if os.path.isdir(logs_dir):
        try:
            log_files = sorted(os.listdir(logs_dir))[-10:]
        except OSError:
            pass
    game_dir = paths.game_dir(window.settings, pid)
    game_exe = install_engine.find_game_exe(game_dir) if os.path.isdir(game_dir) else None
    return {
        "id": pid,
        "name": getattr(recipe, "display", "") if recipe is not None else "",
        "repo": getattr(recipe, "repo", ""),
        "source_type": getattr(getattr(recipe, "source", None), "type", ""),
        "asset": getattr(getattr(recipe, "source", None), "asset", ""),
        "recipe": recipe is not None,
        "installed": state.is_ready,
        "can_launch": state.can_launch,
        "phase": state.phase,
        "installed_ref": state.installed_ref or "",
        "last_error": state.last_error or "",
        "exe": exe,
        "exe_exists": bool(exe) and os.path.isfile(exe),
        "port_dir": paths.port_dir(window.settings, pid),
        "app_dir": paths.app_dir(window.settings, pid),
        "game_dir": game_dir,
        "logs_dir": logs_dir,
        "log_files": log_files,
        "game_folder": window.settings.game_folder or "",
        "game_exe_found": game_exe or "",
        "runs": state.runs,
        "playtime_seconds": state.playtime_seconds,
        "last_run_utc": state.last_run_utc or "",
        "installed_at": state.installed_at or "",
    }


def _tail_file(path: str, lines: int, contains: str = "") -> str:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            all_lines = f.read().splitlines()
    except OSError as ex:
        return f"Could not read {path}: {ex}"
    needle = (contains or "").strip().lower()
    if needle:
        all_lines = [line for line in all_lines if needle in line.lower()]
    return "\n".join(all_lines[-max(1, lines):])


def _newest_log(folder: str, suffix: str = ".log") -> Optional[str]:
    try:
        files = [os.path.join(folder, name) for name in os.listdir(folder) if name.endswith(suffix)]
        files = [f for f in files if os.path.isfile(f)]
    except OSError:
        return None
    if not files:
        return None
    return max(files, key=lambda f: os.path.getmtime(f))


def _port_rows(window, which: str) -> List[Dict[str, Any]]:
    out: List[Dict[str, Any]] = []
    for row in window.rows:
        pid = row.effort.id
        state = port_store.load_state(window.settings, pid)
        if which == "installed" and not state.is_ready:
            continue
        if which == "available" and state.is_ready:
            continue
        out.append({
            "id": pid,
            "name": row.name,
            "repo": row.effort.repo,
            "platform": getattr(row.effort, "platform", "") or "windows",
            "installed": state.is_ready,
            "phase": state.phase,
            "version": state.installed_ref or "",
            "update_available": bool(getattr(row, "needs_update", False)),
            "latest_ref": getattr(row, "latest_ref", "") or "",
            "version_line": getattr(row, "version_line", ""),
            "error": state.last_error or "",
            "fit": getattr(row.effort, "fit", 0),
            "fps": getattr(row.effort, "fps", 0.0),
        })
    return out


def _verify(window, pid: str) -> Dict[str, Any]:
    state = port_store.load_state(window.settings, pid)
    doc = _state_doc(window, pid)
    issues: List[str] = []
    if not doc["recipe"]:
        issues.append("No install recipe for this port in this build.")
    if not os.path.isdir(doc["port_dir"]):
        issues.append("The port folder does not exist yet (not installed).")
    if state.last_error:
        issues.append("Last error: " + state.last_error)
    if state.is_ready and not doc["exe_exists"]:
        issues.append("Port state is ready but the executable is missing: " + (doc["exe"] or "(empty)"))
    game = (window.settings.game_folder or "").strip()
    if not game:
        issues.append("Game folder is not set in Settings.")
    elif not os.path.isdir(game):
        issues.append("Game folder does not exist: " + game)
    elif not doc["game_exe_found"]:
        issues.append("game_scarlett_master.exe was not found in the port's game folder.")
    changed: List[str] = []
    if state.game_root and state.snapshot:
        try:
            for item in hardlinker.verify(state.game_root, state.snapshot):
                changed.append(getattr(item, "rel", item) if not isinstance(item, str) else item)
        except Exception as ex:  # noqa: BLE001
            issues.append("Could not verify the game snapshot: " + str(ex))
    if changed:
        issues.append(f"{len(changed)} game file(s) changed since install: " + ", ".join(map(str, changed[:5])))
    free_gb: Optional[float] = None
    try:
        free_gb = round(shutil.disk_usage(doc["port_dir"]).free / 1024 ** 3, 1)
    except OSError:
        try:
            parent = os.path.dirname(doc["port_dir"])
            free_gb = round(shutil.disk_usage(parent).free / 1024 ** 3, 1)
        except OSError:
            pass
    if free_gb is not None and free_gb < 5:
        issues.append(f"Only {free_gb} GB free on the ports drive; installs need about 12-15 GB.")
    return {
        "ok": not issues,
        "issues": issues,
        "changed_game_files": changed,
        "free_gb": free_gb,
        "tools": {"git": bool(shutil.which("git")), "cargo": bool(shutil.which("cargo"))},
        "port": doc,
    }


def _settings_doc(window) -> Dict[str, Any]:
    s = window.settings
    mcp = getattr(window, "_mcp_server", None)
    return {
        "version": VERSION,
        "theme": s.theme,
        "game_folder": s.game_folder or "",
        "workspace_root": paths.workspace(s),
        "selected_port": s.selected_port or "",
        "check_on_start": s.check_on_start,
        "check_interval_minutes": s.check_interval_minutes,
        "auto_update_ports": s.auto_update_ports,
        "auto_update_app": s.auto_update_app,
        "show_console": s.show_console,
        "minimise_on_launch": s.minimise_on_launch,
        "session_reports": s.session_reports,
        "session_screenshots": getattr(s, "session_screenshots", False),
        "proxy_enabled": s.proxy_enabled,
        "proxy_url": s.proxy_url,
        "cache_folder": s.cache_folder or "",
        "output_folder": s.output_folder or "",
        "log_level": s.log_level,
        "share_data": s.share_data,
        "portwatch_migration_done": getattr(s, "portwatch_migration_done", False),
        "legacy_ports_enabled": getattr(s, "legacy_ports_enabled", False),
        "show_buildwatch_ports": getattr(s, "show_buildwatch_ports", False),
        "mcp_enabled": s.mcp_enabled,
        "mcp_port": s.mcp_port,
        "mcp_running": bool(mcp and mcp.running),
        "mcp_url": mcp.url if mcp else f"http://127.0.0.1:{s.mcp_port or 8765}/mcp",
    }


def _set_setting(window, key: str, raw: Any) -> Dict[str, Any]:
    s = window.settings
    key = str(key or "").strip()
    bool_keys = {"show_console", "auto_update_ports", "check_on_start", "minimise_on_launch",
                 "session_reports", "proxy_enabled", "mcp_enabled"}
    int_keys = {"check_interval_minutes", "mcp_port"}
    str_keys = {"proxy_url", "cache_folder", "output_folder", "log_level", "theme"}
    if key in bool_keys:
        value: Any = _bool(raw)
        if key == "show_console":
            s.show_console = value
        elif key == "auto_update_ports":
            s.auto_update_ports = value
        elif key == "check_on_start":
            s.check_on_start = value
        elif key == "minimise_on_launch":
            s.minimise_on_launch = value
        elif key == "session_reports":
            s.session_reports = value
        elif key == "proxy_enabled":
            s.proxy_enabled = value
        elif key == "mcp_enabled":
            s.mcp_enabled = value
    elif key in int_keys:
        value = _int(raw)
        if key == "check_interval_minutes":
            if value < 0 or value > 1440:
                raise ValueError("check_interval_minutes must be between 0 and 1440.")
            s.check_interval_minutes = value
        else:
            if value < 1024 or value > 65535:
                raise ValueError("mcp_port must be between 1024 and 65535.")
            s.mcp_port = value
    elif key in str_keys:
        value = str("" if raw is None else raw).strip()
        if key == "log_level":
            if value.lower() not in ("normal", "debug", "trace"):
                raise ValueError("log_level must be normal, debug or trace.")
            s.log_level = value.lower()
        elif key == "theme":
            try:
                from ..ui import theme
                prefs = [pref for pref, _name in theme.THEME_OPTIONS]
            except Exception:  # noqa: BLE001
                theme = None
                prefs = ["dark", "light", "system"]
            if value.lower() not in prefs:
                raise ValueError("theme must be one of: " + ", ".join(prefs) + ".")
            s.theme = value.lower()
            if theme is not None:
                try:
                    theme.install_name(s.theme)
                except Exception:  # noqa: BLE001
                    pass
        elif key == "proxy_url":
            s.proxy_url = value
        elif key == "cache_folder":
            s.cache_folder = value or None
        else:
            s.output_folder = value or None
    else:
        raise ValueError("Unknown setting key: " + key)
    port_store.save_settings(s)
    if key in ("mcp_enabled", "mcp_port"):
        window._apply_mcp()
    if key in ("proxy_enabled", "proxy_url"):
        proxy.apply(s)
    try:
        window._settings_changed()
    except Exception:  # noqa: BLE001
        pass
    return {"ok": True, "key": key, "value": value, "mcp_running": bool(
        getattr(window, "_mcp_server", None) and window._mcp_server.running)}


def call_tool(window, name: str, args: Dict[str, Any]) -> str:
    args = args if isinstance(args, dict) else {}
    s = window.settings
    if name == "get_app_state":
        mcp = getattr(window, "_mcp_server", None)
        return _dump({
            "version": VERSION,
            "os": "linux",
            "selected_port": window.effort.id if window.effort else "",
            "selected_name": window.effort.name if window.effort else "",
            "busy": window.busy,
            "running": window.running,
            "installing_id": window.installing_id or "",
            "console_open": window.console is not None,
            "ports_count": len(window.rows),
            "game_folder": s.game_folder or "",
            "ports_folder": paths.workspace(s),
            "data_folder": paths.local_root(),
            "mcp_enabled": s.mcp_enabled,
            "mcp_url": mcp.url if mcp else "",
            "mcp_running": bool(mcp and mcp.running),
        })
    if name == "list_ports":
        which = str(args.get("filter") or "all").lower()
        if which not in ("all", "installed", "available"):
            raise ValueError("filter must be all, installed or available.")
        return _dump({"ports": _port_rows(window, which)})
    if name == "get_port":
        row = _row(window, args.get("port_id"))
        doc = _state_doc(window, row.effort.id)
        doc["update_available"] = bool(getattr(row, "needs_update", False))
        doc["version_line"] = getattr(row, "version_line", "")
        doc["latest_ref"] = getattr(row, "latest_ref", "")
        return _dump(doc)
    if name == "select_port":
        row = _row(window, args.get("port_id"))
        _select(window, row)
        return _dump({"selected": True, "port": row.effort.id,
                      "message": f"Selected {row.name} in the launcher."})
    if name == "install_port":
        if window.busy:
            raise RuntimeError("An install or update is already running.")
        if window.running:
            raise RuntimeError("A port is running; stop it before installing.")
        row = _row(window, args.get("port_id"))
        if not (s.game_folder or "") or not os.path.isdir(s.game_folder or ""):
            raise RuntimeError("Set the GTA VI game folder in Settings first.")
        _select(window, row)
        mode = str(args.get("mode") or "install")
        window.install()
        return _dump({"started": True, "port": row.effort.id, "mode": mode,
                      "message": f"Install started in the launcher for {row.name}."})
    if name == "fix_port":
        if window.busy:
            raise RuntimeError("An install or update is already running.")
        if window.running:
            raise RuntimeError("A port is running; stop it before repairing.")
        row = _row(window, args.get("port_id"))
        if not (s.game_folder or "") or not os.path.isdir(s.game_folder or ""):
            raise RuntimeError("Set the GTA VI game folder in Settings first.")
        state = port_store.load_state(s, row.effort.id)
        if state.phase in ("Failed", "Cancelled"):
            state.phase = "NotInstalled"
        state.last_error = None
        port_store.save_state(s, row.effort.id, state)
        _select(window, row)
        window.install()
        return _dump({"started": True, "port": row.effort.id, "action": "repair",
                      "message": f"Repair/reinstall started for {row.name}."})
    if name == "verify_port":
        row = _row(window, args.get("port_id"))
        return _dump(_verify(window, row.effort.id))
    if name == "launch_port":
        if window.busy:
            raise RuntimeError("An install or update is running; wait for it to finish.")
        if window.running:
            raise RuntimeError("A port is already running.")
        row = _row(window, args.get("port_id"))
        state = port_store.load_state(s, row.effort.id)
        if not state.is_ready or not state.can_launch:
            raise RuntimeError(f"{row.name} is not ready to launch (phase {state.phase}).")
        _select(window, row)
        window.launch(no_mods=_bool(args.get("no_mods", False)))
        return _dump({"started": True, "port": row.effort.id, "no_mods": _bool(args.get("no_mods", False)),
                      "message": f"Launch started for {row.name}."})
    if name == "stop_port":
        if not window.running:
            return _dump({"stopped": False, "message": "No port is running."})
        window.stop_current_process()
        return _dump({"stopped": True, "message": "Stop requested for the running port."})
    if name == "cancel_task":
        cancelled = False
        if getattr(window, "install_cancel", None) is not None:
            window.install_cancel.cancel()
            cancelled = True
        if getattr(window, "run_cancel", None) is not None:
            window.run_cancel.cancel()
            cancelled = True
        return _dump({"cancelled": cancelled,
                      "message": "Cancellation requested." if cancelled else "Nothing is in progress."})
    if name == "read_console":
        lines = max(1, min(2000, _int(args.get("lines", 120))))
        contains = str(args.get("contains") or "")
        console = getattr(window, "console", None)
        if console is not None and hasattr(console, "tail_text"):
            return _dump({"console_open": True, "lines": lines, "text": console.tail_text(lines, contains)})
        path = _newest_log(debug_log.folder())
        text = _tail_file(path, lines, contains) if path else ""
        if path and not contains:
            filtered = [line for line in text.splitlines() if "[console]" in line]
            text = "\n".join(filtered[-lines:])
        return _dump({"console_open": False, "text": text,
                      "note": "The console window is not open; showing console lines from the newest debug log."})
    if name == "read_logs":
        source = str(args.get("source") or "debug").lower()
        lines = max(1, min(5000, _int(args.get("lines", 120))))
        contains = str(args.get("contains") or "")
        if source == "port":
            row = _row(window, args.get("port_id"))
            folder = paths.logs_dir(s, row.effort.id)
            candidates: List[str] = []
            if os.path.isdir(folder):
                for root, _dirs, files in os.walk(folder):
                    for fname in files:
                        candidates.append(os.path.join(root, fname))
            if not candidates:
                return _dump({"source": "port", "port": row.effort.id, "file": None, "text": "",
                              "note": "No log file exists for this port yet."})
            latest = max(candidates, key=lambda p: os.path.getmtime(p))
            return _dump({"source": "port", "port": row.effort.id, "file": latest,
                          "files": [os.path.basename(p) for p in sorted(candidates, key=os.path.getmtime)[-10:]],
                          "text": _tail_file(latest, lines, contains)})
        if source != "debug":
            raise ValueError("source must be debug or port.")
        path = _newest_log(debug_log.folder())
        if not path:
            return _dump({"source": "debug", "file": None, "text": "", "note": "No debug log exists yet."})
        return _dump({"source": "debug", "file": path, "text": _tail_file(path, lines, contains)})
    if name == "get_console_stats":
        console = getattr(window, "console", None)
        if console is None or not hasattr(console, "snapshot"):
            return _dump({"console_open": False, "note": "No console window is open."})
        data = console.snapshot()
        return _dump({"console_open": True, **data})
    if name == "refresh_ports":
        window.load_ports(True, False)
        if _bool(args.get("check_updates", True)):
            window.check_port_updates()
        return _dump({"started": True, "message": "Port list refresh started."})
    if name == "get_settings":
        return _dump(_settings_doc(window))
    if name == "set_setting":
        return _dump(_set_setting(window, args.get("key"), args.get("value")))
    raise ValueError("Unknown tool: " + str(name))
