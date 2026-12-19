"""PortWatch is ViceLauncher's only port source.

Reads PortWatch's own published JSON files (no HTML scraping):
  * data/tracker.json     - tracker metadata, descriptions, GPU targets and watchlist
  * data/community.json   - PortWatch Lab race metrics, including Memory use
  * assets/js/lab-engine.js - README-backed Intel claims (LAB_GPU_CLAIMS)

Both JSON files are merged and deduplicated by repository/id aliases, then cached so an
offline start keeps the last list and a first start still has a bundled fallback.
"""

from __future__ import annotations

import datetime as _dt
import json
import math
import os
import re
import time
from dataclasses import dataclass, field
from typing import List, Optional

from ..model import Effort, GroundworkInfo
from . import debug_log, http, paths, recipe_store, runners, score

URL_TRACKER = "https://portwatch-vi.xyz/data/tracker.json"
URL_COMMUNITY = "https://portwatch-vi.xyz/data/community.json"
URL_CLAIMS = "https://portwatch-vi.xyz/assets/js/lab-engine.js"
FRESH_SECONDS = 3 * 3600
RACE_MAX = 10  # PortWatch's front page shows only the first 10 race cards
KEEP_ALWAYS = {"victory-xmem"}
LAB_PARTS = (("perf", ("fps",)), ("render", ("render",)), ("memory", ("vramGb", "ramGb")))

FALLBACK = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data",
                        "portwatch-fallback.json")

# Old Build Watch / recipe ids that PortWatch names differently. Kept tiny and explicit so the two
# lists never show the same port twice.
ID_ALIASES = {
    "larpcity": "cnf",
    "larp-amd": "cnf-amd",
    "gimmzy": "gimzzy",
}

INTEL_CLAIMS_FALLBACK = {
    "victory-intel": ["Intel"], "clancy-larp": ["Intel"], "larp-amd": ["Intel"],
    "larp-amd-rdna1": ["Intel"], "port-live": ["Intel"], "projectmattia": ["Intel"],
    "leila": ["Intel"], "longroad": ["Intel"], "victory-lite": ["Intel"], "jlvi": ["Intel"],
    "miamivice": ["Intel"], "palmline": ["Intel"],
}


@dataclass
class PortWatchResult:
    efforts: List[Effort] = field(default_factory=list)
    fetched_at: Optional[_dt.datetime] = None
    offline: bool = False
    error: Optional[str] = None
    built_in: bool = False


def cache_paths() -> tuple[str, str, str]:
    base = os.path.join(paths.local_root(), "cache")
    return (os.path.join(base, "portwatch-tracker.json"),
            os.path.join(base, "portwatch-community.json"),
            os.path.join(base, "portwatch-claims.json"))


def repo_key(repo: str) -> str:
    """Canonical owner/name key across GitHub, Gitea mirrors, host paths and .git URLs."""
    text = (repo or "").strip().lower()
    if not text:
        return ""
    if "://" in text:
        text = text.split("://", 1)[1]
    text = text.rstrip("/")
    if text.endswith(".git"):
        text = text[:-4]
    if text.startswith("www."):
        text = text[4:]
    if text.startswith("rad:"):
        return text
    parts = [p for p in text.split("/") if p]
    if not parts:
        return ""
    if len(parts) == 1:
        return parts[0]
    if len(parts) == 2:
        return parts[0] + "/" + parts[1]
    host = parts[0]
    if host == "git.gtahub.st" and parts[1] == "github" and "--" in parts[2]:
        left, right = parts[2].split("--", 1)
        return left + "/" + right
    if host in ("github.com", "www.github.com", "git.gtahub.st"):
        return parts[-2] + "/" + parts[-1]
    return parts[-2] + "/" + parts[-1]


