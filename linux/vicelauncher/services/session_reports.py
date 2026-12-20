"""Sessionreports: one Play, measured, kept with the launcher.

The Linux launcher runs a port through Proton, so the readings come from the renderer's own output
(the same lines the Windows launcher parses). The report is the same shape as the Windows one: the
first two minutes are left out, a shorter session keeps every reading, and frames above the
display's refresh are not invented. Sessions are stored with the launcher, never in the port folder
or the saves, and only a session somebody shares reaches the board.
"""

from __future__ import annotations

import json
import math
import os
import re
import shutil
import subprocess
import threading
import time
from dataclasses import asdict, dataclass, field
from typing import Callable, List, Optional

from . import paths, system_monitor

SKIP_SECONDS = 120.0
MAX_TRACKED_FPS = 500.0
KEEP_PER_PORT = 20
BANDS = [
    ("<15", 0.0, 15.0), ("15-20", 15.0, 20.0), ("20-25", 20.0, 25.0), ("25-30", 25.0, 30.0),
    ("30-40", 30.0, 40.0), ("40-60", 40.0, 60.0), ("60+", 60.0, float("inf")),
]
NOTE_SUBJECTS = ("dlss", "fsr", "xess", "frame generation", "settings", "resolution", "swap chain",
                 "adapter", "upscaler", "hdr", "frame interval", "present budget")

_ANSI = re.compile(r"\x1B\[[0-9;?]*[A-Za-z]")
_VICTORY = re.compile(
    r"frame times:\s*(?P<frames>\d+)\s*frames,\s*median\s*(?P<median>[\d.]+)\s*ms"
    r"(?:,\s*p95\s*(?P<p95>[\d.]+))?(?:,\s*p99\s*(?P<p99>[\d.]+))?", re.IGNORECASE)
_LARP = re.compile(r"(?P<fps>\d+(?:\.\d+)?)\s*fps[\s,]+(?P<ms>\d+(?:\.\d+)?)\s*ms/frame",
                   re.IGNORECASE)
_NOT_FPS = ("target", "desired", "frame_rate", "frame rate cap", "budget", "cap of")


@dataclass
class Reading:
    at: float          # seconds since the Play started
    fps: float
    low5: Optional[float] = None
    low1: Optional[float] = None
    frames: int = 0


@dataclass
class Band:
    label: str
    seconds: float = 0.0
    percent: float = 0.0


@dataclass
class Stats:
    avg: float = 0.0
    median: float = 0.0
    low5: float = 0.0
    low1: float = 0.0
    frames: int = 0
    measured: float = 0.0
    whole: bool = False
    bands: List[Band] = field(default_factory=list)


@dataclass
class SessionReport:
    id: str
    port_id: str
    port_name: str
    build: str
    gpu: str
    machine: str
    started: float                      # seconds since 1970
    seconds: float = 0.0
    measured_seconds: float = 0.0
    skip_seconds: float = SKIP_SECONDS
    avg_fps: float = 0.0
    median_fps: float = 0.0
    low5_fps: float = 0.0
    low1_fps: float = 0.0
    frames: int = 0
    peak_working_set: int = 0
    peak_ram_percent: float = 0.0
    peak_vram_gb: float = 0.0
    avg_cpu_percent: float = 0.0
    exit_code: int = 0
    bands: List[dict] = field(default_factory=list)
    samples: List[dict] = field(default_factory=list)
    build_notes: List[str] = field(default_factory=list)
    frame_source: str = "build"
    whole_session: bool = False
    system_samples: List[dict] = field(default_factory=list)  # {t, cpu, ram, vram}
    shots: List[str] = field(default_factory=list)
    shot_seconds: List[float] = field(default_factory=list)

    @property
    def has_frames(self) -> bool:
        return bool(self.samples) or self.frames > 0


# ------------------------------------------------------------------------------------ parsing

def strip_ansi(text: str) -> str:
    return _ANSI.sub("", text or "")


def parse_line(raw: str, at: float) -> Optional[Reading]:
    """A frame reading on a renderer line, or None. The same two shapes the Windows port prints."""
    line = strip_ansi(raw)
    victory = _VICTORY.search(line)
    if victory:
        median = float(victory.group("median") or 0)
        if median <= 0:
            return None
        fps = 1000.0 / median
        if not math.isfinite(fps) or fps <= 0 or fps > MAX_TRACKED_FPS:
            return None
        p95 = float(victory.group("p95") or 0) or None
        p99 = float(victory.group("p99") or 0) or None
        low5 = 1000.0 / p95 if p95 else None
        low1 = 1000.0 / p99 if p99 else None
        if low5 is not None and low5 > MAX_TRACKED_FPS:
            low5 = None
        if low1 is not None and low1 > MAX_TRACKED_FPS:
            low1 = None
        frames = int(victory.group("frames") or 0)
        return Reading(at, fps, low5, low1, frames)
    larp = _LARP.search(line)
    if larp:
        lower = line.lower()
        if any(word in lower for word in _NOT_FPS):
            return None
        fps = float(larp.group("fps"))
        if fps <= 0 or not math.isfinite(fps) or fps > MAX_TRACKED_FPS:
            return None
        return Reading(at, fps)
    return None


