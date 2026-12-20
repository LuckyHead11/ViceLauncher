"""SetupCheck: the assumptions an install depends on, checked in one go.

Nothing here changes anything except one temporary file inside the ports folder, removed again
immediately. The point is to say which parts of the setup are ready before the first install has
to find out the hard way.
"""

from __future__ import annotations

import os
import shutil
from typing import List, Optional, Tuple

from ..model import Settings
from . import install_engine, paths, proton, toolchain

# (ok, name, detail)
Item = Tuple[bool, str, str]
# (name, ok, detail, action, per_port): action is the installer key or the link to open.
PackRow = Tuple[str, bool, str, Optional[str], bool]


def run(s: Settings) -> List[Item]:
    items: List[Item] = []

    game = (s.game_folder or "").strip()
    game_ok = bool(game) and os.path.isdir(game)
    exe = install_engine.find_game_exe(game) if game_ok else None
    items.append((bool(exe), "Game folder",
                  exe or ("no GTA VI executable in " + game if game_ok
                          else "not set, or the folder is missing")))

    readable = False
    why = ""
    if game_ok:
        try:
            with os.scandir(game) as it:
                readable = next(it, None) is not None
            if not readable:
                why = "the folder is empty"
        except OSError as ex:
            why = str(ex)
    items.append((game_ok and readable, "Game folder readable",
                  "readable, and never written to" if readable else (why or "needs the folder above")))

    ws = paths.workspace(s)
    same = False
    if game_ok:
        try:
            parent = os.path.dirname(ws.rstrip("/")) or ws
            os.makedirs(parent, exist_ok=True)
            same = os.stat(game).st_dev == os.stat(parent).st_dev
        except OSError:
            same = False
    items.append((same, "Ports on the game's drive",
                  ws if same else f"{ws} is not on the game's filesystem, so game files would be copied"))

    writable = False
    wwhy = ""
    try:
        os.makedirs(ws, exist_ok=True)
        probe = os.path.join(ws, ".vl-write.tmp")
        with open(probe, "w", encoding="utf-8") as f:
            f.write("x")
        os.remove(probe)
        writable = True
    except OSError as ex:
        wwhy = str(ex)
    items.append((writable, "Ports folder writable", ws if writable else wwhy))

    free_gb = -1.0
    try:
        if os.path.isdir(ws):
            free_gb = shutil.disk_usage(ws).free / (1024 ** 3)
    except OSError:
        pass
    items.append((free_gb < 0 or free_gb >= 15, "Free space for a source build",
                  "unknown" if free_gb < 0 else f"{free_gb:.0f} GB free; a source build needs about 15 GB"))

    git = toolchain.find_git()
    items.append((git is not None, "git",
                  git or "not found: needed by source builds, and the launcher installs it when one needs it"))

    cargo = toolchain.find_cargo()
    items.append((cargo is not None, "Rust",
                  cargo or "not installed yet: the launcher installs it when a port is built from source"))

    gcc = toolchain.find_rust_mingw_gcc()
    items.append((gcc is not None, "MinGW cross-linker",
                  gcc or ("missing or lacking libgcc: Rust needs a GCC MinGW; install it with root: "
                          + toolchain.install_command("mingw"))))

    found = proton.pick_proton(s)
    items.append((found is not None, "Proton",
                  found.name if found else "not found in any Steam library; Windows ports need it"))

    return items


def runtime_packs(s: Settings, protons: Optional[list] = None) -> List[PackRow]:
    """Rows for the Linux Runtime packs window, matching the Windows window's list and actions."""
    git = toolchain.find_git()
    git_ok = git is not None and toolchain.run_capture([git, "--version"]) is not None
    rust_ok = toolchain.has_cargo()
    mingw = toolchain.find_rust_mingw_gcc()
    cc = next((p for name in ("cc", "gcc", "clang") for p in [toolchain.which(name)] if p), None)
    chosen = proton.pick_proton(s, protons) if protons is not None else proton.pick_proton(s)
    slr_ok = chosen is not None and chosen.runtime_ok
    if chosen is None:
        steam_detail = "Not found. Steam's Proton builds include it; install Proton in Steam."
    elif slr_ok:
        steam_detail = f"{chosen.name}: {chosen.runtime_label}."
    else:
        steam_detail = f"{chosen.name} needs {chosen.runtime_label}; check its Steam install."

    return [
        ("Git", git_ok, "Clones a port's source for a build." if git_ok
         else "Not found. Needed by source builds.", None if git_ok else "git", False),
        ("Rust toolchain", rust_ok, "Builds a port from source." if rust_ok
         else "Not found. Source builds need cargo from rustup.", None if rust_ok else "rust", False),
        ("MinGW cross-linker", mingw is not None, "Links Windows builds: " + mingw if mingw
         else "Not found. Rust's Windows target needs a GCC MinGW (" + toolchain.install_command("mingw") + ").",
         None if mingw else "mingw", False),
        ("C compiler", cc is not None, "Build scripts use " + cc if cc
         else "Not found. Cargo needs a C compiler on this machine.", None if cc else "cc", False),
        ("Proton", chosen is not None, f"{chosen.name} found." if chosen
         else "Not found in any Steam library. Install Proton Experimental or GE-Proton in Steam.",
         None if chosen else "proton", False),
        ("Steam Linux Runtime", slr_ok, steam_detail, None if slr_ok else "proton", False),
        ("Streamline (NVIDIA DLSS)", False,
         "Some ports ask for it beside their executable. Download the release the port names.",
         "streamline", True),
        ("D3D12 Agility SDK", False,
         "Whiplash and other Direct3D 12 ports may carry D3D12Core.dll. Windows 11 has it built in.",
         "agility", True),
        ("DXVK / VKD3D", chosen is not None,
         "On Linux these come with Proton; the launcher's own Proton handling picks them up." if chosen
         else "Not found: they come with Proton, so install Proton in Steam first.",
         None if chosen else "proton", False),
    ]


def describe(items: List[Item]) -> Tuple[str, str]:
    """Title and body for the dialog: ticks for what is right, crosses for what is not."""
    bad = sum(1 for ok, _name, _detail in items if not ok)
    title = ("Your setup is ready" if bad == 0
             else "One thing needs attention" if bad == 1 else f"{bad} things need attention")
    body = "\n".join(("✓ " if ok else "✗ ") + name + "\n     " + detail for ok, name, detail in items)
    return title, body
