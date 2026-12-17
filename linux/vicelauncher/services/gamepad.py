"""Gamepad: reads a Linux joystick (/dev/input/js*) and turns it into navigation actions.

Steam Deck in Gaming Mode also maps its controls to a keyboard, so both routes work: this reader
covers a pad that speaks the joystick API (a Deck in Desktop Mode, an Xbox or DualSense pad), and
the app's own keyboard focus handling covers Steam Input's keyboard mapping.
"""

from __future__ import annotations

import glob
import os
import select
import struct
import threading
import time
from typing import Callable, List, Optional

try:
    import fcntl
except ImportError:  # Windows: the self-test imports this module for its decoder
    fcntl = None

# The standard Linux gamepad layout (Xbox-style, which the Deck follows in Desktop Mode).
BUTTONS = {
    0: "a", 1: "b", 2: "x", 3: "y",
    4: "lb", 5: "rb",
    6: "back", 7: "start", 8: "guide",
    9: "lstick", 10: "rstick",
}
# evdev's standard Linux gamepad codes, for a Deck or a pad with no joystick node.
EV_BUTTONS = {
    0x130: "a", 0x131: "b", 0x132: "x", 0x133: "y",
    0x136: "lb", 0x137: "rb", 0x13A: "back", 0x13B: "start", 0x13C: "guide",
}
EV_DPAD = {0x220: "up", 0x221: "down", 0x222: "left", 0x223: "right"}
AXIS_PRESS = 20000
AXIS_RELEASE = 9000
FIRST_DELAY = 0.38
REPEAT = 0.12
# Sunshine's libvirtualhid creates a virtual mouse that exposes /dev/input/js0 (and a virtual
# gamepad). Clicking in a streamed session then looked like pad input to the launcher (#268).
VIRTUAL_DEVICE_MARKS = ("libvirtualhid", "sunshine")


def decode(data: bytes) -> List[tuple]:
    """Parse js_event structs into (kind, number, value); kind is 1 for a button, 2 for an axis."""
    events = []
    for offset in range(0, len(data) - 7, 8):
        _stamp, value, kind, number = struct.unpack_from("<IhBB", data, offset)
        events.append((kind & 0x7F, number, value))
    return events


def _sysfs_text(parent: str, *parts: str) -> str:
    try:
        with open(os.path.join(parent, *parts), encoding="utf-8", errors="replace") as f:
            return f.read().strip()
    except OSError:
        return ""


def _input_parent(path: str) -> str:
    return os.path.realpath(os.path.join("/sys/class/input", os.path.basename(path), "device"))


def ignored_device(name: str, phys: str = "") -> bool:
    """True for a remote/virtual input device, which is not the player's own controller."""
    text = f"{name or ''} {phys or ''}".lower()
    return any(mark in text for mark in VIRTUAL_DEVICE_MARKS)


def is_virtual_device(path: str) -> bool:
    parent = _input_parent(path)
    if not parent or not os.path.isdir(parent):
        return False
    return ignored_device(_sysfs_text(parent, "name"), _sysfs_text(parent, "phys"))


def is_controller_js(path: str) -> bool:
    """A real controller's joystick node, not a stray js node from a virtual mouse or joystick."""
    if is_virtual_device(path):
        return False
    parent = _input_parent(path)
    if not parent or not os.path.isdir(parent):
        return True
    for event in sorted(glob.glob("/sys/class/input/event*")):
        if _input_parent(event) != parent:
            continue
        dev = "/dev/input/" + os.path.basename(event)
        if os.path.exists(dev):
            return is_gamepad(dev)
    return True