def parse_intel_claims(text: str) -> dict:
    """Pull PortWatch's explicit README-backed Intel claims out of lab-engine.js."""
    out = dict(INTEL_CLAIMS_FALLBACK)
    m = re.search(r"LAB_GPU_CLAIMS\s*=\s*\{(.*?)\}\s*;", text or "", re.S)
    if not m:
        return out
    body = m.group(1)
    for match in re.finditer(r"(?:'([^']+)'|\b([A-Za-z0-9_-]+))\s*:\s*\[([^\]]*)\]", body):
        name = match.group(1) or match.group(2)
        gpus = [g for g in re.findall(r"['\"]([^'\"]+)['\"]", match.group(3)) if g]
        if name:
            out[name.strip().lower()] = gpus
    return out


def _txt(e, name) -> str:
    v = e.get(name) if isinstance(e, dict) else None
    return v.strip() if isinstance(v, str) else ""


def _num(e, name, default: float = 0.0) -> float:
    v = e.get(name) if isinstance(e, dict) else None
    return float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else default


def _val(e, name) -> float:
    v = e.get(name) if isinstance(e, dict) else None
    if v is True:
        return 1.0
    if isinstance(v, (int, float)) and not isinstance(v, bool):
        return float(v)
    return 0.0


def _strings(e, name) -> list:
    v = e.get(name) if isinstance(e, dict) else None
    if not isinstance(v, list):
        return []
    return [x.strip() for x in v if isinstance(x, str) and x.strip()]


def is_safe_id(pid: str) -> bool:
    if not pid or not pid.strip() or pid in (".", ".."):
        return False
    bad = set('/\\\0<>:"|?*')
    return not any(c in bad or ord(c) < 32 for c in pid)


def _recipe_meta(pid: str) -> tuple[str, str, bool, bool]:
    """(repo, platform, linux_badge, linux_fit) from shipped recipes/runners, if any."""
    repo, platform, badge, linux_fit = "", "", False, 0
    runner = runners.find(pid)
    if runner is not None:
        repo = (runner.recipe.repo if runner.recipe else "") or runner.repo
        platform = runner.platform or ""
        linux_fit = int(runner.linux_fit or 0)
    if not repo and recipe_store.has_recipe(pid):
        try:
            r = recipe_store.load(pid)
            repo = r.repo or r.homepage or ""
            platform = (r.platform or "").lower() if hasattr(r, "platform") else platform
            badge = bool(getattr(r, "linux_badge", False))
            linux_fit = int(getattr(r, "linux_fit", 0) or linux_fit)
        except Exception:  # noqa: BLE001
            pass
    return repo, platform, badge, linux_fit


def _existing_index() -> dict:
    """repo_key -> existing recipe/runner id, plus id -> id."""
    by_repo: dict[str, str] = {}
    ids: dict[str, str] = {}
    try:
        rdir = recipe_store.recipes_dir()
        for name in sorted(os.listdir(rdir)):
            if not name.endswith(".json") or name.startswith("_"):
                continue
            try:
                data = json.load(open(os.path.join(rdir, name), encoding="utf-8-sig"))
            except (OSError, ValueError):
                continue
            rid = (data.get("id") or name[:-5]).strip().lower()
            ids[rid] = rid
            for field in ("repo", "homepage"):
                key = repo_key(data.get(field) or "")
                if key:
                    by_repo[key] = rid
    except OSError:
        pass
    try:
        for entry in runners.all_entries():
            rid = (entry.id or "").strip().lower()
            ids[rid] = rid
            recipe = entry.recipe
            for raw in ((recipe.repo if recipe else ""), (recipe.homepage if recipe else ""), entry.repo):
                key = repo_key(raw or "")
                if key:
                    by_repo[key] = rid
    except Exception:  # noqa: BLE001
        pass
    return {"repos": by_repo, "ids": ids}


def _canonical_id(raw_id: str, repo: str, index: dict, build_key: str = "") -> str:
    key = repo_key(repo)
    if key and key in index["repos"]:
        return index["repos"][key]
    lowered = (raw_id or build_key or "").strip().lower()
    if lowered in ID_ALIASES:
        lowered = ID_ALIASES[lowered]
    if lowered in index["ids"]:
        return index["ids"][lowered]
    return lowered


