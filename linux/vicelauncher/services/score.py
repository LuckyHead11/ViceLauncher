"""Score: the tracker's own scoring model, plus a rig-fit score that is ours."""

from __future__ import annotations

import math
from typing import Optional

from ..model import Effort, Rig, fmt0

LADDER = (("loads", 10), ("boots", 20), ("menu", 30), ("world", 40), ("playable", 50))

# Builds whose own documentation covers more cards than the tracker's original list.
WIDENED_VENDORS = {"vodka"}


def supported_here(e: Effort, rig: Rig, windows: bool = False) -> bool:
    """Whether this build can run on this PC: its OS and GPU vendor are supported here."""
    if windows and (e.platform or "").lower() == "linux":
        return False
    return not wrong_vendor(e, rig)


def furthest_along(rows, rig: Optional[Rig] = None, windows: bool = False) -> Optional[Effort]:
    """The gold outline's port: the furthest along that runs on this PC and has a repository.

    Without a rig, only the repository requirement applies (used by callers and tests that do
    not know the PC)."""
    return max((e for e in rows if (e.percent or 0) > 0 and (e.repo or "").strip()
                and (rig is None or supported_here(e, rig, windows))),
               key=lambda e: e.percent, default=None)


def clamp(v: float, lo: float, hi: float) -> float:
    try:
        v = float(v)
    except (TypeError, ValueError):
        return lo
    if not math.isfinite(v):
        return lo
    return min(hi, max(lo, v))


def percent(e: Effort) -> float:
    if e.manual_score is not None:
        return clamp(e.manual_score, 0, 100)

    gw = 0.0
    if e.groundwork is not None:
        g = e.groundwork
        gw = (0.2 * clamp(g.loader, 0, 1) + 0.28 * clamp(g.shaders, 0, 1)
              + 0.32 * clamp(g.graphics, 0, 1) + 0.2 * clamp(g.proven, 0, 1))

    score = 10 * gw
    prev = score
    reached = "groundwork"
    for key, at in LADDER:
        v = clamp(getattr(e, key), 0, 1)
        if v >= 1:
            score = at
            prev = score
            reached = key
            continue
        if v > 0:
            score = max(score, prev + v * (at - prev))
        break

    quality = (0.35 * clamp(e.story, 0, 1) + 0.25 * clamp(e.render, 0, 1)
               + 0.2 * clamp(e.fps / 30.0, 0, 1) + 0.2 * clamp(e.stability, 0, 1))
    if reached == "playable":
        score = 50 + quality * 50
    # Math.Round in C# is banker's rounding, as is Python's round().
    return round(score * 10) / 10


def render_label(v: float) -> str:
    if v >= 0.99: return "Matches the console"
    if v >= 0.75: return "Close to the console"
    if v >= 0.5: return "Lit, major effects missing"
    if v >= 0.25: return "Shapes drawn, mostly unlit"
    return "Black or broken"


def story_label(v: float) -> str:
    if v >= 0.99: return "100% completion"
    if v >= 0.85: return "Main story to the credits"
    if v >= 0.6: return "Half the story"
    if v >= 0.4: return "First act"
    if v >= 0.25: return "First missions"
    if v >= 0.1: return "Prologue cleared"
    return "Stuck in the opening"


def stability_label(v: float) -> str:
    if v >= 0.99: return "Stable"
    if v >= 0.75: return "Rarely crashes"
    if v >= 0.5: return "Crashes sometimes"
    if v >= 0.2: return "Crashes often"
    return "Crashes constantly"


def _vendor_family(value) -> str:
    text = str(value or "").strip().upper()
    if not text:
        return ""
    if "NVIDIA" in text or "GEFORCE" in text or "RTX" in text or "GTX" in text:
        return "NVIDIA"
    if "AMD" in text or "RADEON" in text:
        return "AMD"
    if "INTEL" in text or "ARC" in text:
        return "INTEL"
    return text


