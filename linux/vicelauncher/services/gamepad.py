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

# The standard Linux gamepad layout (Xbox-style, which the Deck follows in Desktop Mode).
BUTTONS = {
    0: "a", 1: "b", 2: "x", 3: "y",
    4: "lb", 5: "rb",
    6: "back", 7: "start", 8: "guide",
    9: "lstick", 10: "rstick",
}
AXIS_PRESS = 20000
AXIS_RELEASE = 9000
FIRST_DELAY = 0.38
REPEAT = 0.12


def decode(data: bytes) -> List[tuple]:
    """Parse js_event structs into (kind, number, value); kind is 1 for a button, 2 for an axis."""
    events = []
    for offset in range(0, len(data) - 7, 8):
        _stamp, value, kind, number = struct.unpack_from("<IhBB", data, offset)
        events.append((kind & 0x7F, number, value))
    return events


class Reader(threading.Thread):
    """A daemon thread that reads the first working joystick and emits navigation actions."""

    def __init__(self, emit: Callable[[str], None], paths: Optional[List[str]] = None) -> None:
        super().__init__(daemon=True)
        self._emit = emit
        self._paths = paths if paths is not None else sorted(glob.glob("/dev/input/js*"))
        self._stop = threading.Event()
        self._fd: Optional[int] = None
        self._last_direction = ""
        self._next_repeat = 0.0
        self._buttons_down: set = set()

    def available(self) -> bool:
        return bool(self._paths)

    def start(self) -> None:  # noqa: D401 - threading.Thread
        if self.available():
            super().start()

    def stop(self) -> None:
        self._stop.set()

    # --------------------------------------------------------------------------------- reading

    def run(self) -> None:
        while not self._stop.is_set():
            if self._fd is None and not self._open():
                self._stop.wait(2.0)
                continue
            try:
                ready, _, _ = select.select([self._fd], [], [], 0.1)
                if ready:
                    data = os.read(self._fd, 8 * 64)
                    if not data:
                        raise OSError("joystick closed")
                    for kind, number, value in decode(data):
                        self._handle(kind, number, value)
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

    def _close(self) -> None:
        if self._fd is not None:
            try:
                os.close(self._fd)
            finally:
                self._fd = None

    def _handle(self, kind: int, number: int, value: int) -> None:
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
        direction = ""
        if number in (0, 1):
            if abs(value) >= AXIS_PRESS:
                direction = ("right" if value > 0 else "left") if number == 0 else \
                            ("down" if value > 0 else "up")
        elif number in (6, 7):
            if value >= AXIS_PRESS:
                direction = "right" if number == 6 else "down"
            elif value <= -AXIS_PRESS:
                direction = "left" if number == 6 else "up"
        else:
            return

        if not direction:
            if abs(value) < AXIS_RELEASE:
                self._last_direction = ""
            return
        if direction == self._last_direction:
            return
        self._last_direction = direction
        self._next_repeat = time.monotonic() + FIRST_DELAY
        self._emit(direction)

    def _tick_repeat(self) -> None:
        if self._last_direction and time.monotonic() >= self._next_repeat:
            self._next_repeat = time.monotonic() + REPEAT
            self._emit(self._last_direction)