def _finite_number(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def _race_top_build_ids(community_doc: dict, tracker_doc: dict) -> list:
    """The front-page race's first RACE_MAX build ids (score, testers), mirroring app.js/lab-engine.js."""
    builds = community_doc.get("builds") if isinstance(community_doc, dict) else None
    if not isinstance(builds, dict):
        return []
    nuked = {str(n.get("lab") or "").strip().lower() for n in (tracker_doc.get("nukedBuilds") or [])
             if isinstance(n, dict) and n.get("lab")}
    ranked = []
    for key, build in builds.items():
        if not isinstance(build, dict):
            continue
        bid = str(key).strip().lower()
        if (_txt(build, "status") or "testing").lower() != "testing" or bid in nuked:
            continue
        modes = build.get("modes") if isinstance(build.get("modes"), dict) else {}
        m = modes.get("on") if isinstance(modes.get("on"), dict) else {}
        testers = m.get("testers", build.get("testers")) if build.get("rt") == "on" else m.get("testers")
        if not _finite_number(testers) or float(testers) < 25:
            continue
        under_review = bool(m.get("burst")) if m else (build.get("rt") == "on" and bool(build.get("burst")))
        if under_review:
            continue
        if isinstance(m.get("lab"), dict):
            entry_lab, entry_gta = m["lab"], (m.get("gta") if isinstance(m.get("gta"), dict) else {})
        elif build.get("rt") == "on" and isinstance(build.get("lab"), dict):
            entry_lab, entry_gta = build["lab"], (build.get("gta") if isinstance(build.get("gta"), dict) else {})
        else:
            score_m = m.get("score")
            entry_lab = {"playable": _finite_number(score_m) and float(score_m) >= 30}
            entry_gta = {"fps": m.get("fps"), "render": m.get("render")}
        if entry_lab.get("playable"):
            need = m.get("need") if isinstance(m.get("need"), dict) else {}
            missing = False
            for part, fields in LAB_PARTS:
                has = any(entry_gta.get(f) not in (None, "") and _finite_number(entry_gta.get(f)) for f in fields) \
                    or need.get(part) == 0
                if not has:
                    missing = True
                    break
            if missing:
                continue
        if build.get("rt") == "on":
            lab = build.get("lab") if isinstance(build.get("lab"), dict) else {}
            testers_view = testers
        elif isinstance(m.get("lab"), dict):
            lab = m["lab"]
            testers_view = m.get("testers")
        else:
            lab = {"score": m.get("score")}
            testers_view = m.get("testers")
        score_view = lab.get("score")
        if not _finite_number(score_view):
            continue
        ranked.append((float(score_view), float(testers_view or 0), bid))
    ranked.sort(key=lambda row: (-row[0], -row[1]))
    return [bid for _, _, bid in ranked[:RACE_MAX]]


def _gpu_names(values) -> list:
    out = []
    for value in values or []:
        if not isinstance(value, str):
            continue
        v = value.strip()
        if not v:
            continue
        low = v.lower()
        name = "NVIDIA" if low.startswith("nvidia") else ("AMD" if low in ("amd", "radeon") else
                                                          ("Intel" if low.startswith("intel") else v))
        if name not in out:
            out.append(name)
    return out


def _tracker_effort(e: dict) -> Effort:
    gta = e.get("gta") if isinstance(e.get("gta"), dict) else {}
    stats = e.get("stats") if isinstance(e.get("stats"), dict) else {}
    effort = Effort(
        id=_txt(e, "id"), name=_txt(e, "name"), repo=_txt(e, "repo"),
        approach=_txt(e, "approach"), target=_txt(e, "target"), summary=_txt(e, "summary"),
        gpu=_gpu_names(_strings(e, "gpu")), highlights=_strings(e, "highlights"),
        blockers=_strings(e, "blockers"), based_on=_strings(e, "basedOn"),
        stars=int(_num(stats, "stars")))
    manual = e.get("manualScore")
    if isinstance(manual, (int, float)) and not isinstance(manual, bool):
        effort.manual_score = float(manual)
    gw = e.get("groundwork")
    if isinstance(gw, dict):
        effort.groundwork = GroundworkInfo(_num(gw, "loader"), _num(gw, "shaders"),
                                           _num(gw, "graphics"), _num(gw, "proven"))
    effort.fps = _num(gta, "fps")
    effort.story = _num(gta, "story")
    effort.render = _num(gta, "render")
    effort.stability = _num(gta, "stability")
    effort.loads = _val(gta, "loads")
    effort.boots = _val(gta, "boots")
    effort.menu = _val(gta, "menu")
    effort.world = _val(gta, "world")
    effort.playable = _val(gta, "playable")
    proof = e.get("proof") if isinstance(e.get("proof"), dict) else {}
    effort.proof_url = _txt(proof, "url")
    return effort


def _apply_metrics(effort: Effort, gta: dict, gpus=None, manual=None) -> None:
    if not isinstance(gta, dict):
        return
    fps = _num(gta, "fps")
    render = _num(gta, "render")
    story = _num(gta, "story")
    stability = _num(gta, "stability")
    if fps > 0:
        effort.fps = fps
    if render > 0:
        effort.render = render
    if story > 0:
        effort.story = story
    if stability > 0:
        effort.stability = stability
    if _num(gta, "vramGb") > 0:
        effort.vram_gb = _num(gta, "vramGb")
    if _num(gta, "ramGb") > 0:
        effort.ram_gb = _num(gta, "ramGb")
    for key in ("loads", "boots", "menu", "world", "playable"):
        if _val(gta, key) > 0:
            setattr(effort, key, _val(gta, key))
    if gpus:
        for g in gpus:
            if g not in effort.gpu:
                effort.gpu.append(g)
    if manual is not None:
        effort.manual_score = manual


def _merge_gpu(effort: Effort, gpus) -> None:
    for g in _gpu_names(gpus):
        if g not in effort.gpu:
            effort.gpu.append(g)


def _community_gpus(build: dict, key: str, claims: dict) -> list:
    out = []
    for vendor in (build.get("byVendor") or {}).keys():
        out.extend(_gpu_names([vendor]))
    out.extend(_gpu_names(claims.get(key.lower()) or []))
    return list(dict.fromkeys(out))


def parse(tracker_text: str, community_text: str, claims: Optional[dict] = None) -> List[Effort]:
    try:
        tracker_doc = json.loads(tracker_text)
    except (TypeError, ValueError):
        tracker_doc = {}
    try:
        community_doc = json.loads(community_text)
    except (TypeError, ValueError):
        community_doc = {}
    tracker_list = tracker_doc.get("efforts") if isinstance(tracker_doc, dict) else None
    if not isinstance(tracker_list, list):
        tracker_list = []
    builds = community_doc.get("builds") if isinstance(community_doc, dict) else None
    if not isinstance(builds, dict):
        builds = {}
    claims = {str(k).lower(): list(v or []) for k, v in (claims or INTEL_CLAIMS_FALLBACK).items()}
    index = _existing_index()
    existing_cache: dict[str, tuple[str, str, bool, bool]] = {}

    def meta_for(pid: str):
        if pid not in existing_cache:
            existing_cache[pid] = _recipe_meta(pid)
        return existing_cache[pid]

    tracker_by_id: dict[str, dict] = {}
    tracker_by_repo: dict[str, dict] = {}
    public_tracker: list[dict] = []
    for item in tracker_list:
        if not isinstance(item, dict):
            continue
        tier = _txt(item, "tier").lower()
        stats = item.get("stats") if isinstance(item.get("stats"), dict) else {}
        if tier not in ("tracked", "watchlist"):
            continue
        if isinstance(item.get("nuked"), dict) or stats.get("missing") is True:
            continue
        repo = _txt(item, "repo")
        if not repo:
            continue
        pid = _txt(item, "id") or _txt(item, "name").lower().replace(" ", "-")
        if not is_safe_id(pid):
            continue
        public_tracker.append(item)
        tracker_by_id[pid.lower()] = item
        rk = repo_key(repo)
        if rk:
            tracker_by_repo[rk] = item

    by_id: dict[str, Effort] = {}
    by_repo: dict[str, Effort] = {}
    candidates: list[tuple[str, Effort, str]] = []

    def add(effort: Effort, source_key: str) -> None:
        if not effort.id or not is_safe_id(effort.id):
            return
        rk = repo_key(effort.repo)
        if rk in by_repo and by_repo[rk] is not effort:
            existing = by_repo[rk]
            _combine(existing, effort)
            return
        if effort.id in by_id and by_id[effort.id] is not effort:
            existing = by_id[effort.id]
            _combine(existing, effort)
            return
        by_id[effort.id] = effort
        if rk:
            by_repo[rk] = effort

    def _combine(old: Effort, new: Effort) -> None:
        # Keep the stronger listing; fill missing metadata from the duplicate.
        if (new.percent or 0) > (old.percent or 0) and new.fps > 0:
            for f in ("fps", "render", "story", "stability", "percent", "manual_score",
                      "vram_gb", "ram_gb", "memory_score", "name"):
                setattr(old, f, getattr(new, f))
        if not old.repo and new.repo:
            old.repo = new.repo
        if not old.summary and new.summary:
            old.summary = new.summary
        if not old.highlights and new.highlights:
            old.highlights = new.highlights
        if not old.blockers and new.blockers:
            old.blockers = new.blockers
        _merge_gpu(old, new.gpu)
        old.verified = old.verified or new.verified
        if not old.platform and new.platform:
            old.platform = new.platform
        if not old.linux_fit and new.linux_fit:
            old.linux_fit = new.linux_fit

    # Lab race builds first: they carry current metrics including Memory use.
    for key, build in builds.items():
        if not isinstance(build, dict):
            continue
        if (_txt(build, "status") or "testing").lower() != "testing":
            continue
        bid = str(key).strip().lower()
        repo = _txt(build, "repo")
        canon = _canonical_id(bid, repo, index, build_key=bid)
        if not repo and canon:
            repo, _platform, _badge, _lf = meta_for(canon)
        if not repo or not is_safe_id(canon):
            continue
        effort = Effort(
            id=canon,
            name=_txt(build, "name") or canon,
            repo=repo,
            gpu=_community_gpus(build, bid, claims),
            from_portwatch=True,
        )
        gta = build.get("gta") if isinstance(build.get("gta"), dict) else {}
        fallback_tracker = tracker_by_id.get(bid) or tracker_by_repo.get(repo_key(repo))
        if fallback_tracker:
            _apply_tracker_meta(effort, fallback_tracker, claims, meta_for)
        # Lab metrics win over tracker fallback values.
        _apply_metrics(effort, gta, gpus=effort.gpu)
        lab = build.get("lab") if isinstance(build.get("lab"), dict) else {}
        tracks = lab.get("tracks") if isinstance(lab.get("tracks"), dict) else {}
        if _num(tracks, "memory") > 0:
            effort.memory_score = _num(tracks, "memory")
        if isinstance(lab.get("score"), (int, float)) and not isinstance(lab.get("score"), bool):
            effort.manual_score = float(lab["score"])
        _repo, platform, badge, linux_fit = meta_for(canon)
        if platform and not effort.platform:
            effort.platform = platform
        if linux_fit and not effort.linux_fit:
            effort.linux_fit = linux_fit
        if badge:
            effort.linux_badge = True
        effort.percent = score.percent(effort)
        add(effort, bid)

    # Tracker-only entries (watchlist / builds the Lab has not picked up yet).
    for item in public_tracker:
        tid = _txt(item, "id") or _txt(item, "name").lower().replace(" ", "-")
        repo = _txt(item, "repo")
        canon = _canonical_id(tid, repo, index, build_key=tid)
        if not canon or not is_safe_id(canon):
            continue
        if canon in by_id or repo_key(repo) in by_repo:
            existing = by_id.get(canon) or by_repo.get(repo_key(repo))
            if existing is not None:
                _apply_tracker_meta(existing, item, claims, meta_for, metrics=False)
                continue
        effort = _tracker_effort(item)
        effort.id = canon
        effort.from_portwatch = True
        _apply_tracker_meta(effort, item, claims, meta_for)
        effort.percent = score.percent(effort)
        add(effort, tid)

    # Keep VIctory xmem always present, even when PortWatch drops its tracker row.
    xm = by_id.get("victory-xmem") or by_repo.get(repo_key("lobomfz/VIctory-xmem"))
    xm_runner = runners.find("victory-xmem")
    if xm is None:
        if xm_runner is not None:
            xm = Effort(
                id="victory-xmem", name=xm_runner.name or "VIctory xmem",
                platform=xm_runner.platform or "linux", linux_fit=xm_runner.linux_fit or 96,
                repo=(xm_runner.recipe.repo if xm_runner.recipe else "") or xm_runner.repo,
                gpu=_gpu_names(xm_runner.gpu or ["AMD"]), verified=xm_runner.verified,
                approach=xm_runner.approach or "Native Linux runtime",
                summary=xm_runner.notes or "", from_portwatch=True,
                fps=float(xm_runner.fps or 0), render=float(xm_runner.render or 0),
                story=float(xm_runner.story or 0), stability=float(xm_runner.stability or 0),
                loads=1.0 if (xm_runner.fps or 0) > 0 else 0.0,
                boots=1.0 if (xm_runner.fps or 0) > 0 else 0.0,
                menu=1.0 if (xm_runner.fps or 0) > 0 else 0.0,
                world=1.0 if (xm_runner.fps or 0) > 0 else 0.0,
                playable=1.0 if (xm_runner.fps or 0) > 0 else 0.0,
            )
            xm.manual_score = None
            xm.percent = float(xm_runner.percent or 0) or score.percent(xm)
            add(xm, "victory-xmem")
    if xm is not None:
        xm.platform = xm.platform or (xm_runner.platform if xm_runner else "") or "linux"
        xm.linux_fit = xm.linux_fit or (xm_runner.linux_fit if xm_runner else 0) or 96
        if xm_runner is not None:
            _merge_gpu(xm, (xm_runner.gpu or []) or ["AMD"])
            if xm.fps <= 0 and (xm_runner.fps or 0) > 0:
                xm.fps, xm.render = float(xm_runner.fps or 0), float(xm_runner.render or 0)
                xm.story, xm.stability = float(xm_runner.story or 0), float(xm_runner.stability or 0)
                xm.loads = xm.boots = xm.menu = xm.world = xm.playable = 1.0
                if (xm.percent or 0) <= 0:
                    xm.percent = float(xm_runner.percent or 0) or score.percent(xm)

    # Runner metadata is authoritative for GPU targets and available measurements when the
    # tracker/community data does not carry them (larp-more-better on AMD, for example).
    for effort in list(by_id.values()):
        runner = runners.find(effort.id)
        if runner is None:
            continue
        # A shipped runner that targets one vendor and only runs natively on Linux is authoritative for
        # the GPU list: community reports from other vendors or Windows do not widen its targets.
        native_target = ((runner.platform or "").lower() == "linux" and runner.gpu)
        if native_target:
            effort.gpu = _gpu_names(runner.gpu)
        else:
            _merge_gpu(effort, runner.gpu or [])
        if not effort.repo:
            effort.repo = (runner.recipe.repo if runner.recipe else "") or runner.repo or ""
        if not effort.platform:
            effort.platform = runner.platform or ""
        if not effort.linux_fit:
            effort.linux_fit = int(runner.linux_fit or 0)
        if not effort.summary and runner.notes:
            effort.summary = runner.notes
        if effort.fps <= 0 and (runner.fps or 0) > 0:
            effort.fps = float(runner.fps)
            if effort.render <= 0:
                effort.render = float(runner.render or 0)
            if effort.story <= 0:
                effort.story = float(runner.story or 0)
            if effort.stability <= 0:
                effort.stability = float(runner.stability or 0)
            if effort.playable <= 0:
                effort.loads = effort.boots = effort.menu = effort.world = effort.playable = 1.0
            if (effort.percent or 0) <= 0:
                effort.percent = float(runner.percent or 0) or score.percent(effort)

    # Trim PortWatch to the front-page race's top ten, always keeping victory-xmem.
    builds_doc = community_doc if isinstance(community_doc, dict) else {}
    builds_map = builds_doc.get("builds") if isinstance(builds_doc.get("builds"), dict) else {}
    by_lower = {str(k).strip().lower(): v for k, v in builds_map.items()}
    top_ids = set()
    for raw in _race_top_build_ids(community_doc, tracker_doc):
        build = by_lower.get(raw)
        repo = _txt(build, "repo") if isinstance(build, dict) else ""
        canon = _canonical_id(raw, repo, index, build_key=raw)
        if canon:
            top_ids.add(canon.lower())
    ordered = [e for e in by_id.values()
               if (e.id or "").lower() in top_ids or (e.id or "").lower() in KEEP_ALWAYS]
    ordered.sort(key=lambda e: (-(e.percent or 0), -(e.stars or 0), e.name.lower()))
    for i, effort in enumerate(ordered, start=1):
        effort.rank = i
    return ordered


def _apply_tracker_meta(effort: Effort, item: dict, claims: dict, meta_for,
                        metrics: bool = True) -> None:
    tid = (_txt(item, "id") or "").lower()
    if _txt(item, "name"):
        if not effort.name or effort.legacy:
            effort.name = _txt(item, "name")
    if _txt(item, "summary") and not effort.summary:
        effort.summary = _txt(item, "summary")
    if _txt(item, "approach") and not effort.approach:
        effort.approach = _txt(item, "approach")
    if _txt(item, "target") and not effort.target:
        effort.target = _txt(item, "target")
    if _strings(item, "highlights") and not effort.highlights:
        effort.highlights = _strings(item, "highlights")
    if _strings(item, "blockers") and not effort.blockers:
        effort.blockers = _strings(item, "blockers")
    if _strings(item, "basedOn") and not effort.based_on:
        effort.based_on = _strings(item, "basedOn")
    stats = item.get("stats") if isinstance(item.get("stats"), dict) else {}
    if _num(stats, "stars") > 0 and not effort.stars:
        effort.stars = int(_num(stats, "stars"))
    manual = item.get("manualScore")
    if effort.manual_score is None and isinstance(manual, (int, float)) and not isinstance(manual, bool):
        effort.manual_score = float(manual)
    gw = item.get("groundwork")
    if effort.groundwork is None and isinstance(gw, dict):
        effort.groundwork = GroundworkInfo(_num(gw, "loader"), _num(gw, "shaders"),
                                           _num(gw, "graphics"), _num(gw, "proven"))
    gta = item.get("gta") if isinstance(item.get("gta"), dict) else {}
    if metrics:
        _apply_metrics(effort, gta)
        if effort.fps <= 0:
            effort.fps = _num(gta, "fps")
    _merge_gpu(effort, _strings(item, "gpu"))
    _merge_gpu(effort, claims.get(tid) or [])
    repo, platform, badge, linux_fit = meta_for(effort.id)
    if platform and not effort.platform:
        effort.platform = platform
    if linux_fit and not effort.linux_fit:
        effort.linux_fit = linux_fit
    if badge:
        effort.linux_badge = True
    if _txt(item, "verified"):
        effort.verified = True


def _mtime_utc(path: str) -> Optional[_dt.datetime]:
    try:
        return _dt.datetime.fromtimestamp(os.path.getmtime(path), _dt.timezone.utc)
    except OSError:
        return None


def _try_parse(tracker_text: str, community_text: str, claims: dict) -> Optional[List[Effort]]:
    try:
        result = parse(tracker_text, community_text, claims)
        return result or None
    except Exception:  # noqa: BLE001
        return None


def _load_cached(force: bool) -> Optional[PortWatchResult]:
    tracker_path, community_path, claims_path = cache_paths()
    if not (os.path.isfile(tracker_path) and os.path.isfile(community_path)):
        return None
    stamp = _mtime_utc(tracker_path)
    if not force and stamp is not None:
        age = time.time() - os.path.getmtime(tracker_path)
        if age > FRESH_SECONDS:
            return None
    try:
        tracker_text = open(tracker_path, encoding="utf-8").read()
        community_text = open(community_path, encoding="utf-8").read()
    except OSError:
        return None
    claims = INTEL_CLAIMS_FALLBACK
    if os.path.isfile(claims_path):
        try:
            loaded_claims = json.load(open(claims_path, encoding="utf-8"))
            if isinstance(loaded_claims, dict):
                claims = loaded_claims
        except (OSError, ValueError):
            pass
    efforts = _try_parse(tracker_text, community_text, claims)
    if efforts:
        return PortWatchResult(efforts, stamp, False, None)
    return None


def _load_fallback() -> Optional[List[Effort]]:
    try:
        data = json.load(open(FALLBACK, encoding="utf-8"))
        tracker = json.dumps({"updated": data.get("updated"), "efforts": data.get("efforts") or []})
        community = json.dumps({"updated": data.get("updated"), "builds": data.get("builds") or {}})
        claims = data.get("claims") or INTEL_CLAIMS_FALLBACK
        return parse(tracker, community, claims) or None
    except (OSError, ValueError, TypeError):
        return None


def load(force: bool = False) -> PortWatchResult:
    paths.ensure_local()
    if not force:
        cached = _load_cached(force)
        if cached is not None:
            return cached

    tracker_path, community_path, claims_path = cache_paths()
    error = None
    try:
        tracker_text = http.get_text(URL_TRACKER, timeout=25)
        community_text = http.get_text(URL_COMMUNITY, timeout=25)
        claims = INTEL_CLAIMS_FALLBACK
        try:
            claims = parse_intel_claims(http.get_text(URL_CLAIMS, timeout=20))
        except Exception:  # noqa: BLE001 - claims are an enhancement; the fallback table still labels Intel
            pass
        efforts = parse(tracker_text, community_text, claims)
        if not efforts:
            raise RuntimeError("PortWatch returned no usable ports")
        os.makedirs(os.path.dirname(tracker_path), exist_ok=True)
        for path, text in ((tracker_path, tracker_text), (community_path, community_text),
                           (claims_path, json.dumps(claims))):
            part = path + ".part"
            with open(part, "w", encoding="utf-8") as f:
                f.write(text)
            os.replace(part, path)
        return PortWatchResult(efforts, _mtime_utc(tracker_path), False, None)
    except Exception as ex:  # noqa: BLE001 - offline is normal
        error = str(ex)
        debug_log.write("portwatch", f"read failed: {ex}")
        cached = _load_cached(True)
        if cached is not None:
            cached.offline = True
            cached.error = error
            return cached
        built_in = _load_fallback()
        if built_in:
            return PortWatchResult(built_in, None, True, error, True)
        return PortWatchResult([], None, True, error)
