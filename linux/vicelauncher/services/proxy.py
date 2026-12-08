"""The proxy chosen in Advanced settings.

It goes into the environment, which is what urllib reads for every request and what git, cargo,
curl and the rest inherit when an install shells out. With no proxy chosen the environment is put
back exactly as it was at launch, so the system's own proxy keeps working.
"""

from __future__ import annotations

import os
import urllib.parse
from typing import Dict, Optional

VARIABLES = ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy")

_original: Dict[str, Optional[str]] = {}
_captured = False


def normalize(raw: str) -> Optional[str]:
    """http://host:port or https://host:port, with or without the scheme; None when unusable."""
    text = (raw or "").strip()
    if not text:
        return None
    if "://" not in text:
        text = "http://" + text
    try:
        parts = urllib.parse.urlsplit(text)
        if parts.scheme not in ("http", "https") or not parts.hostname:
            return None
        parts.port  # raises ValueError on a malformed port
    except ValueError:
        return None
    return text


def is_valid(raw: str) -> bool:
    return normalize(raw) is not None


def apply(settings) -> None:
    """Point the process (and its children) at the chosen proxy, or back at the system one."""
    global _captured
    url = normalize(getattr(settings, "proxy_url", "") or "") \
        if getattr(settings, "proxy_enabled", False) else None
    if not _captured:
        for name in VARIABLES:
            _original[name] = os.environ.get(name)
        _captured = True
    for name in VARIABLES:
        value = url if url is not None else _original[name]
        if value is None:
            os.environ.pop(name, None)
        else:
            os.environ[name] = value
