"""One-time legacy Build Watch port snapshot for the PortWatch migration.

Nothing on disk is ever removed: option 1 snapshots every old port, option 2 snapshots only
ports whose workspace folder is already installed. The snapshot is merged beside PortWatch
and deduplicated by id/repository so the two lists never show the same port twice.
"""

from __future__ import annotations

import glob
import json
import os
from typing import List

from ..model import Effort
from .. import resource
from . import paths, port_store, portwatch, recipe_store, runners

_FIELDS = (
    "id", "name", "repo", "platform", "linux_fit", "linux_badge", "repo_gone", "approach",
    "target", "summary", "gpu", "highlights", "blockers", "based_on", "fps", "story",
    "render", "stability", "loads", "boots", "menu", "world", "playable", "manual_score",
    "nuked", "stars", "missing", "proof_url", "percent", "vram_gb", "ram_gb",
    "memory_score", "legacy",
)


def snapshot_path() -> str:
    return os.path.join(paths.local_root(), "legacy_ports.json")


def _to_dict(effort: Effort) -> dict:
    out = {}
    for name in _FIELDS:
        value = getattr(effort, name, None)
        if isinstance(value, (str, int, float, bool, list)) or value is None:
            out[name] = value
    return out


def _from_dict(data: dict) -> Effort:
    effort = Effort()
    for name in _FIELDS:
        if name not in data:
            continue
        value = data.get(name)
        current = getattr(effort, name)
        try:
            if isinstance(current, bool):
                value = bool(value)
            elif isinstance(current, list):
                value = list(value) if isinstance(value, list) else []
            elif isinstance(current, float):
                value = float(value or 0)
            elif isinstance(current, int) and not isinstance(current, bool):
                value = int(value or 0)
            elif isinstance(value, str):
                value = value
            else:
                continue
        except (TypeError, ValueError):
            continue
        setattr(effort, name, value)
    effort.legacy = True
    return effort


def _match_existing_id(name: str, repo: str) -> str:
    try:
        from . import buildwatch
        ids = recipe_store.ids_for_buildwatch(name)
        if ids:
            return ids[0]
        by_repo = buildwatch.id_for_repo(repo)
        if by_repo and recipe_store.has_recipe(by_repo):
            return by_repo
        slug = buildwatch.slug(name)
        if runners.has(slug) or recipe_store.has_recipe(slug):
            return slug
        for candidate in ((name or "").strip().lower(), (name or "").strip()):
            if candidate and (runners.has(candidate) or recipe_store.has_recipe(candidate)):
                return candidate
    except Exception:  # noqa: BLE001
        pass
    return ""


