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


def _release_parts(repo: str):
    text = (repo or "").strip()
    if "://" in text:
        text = text.split("://", 1)[1]
    parts = text.strip("/").split("/")
    if len(parts) == 2:
        return "github.com", parts[0], parts[1]
    if len(parts) >= 3:
        name = parts[2]
        if name.endswith(".git"):
            name = name[:-4]
        return parts[0].lower(), parts[1], name
    return "", "", ""


def is_gitea(repo: str) -> bool:
    host, _owner, _name = _release_parts(repo)
    return host in ("git.gtahub.st", "git.larpcity.xyz", "codeberg.org")


def _release_page(repo: str) -> str:
    repo = (repo or "").strip().rstrip("/")
    if repo.lower().endswith(".git"):
        repo = repo[:-4]
    if "://" in repo:
        return repo + "/releases"
    return ("https://" + repo if len(repo.split("/")) >= 3 else "https://github.com/" + repo) + "/releases"


def releases(repo: str) -> list:
    """Every release of a port, newest first, pre-releases included and drafts skipped."""
    host, owner, name = _release_parts(repo)
    if not host:
        return []
    url = (f"https://{host}/api/v1/repos/{owner}/{name}/releases?limit=50" if is_gitea(repo)
           else f"https://api.github.com/repos/{owner}/{name}/releases?per_page=40")
    return parse_releases(GitHubApi.get(url))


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
                    "assets": [a.get("name") if isinstance(a, dict) else a
                               for a in (item.get("assets") or [])
                               if (a.get("name") if isinstance(a, dict) else a)]})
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


def _has_asset(item: dict, asset_glob: str) -> bool:
    for asset in item.get("assets") or []:
        name = asset.get("name") if isinstance(asset, dict) else asset
        if name and hardlinker.glob_match(str(name), asset_glob):
            return True
    return False


def _single_zip(item: dict) -> bool:
    names = [str(a.get("name") if isinstance(a, dict) else a) for a in item.get("assets") or []]
    return len([n for n in names if n.lower().endswith(".zip")]) == 1


def channel_release(items: list, tag_glob: str, asset_glob: str) -> Optional[dict]:
    """The newest release on a channel that carries a file the recipe can install.

    Larpcity's Linux build ships as a pre-release on its own tags, which GitHub's
    ``releases/latest`` never returns: the update check has to walk the list the install does,
    or every update installs the same build and the "update available" box comes back.

    A release with a renamed single zip only counts when no release matches the recipe by name:
    otherwise a test package with one zip would win over the real channel build (#211).
    """
    candidates = []
    for item in items or []:
        if not isinstance(item, dict) or item.get("draft"):
            continue
        if not hardlinker.glob_match(item.get("tag_name") or item.get("tag") or "", tag_glob):
            continue
        candidates.append(item)
    for item in candidates:
        if _has_asset(item, asset_glob):
            return item
    return next((item for item in candidates if _single_zip(item)), None)


def stable_release(items: list, asset_glob: str) -> Optional[dict]:
    """The newest stable release that carries a file the recipe can install."""
    candidates = [item for item in items or []
                  if isinstance(item, dict) and not item.get("draft")]
    carrying = [item for item in candidates if _has_asset(item, asset_glob)]
    if not carrying:
        carrying = [item for item in candidates if _single_zip(item)]
    return next((item for item in carrying if not item.get("prerelease")),
                carrying[0] if carrying else None)


def _release_to_compare(recipe: Recipe) -> Optional[dict]:
    channel = (recipe.source.tag or "").strip()
    if channel:
        hit = channel_release(releases(recipe.repo), channel, recipe.source.asset or "*")
    elif is_gitea(recipe.repo):
        hit = stable_release(releases(recipe.repo), recipe.source.asset or "*")
    else:
        text = GitHubApi.get(f"https://api.github.com/repos/{recipe.repo}/releases/latest")
        if text is None:
            return None
        data = json.loads(text)
        return data if isinstance(data, dict) else None
    if hit is None:
        return None
    return {"tag_name": hit.get("tag_name") or hit.get("tag"),
            "published_at": hit.get("published_at") or hit.get("published")}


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
                behind, installed, tag, _release_page(recipe.repo),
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