def build_note(raw: str) -> Optional[str]:
    line = strip_ansi(raw).strip()
    if len(line) < 12 or len(line) > 240:
        return None
    lower = line.lower()
    return line if any(subject in lower for subject in NOTE_SUBJECTS) else None


def band_of(fps: float) -> str:
    for label, low, high in BANDS:
        if low <= fps < high:
            return label
    return BANDS[0][0]


# -------------------------------------------------------------------------------------- stats

def compute(samples: List[Reading], seconds: float, skip: float = SKIP_SECONDS) -> Stats:
    """The report's figures: time-weighted (a reading stands for the time until the next)."""
    valid = [s for s in samples
             if math.isfinite(s.fps) and 0 <= s.fps <= MAX_TRACKED_FPS]
    kept = [s for s in valid if s.at >= skip]
    whole = False
    if not kept and valid:
        kept = valid
        whole = True
    kept.sort(key=lambda s: s.at)
    result = Stats(measured=max(0.0, seconds - skip), whole=whole)
    if not kept:
        return result

    weights = []
    for i, sample in enumerate(kept):
        end = kept[i + 1].at if i + 1 < len(kept) else max(seconds, sample.at)
        weights.append(max(0.1, end - sample.at))
    total = sum(weights)
    result.measured = max(0.0, seconds) if whole else max(0.0, seconds - skip)
    result.avg = sum(s.fps * w for s, w in zip(kept, weights)) / total
    result.median = _percentile(kept, weights, 0.5)
    with_lows = [(sample, weight) for sample, weight in zip(kept, weights)
                 if sample.low5 and sample.low1]
    if with_lows:
        low_total = sum(weight for _sample, weight in with_lows)
        result.low5 = sum(sample.low5 * weight for sample, weight in with_lows) / low_total
        result.low1 = sum(sample.low1 * weight for sample, weight in with_lows) / low_total
    else:
        result.low5 = _percentile(kept, weights, 0.05)
        result.low1 = _percentile(kept, weights, 0.01)
    result.frames = sum(s.frames for s in kept)
    if result.frames == 0:
        result.frames = int(max(0.0, result.avg * result.measured))

    seconds_in_band = {label: 0.0 for label, _low, _high in BANDS}
    for sample, weight in zip(kept, weights):
        seconds_in_band[band_of(sample.fps)] += weight
    result.bands = [
        Band(label, round(seconds_in_band[label], 1),
             round(seconds_in_band[label] * 100 / total, 1) if total else 0.0)
        for label, _low, _high in BANDS
    ]
    return result


def _percentile(samples: List[Reading], weights: List[float], share: float) -> float:
    target = sum(weights) * share
    accumulated = 0.0
    for sample, weight in sorted(zip(samples, weights), key=lambda pair: pair[0].fps):
        accumulated += weight
        if accumulated >= target:
            return sample.fps
    return max(s.fps for s in samples)


# -------------------------------------------------------------------------------------- store

def root(port_id: Optional[str] = None) -> str:
    base = os.path.join(paths.local_root(), "sessions")
    return os.path.join(base, port_id) if port_id else base


def shot_path(report: SessionReport, name: str) -> str:
    return os.path.join(root(report.port_id), name)


def save(report: SessionReport) -> str:
    folder = root(report.port_id)
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, report.id + ".json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump(asdict(report), f, ensure_ascii=False, indent=None)
    _prune(report.port_id)
    return path


def load(port_id: str, report_id: str) -> Optional[SessionReport]:
    path = os.path.join(root(port_id), report_id + ".json")
    try:
        with open(path, encoding="utf-8") as f:
            return SessionReport(**json.load(f))
    except (OSError, ValueError, TypeError):
        return None