def build_snapshot(settings) -> List[Effort]:
    """Every old Build Watch port plus the shipped recipes/runners, without deleting any."""
    found: dict[str, Effort] = {}

    try:
        from . import buildwatch
        cache = buildwatch.cache_path()
        if os.path.isfile(cache):
            old_ports = buildwatch.parse(open(cache, encoding="utf-8", errors="replace").read())
            for effort in old_ports:
                rid = _match_existing_id(effort.name, effort.repo) or effort.id
                effort.legacy = True
                effort.from_portwatch = False
                if effort.from_buildwatch:
                    effort.percent = 0
                    effort.manual_score = None
                if rid:
                    effort.id = rid
                    try:
                        if recipe_store.has_recipe(rid):
                            from . import recipe_store as rs
                            r = rs.load(rid)
                            effort.name = (r.display or r.buildwatch or effort.name or rid).strip()
                            if not effort.repo:
                                effort.repo = r.repo or r.homepage or ""
                    except Exception:  # noqa: BLE001
                        pass
                found[effort.id.lower()] = effort
    except Exception:  # noqa: BLE001 - a missing old cache still leaves shipped recipes/runners
        pass

    for path in sorted(glob.glob(os.path.join(recipe_store.recipes_dir(), "*.json"))):
        name = os.path.basename(path)[:-5]
        if name.startswith("_"):
            continue
        try:
            data = json.load(open(path, encoding="utf-8-sig"))
        except (OSError, ValueError):
            continue
        rid = (data.get("id") or name).strip()
        if rid.lower() in found:
            continue
        display = (data.get("display") or data.get("buildwatch") or rid).strip()
        repo = (data.get("repo") or data.get("homepage") or "").strip()
        found[rid.lower()] = Effort(id=rid, name=display, repo=repo, legacy=True,
                                    from_portwatch=False)

    try:
        for entry in runners.all_entries():
            rid = (entry.id or "").strip()
            if not rid or rid.lower() in found:
                continue
            effort = Effort(
                id=rid, name=entry.name or rid,
                repo=(entry.recipe.repo if entry.recipe else "") or entry.repo,
                platform=entry.platform or "", linux_fit=int(entry.linux_fit or 0),
                approach=entry.approach or "", summary=entry.notes or "",
                gpu=list(entry.gpu or []), verified=bool(entry.verified),
                fps=float(entry.fps or 0), render=float(entry.render or 0),
                story=float(entry.story or 0), stability=float(entry.stability or 0),
                loads=1 if entry.fps > 0 else 0, boots=1 if entry.fps > 0 else 0,
                menu=1 if entry.fps > 0 else 0, world=1 if entry.fps > 0 else 0,
                playable=1 if entry.fps > 0 else 0,
                legacy=True, from_portwatch=False,
            )
            effort.percent = float(entry.percent or 0)
            found[rid.lower()] = effort
    except Exception:  # noqa: BLE001
        pass
    return list(found.values())


def buildwatch_snapshot() -> List[Effort]:
    """The 2026-12-17 Build Watch list, mapped onto shipped recipe/runner ids."""
    from . import buildwatch
    found: dict[str, Effort] = {}
    for effort in buildwatch.load_snapshot():
        if recipe_store.is_buildwatch_alias(effort.name):
            continue
        rid = _match_existing_id(effort.name, effort.repo) or effort.id
        if not rid or rid.lower() in found:
            continue
        effort.id = rid
        effort.legacy = True
        effort.from_portwatch = False
        runner = runners.find(rid)
        if runner is not None:
            repo = (runner.recipe.repo if runner.recipe else "") or runner.repo or ""
            if repo:
                effort.repo = repo
            merged_gpu = []
            for g in list(effort.gpu or []) + list(runner.gpu or []):
                from . import portwatch
                names = portwatch._gpu_names([g])
                for name in names:
                    if name not in merged_gpu:
                        merged_gpu.append(name)
            effort.gpu = merged_gpu
            effort.platform = effort.platform or runner.platform or ""
            effort.linux_fit = effort.linux_fit or int(runner.linux_fit or 0)
            if runner.name:
                effort.name = runner.name
        elif recipe_store.has_recipe(rid):
            try:
                r = recipe_store.load(rid)
                if r.display or r.buildwatch:
                    effort.name = (r.display or r.buildwatch or effort.name).strip()
                if not effort.repo:
                    effort.repo = r.repo or r.homepage or ""
                if not effort.platform and getattr(r, "platform", ""):
                    effort.platform = r.platform
            except Exception:  # noqa: BLE001
                pass
        effort.from_buildwatch = True
        effort.percent = 0
        effort.manual_score = None
        found[rid.lower()] = effort
    return list(found.values())


def merge_into(ordered: List[Effort], extras: List[Effort]) -> None:
    """Appends old ports not already present on PortWatch, matching id and repo aliases."""
    existing_ids = {(e.id or "").lower() for e in ordered}
    existing_repos = {portwatch.repo_key(e.repo) for e in ordered if e.repo}
    # PortWatch entries dedupe by id and repo key; extra entries also dedupe against each other.
    for extra in extras:
        if not extra.id or extra.id.lower() in existing_ids:
            continue
        rk = portwatch.repo_key(extra.repo)
        if rk and rk in existing_repos:
            continue
        extra.legacy = True
        extra.from_portwatch = False
        ordered.append(extra)
        existing_ids.add(extra.id.lower())
        if rk:
            existing_repos.add(rk)


