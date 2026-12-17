"""Estimated time left for a download, from the average speed so far (matches TransferEta.cs)."""

from __future__ import annotations

import math
from typing import Optional


def seconds(done: int, total: int, elapsed: float) -> Optional[float]:
    """Seconds left, or None until there is progress and at least a second of timing."""
    if done <= 0 or total <= 0 or done >= total:
        return None
    fraction = done / total
    if elapsed < 1.0:
        return None
    return elapsed * (1.0 - fraction) / fraction


def text(left: Optional[float]) -> str:
    """"about 2m 05s left", "about 45s left"; empty when there is no estimate yet."""
    if left is None:
        return ""
    total = int(math.ceil(max(0.0, left)))
    if total <= 1:
        return "about 1s left"
    if total < 60:
        return f"about {total}s left"
    if total < 3600:
        return f"about {total // 60}m {total % 60:02d}s left"
    return f"about {total // 3600}h {(total % 3600) // 60:02d}m left"


def suffix(done: int, total: int, elapsed: float) -> str:
    label = text(seconds(done, total, elapsed))
    return "" if not label else " · " + label