def list_reports(port_id: Optional[str] = None) -> List[SessionReport]:
    base = root(port_id)
    found: List[SessionReport] = []
    if not os.path.isdir(base):
        return found
    folders = [base] if port_id else [os.path.join(base, name) for name in os.listdir(base)]
    for folder in folders:
        if not os.path.isdir(folder):
            continue
        for name in os.listdir(folder):
            if not name.endswith(".json"):
                continue
            try:
                with open(os.path.join(folder, name), encoding="utf-8") as f:
                    data = json.load(f)
                found.append(SessionReport(**data))
            except (OSError, ValueError, TypeError):
                continue
    return sorted(found, key=lambda r: r.started, reverse=True)


def delete(report: SessionReport) -> None:
    try:
        os.remove(os.path.join(root(report.port_id), report.id + ".json"))
    except OSError:
        pass


def _prune(port_id: str) -> None:
    for old in list_reports(port_id)[KEEP_PER_PORT:]:
        delete(old)


# ----------------------------------------------------------------------------------- recorder

def _tree_rss(root_pid: int) -> int:
    """Resident memory of a process and everything it started, in bytes; 0 when it is gone."""
    parents, rss = {}, {}
    try:
        names = [n for n in os.listdir("/proc") if n.isdigit()]
    except OSError:
        return 0
    for name in names:
        try:
            with open(f"/proc/{name}/stat", encoding="utf-8", errors="replace") as f:
                stat = f.read()
            close = stat.rfind(")")
            parent = int(stat[close + 2:].split()[1])
            parents[int(name)] = parent
            with open(f"/proc/{name}/status", encoding="utf-8", errors="replace") as f:
                for line in f:
                    if line.startswith("VmRSS:"):
                        rss[int(name)] = int(line.split()[1]) * 1024
                        break
        except (OSError, ValueError, IndexError):
            continue
    total = 0
    for pid, kb in rss.items():
        hop = 0
        while pid and hop < 16:
            if pid == root_pid:
                total += kb
                break
            pid = parents.get(pid, 0)
            hop += 1
    return total


def screenshot_commands(target: str) -> List[List[str]]:
    """Silent capture tools only. gnome-screenshot is deliberately absent: on current GNOME/Fedora
    it opens its own window (or falls back to the interactive UI) and steals focus every interval."""
    return [
        ["grim", target],                           # wlroots Wayland compositors
        ["spectacle", "-b", "-n", "-o", target],    # KDE Plasma, background and without a notification
        ["scrot", target],                          # X11
        ["import", "-window", "root", target],      # X11 (ImageMagick)
    ]