def installed(settings, effort: Effort) -> bool:
    try:
        return bool(port_store.port_exists(settings, effort.id)
                    or port_store.load_state(settings, effort.id).is_ready)
    except Exception:  # noqa: BLE001
        return False


def keep_installed(settings, efforts: List[Effort]) -> List[Effort]:
    return [e for e in efforts if installed(settings, e)]


def filter_outdated_buildwatch(settings, efforts: List[Effort]) -> List[Effort]:
    """Optionally hides outdated Build Watch-only ports; installed ones always stay."""
    efforts = list(efforts)
    if not getattr(settings, "hide_buildwatch_ports", False):
        return efforts
    return [e for e in efforts
            if not (e.from_buildwatch and not e.from_portwatch) or installed(settings, e)]


def save_snapshot(efforts: List[Effort], path: str = "") -> None:
    target = path or snapshot_path()
    os.makedirs(os.path.dirname(target), exist_ok=True)
    part = target + ".part"
    with open(part, "w", encoding="utf-8") as f:
        json.dump([_to_dict(e) for e in efforts], f, ensure_ascii=False)
    os.replace(part, target)


def apply_choice(settings, keep_all: bool) -> List[Effort]:
    """Builds and stores the snapshot for the user's migration choice."""
    efforts = build_snapshot(settings)
    if not keep_all:
        efforts = keep_installed(settings, efforts)
    save_snapshot(efforts)
    settings.legacy_ports_enabled = bool(keep_all)
    settings.portwatch_migration_done = True
    port_store.save_settings(settings)
    return efforts


def hide_old_once(settings) -> bool:
    """Hides the old lists once for existing installs; installed ports always stay listed."""
    if getattr(settings, "old_ports_reset_done", False):
        return False
    settings.old_ports_reset_done = True
    settings.legacy_ports_enabled = False
    settings.show_buildwatch_ports = False
    return True


def _visible(settings, efforts: List[Effort]) -> List[Effort]:
    if getattr(settings, "legacy_ports_enabled", False):
        return efforts
    return keep_installed(settings, efforts)


def load(settings) -> List[Effort]:
    try:
        data = json.load(open(snapshot_path(), encoding="utf-8"))
        if not isinstance(data, list):
            raise ValueError("legacy snapshot is not a list")
    except (OSError, ValueError):
        # Missing or corrupt snapshot: rebuild it from shipped recipes/runners instead of
        # silently dropping every preserved old port.
        rebuilt = build_snapshot(settings)
        try:
            save_snapshot(rebuilt)
        except OSError:
            pass
        return _visible(settings, rebuilt)
    out = []
    for item in data:
        if not isinstance(item, dict):
            continue
        try:
            effort = _from_dict(item)
        except Exception:  # noqa: BLE001 - skip only the malformed entry
            continue
        if effort.id:
            out.append(effort)
    if not out and data:
        rebuilt = build_snapshot(settings)
        try:
            save_snapshot(rebuilt)
        except OSError:
            pass
        return _visible(settings, rebuilt)
    return _visible(settings, out)


def needs_prompt(settings) -> bool:
    """Existing installs get the one-time dialog; fresh installs do not."""
    if getattr(settings, "portwatch_migration_done", False):
        return False
    if getattr(settings, "known_ports", None) or getattr(settings, "recent_ports", None):
        return True
    try:
        if os.path.isfile(os.path.join(paths.local_root(), "cache", "buildwatch.js")):
            return True
        workspace = paths.workspace(settings)
        if os.path.isdir(workspace) and any(
                os.path.isdir(os.path.join(workspace, name)) for name in os.listdir(workspace)):
            return True
    except OSError:
        pass
    return False


def mark_fresh(settings) -> None:
    settings.portwatch_migration_done = True
    settings.legacy_ports_enabled = False
    port_store.save_settings(settings)
