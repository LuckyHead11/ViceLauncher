"""Tiny urllib wrapper: one place for the User-Agent, timeouts and streamed downloads."""

from __future__ import annotations

import http.client
import os
import socket
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Callable, Dict, List, Optional, Tuple

from .. import VERSION
from .cancel import CancelToken

USER_AGENT = f"ViceLauncher/{VERSION} (Linux; +desktop launcher)"


def _prefer_ipv4(addresses):
    """IPv4 routes first, IPv6 kept as a fallback: broken IPv6 routes time out on many PCs."""
    ipv4 = [info for info in addresses if info[0] == socket.AF_INET]
    return ipv4 + [info for info in addresses if info[0] != socket.AF_INET]


def _ipv4_first_create_connection(address, timeout=socket._GLOBAL_DEFAULT_TIMEOUT, source_address=None):
    host, port = address
    infos = _prefer_ipv4(socket.getaddrinfo(host, port, 0, socket.SOCK_STREAM))
    if not infos:
        raise OSError("getaddrinfo returns an empty list")
    errors: List[OSError] = []
    for family, socktype, proto, _canon, sockaddr in infos:
        sock = None
        try:
            sock = socket.socket(family, socktype, proto)
            if timeout is not socket._GLOBAL_DEFAULT_TIMEOUT:
                sock.settimeout(timeout)
            if source_address:
                sock.bind(source_address)
            sock.connect(sockaddr)
            return sock
        except OSError as ex:
            errors.append(ex)
            if sock is not None:
                try:
                    sock.close()
                except OSError:
                    pass
    raise errors[-1] if errors else OSError("could not connect")


class _IPv4FirstHTTPConnection(http.client.HTTPConnection):
    _create_connection = staticmethod(_ipv4_first_create_connection)


class _IPv4FirstHTTPSConnection(http.client.HTTPSConnection):
    _create_connection = staticmethod(_ipv4_first_create_connection)


class _IPv4FirstHTTPHandler(urllib.request.HTTPHandler):
    def http_open(self, req):
        return self.do_open(_IPv4FirstHTTPConnection, req)


class _IPv4FirstHTTPSHandler(urllib.request.HTTPSHandler):
    def https_open(self, req):
        kwargs = {"context": self._context}
        if hasattr(self, "_check_hostname"):
            kwargs["check_hostname"] = self._check_hostname
        return self.do_open(_IPv4FirstHTTPSConnection, req, **kwargs)


def _make_opener() -> urllib.request.OpenerDirector:
    # Built per request so proxy variables applied in Settings take effect immediately.
    return urllib.request.build_opener(_IPv4FirstHTTPHandler(), _IPv4FirstHTTPSHandler())


def mirror_fallbacks(url: str) -> List[str]:
    """Original GitHub download links for a Gitea/lucia.st mirror asset (the mirror may be blocked)."""
    try:
        parts = urllib.parse.urlsplit(url)
    except ValueError:
        return []
    host = (parts.hostname or "").lower()
    seg = [s for s in parts.path.split("/") if s]
    out: List[str] = []

    def add_github(owner: str, repo: str, tag: str, asset: str) -> None:
        if owner and repo and tag and asset:
            out.append(f"https://github.com/{owner}/{repo}/releases/download/{tag}/{asset}")

    if host == "git.gtahub.st":
        if len(seg) >= 6 and seg[0].lower() == "github" and "--" in seg[1] \
                and seg[2].lower() == "releases" and seg[3].lower() == "download":
            owner, repo = seg[1].split("--", 1)
            add_github(owner, repo, seg[4], "/".join(seg[5:]))
        elif len(seg) >= 5 and seg[2].lower() == "releases" and seg[3].lower() == "download":
            add_github(seg[0], seg[1], seg[4], "/".join(seg[5:]))
    elif host == "lucia.st":
        if len(seg) >= 4 and seg[0].lower() == "releases" and "--" in seg[1]:
            owner, repo = seg[1].split("--", 1)
            add_github(owner, repo, seg[2], "/".join(seg[3:]))
    elif host == "git.larpcity.xyz":
        if len(seg) >= 5 and seg[2].lower() == "releases" and seg[3].lower() == "download":
            add_github(seg[0], seg[1], seg[4], "/".join(seg[5:]))
    return list(dict.fromkeys(u for u in out if u != url))


def request(url: str, headers: Optional[Dict[str, str]] = None, timeout: float = 25
            ) -> Tuple[int, Dict[str, str], bytes]:
    """GET url. Returns (status, headers, body); HTTP errors come back as their status, not raised."""
    h = {"User-Agent": USER_AGENT}
    if headers:
        h.update(headers)
    req = urllib.request.Request(url, headers=h)
    try:
        with _make_opener().open(req, timeout=timeout) as res:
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


def _remove(path: str) -> None:
    try:
        os.remove(path)
    except OSError:
        pass


def _download_once(opener: urllib.request.OpenerDirector, url: str, path: str, tmp: str,
                   expected: int, progress: Optional[Callable[[int, int], None]],
                   cancel: Optional[CancelToken], timeout: float) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with opener.open(req, timeout=timeout) as res:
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


def download(url: str, path: str, expected: int = 0,
             progress: Optional[Callable[[int, int], None]] = None,
             cancel: Optional[CancelToken] = None, timeout: float = 60) -> None:
    tmp = path + ".part"
    opener = _make_opener()
    candidates = [url] + mirror_fallbacks(url)
    last: Optional[BaseException] = None
    for attempt in range(1, 4):
        transient = False
        for candidate in candidates:
            try:
                _download_once(opener, candidate, path, tmp, expected, progress, cancel, timeout)
                return
            except urllib.error.HTTPError as ex:
                # A status answer is the server's final word for this URL; try the next source.
                _remove(tmp)
                last = ex if candidate == url or last is None else last
                continue
            except Exception as ex:  # noqa: BLE001 - URLError, OSError, TimeoutError
                if cancel is not None:
                    try:
                        cancel.throw_if_cancelled()
                    except Exception as cancelled:
                        _remove(tmp)
                        raise cancelled from None
                _remove(tmp)
                transient = True
                last = last if candidate != url and last is not None else ex
        if not transient:
            break
        if attempt < 3:
            time.sleep(attempt)
    raise last if last is not None else RuntimeError("download failed")
