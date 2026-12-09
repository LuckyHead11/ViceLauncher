"""GitHubApi (ETag-cached reads) and UpdateChecker (is an installed port behind its repository?)."""

from __future__ import annotations

import datetime as _dt
import json
import os
import threading
import urllib.parse
from dataclasses import dataclass
from typing import Dict, Optional, Tuple

from ..model import Effort, PortState, Recipe, parse_utc
from . import fs_util, hardlinker, http
from .launcher import run_capture


@dataclass
class UpdateStatus:
    available: bool
    installed_ref: Optional[str]
    latest_ref: Optional[str]
    url: str
    version_line: str
    version_detail: str


def releases(repo: str) -> list:
    """Every release of a port, newest first, pre-releases included and drafts skipped."""
    repo = (repo or "").strip()
    if not repo:
        return []
    return parse_releases(
        GitHubApi.get(f"https://api.github.com/repos/{repo}/releases?per_page=40"))


def parse_releases(text: Optional[str]) -> list:
    """The version picker's rows: tag, name, whether it is a pre-release, when it shipped."""
    if not text:
        return []
    try:
        root = json.loads(text)
    except ValueError:
        return []
    if not isinstance(root, list):
        return []
    out = []
    for item in root:
        if not isinstance(item, dict) or item.get("draft"):
            continue
        tag = (item.get("tag_name") or "").strip()
        if not tag:
            continue
        out.append({"tag": tag, "name": item.get("name") or tag,
                    "prerelease": bool(item.get("prerelease")),
                    "published": item.get("published_at") or "",
                    "assets": [a.get("name") for a in (item.get("assets") or [])
                               if isinstance(a, dict) and a.get("name")]})
    return out


class GitHubApi:
    """Sends If-None-Match with the last ETag. GitHub does not count a 304 against the 60/hour
    anonymous limit, so pressing Refresh repeatedly costs almost nothing."""

    _cache: Dict[str, Tuple[str, str]] = {}
    _gate = threading.Lock()
    rate_limited = False
    reset_at: Optional[_dt.datetime] = None

    @classmethod
    def get(cls, url: str) -> Optional[str]:
        with cls._gate:
            hit = cls._cache.get(url.lower())
        headers = {"Accept": "application/vnd.github+json"}
        if hit:
            headers["If-None-Match"] = hit[0]
        try:
            status, h, body = http.request(url, headers, timeout=20)
        except Exception:  # noqa: BLE001 - offline
            return None

        if status == 304 and hit:
            cls.rate_limited = False
            return hit[1]
        if status >= 400 or status < 200:
            cls.rate_limited = status in (401, 403, 429)
            reset = h.get("x-ratelimit-reset")
            if cls.rate_limited and reset and reset.isdigit():
                cls.reset_at = _dt.datetime.fromtimestamp(int(reset)).astimezone()
            return None

        text = body.decode("utf-8", errors="replace")
        etag = h.get("etag")
        if etag:
            with cls._gate:
                cls._cache[url.lower()] = (etag, text)
        cls.rate_limited = False
        return text

    @classmethod
    def unavailable_message(cls) -> str:
        if cls.rate_limited and cls.reset_at is not None:
            return f"Could not check · GitHub allows 60 an hour, resets at {cls.reset_at:%H:%M}"
        if cls.rate_limited:
            return "Could not check · GitHub rate limit reached"
        return "Could not check just now"


def short(value: Optional[str]) -> str:
    if not value:
        return "unknown"
    if value.lower().startswith("board:"):
        value = value[6:]
    return value if len(value) <= 7 else value[:7]


def url_status(recipe: Recipe, port_dir: str, state: PortState) -> Optional[UpdateStatus]:
    """A download the recipe owns: the kept archive is compared with the recipe's checksum.

    Comparing it to the repository's commit (what this used to do) meant an installed download
    never looked current, so Update now came back after every update.
    """
    if recipe.source.type != "url":
        return None
    address = (recipe.source.url or "").strip()
    digest = (recipe.source.sha256 or "").strip().lower()
    if not address or not digest:
        return None

    name = os.path.basename(urllib.parse.urlparse(address).path)
    if not name:
        name = (recipe.id or "download") + ".zip"

    archive = os.path.join(port_dir, "archive", name)
    try:
        behind = not os.path.isfile(archive) or fs_util.sha256_file(archive) != digest
    except OSError:
        return None

    installed = state.installed_ref or "an older download"
    return UpdateStatus(
        behind, installed, name, recipe.web_url,
        "a newer download is ready" if behind else "downloaded build · up to date",
        "this build comes from a file the launcher downloads; the recipe now names a different one"
        if behind else "matches the file the recipe downloads")