def wrong_vendor(e: Effort, rig: Rig) -> bool:
    """A build whose GPU list does not include this PC's card."""
    # VODKA 0.7.0 and newer also run on Radeon (experimental), whatever the tracker says.
    targets = {_vendor_family(g) for g in (e.gpu or []) if _vendor_family(g)}
    if (e.id or "").lower() in WIDENED_VENDORS:
        targets.add("AMD")
    vendor = _vendor_family(rig.gpu_vendor)
    return bool(targets and vendor and vendor != "UNKNOWN" and vendor not in targets)


def _vendor_match(e: Effort, rig: Rig) -> bool:
    return not wrong_vendor(e, rig)


def fit(e: Effort, rig: Rig) -> int:
    """0-100: how well this build is likely to behave on this machine."""
    if e.fps <= 0 and e.playable < 1:
        return 0
    # The card the build was made for decides most of it: an NVIDIA-only build on a Radeon is the
    # one mistake this score exists to prevent. A build with no target runs anywhere.
    gpu = 82 if not e.gpu else (100 if _vendor_match(e, rig) else 18)
    # PortWatch does not publish stability or story for every row. Missing values get a neutral
    # middle instead of zero, or a row with fewer published fields would lose for that alone.
    stability = clamp(e.stability, 0, 1) if (e.stability or 0) > 0 else 0.6
    story = clamp(e.story, 0, 1) if (e.story or 0) > 0 else 0.4
    # Progress is the biggest signal after the GPU and speed: a port further along is a better
    # pick on this PC, and a Build Watch-only port with no progress score scores zero here.
    value = (0.35 * gpu
             + 0.20 * clamp(e.fps / 30.0, 0, 1) * 100
             + 0.30 * clamp((e.percent or 0) / 100.0, 0, 1) * 100
             + 0.10 * stability * 100
             + 0.05 * story * 100)
    # A native Linux build skips Proton entirely, which is worth a few points on Linux.
    if (e.platform or "").lower() == "linux":
        value += 4
    # A build tuned for a small card fits that card best; a card far above it gains nothing,
    # and a card below the tuning is penalised.
    if e.vram > 0 and rig.vram_gb > 0:
        if rig.vram_gb < e.vram:
            value -= 10
        elif rig.vram_gb <= e.vram + 3:
            value += 10
    # MiniXS reports a city-only low-memory figure and drops to about 19 fps in heavy draws;
    # its raw 30 fps claim otherwise puts it level with the full builds.
    if (e.id or "").lower() == "minixs":
        value -= 10
    return max(0, min(100, int(round(value))))


def native_linux_fit(e: Effort, rig: Rig) -> Optional[int]:
    """The fit floor for a native Linux build, or None when it should not apply."""
    if not ((e.platform or "").lower() == "linux" or getattr(e, "linux_badge", False)):
        return None
    if e.fps <= 0 or wrong_vendor(e, rig):
        return None
    return int(e.linux_fit or 92)


def fit_label(f: int) -> str:
    if f >= 75: return "Strong match"
    if f >= 55: return "Should run"
    if f >= 35: return "Borderline"
    if f >= 1: return "Poor match"
    return "Not running yet"


def fit_reason(e: Effort, rig: Rig, f: int) -> str:
    if e.fps <= 0:
        return "No playable build yet, so there is nothing to rate."
    gpus = "/".join(e.gpu)
    if not e.gpu:
        vendor = "no GPU target listed"
    elif _vendor_match(e, rig):
        vendor = f"built for {gpus}"
    else:
        vendor = f"{gpus}-only build on your {rig.gpu_vendor} card"
    if e.fps >= 25:
        pace = f"{fmt0(e.fps)} fps, close to the console's 30"
    elif e.fps >= 12:
        pace = f"{fmt0(e.fps)} fps, playable but slow"
    else:
        pace = f"{fmt0(e.fps)} fps, far from playable speed"
    if e.percent > 0:
        pace += f" · {fmt0(e.percent)}% of the way"
    if (e.platform or "").lower() == "linux":
        vendor += " · native Linux build"
    if e.vram > 0 and rig.vram_gb > 0:
        if rig.vram_gb + 1 < e.vram:
            pace += f" · tuned for a {e.vram} GB card, this PC has {rig.vram_gb} GB"
        elif rig.vram_gb <= e.vram + 3:
            pace += f" · tuned for a {e.vram} GB card"
    return f"{vendor} · {pace}"
