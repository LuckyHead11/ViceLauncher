"""The app-wide task list: every install, update, uninstall, mod change and check reports here.

The main window draws these tasks in a bar above the status line, so two things running at the
same time (a port install and a mod install) both stay visible with their own detail.
"""

from __future__ import annotations

import threading
import time
from dataclasses import dataclass
from typing import Callable, List, Optional

RUNNING = "running"
DONE = "done"
FAILED = "failed"
CANCELLED = "cancelled"

_UNSET = object()


@dataclass
class Task:
    id: int
    title: str
    detail: str
    percent: Optional[float]
    state: str
    started: float
    ended: Optional[float]


_lock = threading.RLock()
_tasks: List[Task] = []
_next_id = 0
_listeners: List[Callable[[], None]] = []


def subscribe(fn: Callable[[], None]) -> None:
    with _lock:
        if fn not in _listeners:
            _listeners.append(fn)


def unsubscribe(fn: Callable[[], None]) -> None:
    with _lock:
        if fn in _listeners:
            _listeners.remove(fn)


def _notify() -> None:
    with _lock:
        listeners = list(_listeners)
    for fn in listeners:
        try:
            fn()
        except Exception:  # noqa: BLE001 - a broken listener must not stop the work
            pass


def start(title: str, detail: str = "Starting…") -> int:
    global _next_id
    with _lock:
        _next_id += 1
        task_id = _next_id
        _tasks.append(Task(task_id, title or "", detail or "", None, RUNNING, time.monotonic(), None))
    _notify()
    return task_id


def update(task_id: Optional[int], detail: Optional[str] = None, percent=_UNSET) -> None:
    if task_id is None:
        return
    with _lock:
        task = next((t for t in _tasks if t.id == task_id), None)
        if task is None or task.state != RUNNING:
            return
        if detail:
            task.detail = detail
        if percent is not _UNSET:
            task.percent = percent
    _notify()


def _finish(task_id: Optional[int], state: str, detail: Optional[str]) -> None:
    if task_id is None:
        return
    with _lock:
        task = next((t for t in _tasks if t.id == task_id), None)
        if task is None or task.state != RUNNING:
            return
        task.state = state
        if detail:
            task.detail = detail
        if state == DONE:
            task.percent = 100.0
        task.ended = time.monotonic()
    _notify()


def complete(task_id: Optional[int], detail: Optional[str] = None) -> None:
    _finish(task_id, DONE, detail)


def fail(task_id: Optional[int], detail: Optional[str] = None) -> None:
    _finish(task_id, FAILED, detail)


def cancel(task_id: Optional[int], detail: Optional[str] = None) -> None:
    _finish(task_id, CANCELLED, detail)


def show_overall(visible_tasks: int) -> bool:
    """The panel always keeps one main overall bar, including for a single task."""
    return visible_tasks > 0


def summary(active_tasks: int, title: str = "") -> str:
    """Header: the running task's title for one task, or how many tasks are running."""
    if active_tasks == 1 and (title or "").strip():
        return title.strip().upper()
    return "1 TASK RUNNING" if active_tasks == 1 else f"{max(0, active_tasks)} TASKS RUNNING"


def progress(task) -> str:
    """Current step and percentage for the single running task."""
    position = "Working…" if task.percent is None else f"{task.percent:.0f}%"
    detail = (task.detail or "").strip()
    return f"{detail} · {position}" if detail else position


def snapshot(keep_finished_seconds: float = 4.0) -> List[Task]:
    """Running tasks plus recently finished ones, as copies safe to read from the UI."""
    cutoff = time.monotonic() - max(0.0, keep_finished_seconds)
    with _lock:
        _tasks[:] = [t for t in _tasks
                     if t.state == RUNNING or (t.ended if t.ended is not None else t.started) >= cutoff]
        return [Task(t.id, t.title, t.detail, t.percent, t.state, t.started, t.ended) for t in _tasks]