def relative(when: Optional[_dt.datetime]) -> str:
    if when is None:
        return ""
    span = (_dt.datetime.now(_dt.timezone.utc) - when).total_seconds()
    if span < 3600:
        return f"{int(max(1, span // 60))} min ago"
    if span < 86400:
        return f"{int(span // 3600)} h ago"
    if span < 7 * 86400:
        return f"{int(span // 86400)} d ago"
    local = when.astimezone()
    return f"{local.day} {local:%b}"


def channel_release(items: list, tag_glob: str, asset_glob: str) -> Optional[dict]:
    """The newest release on a channel that carries a file the recipe can install.

    Larpcity's Linux build ships as a pre-release on its own tags, which GitHub's
    ``releases/latest`` never returns: the update check has to walk the list the install does,
    or every update installs the same build and the "update available" box comes back.
    """
    for item in items or []:
        if not isinstance(item, dict) or item.get("draft"):
            continue
        if not hardlinker.glob_match(item.get("tag_name") or "", tag_glob):
            continue
        if any(hardlinker.glob_match(a.get("name") or "", asset_glob)
               for a in (item.get("assets") or []) if isinstance(a, dict)):
            return item
    return None


def _release_to_compare(recipe: Recipe) -> Optional[dict]:
    channel = (recipe.source.tag or "").strip()
    if not channel:
        text = GitHubApi.get(f"https://api.github.com/repos/{recipe.repo}/releases/latest")
        if text is None:
            return None
        data = json.loads(text)
        return data if isinstance(data, dict) else None
    text = GitHubApi.get(f"https://api.github.com/repos/{recipe.repo}/releases?per_page=50")
    if text is None:
        return None
    data = json.loads(text)
    if not isinstance(data, list):
        return None
    return channel_release(data, channel, recipe.source.asset or "*")


def check(effort: Effort, recipe: Recipe, state: PortState, port_dir: str) -> Optional[UpdateStatus]:
    if not state.is_ready and not state.can_launch:
        return None
    if recipe.source.type == "url":
        return url_status(recipe, port_dir, state)
    if not recipe.repo.strip():
        return None
    try:
        if recipe.source.type == "release":
            release = _release_to_compare(recipe)
            if release is None:
                return None
            tag = release.get("tag_name") or ""
            if not tag:
                return None
            published = parse_utc(release.get("published_at"))
            installed = state.installed_ref
            if installed is None:
                at = state.installed_at_dt()
                behind = at is None or (published is not None and published > at - _dt.timedelta(minutes=5))
            else:
                behind = tag.lower() != installed.lower()
            installed_label = installed or "an older release"
            latest_label = tag if published is None else f"{tag} · {relative(published)}"
            return UpdateStatus(
                behind, installed, tag, f"https://github.com/{recipe.repo}/releases",
                f"{installed_label} → {tag}" if behind else f"{tag} · up to date",
                f"installed {installed_label} · latest {latest_label} · "
                + ("update available" if behind else "up to date"))

        if recipe.is_url:
            # A mirror on another host has no GitHub API, but git itself answers the same question.
            listing = run_capture(["git", "ls-remote", recipe.clone_url, recipe.branch], port_dir)
            sha = ""
            for line in (listing or "").splitlines():
                parts = line.split("\t")
                if parts and parts[0].strip():
                    sha = parts[0].strip()
                    break
            if not sha:
                return None
            current = state.installed_ref
            if not current or not current.strip():
                current = run_capture(["git", "rev-parse", "HEAD"], os.path.join(port_dir, "app"))
            if not current or not current.strip():
                return None
            is_behind = (not sha.lower().startswith(current.lower())
                         and not current.lower().startswith(sha.lower()))
            return UpdateStatus(
                is_behind, current, sha, recipe.web_url,
                f"{short(current)} → {short(sha)}" if is_behind else f"{short(current)} · up to date",
                f"installed {short(current)} · latest {short(sha)} · "
                + ("update available" if is_behind else "up to date"))

        text = GitHubApi.get(f"https://api.github.com/repos/{recipe.repo}/commits/{recipe.branch}")
        if text is None:
            return None
        root = json.loads(text)
        sha = root.get("sha") or ""
        if not sha:
            return None
        commit = root.get("commit") or {}
        committed = parse_utc(((commit.get("committer") or {}).get("date")))
        current = state.installed_ref
        if not current or not current.strip():
            current = run_capture(["git", "rev-parse", "HEAD"], os.path.join(port_dir, "app"))
        if not current or not current.strip():
            return None
        is_behind = not sha.lower().startswith(current.lower()) and not current.lower().startswith(sha.lower())
        latest_label = short(sha) if committed is None else f"{short(sha)} · {relative(committed)}"
        return UpdateStatus(
            is_behind, current, sha, f"https://github.com/{recipe.repo}/commits/{recipe.branch}",
            f"{short(current)} → {short(sha)}" if is_behind else f"{short(current)} · up to date",
            f"installed {short(current)} · latest {latest_label} · "
            + ("update available" if is_behind else "up to date"))
    except Exception:  # noqa: BLE001
        return None
