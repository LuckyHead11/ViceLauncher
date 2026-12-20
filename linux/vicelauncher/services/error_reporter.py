"""ErrorReporter: a prefilled GitHub issue from a failure, with local paths removed."""

from __future__ import annotations

import os
import re
import urllib.parse
from typing import Optional

from .. import VERSION
from ..model import Effort, Rig, Settings
from . import paths
from .proton import to_wine_path

REPO = "LuckyHead11/ViceLauncher"


def title(stage: str, port_name: str) -> str:
    return f"{stage}: {port_name}"


def body(stage: str, effort: Effort, error: str, log_tail: str, settings: Settings, rig: Rig) -> str:
    lines = [
        "**What happened**",
        f"{stage} for **{effort.name}** (`{effort.repo}`).",
        "",
        "**Error**",
        "```",
        sanitize(error, effort, settings).strip(),
        "```",
        "",
        "**App**",
        f"- ViceLauncher {VERSION} (Linux)",
        f"- {rig.os} · {rig.gpu_name} ({rig.vram_gb} GB) · {rig.cpu} · {rig.ram_gb} GB RAM",
        "",
    ]
    if log_tail and log_tail.strip():
        lines += ["**Log (last lines)**", "```", sanitize(log_tail, effort, settings).rstrip(), "```", ""]
    lines.append("_Paths were replaced with placeholders before this page opened. "
                 "Remove anything else you do not want public, then submit._")
    return "\n".join(lines) + "\n"


def _replace(text: str, value: Optional[str], placeholder: str) -> str:
    """Replaces a path in POSIX form and in the Z:\\ form Wine prints, case-insensitively for Wine."""
    if not value or not value.strip() or value.strip() in ("/", "\\"):
        return text
    v = value.rstrip("/") or value
    text = text.replace(v, placeholder)
    wine = to_wine_path(v)
    text = re.sub(re.escape(wine), lambda _m: placeholder.replace("/", "\\"), text, flags=re.IGNORECASE)
    # Wine also prints the path with forward slashes behind its drive letter.
    text = re.sub(re.escape("Z:" + v), lambda _m: placeholder, text, flags=re.IGNORECASE)
    return text


def sanitize(text: str, effort: Optional[Effort], settings: Settings) -> str:
    if not text:
        return ""
    result = text
    if effort is not None:
        result = _replace(result, paths.port_dir(settings, effort.id), "<port folder>")
    result = _replace(result, paths.workspace(settings), "<ports folder>")
    if settings.game_folder and settings.game_folder.strip():
        result = _replace(result, settings.game_folder, "<game folder>")
        result = _replace(result, os.path.realpath(settings.game_folder), "<game folder>")
    result = _replace(result, paths.local_root(), "~/.local/share/ViceLauncher")
    home = os.path.expanduser("~")
    for h in {home, os.path.realpath(home)}:
        result = _replace(result, h, "~")
    user = os.path.basename(home.rstrip("/"))
    if len(user) >= 3:
        # /run/user/<uid> is harmless; a bare "/home/<name>" or "\users\<name>" anywhere else is not.
        result = re.sub(r"(?i)([/\\](?:home|users)[/\\])" + re.escape(user) + r"(?=[/\\\s'\"]|$)",
                        lambda m: m.group(1) + "<user>", result)
    return result


def issue_url(t: str, b: str) -> str:
    trimmed = b if len(b) <= 2200 else b[:2200] + "\n…(truncated)"
    return (f"https://github.com/{REPO}/issues/new?title={urllib.parse.quote(t, safe='')}"
            f"&body={urllib.parse.quote(trimmed, safe='')}&labels=bug")


def port_crash_url(effort: Effort, exit_code: int, log: str, settings: Settings, rig: Rig) -> str:
    """The launcher's port-crash form, prefilled by field id.

    A port failure still gets filed here sometimes, and arriving with the exit code and log already
    in the form is the difference between a usable report and "No response" in both fields.
    """
    from . import failure_classifier

    tail = sanitize(failure_classifier.tail(log, 60), effort, settings)
    if len(tail) > 3000:
        # Keep the end: the crash or error line is the newest one, not the oldest.
        tail = tail[-3000:]
        first_nl = tail.find("\n")
        if 0 <= first_nl < 200:
            tail = tail[first_nl + 1:]

    system = sanitize(f"{rig.os} · {rig.gpu_name} ({rig.vram_gb} GB) · {rig.cpu} · {rig.ram_gb} GB RAM",
                      effort, settings)
    params = {
        "template": "port-crash.yml",
        "port": effort.name,
        "code": f"{exit_code} (0x{exit_code & 0xFFFFFFFF:08X})",
        "log": tail,
        "system": system,
    }
    return f"https://github.com/{REPO}/issues/new?" + urllib.parse.urlencode(params)
