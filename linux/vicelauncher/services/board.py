"""The public board: a heartbeat now and then, and a review when someone asks for one.

Nothing here may take the launcher down: every failure is one line in the debug log and the
next tick tries again. A board that is down is a board that is down.
"""

from __future__ import annotations

import json
import os
import threading
import time
import urllib.error
import urllib.request
import uuid
from typing import Optional, Tuple

from .. import VERSION
from . import debug_log, port_store, runners, steam_deck, system_info

DEFAULT_URL = "https://vice.kirbybirdies.com"
# Where the Vice Board is published. The API is separate, and stays on DEFAULT_URL.
WEBSITE = "https://luckyhead11.github.io/ViceLauncher/"
IDLE_SECONDS = 300      # five minutes while the launcher just sits there
PLAYING_SECONDS = 60    # a minute while a port runs

_lock = threading.Lock()
_settings = None
_playing: Optional[Tuple[str, Optional[str], Optional[str], int]] = None
_sent = 0.0
_thread: Optional[threading.Thread] = None


def base_url(settings) -> str:
    return (getattr(settings, "board_url", None) or DEFAULT_URL).rstrip("/")


def history(settings, hours: int = 48):
    """The board's last hours: one value per quarter hour, None where nothing was recorded."""
    try:
        url = base_url(settings) + f"/api/history?hours={max(1, int(hours))}"
        req = urllib.request.Request(url, headers={"User-Agent": f"ViceLauncher/{VERSION}"})
        with urllib.request.urlopen(req, timeout=12) as res:
            return json.loads(res.read().decode("utf-8", "replace"))
    except Exception as ex:  # noqa: BLE001 - the play screen simply keeps its old chart
        debug_log.write("board", f"history failed: {ex}")
        return None


def install_id(settings) -> str:
    """The random id this install is counted by. Made once, never derived from the machine."""
    if not getattr(settings, "install_id", None):
        settings.install_id = str(uuid.uuid4())
        port_store.save_settings(settings)
    return settings.install_id


def start(settings) -> None:
    global _settings, _thread
    with _lock:
        _settings = settings
        if _thread is not None:
            return
        _thread = threading.Thread(target=_loop, name="board", daemon=True)
        _thread.start()


def set_playing(port_id: Optional[str], name: Optional[str] = None,
                gpu: Optional[str] = None, playtime: int = 0) -> None:
    global _playing
    with _lock:
        _playing = (port_id, name, gpu, int(playtime or 0)) if port_id else None


def _loop() -> None:
    while True:
        try:
            _tick()
        except Exception as ex:  # noqa: BLE001 - the board must never take the launcher down
            debug_log.write("board", f"heartbeat failed: {ex}")
        time.sleep(15)


def _tick() -> None:
    global _sent
    with _lock:
        settings, playing = _settings, _playing
    if settings is None or getattr(settings, "share_data", None) is not True:
        return
    wait = IDLE_SECONDS if playing is None else PLAYING_SECONDS
    if time.time() - _sent < wait:
        return
    _sent = time.time()

    # Every sharing launcher reports its machine with the heartbeat, not only a review, so the
    # board's hardware page counts all of them.
    rig = system_info.detect()
    body = {"install": install_id(settings), "version": VERSION, "os": "linux",
            "distro": system_info.os_name(), "deck": steam_deck.is_deck(),
            "cpu": rig.cpu, "ram_gb": rig.ram_gb, "pc_gpu": rig.gpu_name}
    if playing:
        body.update({"port": playing[0], "name": playing[1], "gpu": playing[2],
                     "playtime": playing[3] if len(playing) > 3 else 0})
        if runners.is_user_entry(playing[0]):
            body["custom"] = True

    status, _answer = _post(base_url(settings) + "/api/heartbeat", body)
    if status >= 300:
        debug_log.write("board", f"heartbeat answered {status}")


def report_playtime(settings, port_id: str, name: Optional[str], gpu: Optional[str],
                    seconds: int, run_seconds: int = 0) -> None:
    """One last heartbeat with the session's total and this run's length.

    The run length is sent on every finish, whether or not the player shares a session report:
    the board's average session is built from these, and nothing else from the run leaves here.
    """
    if getattr(settings, "share_data", None) is not True:
        return
    try:
        rig = system_info.detect()
        body = {"install": install_id(settings), "version": VERSION, "os": "linux",
                "distro": system_info.os_name(), "deck": steam_deck.is_deck(),
                "cpu": rig.cpu, "ram_gb": rig.ram_gb, "pc_gpu": rig.gpu_name,
                "port": port_id, "name": name, "gpu": gpu,
                "playtime": int(max(0, seconds)), "run_seconds": int(max(0, run_seconds))}
        if runners.is_user_entry(port_id):
            body["custom"] = True
        status, _answer = _post(base_url(settings) + "/api/heartbeat", body)
        if status >= 300:
            debug_log.write("board", f"playtime answered {status}")
    except Exception as ex:  # noqa: BLE001 - the board must never take the launcher down
        debug_log.write("board", f"playtime failed: {ex}")