class SessionRecorder:
    """Collects one Play while the port runs, then writes the report. Never raises into the UI."""

    def __init__(self, settings, effort, build: str, rig) -> None:
        self.settings = settings
        self.effort = effort
        self.report = SessionReport(
            id=time.strftime("%Y%m%d-%H%M%S"),
            port_id=effort.id,
            port_name=effort.name,
            build=build or "unknown",
            gpu="/".join(effort.gpu or []),
            machine=f"{rig.gpu_name} · {rig.cpu} · {rig.ram_gb} GB",
            started=time.time(),
        )
        self._clock = time.monotonic()
        self._lock = threading.Lock()
        self._readings: List[Reading] = []
        self._notes: List[str] = []
        self._system: List[dict] = []
        self._pid: Optional[int] = None
        self._current_rss = 0
        self._peak_rss = 0
        self._peak_ram = 0.0
        self._peak_vram = 0.0
        self._cpu_total = 0.0
        self._cpu_samples = 0
        self._stop = threading.Event()
        self._monitor = system_monitor.SystemMonitor(getattr(rig, "vram_gb", 0))
        self._shot_interval = max(15.0, min(7200.0, float(getattr(settings, "session_shot_minutes", 12) or 12) * 60.0))
        self._last_shot = 0.0
        self._shots: List[str] = []
        self._shot_seconds: List[float] = []
        self._thread = threading.Thread(target=self._sample_loop, name="session", daemon=True)
        self._thread.start()
        self.on_fps: Optional[Callable[[float], None]] = None

    def attach(self, pid: Optional[int]) -> None:
        with self._lock:
            if self._pid is None:
                self._pid = pid

    def line(self, raw: str) -> None:
        at = time.monotonic() - self._clock
        reading = parse_line(raw, at)
        with self._lock:
            if reading is not None:
                self._readings.append(reading)
            else:
                note = build_note(raw)
                if note and len(self._notes) < 12 and note not in self._notes:
                    self._notes.append(note)
        if reading is not None and self.on_fps is not None:
            try:
                self.on_fps(reading.fps)
            except Exception:  # noqa: BLE001 - a live readout must not end the session
                pass

    def live_frame_data(self):
        """Live readings for the console's dashboard, without waiting for finish()."""
        with self._lock:
            return max(0.0, time.monotonic() - self._clock), list(self._readings)

    def live_memory(self):
        """Current and peak resident memory of the port's process tree, in bytes."""
        with self._lock:
            return self._current_rss, self._peak_rss

    def _sample_loop(self) -> None:
        while not self._stop.wait(5.0):
            try:
                metrics = self._monitor.sample()
                with self._lock:
                    if metrics.ram_total_gb > 0:
                        self._peak_ram = max(self._peak_ram, metrics.ram_used_gb * 100 / metrics.ram_total_gb)
                    self._peak_vram = max(self._peak_vram, metrics.vram_used_gb)
                    self._cpu_total += metrics.cpu_percent
                    self._cpu_samples += 1
                    pid = self._pid
                    self._system.append({
                        "t": round(time.monotonic() - self._clock, 1),
                        "cpu": round(metrics.cpu_percent, 1),
                        "ram": round(metrics.ram_used_gb * 100 / metrics.ram_total_gb, 1)
                               if metrics.ram_total_gb > 0 else 0.0,
                        "vram": round(metrics.vram_used_gb, 2),
                    })
                if pid:
                    current_rss = _tree_rss(pid)
                    with self._lock:
                        self._current_rss = current_rss
                        self._peak_rss = max(self._peak_rss, current_rss)
                at = time.monotonic() - self._clock
                if (getattr(self.settings, "session_reports", True)
                        and getattr(self.settings, "session_screenshots", True)
                        and at >= self._shot_interval and at - self._last_shot >= self._shot_interval):
                    self._maybe_shot(at)
            except Exception:  # noqa: BLE001 - a sampler must not end the session
                continue

    def _maybe_shot(self, at: float) -> None:
        if len(self._shots) >= 60:
            return
        folder = root(self.report.port_id)
        try:
            os.makedirs(folder, exist_ok=True)
        except OSError:
            return
        name = f"{self.report.id}-{len(self._shots) + 1}.png"
        target = os.path.join(folder, name)
        candidates = screenshot_commands(target)
        for argv in candidates:
            if not shutil.which(argv[0]):
                continue
            try:
                result = subprocess.run(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                        timeout=6, check=False)
                if result.returncode == 0 and os.path.isfile(target):
                    self._resize_shot(target)
                    self._shots.append(name)
                    self._shot_seconds.append(round(at, 1))
                    self._last_shot = at
                    return
            except Exception:  # noqa: BLE001 - try the next capture tool
                continue

    @staticmethod
    def _resize_shot(path: str) -> None:
        try:
            import gi
            gi.require_version("GdkPixbuf", "2.0")
            from gi.repository import GdkPixbuf
            pix = GdkPixbuf.Pixbuf.new_from_file(path)
            width, height = pix.get_width(), pix.get_height()
            if width > 960 and width > 0:
                pix = pix.scale_simple(960, max(1, int(height * 960 / width)), GdkPixbuf.InterpType.BILINEAR)
                pix.savev(path, "png", [], [])
        except Exception:  # noqa: BLE001 - full-size initial PNG still works
            pass

    def finish(self, exit_code: int) -> Optional[SessionReport]:
        self._stop.set()
        self._thread.join(2.0)
        self._monitor.dispose()
        seconds = max(0.0, time.monotonic() - self._clock)
        with self._lock:
            readings = list(self._readings)
            notes = list(self._notes)
            system = list(self._system)
        stats = compute(readings, seconds)
        report = self.report
        report.seconds = seconds
        report.measured_seconds = stats.measured
        report.whole_session = stats.whole
        report.avg_fps = round(stats.avg, 1)
        report.median_fps = round(stats.median, 1)
        report.low5_fps = round(stats.low5, 1)
        report.low1_fps = round(stats.low1, 1)
        report.frames = stats.frames
        report.peak_working_set = self._peak_rss
        report.peak_ram_percent = round(self._peak_ram, 1)
        report.peak_vram_gb = round(self._peak_vram, 2)
        report.avg_cpu_percent = round(self._cpu_total / self._cpu_samples, 1) if self._cpu_samples else 0.0
        report.exit_code = exit_code
        report.bands = [asdict(band) for band in stats.bands]
        step = max(1, len(readings) // 600)
        report.samples = [{"t": round(r.at, 1), "fps": round(r.fps, 1)} for r in readings[::step]]
        system_step = max(1, len(system) // 600)
        report.system_samples = [dict(s) for s in system[::system_step]]
        report.build_notes = notes
        report.frame_source = "build" if readings else ""
        report.shots = list(self._shots)
        report.shot_seconds = list(self._shot_seconds)
        if getattr(self.settings, "session_reports", True) and (seconds >= 20 or report.samples):
            save(report)
        return report
