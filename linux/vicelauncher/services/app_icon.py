"""Keep the user's installed app icon in step with the Christmas decoration season/toggle."""

from __future__ import annotations

import os
import subprocess

from .. import APP_ID, resource
from . import paths


def sync_app_icon(festive: bool) -> None:
    name = "logo-christmas.png" if festive else "logo.png"
    source = ""
    for candidate in (resource(name), resource("src", name)):
        if os.path.isfile(candidate):
            source = candidate
            break
    if not source:
        return
    data = os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")
    icons = os.path.join(data, "icons", "hicolor", "256x256", "apps")
    target = os.path.join(icons, APP_ID + ".png")
    try:
        with open(source, "rb") as f:
            wanted = f.read()
        try:
            with open(target, "rb") as f:
                if f.read() == wanted:
                    return
        except OSError:
            pass
        os.makedirs(icons, exist_ok=True)
        temp = target + ".tmp"
        with open(temp, "wb") as f:
            f.write(wanted)
        os.replace(temp, target)
    except OSError:
        return
    try:
        subprocess.run(["gtk-update-icon-cache", "-q", "-f", "-t", os.path.join(data, "icons", "hicolor")],
                       timeout=5, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    except (OSError, subprocess.SubprocessError):
        pass