def share_session(settings, report, shots=None) -> Tuple[bool, str]:
    """One session report, with the same fields the Windows launcher sends."""
    if getattr(settings, "share_data", None) is not True:
        return False, "Sharing is off in Settings, so the board has nothing from this install."
    import base64
    chosen = []
    for item in (shots or [])[:5]:
        try:
            path, at = item if isinstance(item, (tuple, list)) else (item, -1)
            if not os.path.isfile(path):
                continue
            size = os.path.getsize(path)
            if size <= 0 or size > 3 * 1024 * 1024:
                continue
            with open(path, "rb") as handle:
                chosen.append({"at": round(max(0.0, float(at)), 1),
                               "image": base64.b64encode(handle.read()).decode("ascii")})
        except (OSError, ValueError, TypeError):
            continue
    # A launcher that just turned sharing on has not checked in yet; the board needs that row
    # before it accepts a report from it. The port row too, if the periodic beat has not run
    # since the port was last played. The Windows client sends the same beat first.
    try:
        _post(base_url(settings) + "/api/heartbeat",
              {"install": install_id(settings), "version": VERSION, "os": "linux",
               "port": report.port_id, "name": report.port_name, "gpu": report.gpu, "playtime": 0})
    except RuntimeError:
        pass
    body = {
        "install": install_id(settings),
        "id": report.id,
        "port": report.port_id,
        "name": report.port_name,
        "build": report.build,
        "gpu": report.gpu,
        "machine": report.machine,
        "os": "linux",
        "started": int(report.started),
        "seconds": round(report.seconds, 1),
        "measured": round(report.measured_seconds, 1),
        "whole": report.whole_session,
        "avg": report.avg_fps,
        "median": report.median_fps,
        "low5": report.low5_fps,
        "low1": report.low1_fps,
        "frames": report.frames,
        "peak_working_set": report.peak_working_set,
        "peak_ram": report.peak_ram_percent,
        "peak_vram": report.peak_vram_gb,
        "avg_cpu": report.avg_cpu_percent,
        "bands": report.bands,
        "samples": report.samples,
        "notes": report.build_notes,
        "version": VERSION,
        "screenshots": chosen,
    }
    try:
        status, answer = _post(base_url(settings) + "/api/session", body)
    except RuntimeError as ex:
        debug_log.write("board", f"session failed: {ex}")
        return False, "The board could not be reached, so nothing was sent."
    if 200 <= status < 300:
        return True, ("Shared. It is on the Vice Board's Sessions page." if not chosen else
                      f"Shared with {len(chosen)} screenshot{'s' if len(chosen) != 1 else ''}. "
                      "It is on the Vice Board's Sessions page.")
    if status == 413:
        return False, "The report was too large for the board."
    if status == 422:
        return False, answer.get("error") or "The board has not seen this install yet. Play a port once, then share."
    debug_log.write("board", f"session answered {status}: {answer}")
    return False, f"The board refused the session ({status})."


def review(settings, port: str, verdict: int, reached: Optional[str], fps: Optional[int],
           resolution: Optional[str], issues, build: Optional[str]) -> Tuple[bool, str]:
    """One review. The answer is meant for the window that asked, so it says what happened."""
    rig = system_info.detect()
    body = {
        "install": install_id(settings),
        "port": port,
        "verdict": verdict,
        "reached": reached,
        "fps": fps,
        "resolution": resolution,
        "issues": ",".join(issues or []),
        "cpu": rig.cpu,
        "ram_gb": rig.ram_gb,
        "gpu": rig.gpu_name,
        "os": "linux",
        "version": VERSION,
        "build": build,
    }
    try:
        status, answer = _post(base_url(settings) + "/api/review", body)
    except RuntimeError as ex:
        debug_log.write("board", f"review failed: {ex}")
        return False, "The board could not be reached, so nothing was sent."

    if 200 <= status < 300:
        return True, "Sent. It is on the board."
    if status == 409:
        return False, "This port was already reviewed today. Tomorrow it opens again."
    if status == 422:
        return False, answer.get("error") or "The board has not seen this port yet. Run it once."
    debug_log.write("board", f"review answered {status}: {answer}")
    return False, f"The board refused the review ({status})."


def snapshot(settings) -> Optional[dict]:
    """The whole board in one call, as the page reads it."""
    try:
        status, answer = _get(base_url(settings) + "/api/board")
    except RuntimeError:
        return None
    if status >= 300 or not isinstance(answer, dict):
        return None
    return answer


def counts(settings, port_id: str) -> Optional[dict]:
    """What the board knows about one port right now, or None if it cannot be asked."""
    try:
        status, answer = _get(base_url(settings) + "/api/board")
    except RuntimeError:
        return None
    if status >= 300:
        return None
    for port in answer.get("ports") or []:
        if port.get("id") == port_id:
            return port
    return None


def _get(url: str, timeout: float = 15) -> Tuple[int, dict]:
    request = urllib.request.Request(
        url, headers={"User-Agent": f"ViceLauncher/{VERSION} (Linux; +desktop launcher)"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as res:
            return res.status, _json(res.read())
    except urllib.error.HTTPError as ex:
        try:
            raw = ex.read()
        except Exception:  # noqa: BLE001
            raw = b""
        return ex.code, _json(raw)
    except (urllib.error.URLError, OSError) as ex:
        raise RuntimeError(str(ex)) from ex


def _post(url: str, body: dict, timeout: float = 15) -> Tuple[int, dict]:
    data = json.dumps(body).encode("utf-8")
    request = urllib.request.Request(
        url, data=data, method="POST",
        headers={
            "Content-Type": "application/json",
            "User-Agent": f"ViceLauncher/{VERSION} (Linux; +desktop launcher)",
        })
    try:
        with urllib.request.urlopen(request, timeout=timeout) as res:
            return res.status, _json(res.read())
    except urllib.error.HTTPError as ex:
        try:
            raw = ex.read()
        except Exception:  # noqa: BLE001
            raw = b""
        return ex.code, _json(raw)
    except (urllib.error.URLError, OSError) as ex:
        raise RuntimeError(str(ex)) from ex


def _json(raw: bytes) -> dict:
    try:
        got = json.loads(raw.decode("utf-8"))
        return got if isinstance(got, dict) else {}
    except (ValueError, UnicodeDecodeError):
        return {}