def is_gamepad(path: str) -> bool:
    """True when an evdev node advertises a gamepad's south button (EVIOCGBIT for EV_KEY)."""
    if fcntl is None:
        return False
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
    except OSError:
        return False
    try:
        bits = bytearray(64)
        # _IOC(_IOC_READ, 'E', 0x20 + EV_KEY, 64)
        fcntl.ioctl(fd, 0x80404521, bits)
        return bool(bits[0x130 // 8] & (1 << (0x130 % 8)))
    except OSError:
        return False
    finally:
        os.close(fd)


class Reader(threading.Thread):
    """A daemon thread that reads the first working joystick and emits navigation actions."""

    def __init__(self, emit: Callable[[str], None], paths: Optional[List[str]] = None,
                 on_activity: Optional[Callable[[], None]] = None) -> None:
        super().__init__(daemon=True)
        self._emit = emit
        self._on_activity = on_activity
        self._paths = paths if paths is not None else [
            path for path in sorted(glob.glob("/dev/input/js*")) if is_controller_js(path)]
        self._event_paths = ([] if paths is not None else [
            path for path in sorted(glob.glob("/dev/input/event*"))
            if is_gamepad(path) and not is_virtual_device(path)])
        self._mode = "js" if self._paths else "ev"
        self._halt = threading.Event()
        self._fd: Optional[int] = None
        self._event_fds: List[int] = []
        self._last_direction = ""
        self._next_repeat = 0.0
        self._buttons_down: set = set()

    def available(self) -> bool:
        return bool(self._paths or self._event_paths)

    def start(self) -> None:  # noqa: D401 - threading.Thread
        # Always run: a pad plugged in after the launcher starts is picked up by the loop.
        super().start()

    def stop(self) -> None:
        self._halt.set()
        self._close_events()

    # --------------------------------------------------------------------------------- reading

    def run(self) -> None:
        if self._mode == "ev":
            self._run_ev()
            return
        while not self._halt.is_set():
            if self._fd is None and not self._open():
                if not self._paths:
                    self._paths = [path for path in sorted(glob.glob("/dev/input/js*"))
                                   if is_controller_js(path)]
                self._halt.wait(2.0)
                continue
            try:
                ready, _, _ = select.select([self._fd], [], [], 0.1)
                if ready:
                    data = os.read(self._fd, 8 * 64)
                    if not data:
                        raise OSError("joystick closed")
                    for kind, number, value in decode(data):
                        self._js_event(kind, number, value)
            except OSError:
                self._close()
                continue
            self._tick_repeat()

    def _open(self) -> bool:
        for path in self._paths:
            try:
                self._fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
                return True
            except OSError:
                continue
        return False

    def _open_events(self) -> bool:
        for path in self._event_paths:
            try:
                self._event_fds.append(os.open(path, os.O_RDONLY | os.O_NONBLOCK))
            except OSError:
                continue
        return bool(self._event_fds)

    def _close_events(self) -> None:
        for fd in self._event_fds:
            try:
                os.close(fd)
            except OSError:
                pass
        self._event_fds = []

    def _run_ev(self) -> None:
        """Steam Input and the Deck expose the pad as evdev nodes, often with no joystick node."""
        while not self._halt.is_set():
            if not self._event_fds and not self._open_events():
                self._event_paths = [path for path in sorted(glob.glob("/dev/input/event*"))
                                     if is_gamepad(path) and not is_virtual_device(path)]
                self._halt.wait(2.0)
                continue
            try:
                ready, _, _ = select.select(self._event_fds, [], [], 0.1)
                for fd in ready:
                    data = os.read(fd, 24 * 64)
                    if not data:
                        raise OSError("event node closed")
                    for offset in range(0, len(data) - 23, 24):
                        _sec, _usec, kind, code, value = struct.unpack_from("<qqHHi", data, offset)
                        self._ev_handle(kind, code, value)
            except OSError:
                self._close_events()
                continue
            self._tick_repeat()

    def _ev_handle(self, kind: int, code: int, value: int) -> None:
        if (kind == 1 and value) or (kind == 3 and abs(value) >= AXIS_RELEASE):
            self._activity()
        if kind == 1:  # EV_KEY
            self._ev_key(code, value)
        elif kind == 3:  # EV_ABS
            self._ev_axis(code, value)

    def _activity(self) -> None:
        """Any pad movement, mapped or not, so the controller hints come back."""
        if self._on_activity is not None:
            try:
                self._on_activity()
            except Exception:  # noqa: BLE001 - a hint must not stop the reader
                pass

    def _ev_key(self, code: int, value: int) -> None:
        action = EV_BUTTONS.get(code)
        if action:
            if value:
                self._emit(action)
            return
        direction = EV_DPAD.get(code)
        if direction is None:
            return
        if value:
            self._start_direction(direction)
        elif self._last_direction == direction:
            self._last_direction = ""

    def _ev_axis(self, code: int, value: int) -> None:
        if code in (0, 1, 0x10, 0x11):
            # Stick axes use -32768..32767; hat (d-pad) axes only -1..1.
            pair = ("left", "right") if code in (0, 0x10) else ("up", "down")
            hat = code in (0x10, 0x11)
            released = value == 0 if hat else abs(value) < AXIS_RELEASE
            if released:
                # Clear whichever direction this axis was holding, whatever sign the rest value
                # has: a stick resting slightly off-centre left "up" repeating forever (#266).
                if self._last_direction in pair:
                    self._last_direction = ""
                return
            if not hat and abs(value) < AXIS_PRESS:
                return
            self._start_direction(pair[1] if value > 0 else pair[0])
            return
        if code == 4:  # ABS_RY: the right stick scrolls the page
            if abs(value) < AXIS_RELEASE:
                if self._last_direction in ("scroll-up", "scroll-down"):
                    self._last_direction = ""
            elif abs(value) >= AXIS_PRESS:
                self._start_direction("scroll-down" if value > 0 else "scroll-up")
            return
        if code in (2, 5):  # ABS_Z / ABS_RZ: the triggers scroll
            action = "scroll-down" if code == 5 else "scroll-up"
            if value > 128:
                self._start_direction(action)
            elif value < 64 and self._last_direction == action:
                self._last_direction = ""
            return

    def _start_direction(self, direction: str) -> None:
        if direction == self._last_direction:
            return
        self._last_direction = direction
        self._next_repeat = time.monotonic() + FIRST_DELAY
        self._emit(direction)

    def _close(self) -> None:
        if self._fd is not None:
            try:
                os.close(self._fd)
            finally:
                self._fd = None

    def _js_event(self, kind: int, number: int, value: int) -> None:
        if (kind == 1 and value) or (kind == 2 and abs(value) >= AXIS_RELEASE):
            self._activity()
        if kind == 1:
            self._button(number, value)
        elif kind == 2:
            self._axis(number, value)

    def _button(self, number: int, value: int) -> None:
        action = BUTTONS.get(number)
        if not action:
            return
        if value:
            if number in self._buttons_down:  # js only sends changes; keep it safe
                return
            self._buttons_down.add(number)
            self._emit(action)
        else:
            self._buttons_down.discard(number)

    def _axis(self, number: int, value: int) -> None:
        if number in (0, 1):
            pair = ("left", "right") if number == 0 else ("up", "down")
            if abs(value) < AXIS_RELEASE:
                if self._last_direction in pair:
                    self._last_direction = ""
                return
            if abs(value) >= AXIS_PRESS:
                self._start_direction(pair[1] if value > 0 else pair[0])
            return
        if number in (6, 7):
            pair = ("left", "right") if number == 6 else ("up", "down")
            if value == 0:
                if self._last_direction in pair:
                    self._last_direction = ""
                return
            self._start_direction(pair[1] if value > 0 else pair[0])
            return
        if number == 4:  # the right stick's vertical axis scrolls the page
            if abs(value) < AXIS_RELEASE:
                if self._last_direction in ("scroll-up", "scroll-down"):
                    self._last_direction = ""
            elif abs(value) >= AXIS_PRESS:
                self._start_direction("scroll-down" if value > 0 else "scroll-up")
            return
        if number in (2, 5):  # the triggers scroll
            action = "scroll-down" if number == 5 else "scroll-up"
            if value >= AXIS_PRESS:
                self._start_direction(action)
            elif value < AXIS_RELEASE and self._last_direction == action:
                self._last_direction = ""
            return

    def _tick_repeat(self) -> None:
        if self._last_direction and time.monotonic() >= self._next_repeat:
            self._next_repeat = time.monotonic() + REPEAT
            self._emit(self._last_direction)
