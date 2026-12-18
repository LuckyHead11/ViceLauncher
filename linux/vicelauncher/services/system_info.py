"""SystemInfo: GPU, VRAM, CPU, RAM and OS on Linux, plus a scan of the game folder."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from typing import List, Optional, Tuple

from ..model import GameFolderScan, Rig
from .hardlinker import is_protected
from .launcher import tool_path

PCI_VENDORS = {"0x10de": "NVIDIA", "0x1002": "AMD", "0x1022": "AMD", "0x8086": "Intel"}
KNOWN_GAME_EXES = ("game_scarlett_master.exe", "gta6.exe", "default.exe")


def _read(path: str) -> Optional[str]:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return None


def _cmd(argv: List[str], timeout: float = 4) -> Optional[str]:
    # lspci lives in sbin on Fedora and nvidia-smi in /usr/bin; a desktop-started AppImage has
    # neither on its PATH, which made detection fall back to "Unknown GPU" (#188).
    exe = shutil.which(argv[0], path=tool_path())
    if exe is None:
        return None
    try:
        p = subprocess.run([exe, *argv[1:]], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, timeout=timeout,
                           env={**os.environ, "PATH": tool_path()})
        return p.stdout.decode("utf-8", errors="replace") if p.returncode == 0 else None
    except (OSError, subprocess.TimeoutExpired):
        return None


def vendor(name: str) -> str:
    n = name.lower()
    if "nvidia" in n or "geforce" in n or "quadro" in n:
        return "NVIDIA"
    if "radeon" in n or "amd" in n:
        return "AMD"
    if "intel" in n:
        return "Intel"
    return "Unknown"


def _nvidia() -> Optional[Tuple[str, int]]:
    out = _cmd(["nvidia-smi", "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
    if not out:
        return None
    best = None
    for line in out.strip().splitlines():
        parts = [p.strip() for p in line.split(",")]
        if len(parts) >= 2:
            try:
                mib = float(parts[1])
            except ValueError:
                mib = 0
            if best is None or mib > best[1]:
                best = (parts[0], mib)
    if best is None:
        return None
    return best[0], int(round(best[1] / 1024))


def drm_cards() -> List[dict]:
    """GPUs from /sys/class/drm: vendor, VRAM bytes (amdgpu), PCI slot, and whether it boots the display."""
    cards = []
    base = "/sys/class/drm"
    try:
        names = sorted(n for n in os.listdir(base) if re.fullmatch(r"card\d+", n))
    except OSError:
        return cards
    for n in names:
        dev = os.path.join(base, n, "device")
        vid = (_read(os.path.join(dev, "vendor")) or "").strip().lower()
        if not vid:
            continue
        vram = (_read(os.path.join(dev, "mem_info_vram_total")) or "").strip()
        uevent = _read(os.path.join(dev, "uevent")) or ""
        slot = re.search(r"PCI_SLOT_NAME=(\S+)", uevent)
        cards.append({
            "card": n, "device": dev, "vendor": PCI_VENDORS.get(vid, "Unknown"),
            "vram": int(vram) if vram.isdigit() else 0, "slot": slot.group(1) if slot else None,
            "boot_vga": (_read(os.path.join(dev, "boot_vga")) or "").strip() == "1",
        })
    return cards


def _lspci_name(slot: Optional[str]) -> Optional[str]:
    if not slot:
        return None
    out = _cmd(["lspci", "-vmm", "-s", slot])
    if not out:
        return None
    dev = re.search(r"^Device:\s*(.+)$", out, re.M)
    ven = re.search(r"^Vendor:\s*(.+)$", out, re.M)
    if not dev:
        return None
    name = dev.group(1).strip()
    m = re.search(r"\[(.+)\]", name)
    if m:
        name = m.group(1)
    v = ven.group(1).strip() if ven else ""
    if "AMD" in v or "ATI" in v:
        return name if name.lower().startswith(("amd", "radeon")) else "AMD " + name
    if "Intel" in v:
        return name if name.lower().startswith("intel") else "Intel " + name
    return name


def _glx_renderer() -> Optional[str]:
    out = _cmd(["glxinfo", "-B"])
    if not out:
        return None
    m = re.search(r"OpenGL renderer string:\s*(.+)", out)
    if not m:
        return None
    return re.sub(r"\s*\(.*$", "", m.group(1)).strip() or None


def best_gpu() -> Tuple[str, int, str]:
    """(name, VRAM GB, vendor) of the card games will use: the discrete one with the most VRAM."""
    nv = _nvidia()
    if nv is not None:
        return nv[0], nv[1], "NVIDIA"
    cards = drm_cards()
    discrete = [c for c in cards if c["vendor"] in ("AMD", "NVIDIA")]
    pick = max(discrete, key=lambda c: c["vram"], default=None) or \
        next((c for c in cards if c["boot_vga"]), None) or (cards[0] if cards else None)
    if pick is None:
        name = _glx_renderer() or "Unknown GPU"
        return name, 0, vendor(name)
    name = _lspci_name(pick["slot"]) or _glx_renderer() or f"{pick['vendor']} GPU"
    vram_gb = int(round(pick["vram"] / 1024 ** 3)) if pick["vram"] else 0
    v = pick["vendor"] if pick["vendor"] != "Unknown" else vendor(name)
    return name, vram_gb, v


def cpu_name() -> str:
    text = _read("/proc/cpuinfo") or ""
    m = re.search(r"^model name\s*:\s*(.+)$", text, re.M) or re.search(r"^Hardware\s*:\s*(.+)$", text, re.M)
    return re.sub(r"\s+", " ", m.group(1)).strip() if m else "Unknown CPU"


def meminfo() -> dict:
    out = {}
    for line in (_read("/proc/meminfo") or "").splitlines():
        m = re.match(r"(\w+):\s+(\d+)", line)
        if m:
            out[m.group(1)] = int(m.group(2)) * 1024
    return out


def total_ram_gb() -> float:
    return meminfo().get("MemTotal", 0) / 1024 ** 3


def os_name() -> str:
    text = _read("/etc/os-release") or _read("/usr/lib/os-release") or ""
    m = re.search(r'^PRETTY_NAME="?([^"\n]+)"?', text, re.M)
    return m.group(1).strip() if m else "Linux"


def gpu_choices() -> List[str]:
    names: List[str] = []
    for card in drm_cards():
        name = _lspci_name(card.get("slot")) or _glx_renderer()
        if name and name not in names:
            names.append(name)
    auto = best_gpu()[0]
    if auto and auto != "Unknown GPU" and auto not in names:
        names.insert(0, auto)
    return names


def detect(gpu_adapter: Optional[str] = None) -> Rig:
    if gpu_adapter and gpu_adapter.strip():
        want = gpu_adapter.strip()
        for card in drm_cards():
            name = _lspci_name(card.get("slot")) or ""
            if name and name.lower() == want.lower():
                vram = int(round(card["vram"] / 1024 ** 3)) if card["vram"] else 0
                return Rig(gpu_name=name, gpu_vendor=card["vendor"], vram_gb=vram, cpu=cpu_name(),
                           ram_gb=int(round(total_ram_gb())), os=os_name())
    name, vram, ven = best_gpu()
    return Rig(gpu_name=name, gpu_vendor=ven, vram_gb=vram, cpu=cpu_name(),
               ram_gb=int(round(total_ram_gb())), os=os_name())


def cargo_jobs(ram_gb: Optional[int] = None, cores: Optional[int] = None) -> int:
    """One rustc per core runs a low-RAM PC out of memory; cap jobs by RAM (#174)."""
    ram = int(ram_gb if ram_gb is not None else total_ram_gb())
    count = int(cores if cores is not None else (os.cpu_count() or 1))
    return max(1, min(max(1, count), max(1, ram // 8)))


def find_game_folder(timeout: float = 20.0) -> Optional[str]:
    """Look for game_scarlett_master.exe on mounted drives/home, shallowly (like Find it on Windows)."""
    import time
    skip = {"proc", "sys", "dev", "run", "snap", "tmp", ".cache", "node_modules", "target",
            "AppData", "Windows", "System Volume Information", "lost+found"}
    roots = [os.path.expanduser("~"), "/mnt", "/media"]
    try:
        for line in open("/proc/mounts", encoding="utf-8", errors="replace"):
            parts = line.split()
            if len(parts) >= 2 and parts[1].startswith("/") and not parts[1].startswith(
                    ("/proc", "/sys", "/dev", "/run", "/snap", "/boot")):
                roots.append(parts[1])
    except OSError:
        pass
    started = time.monotonic()
    visited = 0
    seen = set()
    for root in roots:
        root = os.path.abspath(root)
        if root in seen or not os.path.isdir(root):
            continue
        seen.add(root)
        base_depth = root.rstrip("/").count("/")
        for current, dirs, files in os.walk(root, topdown=True, onerror=lambda _e: None):
            visited += 1
            if visited > 40000 or time.monotonic() - started > timeout:
                return None
            depth = current.rstrip("/").count("/") - base_depth
            dirs[:] = [d for d in dirs if d not in skip and not d.startswith(".")] if depth < 3 else []
            if any(name.lower() in KNOWN_GAME_EXES for name in files):
                return current
    return None


def scan(folder: str) -> GameFolderScan:
    """One walk: config, executable, .rpf count, file count and size. Never throws."""
    result = GameFolderScan(folder=folder)
    if not folder or not os.path.isdir(folder):
        return result
    known_hits = {}
    exes = []
    pending = [folder]
    while pending:
        d = pending.pop()
        try:
            with os.scandir(d) as it:
                entries = list(it)
        except OSError:
            continue
        for e in entries:
            if is_protected(e.name):
                continue
            try:
                if e.is_dir(follow_symlinks=False):
                    pending.append(e.path)
                    continue
                if not e.is_file(follow_symlinks=True):
                    continue
                st = e.stat(follow_symlinks=True)
            except OSError:
                continue
            low = e.name.lower()
            result.file_count += 1
            result.total_bytes += st.st_size
            if low.endswith(".rpf"):
                result.rpf_count += 1
            if low == "microsoftgame.config":
                result.has_config = True
            if low in KNOWN_GAME_EXES:
                known_hits.setdefault(low, e.path)
            elif low.endswith(".exe"):
                exes.append((st.st_size, e.path))
    for name in KNOWN_GAME_EXES:
        if name in known_hits:
            result.exe = known_hits[name]
            break
    if result.exe is None and exes:
        result.exe = max(exes)[1]
    return result
