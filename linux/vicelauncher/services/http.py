"""Tiny urllib wrapper: one place for the User-Agent, timeouts and streamed downloads."""

from __future__ import annotations

import os
import time
import urllib.error
import urllib.request
from typing import Callable, Dict, Optional, Tuple

from .. import VERSION
from .cancel import CancelToken

USER_AGENT = f"ViceLauncher/{VERSION} (Linux; +desktop launcher)"


def request(url: str, headers: Optional[Dict[str, str]] = None, timeout: float = 25
            ) -> Tuple[int, Dict[str, str], bytes]:
    """GET url. Returns (status, headers, body); HTTP errors come back as their status, not raised."""
    h = {"User-Agent": USER_AGENT}
    if headers:
        h.update(headers)
    req = urllib.request.Request(url, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as res:
            return res.status, {k.lower(): v for k, v in res.headers.items()}, res.read()
    except urllib.error.HTTPError as ex:
        try:
            body = ex.read()
        except Exception:  # noqa: BLE001
            body = b""
        return ex.code, {k.lower(): v for k, v in (ex.headers or {}).items()}, body


def get_text(url: str, headers: Optional[Dict[str, str]] = None, timeout: float = 25) -> str:
    status, _h, body = request(url, headers, timeout)
    if status >= 400:
        raise RuntimeError(f"HTTP {status} from {url}")
    return body.decode("utf-8", errors="replace")


def download(url: str, path: str, expected: int = 0,
             progress: Optional[Callable[[int, int], None]] = None,
             cancel: Optional[CancelToken] = None, timeout: float = 60) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    tmp = path + ".part"
    last: Optional[BaseException] = None
    for attempt in range(1, 4):
        try:
            with urllib.request.urlopen(req, timeout=timeout) as res:
                total = int(res.headers.get("Content-Length") or 0) or expected
                read = 0
                with open(tmp, "wb") as out:
                    while True:
                        if cancel is not None:
                            cancel.throw_if_cancelled()
                        chunk = res.read(256 * 1024)
                        if not chunk:
                            break
                        out.write(chunk)
                        read += len(chunk)
                        if progress is not None:
                            progress(read, total)
            os.replace(tmp, path)
            return
        except urllib.error.HTTPError:
            # A status answer is the server's final word (404, 403, ...): retrying only delays it.
            try:
                os.remove(tmp)
            except OSError:
                pass
            raise
        except (urllib.error.URLError, OSError, TimeoutError) as ex:
            if cancel is not None:
                cancel.throw_if_cancelled()
            last = ex
            try:
                os.remove(tmp)
            except OSError:
                pass
            if attempt < 3:
                time.sleep(attempt)
    raise last if last is not None else RuntimeError("download failed")
