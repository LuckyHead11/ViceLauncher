"""ViceLauncher board: the numbers behind the public site.

Standard library only, one SQLite file, one process. It answers four things:
a heartbeat, the board, one review, and the reviews of one port.

Nothing here stores or logs an address, a name, a path or a log line: the only
identifier is the random install id the launcher makes for itself.
"""
from __future__ import annotations

import base64
import binascii
import gzip
import hashlib
import json
import os
import re
import sqlite3
import sys
import urllib.request
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

DB_PATH = os.environ.get("VICEBOARD_DB", "/var/lib/viceboard/board.db")
ADDR = os.environ.get("VICEBOARD_ADDR", "127.0.0.1")
PORT = int(os.environ.get("VICEBOARD_PORT", "8790"))
VERSION = "3.1.5"

ONLINE_WINDOW = 10 * 60      # seen in the last ten minutes
# Match ONLINE_WINDOW: after a short board outage the old heartbeats are still counted as online,
# so they must still count as playing rather than showing a false dip to zero.
PLAYING_WINDOW = ONLINE_WINDOW
# A port changes fast, so its verdict only counts the reviews of the last seven days.
VERDICT_WINDOW = 7 * 86400
BOARD_CACHE_SECONDS = 15
SNAPSHOT_STEP = 5 * 60       # one point every five minutes
OLD_STEP = 15 * 60           # and every quarter of an hour until 2026-12-31
RETENTION = 30 * 86400       # a month of history, no more
MAX_HOURS = 24 * 30

# The ports ViceLauncher ships. They are always on the board, even with nobody in them, so a
# reader can see the rating before anyone is playing. Anything else (a runner the user made up)
# can report a heartbeat but can never be reviewed or listed as a port of ours.
PORTS_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ports.json")
try:
    with open(PORTS_FILE, encoding="utf-8") as _f:
        SHIPPED = json.load(_f)
except (OSError, ValueError):
    SHIPPED = []

# The ids the launcher ships. "Custom" means a runner somebody made up, so a shipped port can
# never be one, even if an older launcher reported it that way.
SHIPPED_IDS = {str(port.get("id") or "").lower() for port in SHIPPED if port.get("id")}
# Every name a shipped port answers to: its id, its display name and its Build Watch name. A
# custom runner with one of these names is the shipped port under another id, not a new port.
SHIPPED_NAMES: set[str] = set()
SHIPPED_DISPLAY: dict[str, str] = {}
for _port in SHIPPED:
    SHIPPED_DISPLAY[str(_port.get("id") or "")] = str(_port.get("name") or _port.get("id") or "")
    for _key in ("id", "name", "buildwatch"):
        _value = str(_port.get(_key) or "").strip().lower()
        if _value:
            SHIPPED_NAMES.add(_value)
# Ports with a Classic and a Native engine. A launcher reports the Native one under an id of its own.
TWO_ENGINES = {"suspect": "Suspect", "recompdev-tequila": "Tequila"}
for _id, _name in TWO_ENGINES.items():
    SHIPPED_DISPLAY[_id] = _name + " (Classic)"
    SHIPPED_DISPLAY[_id + "-native"] = _name + " (Native)"
# PortWatch's testers answer for a build under its tracker name; these are our names for them.
MOD_BUILDS = {"larp-amd": "cnf-amd", "gimmzy": "gimzzy"}
for _port in SHIPPED:
    if _port.get("buildwatch") and _port.get("id"):
        MOD_BUILDS.setdefault(str(_port["buildwatch"]).lower(), str(_port["id"]))
SHIPPED_NAME_ARGS = tuple(sorted(SHIPPED_NAMES))
SHIPPED_NAME_MARKS = ",".join("?" for _ in SHIPPED_NAME_ARGS)
# Custom runners the board may name, added here by hand. Install ids are free to invent, so how
# many launchers report a runner proves nothing about its name.
APPROVED_CUSTOM = frozenset({"amer", "larp-amd"})

# The site's own scores, read live from portwatch-vi.xyz and cached for ten minutes. ports.json
# keeps the last copy, so this failing only means the numbers are a little older. The live list also
# names every project the tracker carries, so a port it publishes appears here without a release.
DOWNLOADS_BASE = "https://vice.kirbybirdies.com/downloads/whiplash/"
PORTWATCH_URL = "https://portwatch-vi.xyz/data/community.json"
PORTWATCH_SITE = "https://portwatch-vi.xyz/"
BUILDWATCH_TTL = 300
MODS_URL = "https://portwatch-vi.xyz/data/mods.json"
_ml: dict[str, object] = {"at": 0.0, "checked": 0.0, "list": []}
_bw = {"at": 0.0, "projects": [], "by_repo": {}, "by_slug": {}, "checked": 0.0}


def slug(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", (name or "").lower()).strip("-")


# The forges the launcher accepts as a port's repository; a forum thread or profile is not one.
REPO_HOSTS = {"github.com", "www.github.com", "git.gtahub.st", "gitlab.com", "codeberg.org", "git.larpcity.xyz"}


def repo_identity(repo: str) -> str:
    """One key for a repository across GitHub and its Gitea mirrors.

    Larpcity moved from github.com/larpcity/larp to git.larpcity.xyz/larpcity/larp, and mirror
    repos on git.gtahub.st name their GitHub source as github/<owner>--<name>. Build Watch still
    links the old GitHub URLs, so both forms have to compare equal.
    """
    text = (repo or "").strip().lower().rstrip("/")
    if "://" in text:
        text = text.split("://", 1)[1]
    if text.startswith("www."):
        text = text[4:]
    if text.endswith(".git"):
        text = text[:-4]
    parts = [p for p in text.split("/") if p]
    if len(parts) == 2:
        return parts[0] + "/" + parts[1]
    if len(parts) >= 3:
        host, owner, name = parts[0], parts[1], parts[2]
        if host == "git.gtahub.st" and owner == "github" and "--" in name:
            left, right = name.split("--", 1)
            return left + "/" + right
        if host in ("github.com", "git.larpcity.xyz", "git.gtahub.st", "gitlab.com", "codeberg.org"):
            return owner + "/" + name
        return host + "/" + owner + "/" + name
    return text


def repo_of(url: str) -> str:
    """owner/name on GitHub, host/owner/name on another known forge — the launcher's rule."""
    text = (url or "").strip()
    if not text:
        return ""
    if "://" not in text:
        text = "https://" + text.lstrip("/")
    parsed = urlparse(text)
    host = (parsed.hostname or "").lower()
    if host not in REPO_HOSTS:
        return ""
    parts = [part for part in (parsed.path or "").strip("/").split("/") if part]
    if len(parts) < 2:
        return ""
    name = parts[0] + "/" + parts[1]
    return name if host in ("github.com", "www.github.com") else host + "/" + name


def _watch_row(key: str, build: dict) -> dict | None:
    """One PortWatch build as the board uses it. A score of nought means it has none yet."""
    name = (build.get("name") or "").strip()
    if not name:
        return None
    gta, lab = build.get("gta") or {}, build.get("lab") or {}
    score = lab.get("score")
    score = round(score) if isinstance(score, (int, float)) and score > 0 else None
    # Makers the build names itself, or that testers got it running on at a playable rate.
    vendors = {v.upper() for v in (build.get("gpus") or [])} | {
        v.upper() for v, seen in (build.get("byVendor") or {}).items()
        if isinstance(seen, dict) and (seen.get("reports") or 0) >= 5 and (seen.get("fps") or 0) >= 10}
    gpu = "/".join(v for v in ("NVIDIA", "AMD", "INTEL") if v in vendors)
    repo = (build.get("repo") or "").strip()

    def figure(name: str):
        value = gta.get(name)
        return round(value, 2) if isinstance(value, (int, float)) and value > 0 else None

    features = {str(k)[:20]: round(v, 2) for k, v in (build.get("features") or {}).items()
                if isinstance(v, (int, float))}
    return {
        "id": slug(key), "name": name, "gpu": gpu, "repo": "" if repo.startswith("rad:") else repo,
        "score": score, "verified": build.get("status") == "testing",
        "testing": build.get("status") == "testing",
        "watch": {
            "testing": build.get("status") == "testing",
            "reached": str(lab.get("reached") or "")[:20], "fps": figure("fps"),
            "picture": round(gta["render"] * 100) if isinstance(gta.get("render"), (int, float))
            and gta["render"] > 0 else None,
            "vram_gb": figure("vramGb"), "ram_gb": figure("ramGb"),
            "reports": int(build.get("reports") or 0), "testers": int(build.get("testers") or 0),
            "features": features, "url": PORTWATCH_SITE},
    }


def buildwatch() -> dict:
    """PortWatch's published test results. Build Watch, which this first read, has shut down."""
    now = time.time()
    if _bw["projects"] and now - _bw["at"] < BUILDWATCH_TTL:
        return _bw
    if now - _bw["checked"] < 60:          # a dead source must not cost every request
        return _bw
    _bw["checked"] = now
    try:
        request = urllib.request.Request(PORTWATCH_URL, headers={"User-Agent": "viceboard/3.0"})
        with urllib.request.urlopen(request, timeout=4) as response:
            data = json.loads(response.read(8 * 1024 * 1024).decode("utf-8", "replace"))
        projects, by_repo, by_slug = [], {}, {}
        for key, build in (data.get("builds") or {}).items():
            item = _watch_row(key, build)
            if item is None:
                continue
            by_slug[item["id"]] = item
            if item["repo"]:
                by_repo.setdefault(repo_identity(item["repo"]), item)
            # A build joins the list by itself once testers got it far enough for a real score.
            if item["testing"] and (item["score"] or 0) >= 30:
                projects.append(item)
        if by_slug:
            _bw["projects"], _bw["by_repo"], _bw["by_slug"], _bw["at"] = projects, by_repo, by_slug, now
    except Exception as ex:  # noqa: BLE001 - the snapshot in ports.json is the fallback
        sys.stderr.write("portwatch: %r\n" % (ex,))
    return _bw


def _mod_row(raw: dict) -> dict | None:
    """One mod of PortWatch's public list. A program that starts the game is not a mod."""
    mod_id, name = str(raw.get("id") or "").lower(), str(raw.get("name") or "").strip()
    kind = str(raw.get("category") or "other").lower()
    if not name or raw.get("hidden") or kind == "launchers" \
            or not re.fullmatch(r"[a-z0-9._-]{1,80}", mod_id):
        return None
    gh = raw.get("gh") or {}
    repo = str(raw.get("repo") or "").strip()
    url = str(raw.get("repoUrl") or "")
    if not url and re.fullmatch(r"[\w.-]+/[\w.-]+", repo):
        url = "https://github.com/" + repo
    builds: dict[str, dict] = {}
    for work in raw.get("works") or []:
        build = str(work.get("build") or "").lower()
        if not build:
            continue
        port = MOD_BUILDS.get(build, build)
        seen = builds.setdefault(port, {"id": port, "name": str(work.get("name") or build)[:60],
                                        "yes": 0, "n": 0, "maker": False})
        # "dev" is the mod's own maker saying it works. That is no test, so it is kept apart.
        maker = 1 if work.get("dev") else 0
        seen["maker"] = seen["maker"] or bool(maker)
        seen["yes"] += max(0, int(work.get("yes") or 0) - maker)
        seen["n"] += max(0, int(work.get("n") or 0) - maker)
    about = str(gh.get("description") or gh.get("lead") or "").strip()
    return {"id": mod_id, "name": name[:80], "kind": kind[:20],
            "about": about if len(about) <= 160 else about[:157].rstrip() + "...",
            "url": url if url.startswith("https://") else "", "stars": int(gh.get("stars") or 0),
            "yes": sum(b["yes"] for b in builds.values()),
            "n": sum(b["n"] for b in builds.values()), "builds": list(builds.values())}


def mod_list() -> list[dict]:
    """PortWatch's public mod list, kept for an hour. The last good copy stays while it is down."""
    now = time.time()
    if now - float(_ml["at"]) < 3600 or now - float(_ml["checked"]) < 120:  # type: ignore[arg-type]
        return _ml["list"]  # type: ignore[return-value]
    _ml["checked"] = now
    try:
        request = urllib.request.Request(MODS_URL, headers={"User-Agent": "viceboard/3.0"})
        with urllib.request.urlopen(request, timeout=4) as response:
            data = json.loads(response.read(8 * 1024 * 1024).decode("utf-8", "replace"))
        rows = [row for row in map(_mod_row, data.get("mods") or []) if row]
        if rows:
            _ml["list"], _ml["at"] = rows, now
    except Exception as ex:  # noqa: BLE001 - the last copy is the fallback
        sys.stderr.write("mods: %r\n" % (ex,))
    return _ml["list"]  # type: ignore[return-value]


def catalogue() -> list[dict]:
    """Every port the launcher lists: the shipped snapshot, updated and topped up from PortWatch."""
    live = buildwatch()
    by_repo = live.get("by_repo") or {}
    by_slug = live.get("by_slug") or {}
    out: list[dict] = []
    seen_ids: set[str] = set()
    shipped_repos: set[str] = set()
    for port in SHIPPED:
        item = dict(port)
        # A tracker project named like our port is that port's own row; otherwise the recipe's
        # Build Watch name, then the repository, for a tracker that renames or names a project
        # after its owner (Larpcity, #108). The matched name is not part of the public row.
        watch = (item.pop("buildwatch", "") or "").lower()
        row = (by_slug.get(item["id"]) or by_slug.get(watch)
               or by_repo.get(repo_identity(port.get("repo") or "")))
        if row:
            # Keep the shipped display name. Build Watch slugs are lower-case and sometimes a
            # version behind; the launcher's own name is what the reader sees there.
            if not (item.get("name") or "").strip():
                item["name"] = row["name"] or item["name"]
            item["gpu"] = row["gpu"] or item.get("gpu", "")
            if row["score"] is not None:
                item["score"] = row["score"]
            item["verified"] = row["verified"]
            item["watch"] = row.get("watch")
            if row["repo"]:
                shipped_repos.add(repo_identity(row["repo"]))
        out.append(item)
        seen_ids.add(item["id"])
        if (port.get("repo") or "").strip():
            shipped_repos.add(repo_identity(port["repo"]))
    for row in live.get("projects") or []:
        # Whiplash is shipped as its AMD and NVIDIA entries, not as the tracker's one row, and a
        # project behind a repository we already ship must not appear twice.
        if row["id"] in seen_ids or row["id"] == "whiplash":
            continue
        # A tracker name that is one of our ports (larpcity for cnf) is not a second port.
        if (row["id"] in SHIPPED_NAMES
                or (row.get("name") or "").strip().lower() in SHIPPED_NAMES):
            continue
        if row["repo"] and repo_identity(row["repo"]) in shipped_repos:
            continue
        out.append({"id": row["id"], "name": row["name"], "gpu": row["gpu"], "repo": row["repo"],
                    "score": row["score"], "verified": row["verified"], "source": "portwatch",
                    "watch": row.get("watch")})
        seen_ids.add(row["id"])
        if row["repo"]:
            shipped_repos.add(repo_identity(row["repo"]))
    both: list[dict] = []
    for item in out:
        name = TWO_ENGINES.get(item["id"])
        if not name:
            both.append(item)
            continue
        both.append({**item, "name": name + " (Classic)"})
        # PortWatch does not test the engines apart, so its score stays with Classic.
        both.append({**item, "id": item["id"] + "-native", "name": name + " (Native)",
                     "score": None, "verified": False, "watch": None})
    return both

MAX_BODY = 512 * 1024
# A shared session can carry up to five screenshots, so its route uses its own, larger limit.
SESSION_BODY = 24 * 1024 * 1024

# The things these ports actually do: they run, but badly. Taken from the ports' own
# issue trackers rather than invented.
ISSUES = {"crash", "fps", "stutter", "black", "missing", "stretched", "lighting", "audio",
          "controller", "loading"}
# How far a build got, in the trackers' own words.
REACHED = {"menu", "prologue", "ingame", "mission"}
OSES = {"windows", "linux", "macos"}
MAX_MODS = 100
MOD_DAYS = 30        # a mod counts as used when it ran in the last month
MOD_ANSWER_DAYS = 90 # what players said about a mod longer ago was another version of it
MOD_PLAYERS = 20     # below this many players with mods, testers' reports give the better order

# The page lives on GitHub Pages; localhost is for working on it.
PAGES_ORIGIN = "https://luckyhead11.github.io"
LOCAL_ORIGIN = re.compile(r"^http://(localhost|127\.0\.0\.1)(:\d+)?$")

SCHEMA = """
CREATE TABLE IF NOT EXISTS install (
  id            TEXT PRIMARY KEY,
  created_at    INTEGER NOT NULL,
  last_seen     INTEGER NOT NULL,
  os            TEXT NOT NULL,
  app_version   TEXT NOT NULL,
  playing_port  TEXT,
  playing_since INTEGER,
  cpu           TEXT NOT NULL DEFAULT '',
  ram_gb        INTEGER NOT NULL DEFAULT 0,
  gpu           TEXT NOT NULL DEFAULT '',
  deck          INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS install_seen ON install(last_seen);

-- One row per install per day it checked in. Retention is worked out from these day buckets,
-- never from timestamps: the board only needs "was this install here that day".
CREATE TABLE IF NOT EXISTS install_day (
  install_id TEXT NOT NULL,
  day        TEXT NOT NULL,
  PRIMARY KEY (install_id, day)
);
CREATE INDEX IF NOT EXISTS install_day_day ON install_day(day);

-- One row per finished port run, sent with the final heartbeat even when the player does not
-- share a session report. It carries the length only: no metrics, no screenshots.
CREATE TABLE IF NOT EXISTS port_run (
  install_id TEXT NOT NULL,
  port       TEXT NOT NULL,
  os         TEXT NOT NULL DEFAULT 'windows',
  deck       INTEGER NOT NULL DEFAULT 0,
  seconds    REAL NOT NULL,
  started    INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (install_id, port, started)
);
CREATE INDEX IF NOT EXISTS port_run_port ON port_run(port, created_at DESC);

CREATE TABLE IF NOT EXISTS install_port (
  install_id TEXT NOT NULL,
  port       TEXT NOT NULL,
  first_seen INTEGER NOT NULL,
  last_seen  INTEGER NOT NULL,
  playtime   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (install_id, port)
);
CREATE INDEX IF NOT EXISTS install_port_port ON install_port(port);

-- The listed mods that were switched on while a port ran: the mod's public id and nothing else.
CREATE TABLE IF NOT EXISTS install_mod (
  install_id TEXT NOT NULL,
  port       TEXT NOT NULL,
  mod        TEXT NOT NULL,
  last_seen  INTEGER NOT NULL,
  PRIMARY KEY (install_id, port, mod)
);
CREATE INDEX IF NOT EXISTS install_mod_seen ON install_mod(last_seen);

-- What a player answered to "did this mod work on this port?". The newest answer counts.
CREATE TABLE IF NOT EXISTS mod_answer (
  install_id TEXT NOT NULL,
  port       TEXT NOT NULL,
  mod        TEXT NOT NULL,
  works      INTEGER NOT NULL,
  version    TEXT NOT NULL DEFAULT '',
  build      TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  PRIMARY KEY (install_id, port, mod)
);
CREATE INDEX IF NOT EXISTS mod_answer_at ON mod_answer(created_at);

CREATE TABLE IF NOT EXISTS port (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  gpu        TEXT NOT NULL DEFAULT '',
  first_seen INTEGER NOT NULL,
  custom     INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS review (
  id          INTEGER PRIMARY KEY,
  install_id  TEXT NOT NULL,
  port        TEXT NOT NULL,
  day         TEXT NOT NULL,
  verdict     INTEGER NOT NULL,
  fps         INTEGER,
  resolution  TEXT,
  issues      TEXT NOT NULL DEFAULT '',
  cpu         TEXT NOT NULL,
  ram_gb      INTEGER NOT NULL,
  gpu         TEXT NOT NULL,
  os          TEXT NOT NULL,
  app_version TEXT NOT NULL,
  build       TEXT,
  reached     TEXT,
  created_at  INTEGER NOT NULL,
  UNIQUE (install_id, port, day)
);
CREATE INDEX IF NOT EXISTS review_port ON review(port, created_at DESC);

CREATE TABLE IF NOT EXISTS snapshot (
  at       INTEGER PRIMARY KEY,
  online   INTEGER NOT NULL,
  playing  INTEGER NOT NULL,
  windows  INTEGER NOT NULL DEFAULT 0,
  linux    INTEGER NOT NULL DEFAULT 0,
  macos    INTEGER NOT NULL DEFAULT 0,
  custom   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS port_distro (
  install_id TEXT NOT NULL,
  port       TEXT NOT NULL,
  distro     TEXT NOT NULL,
  first_seen INTEGER NOT NULL,
  PRIMARY KEY (install_id, port)
);
CREATE INDEX IF NOT EXISTS port_distro_port ON port_distro(port, distro);

CREATE TABLE IF NOT EXISTS port_snapshot (
  at      INTEGER NOT NULL,
  port    TEXT NOT NULL,
  playing INTEGER NOT NULL,
  PRIMARY KEY (at, port)
);
CREATE INDEX IF NOT EXISTS port_snapshot_port ON port_snapshot(port, at);

-- Open launchers by version, as counts only.
CREATE TABLE IF NOT EXISTS version_snapshot (
  at      INTEGER NOT NULL,
  version TEXT NOT NULL,
  online  INTEGER NOT NULL,
  PRIMARY KEY (at, version)
);

CREATE TABLE IF NOT EXISTS session (
  sid              TEXT PRIMARY KEY,
  install_id       TEXT NOT NULL,
  session_id       TEXT NOT NULL,
  port             TEXT NOT NULL,
  name             TEXT NOT NULL,
  build            TEXT NOT NULL DEFAULT '',
  gpu              TEXT NOT NULL DEFAULT '',
  machine          TEXT NOT NULL DEFAULT '',
  os               TEXT NOT NULL DEFAULT 'windows',
  started          INTEGER NOT NULL,
  seconds          REAL NOT NULL,
  measured         REAL NOT NULL,
  whole            INTEGER NOT NULL DEFAULT 0,
  avg              REAL NOT NULL DEFAULT 0,
  median           REAL NOT NULL DEFAULT 0,
  low5             REAL NOT NULL DEFAULT 0,
  low1             REAL NOT NULL DEFAULT 0,
  frames           INTEGER NOT NULL DEFAULT 0,
  peak_working_set INTEGER NOT NULL DEFAULT 0,
  peak_ram         REAL NOT NULL DEFAULT 0,
  peak_vram        REAL NOT NULL DEFAULT 0,
  avg_cpu          REAL NOT NULL DEFAULT 0,
  bands            TEXT NOT NULL DEFAULT '[]',
  samples          TEXT NOT NULL DEFAULT '[]',
  notes            TEXT NOT NULL DEFAULT '[]',
  app_version      TEXT NOT NULL DEFAULT '',
  screenshot       BLOB,
  shot_type        TEXT NOT NULL DEFAULT '',
  created_at       INTEGER NOT NULL,
  UNIQUE (install_id, port, session_id)
);
CREATE INDEX IF NOT EXISTS session_port ON session(port, started DESC);
CREATE INDEX IF NOT EXISTS session_started ON session(started DESC);

-- The screenshots a player chose to send with a session. At most five, each with how far into
-- the session it was taken. Older rows keep their one screenshot in session.screenshot.
CREATE TABLE IF NOT EXISTS session_shot (
  sid   TEXT NOT NULL,
  idx   INTEGER NOT NULL,
  at    REAL NOT NULL DEFAULT 0,
  kind  TEXT NOT NULL DEFAULT '',
  still BLOB NOT NULL,
  PRIMARY KEY (sid, idx)
);

-- The site's own page views, one row per UTC day. No address, no cookie, no path: a count.
CREATE TABLE IF NOT EXISTS site_view (
  day   TEXT PRIMARY KEY,
  views INTEGER NOT NULL DEFAULT 0
);
"""


class Bad(Exception):
    """A request the server refuses, with the status and message the client gets."""

    def __init__(self, status: int, message: str, extra: dict | None = None):
        super().__init__(message)
        self.status = status
        self.message = message
        self.extra = extra or {}


# ---------------------------------------------------------------- storage

def connect(path: str | None = None) -> sqlite3.Connection:
    conn = sqlite3.connect(path or DB_PATH, timeout=5)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA journal_mode=WAL")
    conn.execute("PRAGMA busy_timeout=5000")
    return conn


def init_db(path: str) -> None:
    parent = os.path.dirname(path)
    if parent:
        os.makedirs(parent, exist_ok=True)
    with connect(path) as conn:
        conn.executescript(SCHEMA)
        columns = {row[1] for row in conn.execute("PRAGMA table_info(review)")}
        if "reached" not in columns:
            conn.execute("ALTER TABLE review ADD COLUMN reached TEXT")
        # The hardware a launcher reports with its heartbeat, so every sharing launcher counts, not
        # only the ones that left a review.
        install_columns = {row[1] for row in conn.execute("PRAGMA table_info(install)")}
        for name, kind in (("cpu", "TEXT NOT NULL DEFAULT ''"),
                           ("ram_gb", "INTEGER NOT NULL DEFAULT 0"),
                           ("gpu", "TEXT NOT NULL DEFAULT ''"),
                           ("deck", "INTEGER NOT NULL DEFAULT 0")):
            if name not in install_columns:
                conn.execute(f"ALTER TABLE install ADD COLUMN {name} {kind}")
        # Seed the day buckets from what the install row already tells us. New days are added by
        # each heartbeat; this makes yesterday's retention meaningful on the first run.
        for row in conn.execute("SELECT id, created_at, last_seen FROM install"):
            for stamp in (row["created_at"], row["last_seen"]):
                if stamp:
                    conn.execute("INSERT OR IGNORE INTO install_day (install_id, day) VALUES (?, ?)",
                                 (row["id"], day_of(int(stamp))))
        # Custom runners: a port somebody made up, and the players in one, counted apart.
        port_columns = {row[1] for row in conn.execute("PRAGMA table_info(port)")}
        if "custom" not in port_columns:
            conn.execute("ALTER TABLE port ADD COLUMN custom INTEGER NOT NULL DEFAULT 0")
        snapshot_columns = {row[1] for row in conn.execute("PRAGMA table_info(snapshot)")}
        if "custom" not in snapshot_columns:
            conn.execute("ALTER TABLE snapshot ADD COLUMN custom INTEGER NOT NULL DEFAULT 0")
        # A port that later became one the launcher ships (CNF) was marked custom by the first
        # launchers that ran it. Clear that, so the badge and the counts are right.
        if SHIPPED_IDS:
            marks = ",".join("?" for _ in SHIPPED_IDS)
            conn.execute(f"UPDATE port SET custom = 0 WHERE lower(id) IN ({marks})", tuple(SHIPPED_IDS))
        # Hours played, as every sharing launcher reports them for the port it is running.
        install_port_columns = {row[1] for row in conn.execute("PRAGMA table_info(install_port)")}
        if "playtime" not in install_port_columns:
            conn.execute("ALTER TABLE install_port ADD COLUMN playtime INTEGER NOT NULL DEFAULT 0")
        # Macs are counted since launcher 3.1.
        if "macos" not in {row[1] for row in conn.execute("PRAGMA table_info(snapshot)")}:
            conn.execute("ALTER TABLE snapshot ADD COLUMN macos INTEGER NOT NULL DEFAULT 0")
        # Which system reported a session, and whether the whole session was measured (it was
        # shorter than the two-minute warm-up). Older rows are Windows reports, by definition.
        session_columns = {row[1] for row in conn.execute("PRAGMA table_info(session)")}
        for name, kind in (("os", "TEXT NOT NULL DEFAULT 'windows'"),
                           ("whole", "INTEGER NOT NULL DEFAULT 0")):
            if name not in session_columns:
                conn.execute(f"ALTER TABLE session ADD COLUMN {name} {kind}")
        # A launcher that reviewed before the heartbeat carried hardware still has its machine on
        # the board: fill the install's empty fields from its newest review.
        conn.execute(
            "UPDATE install SET"
            " cpu = CASE WHEN cpu = '' THEN COALESCE((SELECT r.cpu FROM review r"
            "   WHERE r.install_id = install.id ORDER BY r.created_at DESC LIMIT 1), '') ELSE cpu END,"
            " ram_gb = CASE WHEN ram_gb = 0 THEN COALESCE((SELECT r.ram_gb FROM review r"
            "   WHERE r.install_id = install.id ORDER BY r.created_at DESC LIMIT 1), 0) ELSE ram_gb END,"
            " gpu = CASE WHEN gpu = '' THEN COALESCE((SELECT r.gpu FROM review r"
            "   WHERE r.install_id = install.id ORDER BY r.created_at DESC LIMIT 1), '') ELSE gpu END")


# ---------------------------------------------------------------- validation

def text(value, limit: int, field: str) -> str:
    if value is None:
        return ""
    if not isinstance(value, str):
        raise Bad(400, f"{field} must be a string")
    cleaned = "".join(ch for ch in value if ch.isprintable()).strip()
    return cleaned[:limit]


def ident(value, field: str, limit: int = 64, minimum: int = 6) -> str:
    got = text(value, limit, field)
    # Install ids are random and long; port ids can be short (cnf, jaxe), so the caller sets
    # the floor. The character class is what keeps either safe.
    if not re.fullmatch(r"[A-Za-z0-9._-]{%d,%d}" % (minimum, limit), got):
        raise Bad(400, f"{field} is not a valid id")
    return got


def number(value, field: str, low: int, high: int) -> int:
    try:
        got = int(value)
    except (TypeError, ValueError, OverflowError):
        raise Bad(400, f"{field} must be a number") from None
    if not low <= got <= high:
        raise Bad(400, f"{field} must be between {low} and {high}")
    return got


def day_of(epoch: int) -> str:
    return time.strftime("%Y-%m-%d", time.gmtime(epoch))


_prune_lock = threading.Lock()
_last_prune = 0
PRUNE_AFTER = 90 * 86400  # installs not seen for 90 days are dropped, as the privacy page says


def prune(conn: sqlite3.Connection, now: int) -> None:
    """Forget installs nobody has seen in a while. At most once an hour."""
    global _last_prune
    with _prune_lock:
        if now - _last_prune < 3600:
            return
        _last_prune = now
    conn.execute("DELETE FROM install WHERE last_seen < ?", (now - PRUNE_AFTER,))
    conn.execute("DELETE FROM port_distro WHERE install_id NOT IN (SELECT id FROM install)")
    conn.execute("DELETE FROM install_port WHERE install_id NOT IN (SELECT id FROM install)")
    conn.execute("DELETE FROM install_mod WHERE last_seen < ?"
                 " OR install_id NOT IN (SELECT id FROM install)", (now - PRUNE_AFTER,))
    conn.execute("DELETE FROM mod_answer WHERE created_at < ?", (now - MOD_ANSWER_DAYS * 86400,))
    conn.execute("DELETE FROM install_day WHERE day < ?", (day_of(now - 180 * 86400),))
    conn.execute("DELETE FROM install_day WHERE install_id NOT IN (SELECT id FROM install)")
    conn.execute("DELETE FROM port_run WHERE created_at < ?", (now - 400 * 86400,))
    conn.execute("DELETE FROM port_run WHERE install_id NOT IN (SELECT id FROM install)")
    conn.commit()


def next_day_epoch(epoch: int) -> int:
    return (epoch // 86400 + 1) * 86400


# ---------------------------------------------------------------- operations

def heartbeat(conn: sqlite3.Connection, body: dict, now: int) -> None:
    install = ident(body.get("install"), "install")
    os_name = text(body.get("os"), 12, "os").lower()
    if os_name not in OSES:
        raise Bad(400, "os must be windows, linux or macos")
    version = text(body.get("version"), 20, "version")
    # Linux only: which distribution ran it. Windows sends nothing here, and nothing is invented.
    distro = text(body.get("distro"), 40, "distro")
    # The hardware every sharing launcher reports, so the board counts more than the reviewers.
    cpu = text(body.get("cpu"), 64, "cpu")
    gpu = text(body.get("pc_gpu"), 64, "pc_gpu")
    ram_gb = 0
    if body.get("ram_gb") not in (None, ""):
        ram_gb = number(body.get("ram_gb"), "ram_gb", 1, 4096)
    # Seconds this install has played the reported port, cumulatively.
    playtime = 0
    if body.get("playtime") not in (None, ""):
        playtime = int(number(body.get("playtime"), "playtime", 0, 10 ** 9))

    port = body.get("port")
    port_id = ident(port, "port", minimum=1) if port else None
    playing_since = now if port_id else None
    # A runner the launcher does not ship. It is counted, never listed with the real ports.
    custom = 1 if body.get("custom") is True and port_id not in SHIPPED_IDS else 0
    # Steam Deck is sent by both clients; it is a device flag, not a fingerprint.
    deck = 1 if body.get("deck") is True else 0
    # The final heartbeat of a run carries its length, even when no session report is shared.
    run_seconds = 0
    if body.get("run_seconds") not in (None, ""):
        run_seconds = number(body.get("run_seconds"), "run_seconds", 0, 86400)

    # The listed mods switched on in the running port. Only shipped ports count, and a name that
    # is not on the public list is dropped here, so nobody's own file can end up on the board.
    mods = body.get("mods") or []
    if not isinstance(mods, list) or len(mods) > MAX_MODS:
        raise Bad(400, f"mods must be a list of at most {MAX_MODS}")
    mods = {ident(mod, "mods", 80, 1).lower() for mod in mods} if port_id and not custom else set()
    if mods:
        mods &= {mod["id"] for mod in mod_list()}

    # The day bucket that retention is worked out from: one row per install per day.
    conn.execute("INSERT OR IGNORE INTO install_day (install_id, day) VALUES (?, ?)",
                 (install, day_of(now)))

    if port_id:
        # First name and family win, so a stranger cannot rename someone's port.
        conn.execute(
            "INSERT OR IGNORE INTO port (id, name, gpu, first_seen, custom) VALUES (?, ?, ?, ?, ?)",
            (port_id, text(body.get("name"), 80, "name") or port_id,
             text(body.get("gpu"), 16, "gpu"), now, custom),
        )
        if custom:
            conn.execute("UPDATE port SET custom = 1 WHERE id = ?", (port_id,))
        if distro:
            # One machine counts once per port, on the distribution it reported from.
            conn.execute(
                "INSERT OR IGNORE INTO port_distro (install_id, port, distro, first_seen)"
                " VALUES (?, ?, ?, ?)", (install, port_id, distro, now))
        # Which machine ran which port, so the port page can show the hardware behind it.
        conn.execute(
            "INSERT INTO install_port (install_id, port, first_seen, last_seen, playtime)"
            " VALUES (?, ?, ?, ?, ?)"
            " ON CONFLICT(install_id, port) DO UPDATE SET last_seen = excluded.last_seen,"
            " playtime = MAX(playtime, excluded.playtime)",
            (install, port_id, now, now, playtime))
        conn.executemany(
            "INSERT INTO install_mod (install_id, port, mod, last_seen) VALUES (?, ?, ?, ?)"
            " ON CONFLICT(install_id, port, mod) DO UPDATE SET last_seen = excluded.last_seen",
            [(install, port_id, mod, now) for mod in sorted(mods)])
        # The final heartbeat of a run: one anonymous length row, no metrics or screenshots.
        if run_seconds > 0:
            conn.execute(
                "INSERT OR IGNORE INTO port_run (install_id, port, os, deck, seconds, started, created_at)"
                " VALUES (?, ?, ?, ?, ?, ?, ?)",
                (install, port_id, os_name, deck, float(run_seconds),
                 max(0, now - run_seconds), now))

    row = conn.execute("SELECT playing_port FROM install WHERE id = ?", (install,)).fetchone()
    if row is None:
        conn.execute(
            "INSERT INTO install (id, created_at, last_seen, os, app_version, playing_port,"
            " playing_since, cpu, ram_gb, gpu, deck) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            (install, now, now, os_name, version, port_id, playing_since, cpu, ram_gb, gpu, deck),
        )
    else:
        keep_since = playing_since
        if port_id and row["playing_port"] == port_id:
            keep_since = conn.execute(
                "SELECT playing_since FROM install WHERE id = ?", (install,)
            ).fetchone()[0]
        conn.execute(
            "UPDATE install SET last_seen = ?, os = ?, app_version = ?,"
            " playing_port = ?, playing_since = ?,"
            " cpu = CASE WHEN ? <> '' THEN ? ELSE cpu END,"
            " ram_gb = CASE WHEN ? > 0 THEN ? ELSE ram_gb END,"
            " gpu = CASE WHEN ? <> '' THEN ? ELSE gpu END,"
            " deck = MAX(deck, ?) WHERE id = ?",
            (now, os_name, version, port_id, keep_since,
             cpu, cpu, ram_gb, ram_gb, gpu, gpu, deck, install),
        )
    conn.commit()
    prune(conn, now)
    snapshot(conn, now)


def _retention(conn: sqlite3.Connection, now: int) -> dict:
    """Who came back. Worked out from day buckets, never from precise timestamps."""
    today = day_of(now)
    yesterday = day_of(now - 86400)
    active_today = conn.execute("SELECT count(*) FROM install_day WHERE day = ?", (today,)).fetchone()[0]
    active_yesterday = conn.execute("SELECT count(*) FROM install_day WHERE day = ?", (yesterday,)).fetchone()[0]
    returning = conn.execute(
        "SELECT count(*) FROM install_day d JOIN install i ON i.id = d.install_id"
        " WHERE d.day = ? AND strftime('%Y-%m-%d', i.created_at, 'unixepoch') < ?",
        (today, today)).fetchone()[0]
    new_today = conn.execute(
        "SELECT count(*) FROM install_day d JOIN install i ON i.id = d.install_id"
        " WHERE d.day = ? AND strftime('%Y-%m-%d', i.created_at, 'unixepoch') = ?",
        (today, today)).fetchone()[0]
    # The 7-day cohort: installs first seen between 14 and 7 days ago, still active in the last
    # week. A day bucket is all that is needed; no per-install history leaves the board.
    cohort_from, cohort_to = now - 14 * 86400, now - 7 * 86400
    cohort = conn.execute(
        "SELECT count(*) FROM install WHERE created_at >= ? AND created_at < ?",
        (cohort_from, cohort_to)).fetchone()[0]
    kept = conn.execute(
        "SELECT count(DISTINCT i.id) FROM install i JOIN install_day d ON d.install_id = i.id"
        " WHERE i.created_at >= ? AND i.created_at < ? AND d.day >= ?",
        (cohort_from, cohort_to, day_of(cohort_to))).fetchone()[0]
    return {
        "active_today": active_today,
        "active_yesterday": active_yesterday,
        "new_today": new_today,
        "returning": returning,
        "returning_pct": round(returning * 100 / active_today) if active_today else None,
        "new_pct": round(new_today * 100 / active_today) if active_today else None,
        "retained_7d": round(kept * 100 / cohort) if cohort else None,
        "cohort_7d": cohort,
    }


# ---------------------------------------------------------------- the site's own views

def add_view(conn: sqlite3.Connection, now: int) -> str:
    """One page view on the site, filed under the UTC day. Returns the day it landed in."""
    day = time.strftime("%Y-%m-%d", time.gmtime(now))
    conn.execute(
        "INSERT INTO site_view (day, views) VALUES (?, 1) "
        "ON CONFLICT(day) DO UPDATE SET views = views + 1",
        (day,),
    )
    conn.commit()
    return day


def site_views(conn: sqlite3.Connection, now: int, days: int) -> dict:
    """A dense run of days, oldest first, so the site draws today even before its first view."""
    days = max(1, min(days, 180))
    counts = {row["day"]: int(row["views"]) for row in conn.execute("SELECT day, views FROM site_view")}
    out = []
    for back in range(days - 1, -1, -1):
        day = time.strftime("%Y-%m-%d", time.gmtime(now - back * 86400))
        out.append({"day": day, "views": counts.get(day, 0)})
    return {
        "generated_at": now,
        "today": out[-1]["views"],
        "total": sum(counts.values()),
        "days": out,
    }


def board(conn: sqlite3.Connection, now: int) -> dict:
    online_since = now - ONLINE_WINDOW
    playing_since = now - PLAYING_WINDOW

    online = conn.execute(
        "SELECT count(*) FROM install WHERE last_seen >= ?", (online_since,)
    ).fetchone()[0]
    installs = conn.execute("SELECT count(*) FROM install").fetchone()[0]
    playing = conn.execute(
        "SELECT count(*) FROM install WHERE last_seen >= ? AND playing_port IS NOT NULL",
        (playing_since,),
    ).fetchone()[0]
    # Every sharing launcher's cumulative playtime, across all its ports: the total the front
    # page shows, and what the number of people in a port adds to each minute.
    played = conn.execute("SELECT coalesce(sum(playtime), 0) FROM install_port").fetchone()[0]

    # Windows, Linux and Mac, counted apart: the board says which one it is looking at.
    os_online = {row["os"]: row["n"] for row in conn.execute(
        "SELECT os, count(*) AS n FROM install WHERE last_seen >= ? GROUP BY os", (online_since,))}
    os_installs = {row["os"]: row["n"] for row in conn.execute(
        "SELECT os, count(*) AS n FROM install GROUP BY os")}
    systems = {
        name: {"online": os_online.get(name, 0), "installs": os_installs.get(name, 0)}
        for name in ("windows", "linux", "macos")
    }
    # Steam Deck is a flag each heartbeat carries; count both open now and ever seen.
    deck = {
        "online": conn.execute(
            "SELECT count(*) FROM install WHERE deck = 1 AND last_seen >= ?", (online_since,)
        ).fetchone()[0],
        "total": conn.execute("SELECT count(*) FROM install WHERE deck = 1").fetchone()[0],
    }
    # Average length of one run, from the final heartbeat every sharing launcher sends even when
    # it shares no session report. The length only: no metrics, screenshots or paths.
    run_totals = conn.execute(
        "SELECT count(*) AS n, avg(seconds) AS avg FROM port_run").fetchone()
    runs_by_port = {
        row["port"]: {"count": row["n"], "avg": row["avg"]}
        for row in conn.execute(
            "SELECT port, count(*) AS n, avg(seconds) AS avg FROM port_run GROUP BY port")
    }
    runs = {
        "count": run_totals["n"] or 0,
        "avg_seconds": round(run_totals["avg"] or 0, 1),
        "avg_minutes": round((run_totals["avg"] or 0) / 60, 1),
    }

    rows = conn.execute(
        """
        SELECT p.id, p.name, p.gpu,
               (SELECT count(*) FROM install i
                 WHERE i.playing_port = p.id AND i.last_seen >= :playing) AS playing,
               (SELECT count(*) FROM install i
                 WHERE i.playing_port = p.id AND i.last_seen >= :online) AS online,
               (SELECT count(*) FROM review r WHERE r.port = p.id) AS reviews,
               (SELECT count(*) FROM review r
                 WHERE r.port = p.id AND r.created_at >= :cut) AS week_reviews,
               (SELECT avg(r.verdict) FROM review r
                 WHERE r.port = p.id AND r.created_at >= :cut) AS verdict
          FROM port p
        """,
        {"playing": playing_since, "online": online_since, "cut": now - VERDICT_WINDOW},
    ).fetchall()

    issues: dict[str, dict[str, int]] = {}
    for row in conn.execute("SELECT port, issues FROM review WHERE issues <> ''"):
        tally = issues.setdefault(row["port"], {})
        for name in row["issues"].split(","):
            if name:
                tally[name] = tally.get(name, 0) + 1

    found = {row["id"]: row for row in rows}

    last_review = {row["port"]: row["last"] for row in conn.execute(
        "SELECT port, max(created_at) AS last FROM review GROUP BY port")}
    avg_fps = {row["port"]: row["fps"] for row in conn.execute(
        "SELECT port, avg(fps) AS fps FROM review WHERE fps IS NOT NULL GROUP BY port")}
    hours_by_port = {row["port"]: row["s"] for row in conn.execute(
        "SELECT port, sum(playtime) AS s FROM install_port GROUP BY port")}
    stages: dict[str, dict[str, int]] = {}
    for row in conn.execute(
            "SELECT port, reached, count(*) AS n FROM review WHERE reached IS NOT NULL"
            " GROUP BY port, reached"):
        stages.setdefault(row["port"], {})[row["reached"]] = row["n"]
    distros: dict[str, list[dict]] = {}
    for row in conn.execute(
            "SELECT port, distro, count(*) AS n FROM port_distro GROUP BY port, distro"
            " ORDER BY n DESC"):
        distros.setdefault(row["port"], []).append({"name": row["distro"], "count": row["n"]})

    # Per port: the machines that reviewed it, who is in it now, and its own two-week history.
    def top_by_port(column: str) -> dict[str, list[dict]]:
        found: dict[str, list[dict]] = {}
        for row in conn.execute(
                f"SELECT port, {column} AS value, count(*) AS n FROM review"
                f" WHERE {column} <> '' GROUP BY port, {column} ORDER BY n DESC, {column}"):
            found.setdefault(row["port"], []).append({"name": row["value"], "count": row["n"]})
        return {key: rows[:3] for key, rows in found.items()}

    hardware_gpu = top_by_port("gpu")
    hardware_cpu = top_by_port("cpu")
    hardware_ram = top_by_port("ram_gb")

    players: dict[str, dict[str, int]] = {}
    for row in conn.execute(
            "SELECT playing_port AS port, os, count(*) AS n FROM install"
            " WHERE playing_port IS NOT NULL AND last_seen >= ? GROUP BY playing_port, os",
            (playing_since,)):
        players.setdefault(row["port"], {})[row["os"]] = row["n"]

    day_counts: dict[str, dict[str, int]] = {}
    for row in conn.execute(
            "SELECT port, day, count(*) AS n FROM review GROUP BY port, day"):
        day_counts.setdefault(row["port"], {})[row["day"]] = row["n"]
    today = now // 86400
    port_days: dict[str, list[dict]] = {}
    for port_id, counts in day_counts.items():
        port_days[port_id] = [
            {"day": time.strftime("%Y-%m-%d", time.gmtime((today - offset) * 86400)),
             "count": counts.get(time.strftime("%Y-%m-%d", time.gmtime((today - offset) * 86400)), 0)}
            for offset in range(13, -1, -1)
        ]

    # Hardware per port from every sharing launcher that ran it; reviews cover launchers that sent
    # their hardware only with a review before this was moved to the heartbeat.
    def top_installs(column: str) -> dict[str, list[dict]]:
        found: dict[str, dict[str, int]] = {}
        for row in conn.execute(
                f"SELECT ip.port AS port, i.{column} AS value, count(DISTINCT i.id) AS n"
                f" FROM install_port ip JOIN install i ON i.id = ip.install_id"
                f" WHERE i.{column} <> '' GROUP BY ip.port, i.{column}"):
            found.setdefault(row["port"], {})[str(row["value"])] = row["n"]
        return {key: [{"name": name, "count": n}
                      for name, n in sorted(values.items(), key=lambda kv: (-kv[1], kv[0]))[:3]]
                for key, values in found.items()}

    install_gpu = top_installs("gpu")
    install_cpu = top_installs("cpu")
    install_ram = top_installs("ram_gb")

    def hardware_of(port_id: str) -> dict:
        return {
            "gpu": install_gpu.get(port_id) or hardware_gpu.get(port_id, []),
            "cpu": install_cpu.get(port_id) or hardware_cpu.get(port_id, []),
            "ram": install_ram.get(port_id) or hardware_ram.get(port_id, []),
        }

    def entry(port: dict) -> dict:
        port_id = port["id"]
        downloads = [
            {"label": item.get("label") or item.get("file"),
             "url": DOWNLOADS_BASE + item["file"],
             "bytes": item.get("bytes") or 0,
             "sha256": item.get("sha256") or ""}
            for item in (port.get("downloads") or [])
        ]
        row = found.get(port_id)
        base = {
            "id": port_id,
            "name": port.get("name") or port_id,
            "gpu": port.get("gpu", ""),
            "system": port.get("system", ""),
            "online": 0,
            "playing": 0,
            "hours": round(hours_by_port.get(port_id, 0) / 3600, 1),
            "reviews": 0,
            "week_reviews": 0,
            "verdict": None,
            "issues": {},
            "shipped": True,
            "gone": bool(port.get("gone")),
            "score": port.get("score"),
            "verified": bool(port.get("verified")),
            "last_review": None,
            "avg_fps": None,
            "stages": stages.get(port_id, {}),
            "downloads": downloads,
            "source": port.get("source") or "",
            "watch": port.get("watch"),
            "distros": distros.get(port_id, []),
            "avg_session": round(runs_by_port[port_id]["avg"] / 60, 1)
            if port_id in runs_by_port and runs_by_port[port_id]["avg"] else None,
            "runs": runs_by_port.get(port_id, {}).get("count", 0),
            "hardware": hardware_of(port_id),
            "players": {"windows": players.get(port_id, {}).get("windows", 0),
                        "linux": players.get(port_id, {}).get("linux", 0),
                        "macos": players.get(port_id, {}).get("macos", 0)},
            "days": port_days.get(port_id, []),
        }
        if row is None:
            return base
        base.update({
            "online": row["online"],
            "playing": row["playing"],
            "reviews": row["reviews"],
            "week_reviews": row["week_reviews"],
            "verdict": round(row["verdict"], 1) if row["verdict"] is not None else None,
            "issues": issues.get(port_id, {}),
            "last_review": last_review.get(port_id),
            "avg_fps": round(avg_fps[port_id], 1) if port_id in avg_fps else None,
        })
        return base

    # Every port the launcher lists, in the order it lists them. A runner somebody made up is
    # counted while it runs, but it is not a port of ours: it is not listed, and it cannot be
    # reviewed. Its name is the user's own text, and this page is public.
    ports = [entry(port) for port in catalogue()]

    # An approved custom runner with five or more people behind it is listed too. Every other one
    # stays in the totals only. One named after a shipped port (larpcity for cnf) is that port
    # under an old id, not a second port.
    excluded = tuple(sorted(SHIPPED_NAMES))
    marks = ",".join("?" for _ in excluded)
    custom_ports = named_custom(conn)
    listed = {port["id"] for port in ports}
    for row in custom_ports:
        if row["id"] in listed:
            continue
        item = entry({"id": row["id"], "name": row["name"], "gpu": row["gpu"]})
        item["shipped"] = False
        item["custom"] = True
        item["players_total"] = row["players"]
        ports.append(item)

    custom_playing = conn.execute(
        "SELECT count(*) FROM install i JOIN port p ON p.id = i.playing_port"
        f" WHERE i.last_seen >= ? AND p.custom = 1 AND lower(p.name) NOT IN ({marks})",
        (playing_since, *excluded)
    ).fetchone()[0]

    retention = _retention(conn, now)
    return {
        "generated_at": now,
        "online": online,
        "installs": installs,
        "playing": playing,
        "played": int(played or 0),
        "custom": {"players": custom_playing, "ports": len(custom_ports)},
        "systems": systems,
        "deck": deck,
        "runs": runs,
        "retention": retention,
        "today": retention["active_today"],
        "new_today": retention["new_today"],
        "reviews": reviews_summary(conn, now),
        "recent": recent_reviews(conn, 6),
        "ports": ports,
    }


def recent_reviews(conn: sqlite3.Connection, limit: int) -> list[dict]:
    """The newest reviews anywhere, so the page has something to read besides counts."""
    return [
        {
            "port": row["port"],
            "name": SHIPPED_DISPLAY.get(row["port"]) or row["name"] or row["port"],
            "verdict": row["verdict"],
            "cpu": row["cpu"],
            "ram_gb": row["ram_gb"],
            "gpu": row["gpu"],
            "os": row["os"],
            "fps": row["fps"],
            "resolution": row["resolution"],
            "issues": [name for name in (row["issues"] or "").split(",") if name],
            "reached": row["reached"],
            "at": row["created_at"],
        }
        for row in conn.execute(
            """
            SELECT r.port, p.name, r.verdict, r.cpu, r.ram_gb, r.gpu, r.os, r.fps, r.resolution,
                   r.issues, r.reached, r.created_at
              FROM review r LEFT JOIN port p ON p.id = r.port
             ORDER BY r.created_at DESC LIMIT ?
            """,
            (limit,),
        )
    ]


def _mean(values: list) -> float:
    return sum(values) / len(values) if values else 0.0


def hardware_insights(rows: list) -> list[str]:
    """Plain sentences from the reviews: which cards report better frames and verdicts."""
    out: list[str] = []
    by_gpu: dict[str, dict] = {}
    by_port: dict[str, dict] = {}
    for row in rows:
        card = (row["gpu"] or "").strip()
        if not card:
            continue
        item = by_gpu.setdefault(card, {"verdicts": [], "fps": []})
        if row["verdict"]:
            item["verdicts"].append(row["verdict"])
        if row["fps"] and row["fps"] > 1:
            item["fps"].append(row["fps"])
            port = by_port.setdefault(row["port"], {}).setdefault(card, [])
            port.append(row["fps"])

    rated = [(card, _mean(v["verdicts"]), len(v["verdicts"]))
             for card, v in by_gpu.items() if len(v["verdicts"]) >= 2]
    if rated:
        card, average, n = max(rated, key=lambda item: (item[1], item[2]))
        out.append(f"{card} reports the best verdict this week: {average:.1f} of 5 over {n} reviews.")

    fast = [(card, _mean(v["fps"]), len(v["fps"]))
            for card, v in by_gpu.items() if v["fps"]]
    if fast:
        card, average, n = max(fast, key=lambda item: (item[1], item[2]))
        out.append(f"{card} reports the highest frame rate so far: {average:.0f} fps"
                   + (f" across {n} reviews." if n > 1 else "."))

    def family(name: str) -> str:
        found = re.search(r"\b(RTX|GTX)\s*(\d{4})", name.upper())
        if not found:
            return ""
        series = int(found.group(2)[:2])
        if found.group(1) == "GTX":
            return "gtx"
        return "40" if series in (40, 50) else "20" if series in (20, 30) else ""

    tiers: dict[str, list[int]] = {"40": [], "20": []}
    for row in rows:
        if not row["fps"]:
            continue
        tier = family(row["gpu"] or "")
        if tier in tiers:
            tiers[tier].append(row["fps"])
    if len(tiers["40"]) >= 2 and len(tiers["20"]) >= 2:
        new, old = _mean(tiers["40"]), _mean(tiers["20"])
        out.append(f"RTX 40 and 50 cards average {new:.0f} fps across {len(tiers['40'])} reviews; "
                   f"RTX 20 and 30 cards, {old:.0f} across {len(tiers['20'])}.")

    # The port with the clearest spread between cards, if any port has two cards reporting fps.
    spreads = []
    for port, cards in by_port.items():
        means = sorted(((card, _mean(fps), len(fps)) for card, fps in cards.items()), key=lambda x: -x[1])
        if len(means) >= 2:
            spreads.append((means[0][1] - means[-1][1], port, means[0], means[-1]))
    if spreads:
        _, port, best, worst = max(spreads, key=lambda item: item[0])
        out.append(f"On {port}, {best[0]} reports {best[1]:.0f} fps against {worst[1]:.0f} for {worst[0]}.")
    return out


def gpu_family(name: str) -> str:
    upper = (name or "").upper()
    if "NVIDIA" in upper or "GEFORCE" in upper or "RTX" in upper or upper.startswith("GTX"):
        return "NVIDIA"
    if "AMD" in upper or "RADEON" in upper or upper.startswith("RX "):
        return "AMD"
    if upper.startswith("APPLE"):
        return "Apple"
    if "INTEL" in upper or " ARC" in upper or upper.startswith("ARC"):
        return "Intel"
    return "Other"


def hardware(conn: sqlite3.Connection, now: int | None = None) -> dict:
    """Every sharing launcher's machine: which GPU and CPU run the most ports, and how they did."""
    machines = conn.execute(
        "SELECT id, os, cpu, ram_gb, gpu FROM install WHERE gpu <> '' OR cpu <> ''").fetchall()

    machine_ports: dict[str, set[str]] = {}
    for row in conn.execute("SELECT install_id, port FROM install_port"):
        machine_ports.setdefault(row["install_id"], set()).add(row["port"])

    reviews = conn.execute(
        "SELECT port, gpu, cpu, CASE WHEN created_at >= ? THEN verdict END AS verdict, fps,"
        " resolution FROM review", ((now or int(time.time())) - VERDICT_WINDOW,)).fetchall()

    def review_stats(field: str) -> dict:
        found: dict[str, dict] = {}
        for row in reviews:
            name = (row[field] or "").strip()
            if not name:
                continue
            item = found.setdefault(name, {"n": 0, "sum": 0, "fps": []})
            if row["verdict"]:
                item["n"] += 1
                item["sum"] += row["verdict"]
            if row["fps"]:
                item["fps"].append(row["fps"])
        return found

    def aggregate(field: str) -> list[dict]:
        stats = review_stats(field)
        found: dict[str, dict] = {}
        for machine in machines:
            name = (machine[field] or "").strip()
            if not name:
                continue
            item = found.setdefault(name, {"name": name, "machines": 0, "ports": set()})
            item["machines"] += 1
            item["ports"] |= machine_ports.get(machine["id"], set())

        out = []
        for item in found.values():
            stat = stats.get(item["name"], {})
            n = stat.get("n") or 0
            out.append({
                "name": item["name"],
                "machines": item["machines"],
                "ports": len(item["ports"]),
                "verdict": round(stat["sum"] / n, 1) if n else None,
                "fps": round(sum(stat["fps"]) / len(stat["fps"]), 1) if stat.get("fps") else None,
            })
        return sorted(out, key=lambda x: (-x["machines"], -x["ports"], x["name"]))

    gpus = aggregate("gpu")
    cpus = aggregate("cpu")

    ram_counts: dict[int, int] = {}
    for machine in machines:
        if machine["ram_gb"]:
            ram_counts[machine["ram_gb"]] = ram_counts.get(machine["ram_gb"], 0) + 1
    ram = [{"name": gb, "count": n}
           for gb, n in sorted(ram_counts.items(), key=lambda kv: (-kv[1], kv[0]))]

    # Which card and processor sit together in the same machine.
    pairs: dict[tuple[str, str], int] = {}
    for machine in machines:
        card = (machine["gpu"] or "").strip()
        processor = (machine["cpu"] or "").strip()
        if card and processor:
            pairs[(card, processor)] = pairs.get((card, processor), 0) + 1
    pair_rows = [
        {"gpu": card, "cpu": processor, "machines": count}
        for (card, processor), count in sorted(
            pairs.items(), key=lambda kv: (-kv[1], kv[0][0], kv[0][1]))[:20]
    ]

    os_counts = {"windows": 0, "linux": 0, "macos": 0}
    for machine in machines:
        if machine["os"] in os_counts:
            os_counts[machine["os"]] += 1

    # Card families: machines from the heartbeats, verdicts and frames from the reviews.
    families_found: dict[str, dict] = {}
    for machine in machines:
        name = gpu_family(machine["gpu"])
        families_found.setdefault(name, {"name": name, "machines": 0, "verdict": [], "fps": []})
        families_found[name]["machines"] += 1
    for row in reviews:
        name = gpu_family(row["gpu"])
        item = families_found.setdefault(name, {"name": name, "machines": 0, "verdict": [], "fps": []})
        if row["verdict"]:
            item["verdict"].append(row["verdict"])
        if row["fps"] and row["fps"] > 1:
            item["fps"].append(row["fps"])
    families = [
        {
            "name": item["name"],
            "machines": item["machines"],
            "verdict": round(_mean(item["verdict"]), 1) if item["verdict"] else None,
            "fps": round(_mean(item["fps"]), 1) if item["fps"] else None,
        }
        for item in families_found.values()
    ]
    families.sort(key=lambda item: (-item["machines"], item["name"]))

    # What resolution the reviews were played at, and how fast that ran.
    resolutions_found: dict[str, dict] = {}
    for row in reviews:
        name = (row["resolution"] or "").strip()
        if not name:
            continue
        item = resolutions_found.setdefault(name, {"name": name, "reviews": 0, "fps": []})
        item["reviews"] += 1
        if row["fps"] and row["fps"] > 1:
            item["fps"].append(row["fps"])
    resolutions = [
        {"name": item["name"], "reviews": item["reviews"],
         "fps": round(_mean(item["fps"]), 1) if item["fps"] else None}
        for item in resolutions_found.values()
    ]
    resolutions.sort(key=lambda item: (-item["reviews"], item["name"]))

    # Machines whose card and processor both come with a frame rate in the review.
    pair_fps: dict[tuple[str, str], list[int]] = {}
    for row in reviews:
        card = (row["gpu"] or "").strip()
        processor = (row["cpu"] or "").strip()
        if card and processor and row["fps"] and row["fps"] > 1:
            pair_fps.setdefault((card, processor), []).append(row["fps"])
    fastest = [
        {"gpu": card, "cpu": processor, "fps": round(_mean(fps), 1), "reviews": len(fps)}
        for (card, processor), fps in pair_fps.items()
    ]
    fastest.sort(key=lambda item: (-item["fps"], -item["reviews"]))
    fastest = fastest[:10]

    distros = [
        {"name": row["distro"], "machines": row["n"]}
        for row in conn.execute(
            "SELECT distro, count(DISTINCT install_id) AS n FROM port_distro"
            " GROUP BY distro ORDER BY n DESC, distro LIMIT 12")
    ]

    ram_values = sorted(machine["ram_gb"] for machine in machines if machine["ram_gb"])
    median_ram = ram_values[len(ram_values) // 2] if ram_values else 0

    catalogue_rows = catalogue()
    names = shown_ports(conn)
    per_port: dict[str, list] = {}
    for row in conn.execute(
            "SELECT ip.port AS port, i.gpu AS gpu, i.cpu AS cpu"
            " FROM install_port ip JOIN install i ON i.id = ip.install_id"
            " WHERE i.gpu <> '' OR i.cpu <> ''"):
        per_port.setdefault(row["port"], []).append(row)

    # Before the heartbeat carried hardware, only reviews knew it; fall back to them per port.
    review_port: dict[str, list] = {}
    for row in conn.execute("SELECT port, gpu, cpu FROM review WHERE gpu <> '' OR cpu <> ''"):
        review_port.setdefault(row["port"], []).append(row)

    fps_by_port = {row["port"]: row["fps"] for row in conn.execute(
        "SELECT port, avg(fps) AS fps FROM review WHERE fps IS NOT NULL GROUP BY port")}

    def top_of(items: list, field: str) -> str:
        counts: dict[str, int] = {}
        for item in items:
            name = (item[field] or "").strip()
            if name:
                counts[name] = counts.get(name, 0) + 1
        return max(counts, key=counts.get) if counts else ""

    ports = []
    for port_id in sorted((set(per_port) | set(review_port)) & set(names)):
        items = per_port.get(port_id) or review_port.get(port_id) or []
        ports.append({
            "id": port_id,
            "name": names[port_id],
            "machines": len(items),
            "gpu": top_of(items, "gpu"),
            "cpu": top_of(items, "cpu"),
            "fps": round(fps_by_port[port_id], 1) if port_id in fps_by_port else None,
        })
    ports.sort(key=lambda x: (-x["machines"], x["name"]))

    return {
        "machines": len(machines),
        "reviews": conn.execute("SELECT count(*) FROM review").fetchone()[0],
        "gpus": len(gpus),
        "cpus": len(cpus),
        "os": os_counts,
        "families": families,
        "median_ram": median_ram,
        "coverage": {"ports": len(ports), "total": len(catalogue_rows)},
        "gpu": gpus[:20],
        "cards": [{k: row[k] for k in ("name", "machines", "ports", "verdict", "fps")} for row in gpus],
        "cpu": cpus[:20],
        "gpu_ports": sorted(gpus, key=lambda x: (-x["ports"], -x["machines"], x["name"]))[:10],
        "cpu_ports": sorted(cpus, key=lambda x: (-x["ports"], -x["machines"], x["name"]))[:10],
        "ram": ram,
        "pairs": pair_rows,
        "resolutions": resolutions,
        "fastest": fastest,
        "distros": distros,
        "insights": hardware_insights(reviews),
        "ports": ports,
    }


def reviews_summary(conn: sqlite3.Connection, now: int) -> dict:
    """Everything the page shows about reviews: how many, how they land, and what ran them."""
    total = conn.execute("SELECT count(*) FROM review").fetchone()[0]

    verdict = {str(score): 0 for score in range(1, 6)}
    for row in conn.execute("SELECT verdict, count(*) AS n FROM review WHERE created_at >= ?"
                            " GROUP BY verdict", (now - VERDICT_WINDOW,)):
        verdict[str(row["verdict"])] = row["n"]

    today = now // 86400
    counts = {row["day"]: row["n"] for row in conn.execute(
        "SELECT day, count(*) AS n FROM review GROUP BY day")}
    days = []
    for offset in range(13, -1, -1):
        day = time.strftime("%Y-%m-%d", time.gmtime((today - offset) * 86400))
        days.append({"day": day, "count": counts.get(day, 0)})

    def top(column: str) -> list[dict]:
        return [
            {"name": row[column], "count": row["n"]}
            for row in conn.execute(
                f"SELECT {column}, count(*) AS n FROM review WHERE {column} <> '' "
                f"GROUP BY {column} ORDER BY n DESC, {column} LIMIT 5")
        ]

    return {
        "total": total,
        "verdict": verdict,
        "days": days,
        "cpu": top("cpu"),
        "gpu": top("gpu"),
        "ram": top("ram_gb"),
    }


def review(conn: sqlite3.Connection, body: dict, now: int) -> dict:
    install = ident(body.get("install"), "install")
    port = ident(body.get("port"), "port", minimum=1)

    seen = conn.execute("SELECT 1 FROM install WHERE id = ?", (install,)).fetchone()
    if seen is None:
        raise Bad(422, "the board has not seen this launcher yet")
    if port not in {item["id"] for item in catalogue()}:
        raise Bad(422, "the board only carries ViceLauncher's own ports")
    known = conn.execute("SELECT 1 FROM port WHERE id = ?", (port,)).fetchone()
    if known is None:
        raise Bad(422, "the board has not seen this port yet")

    verdict = number(body.get("verdict"), "verdict", 1, 5)
    fps = body.get("fps")
    fps = number(fps, "fps", 1, 2000) if fps not in (None, "") else None
    resolution = text(body.get("resolution"), 20, "resolution") or None
    if resolution is not None and not re.fullmatch(r"\d{3,5}x\d{3,5}", resolution):
        raise Bad(400, "resolution must look like 1920x1080")
    issues = sorted({
        name for name in text(body.get("issues"), 200, "issues").split(",")
        if name in ISSUES
    })

    day = day_of(now)
    row = {
        "install": install, "port": port, "day": day, "verdict": verdict,
        "fps": fps, "resolution": resolution, "issues": ",".join(issues),
        "cpu": text(body.get("cpu"), 120, "cpu") or "Unknown CPU",
        "ram_gb": number(body.get("ram_gb") or 0, "ram_gb", 0, 4096),
        "gpu": text(body.get("gpu"), 120, "gpu") or "Unknown GPU",
        "os": text(body.get("os"), 12, "os").lower(),
        "app_version": text(body.get("version"), 20, "version"),
        "build": text(body.get("build"), 60, "build") or None,
        "reached": text(body.get("reached"), 12, "reached") or None,
        "created_at": now,
    }
    if row["os"] not in OSES:
        raise Bad(400, "os must be windows, linux or macos")
    if row["reached"] is not None and row["reached"] not in REACHED:
        raise Bad(400, "reached is not one of the known stages")

    try:
        conn.execute(
            "INSERT INTO review (install_id, port, day, verdict, fps, resolution, issues,"
            " cpu, ram_gb, gpu, os, app_version, build, reached, created_at)"
            " VALUES (:install, :port, :day, :verdict, :fps, :resolution, :issues,"
            " :cpu, :ram_gb, :gpu, :os, :app_version, :build, :reached, :created_at)",
            row,
        )
        conn.commit()
    except sqlite3.IntegrityError:
        raise Bad(409, "this port was already reviewed today",
                  {"next_allowed": next_day_epoch(now)}) from None
    return {"next_allowed": next_day_epoch(now)}


def reviews(conn: sqlite3.Connection, port: str, limit: int = 50) -> dict:
    if port not in {item["id"] for item in catalogue()}:
        return {"port": port, "reviews": []}
    rows = conn.execute(
        "SELECT port, verdict, fps, resolution, issues, cpu, ram_gb, gpu, os,"
        " app_version, build, reached, created_at FROM review WHERE port = ?"
        " ORDER BY created_at DESC LIMIT ?",
        (port, limit),
    ).fetchall()
    return {
        "port": port,
        "reviews": [
            {
                "verdict": row["verdict"],
                "fps": row["fps"],
                "resolution": row["resolution"],
                "issues": [name for name in row["issues"].split(",") if name],
                "cpu": row["cpu"],
                "ram_gb": row["ram_gb"],
                "gpu": row["gpu"],
                "os": row["os"],
                "version": row["app_version"],
                "build": row["build"],
                "reached": row["reached"],
                "at": row["created_at"],
            }
            for row in rows
        ],
    }


# ---------------------------------------------------------------- history

def snapshot(conn: sqlite3.Connection, now: int) -> bool:
    """One point for these five minutes. Called by the timer, and by the first heartbeat of a slot."""
    at = now - (now % SNAPSHOT_STEP)
    if conn.execute("SELECT 1 FROM snapshot WHERE at = ?", (at,)).fetchone():
        return False

    online_since = now - ONLINE_WINDOW
    playing_since = now - PLAYING_WINDOW
    online = conn.execute(
        "SELECT count(*) FROM install WHERE last_seen >= ?", (online_since,)).fetchone()[0]
    playing = conn.execute(
        "SELECT count(*) FROM install WHERE last_seen >= ? AND playing_port IS NOT NULL",
        (playing_since,)).fetchone()[0]
    by_os = {row["os"]: row["n"] for row in conn.execute(
        "SELECT os, count(*) AS n FROM install WHERE last_seen >= ? GROUP BY os", (online_since,))}
    custom = conn.execute(
        "SELECT count(*) FROM install i JOIN port p ON p.id = i.playing_port"
        f" WHERE i.last_seen >= ? AND p.custom = 1 AND lower(p.name) NOT IN ({SHIPPED_NAME_MARKS})",
        (playing_since, *SHIPPED_NAME_ARGS)).fetchone()[0]

    conn.execute(
        "INSERT INTO snapshot (at, online, playing, windows, linux, macos, custom)"
        " VALUES (?, ?, ?, ?, ?, ?, ?)",
        (at, online, playing, by_os.get("windows", 0), by_os.get("linux", 0),
         by_os.get("macos", 0), custom))

    for row in conn.execute(
            "SELECT playing_port, count(*) AS n FROM install"
            " WHERE last_seen >= ? AND playing_port IS NOT NULL GROUP BY playing_port",
            (playing_since,)):
        conn.execute("INSERT OR REPLACE INTO port_snapshot (at, port, playing) VALUES (?, ?, ?)",
                     (at, row["playing_port"], row["n"]))

    conn.execute(
        "INSERT OR REPLACE INTO version_snapshot (at, version, online)"
        " SELECT ?, app_version, count(*) AS n FROM install"
        " WHERE last_seen >= ? AND app_version GLOB '[0-9]*.[0-9]*'"
        " GROUP BY app_version ORDER BY n DESC LIMIT 20", (at, online_since))

    conn.execute("DELETE FROM snapshot WHERE at < ?", (now - RETENTION,))
    conn.execute("DELETE FROM version_snapshot WHERE at < ?", (now - RETENTION,))
    conn.execute("DELETE FROM port_snapshot WHERE at < ?", (now - RETENTION,))
    conn.commit()
    return True


def history(conn: sqlite3.Connection, now: int, hours: int, full: bool = False) -> dict:
    """The last few hours as a dense grid: one slot per five minutes, null where nothing was recorded.

    A quarter hour with only its first point is from before the five minutes, so that point fills it.

    full=True starts at the earliest snapshot still kept, so Full data shows every point the board
    has rather than a fixed rolling window (and does not pad the left with empty slots before the
    board first recorded anything).
    """
    end = now - (now % SNAPSHOT_STEP)
    if full:
        first = conn.execute("SELECT min(at) FROM snapshot").fetchone()[0]
        if first is None:
            first = end
        first = min(first, end)
        steps = max(0, (end - first + SNAPSHOT_STEP - 1) // SNAPSHOT_STEP)
        start = end - steps * SNAPSHOT_STEP
        slots = [start + i * SNAPSHOT_STEP for i in range(steps + 1)]
        hours_out = max(1, int(round((end - start) / 3600)))
    else:
        hours = max(1, min(hours, MAX_HOURS))
        start = end - (hours * 3600)
        slots = [start + i * SNAPSHOT_STEP for i in range(int(hours * 3600 / SNAPSHOT_STEP) + 1)]
        hours_out = hours
    recorded_at = {row[0] for row in conn.execute(
        "SELECT at FROM snapshot WHERE at >= ? AND at <= ?", (start - OLD_STEP, end))}
    # shortcut: a real stop of under a quarter hour is filled too, until OLD_STEP goes after 2027-01-30.
    index: dict[int, list[int]] = {}
    for i, at in enumerate(slots):
        quarter = at - at % OLD_STEP
        later = range(quarter + SNAPSHOT_STEP, quarter + OLD_STEP, SNAPSHOT_STEP)
        source = quarter if at not in recorded_at and not recorded_at.intersection(later) else at
        index.setdefault(source, []).append(i)

    online = [None] * len(slots)
    windows = [None] * len(slots)
    linux = [None] * len(slots)
    macos = [None] * len(slots)
    playing = [None] * len(slots)
    custom = [None] * len(slots)
    # A single five-minute point where playing dropped to zero while the board still counted
    # launchers online on both sides is a collection gap, not real activity. Leave its playing
    # counts empty (the line bridges across it) and mark the time with a placeholder.
    all_snapshots = conn.execute(
        "SELECT at, online, playing FROM snapshot ORDER BY at").fetchall()
    play_gaps = set()
    for i in range(1, len(all_snapshots) - 1):
        before, row, after = all_snapshots[i - 1], all_snapshots[i], all_snapshots[i + 1]
        if (row["playing"] == 0 and row["online"] > 0
                and before["playing"] > 0 and after["playing"] > 0):
            play_gaps.add(row["at"])
    gap_slots = set()
    for at in play_gaps:
        gap_slots.update(index.get(at, ()))
    for row in conn.execute(
            "SELECT at, online, playing, windows, linux, macos, custom FROM snapshot WHERE at >= ? AND at <= ?",
            (start - OLD_STEP, end)):
        for i in index.get(row["at"], ()):
            online[i] = row["online"]
            windows[i] = row["windows"]
            linux[i] = row["linux"]
            macos[i] = row["macos"]
            if row["at"] not in play_gaps:
                playing[i] = row["playing"]
                custom[i] = row["custom"]

    versions: dict[str, list[int | None]] = {}
    counted = set()  # versions are recorded since 3.0.3, so older slots stay null
    for row in conn.execute(
            "SELECT at, version, online FROM version_snapshot WHERE at >= ? AND at <= ?", (start - OLD_STEP, end)):
        for i in index.get(row["at"], ()):
            counted.add(i)
            versions.setdefault(row["version"], [None] * len(slots))[i] = row["online"]
    for values in versions.values():
        for i in counted:
            values[i] = values[i] or 0

    known = {row["id"]: row for row in conn.execute("SELECT id, name, gpu, custom FROM port")}
    big_custom = {row["id"] for row in named_custom(conn)}
    shipped = {port["id"] for port in catalogue()}
    shown = shipped | big_custom

    series: dict[str, list[int | None]] = {}
    for row in conn.execute(
            "SELECT at, port, playing FROM port_snapshot WHERE at >= ? AND at <= ?", (start - OLD_STEP, end)):
        if row["at"] in play_gaps:
            continue
        for i in index.get(row["at"], ()):
            series.setdefault(row["port"], [None] * len(slots))[i] = row["playing"]

    # A port with nobody in it is a zero, not a gap — but only in the slots the board actually
    # recorded. Missing slots stay null so the chart can show its own downtime.
    for port_id in known:
        if port_id in shown:
            series.setdefault(port_id, [None] * len(slots))
    series = {port_id: values for port_id, values in series.items() if port_id in shown}
    for values in series.values():
        for i, value in enumerate(values):
            if value is None and online[i] is not None and i not in gap_slots:
                values[i] = 0

    placeholders = [{
        "at": slots[i],
        "label": "No play counts",
        "text": "The board did not record who was in a port at this time.",
    } for i in sorted(gap_slots) if 0 <= i < len(slots)]

    ports = []
    for port_id, values in series.items():
        meta = known.get(port_id)
        recorded = [values[i] for i in range(len(slots))
                    if online[i] is not None and i not in gap_slots]
        up = sum(1 for v in recorded if v and v > 0)
        ports.append({
            "id": port_id,
            "name": SHIPPED_DISPLAY.get(port_id) or (meta["name"] if meta else port_id),
            "gpu": meta["gpu"] if meta else "",
            "custom": bool(meta["custom"]) and port_id not in SHIPPED_IDS if meta else False,
            "playing": values,
            "uptime": round(up / len(recorded), 3) if recorded else None,
        })
    # the busiest ports first, so the small multiples read in order of interest
    ports.sort(key=lambda p: (-sum(v or 0 for v in p["playing"]), p["name"].lower()))

    return {
        "step": SNAPSHOT_STEP,
        "hours": hours_out,
        "from": start,
        "to": end,
        "at": slots,
        "online": online,
        "playing": playing,
        "windows": windows,
        "linux": linux,
        "macos": macos,
        "custom": custom,
        "placeholders": placeholders,
        "versions": [{"name": name, "online": values} for name, values in
                     sorted(versions.items(), key=lambda v: -sum(n or 0 for n in v[1]))],
        "ports": ports,
    }


# ---------------------------------------------------------------- the dashboard's own numbers

STATS_DAYS = 60
STATS_CACHE_SECONDS = 120
# Run lengths in minutes: the upper edge of each group. The last one has no upper edge.
RUN_GROUPS = ((5, "Under 5 min"), (15, "5 to 15 min"), (30, "15 to 30 min"), (60, "30 to 60 min"),
              (120, "1 to 2 h"), (None, "Over 2 h"))
RELEASES_URL = "https://api.github.com/repos/LuckyHead11/ViceLauncher/releases?per_page=100"
RELEASES_TTL = 300
_rel: dict[str, object] = {"at": 0.0, "checked": 0.0, "body": None}


def day_range(now: int, days: int) -> list[str]:
    return [day_of(now - back * 86400) for back in range(days - 1, -1, -1)]


def release_kind(name: str) -> str:
    """Which download a release file is, or nothing for checksums and the like."""
    low = name.lower()
    if low.endswith(".txt") or "sha256" in low:
        return ""
    for end, kind in ((".exe", "installer"), (".appimage", "appimage"), (".deb", "deb"),
                      (".rpm", "rpm"), (".tar.gz", "tar")):
        if low.endswith(end):
            return kind
    if low.endswith(".zip"):
        if "macos" in low:
            return "mac"
        return "portable" if "win" in low else "linux-zip"
    return ""


def releases() -> dict | None:
    """Every release with its download counts, read from GitHub here so a visitor never has to."""
    now = time.time()
    if _rel["body"] and now - float(_rel["at"]) < RELEASES_TTL:  # type: ignore[arg-type]
        return _rel["body"]  # type: ignore[return-value]
    if now - float(_rel["checked"]) < 120:  # type: ignore[arg-type]
        return _rel["body"]  # type: ignore[return-value]
    _rel["checked"] = now
    try:
        request = urllib.request.Request(RELEASES_URL, headers={
            "User-Agent": "viceboard", "Accept": "application/vnd.github+json"})
        with urllib.request.urlopen(request, timeout=4) as response:
            data = json.loads(response.read().decode("utf-8", "replace"))
        out = []
        for release in data:
            if release.get("draft") or release.get("prerelease"):
                continue
            files = []
            for asset in release.get("assets") or []:
                kind = release_kind(asset.get("name") or "")
                if kind:
                    files.append({"kind": kind, "name": asset["name"],
                                  "url": asset.get("browser_download_url") or "",
                                  "bytes": int(asset.get("size") or 0),
                                  "downloads": int(asset.get("download_count") or 0)})
            windows = sum(f["downloads"] for f in files if f["kind"] in ("installer", "portable"))
            mac = sum(f["downloads"] for f in files if f["kind"] == "mac")
            total = sum(f["downloads"] for f in files)
            out.append({"version": (release.get("tag_name") or "").lstrip("v"),
                        "at": release.get("published_at") or "",
                        "url": release.get("html_url") or "",
                        "downloads": total, "windows": windows, "linux": total - windows - mac, "mac": mac,
                        "files": files})
        if out:
            _rel["body"] = {"total": sum(r["downloads"] for r in out), "latest": out[0],
                            "list": [{k: v for k, v in r.items() if k != "files"} for r in out]}
            _rel["at"] = now
    except Exception as ex:  # noqa: BLE001 - the page then links to GitHub instead
        sys.stderr.write("releases: %r\n" % (ex,))
    return _rel["body"]  # type: ignore[return-value]


def named_custom(conn: sqlite3.Connection) -> list[sqlite3.Row]:
    """The approved custom runners that five or more people have run, most players first."""
    return [row for row in conn.execute(
        "SELECT p.id, p.name, p.gpu, count(DISTINCT ip.install_id) AS players"
        " FROM port p JOIN install_port ip ON ip.port = p.id"
        f" WHERE p.custom = 1 AND lower(p.name) NOT IN ({SHIPPED_NAME_MARKS})"
        " GROUP BY p.id HAVING players >= 5 ORDER BY players DESC", SHIPPED_NAME_ARGS)
        if row["id"] in APPROVED_CUSTOM]


def shown_ports(conn: sqlite3.Connection) -> dict[str, str]:
    """The ports the board may name, with that name. A private runner is never one of them."""
    names = {port["id"]: port.get("name") or port["id"] for port in catalogue()}
    for row in named_custom(conn):
        names.setdefault(row["id"], row["name"])
    return names


def week_grid(rows, now: int) -> list[float | None]:
    """The usual number of players in each hour of the week, Monday 00:00 UTC first.

    Callers pass one average per hour, so weeks with a point every quarter hour weigh the same."""
    sums, counts = [0.0] * 168, [0] * 168
    for row in rows:
        # The epoch began on a Thursday.
        slot = (row["at"] // 3600 + 72) % 168
        sums[slot] += row["n"] or 0
        counts[slot] += 1
    return [round(total / n, 1) if n else None for total, n in zip(sums, counts)]


def run_groups(conn: sqlite3.Connection, port: str | None = None) -> list[dict]:
    out, low = [], 0
    where, args = ("AND port = ?", [port]) if port else ("", [])
    for high, label in RUN_GROUPS:
        cut = "seconds >= ?" + (" AND seconds < ?" if high else "")
        edges = [low * 60] + ([high * 60] if high else [])
        n = conn.execute(f"SELECT count(*) FROM port_run WHERE {cut} {where}",
                         (*edges, *args)).fetchone()[0]
        out.append({"label": label, "runs": n})
        low = high or low
    return out


def stats(conn: sqlite3.Connection, now: int) -> dict:
    """What the dashboard draws over time: people, time played, versions, records and downloads."""
    days = day_range(now, STATS_DAYS)
    first = days[0]
    active = {row["day"]: row["n"] for row in conn.execute(
        "SELECT day, count(*) AS n FROM install_day WHERE day >= ? GROUP BY day", (first,))}
    new = {row["day"]: row["n"] for row in conn.execute(
        "SELECT strftime('%Y-%m-%d', created_at, 'unixepoch') AS day, count(*) AS n"
        " FROM install GROUP BY day")}
    runs = {row["day"]: row for row in conn.execute(
        "SELECT strftime('%Y-%m-%d', created_at, 'unixepoch') AS day, count(*) AS n,"
        " sum(seconds) AS s, count(DISTINCT install_id) AS people FROM port_run"
        " WHERE created_at >= ? GROUP BY day", (now - STATS_DAYS * 86400,))}
    rated = {row["day"]: row["n"] for row in conn.execute(
        "SELECT day, count(*) AS n FROM review WHERE day >= ? GROUP BY day", (first,))}
    began = min([day for day in (*active, *new, *runs) if day] or [days[-1]])
    run_began = min(runs) if runs else None
    daily = []
    for day in days:
        if day < began:
            continue
        run = runs.get(day)
        known = run_began is not None and day >= run_began
        daily.append({
            "day": day, "active": active.get(day, 0), "new": new.get(day, 0),
            "runs": (run["n"] if run else 0) if known else None,
            "hours": (round(run["s"] / 3600, 1) if run else 0) if known else None,
            "players": (run["people"] if run else 0) if known else None,
            "reviews": rated.get(day, 0)})

    def top(column: str) -> dict | None:
        row = conn.execute(
            f"SELECT at, {column} AS n FROM snapshot ORDER BY {column} DESC, at LIMIT 1").fetchone()
        return {"at": row["at"], "count": row["n"]} if row and row["n"] else None

    best_day = max(daily, key=lambda d: d["active"], default=None)
    best_hours = max((d for d in daily if d["hours"]), key=lambda d: d["hours"], default=None)
    week = now - 7 * 86400
    versions = [{"name": row["v"], "launchers": row["n"]} for row in conn.execute(
        "SELECT app_version AS v, count(*) AS n FROM install WHERE last_seen >= ?"
        " AND app_version <> '' GROUP BY v ORDER BY n DESC, v DESC LIMIT 12", (week,))]

    names = shown_ports(conn)
    spans: dict[str, dict] = {}
    for key, low, high in (("now", week, now + 1), ("before", week - 7 * 86400, week)):
        for row in conn.execute(
                "SELECT port, count(*) AS n, sum(seconds) AS s, count(DISTINCT install_id) AS people"
                " FROM port_run WHERE created_at >= ? AND created_at < ? GROUP BY port", (low, high)):
            if row["port"] in names:
                spans.setdefault(row["port"], {})[key] = {
                    "runs": row["n"], "hours": round(row["s"] / 3600, 1), "players": row["people"]}
    owned = {row["port"]: row["n"] for row in conn.execute(
        "SELECT port, count(*) AS n FROM install_port GROUP BY port")}
    back = {row["port"]: row["n"] for row in conn.execute(
        "SELECT port, count(*) AS n FROM (SELECT port, install_id FROM port_run"
        " GROUP BY port, install_id HAVING count(*) >= 3) GROUP BY port")}
    tried = {row["port"]: row["n"] for row in conn.execute(
        "SELECT port, count(DISTINCT install_id) AS n FROM port_run GROUP BY port")}
    empty = {"runs": 0, "hours": 0, "players": 0}
    ports = {}
    for port_id, name in names.items():
        span = spans.get(port_id, {})
        ports[port_id] = {
            "name": name, "players_ever": owned.get(port_id, 0),
            "week": span.get("now", empty), "week_before": span.get("before", empty),
            "stay": round(back.get(port_id, 0) * 100 / tried[port_id])
            if tried.get(port_id, 0) >= 10 else None}

    # Yesterday's line for each port, by the hour, for the small chart in the list.
    slots = [now - now % 3600 - back_h * 3600 for back_h in range(23, -1, -1)]
    lines: dict[str, list[int]] = {}
    recorded = {row["h"] for row in conn.execute(
        "SELECT DISTINCT at - at % 3600 AS h FROM snapshot WHERE at >= ? AND online > 0", (slots[0],))}
    for row in conn.execute(
            "SELECT port, at - at % 3600 AS h, max(playing) AS n FROM port_snapshot"
            " WHERE at >= ? GROUP BY port, h", (slots[0],)):
        if row["port"] in ports and row["h"] in slots:
            lines.setdefault(row["port"], [0] * 24)[slots.index(row["h"])] = row["n"]
    for port_id, line in lines.items():
        ports[port_id]["day"] = [n if slots[i] in recorded else None for i, n in enumerate(line)]

    return {
        "generated_at": now,
        "days": daily,
        "week": week_grid(conn.execute(
            "SELECT at, avg(playing) AS n FROM snapshot WHERE at >= ? AND online > 0 GROUP BY at / 3600",
            (now - 28 * 86400,)), now),
        "records": {
            "online": top("online"), "playing": top("playing"),
            "day": {"day": best_day["day"], "count": best_day["active"]} if best_day else None,
            "hours": {"day": best_hours["day"], "count": best_hours["hours"]} if best_hours else None,
            "longest_run": conn.execute("SELECT max(seconds) FROM port_run").fetchone()[0] or 0},
        "versions": versions,
        "lengths": run_groups(conn),
        "ports": ports,
        "releases": releases(),
    }


def port_detail(conn: sqlite3.Connection, port: str, now: int) -> dict:
    """Everything one port page draws. A port the board does not name has no page."""
    names = shown_ports(conn)
    if port not in names:
        raise Bad(404, "no such port")
    days = day_range(now, 30)
    runs = {row["day"]: row for row in conn.execute(
        "SELECT strftime('%Y-%m-%d', created_at, 'unixepoch') AS day, count(*) AS n,"
        " sum(seconds) AS s, count(DISTINCT install_id) AS people FROM port_run"
        " WHERE port = ? AND created_at >= ? GROUP BY day", (port, now - 30 * 86400))}
    began = conn.execute("SELECT min(created_at) FROM port_run").fetchone()[0]
    daily = []
    for day in days:
        if not began or day < day_of(began):
            continue
        run = runs.get(day)
        daily.append({"day": day, "runs": run["n"] if run else 0,
                      "hours": round(run["s"] / 3600, 1) if run else 0,
                      "players": run["people"] if run else 0})
    peak = conn.execute("SELECT at, playing AS n FROM port_snapshot WHERE port = ?"
                        " ORDER BY playing DESC, at LIMIT 1", (port,)).fetchone()
    lengths = [row[0] for row in conn.execute(
        "SELECT seconds FROM port_run WHERE port = ? ORDER BY seconds", (port,))]

    rows = conn.execute("SELECT verdict, fps, gpu, os, build, created_at FROM review"
                        " WHERE port = ?", (port,)).fetchall()

    def grouped(key) -> list[dict]:
        found: dict[str, dict] = {}
        for row in rows:
            name = key(row)
            if not name:
                continue
            item = found.setdefault(name, {"name": name, "reviews": 0, "rated": 0, "sum": 0,
                                           "fps": [], "last": 0})
            item["reviews"] += 1
            if row["created_at"] >= now - VERDICT_WINDOW:
                item["rated"] += 1
                item["sum"] += row["verdict"]
            item["last"] = max(item["last"], row["created_at"])
            if row["fps"] and row["fps"] > 1:
                item["fps"].append(row["fps"])
        return [{"name": i["name"], "reviews": i["reviews"], "rated": i["rated"],
                 "verdict": round(i["sum"] / i["rated"], 1) if i["rated"] else None,
                 "fps": round(_mean(i["fps"]), 1) if i["fps"] else None, "last": i["last"]}
                for i in found.values()]

    verdict = {str(score): 0 for score in range(1, 6)}
    for row in rows:
        if row["created_at"] >= now - VERDICT_WINDOW:
            verdict[str(row["verdict"])] = verdict.get(str(row["verdict"]), 0) + 1
    # A slot the board recorded without this port in it is a zero.
    grid = week_grid(conn.execute(
        "SELECT s.at AS at, avg(coalesce(p.playing, 0)) AS n FROM snapshot s"
        " LEFT JOIN port_snapshot p ON p.at = s.at AND p.port = ?"
        " WHERE s.at >= ? AND s.online > 0 GROUP BY s.at / 3600", (port, now - 28 * 86400)), now)
    return {
        "id": port, "name": names[port], "generated_at": now,
        "days": daily, "week": grid, "lengths": run_groups(conn, port),
        "median_minutes": round(lengths[len(lengths) // 2] / 60, 1) if lengths else None,
        "longest_minutes": round(lengths[-1] / 60, 1) if lengths else None,
        "peak": {"at": peak["at"], "count": peak["n"]} if peak else None,
        "players_ever": conn.execute(
            "SELECT count(*) FROM install_port WHERE port = ?", (port,)).fetchone()[0],
        "verdict": verdict,
        "cards": sorted(grouped(lambda r: r["gpu"]), key=lambda i: (-i["reviews"], i["name"]))[:20],
        "systems": grouped(lambda r: r["os"]),
        "builds": sorted(grouped(lambda r: (r["build"] or "")[:40]), key=lambda i: -i["last"])[:10],
    }


def all_reviews(conn: sqlite3.Connection, limit: int) -> dict:
    """Every review of a named port, newest first, for the page that searches them."""
    names = shown_ports(conn)
    limit = max(1, min(limit, 1500))
    out = [item for item in recent_reviews(conn, limit) if item["port"] in names]
    for item in out:
        item["name"] = names[item["port"]]
    return {"reviews": out, "total": conn.execute("SELECT count(*) FROM review").fetchone()[0]}


# ---------------------------------------------------------------- sessions

# One installation cannot fill the table: the oldest of its own reports go first.
SESSION_KEEP_PER_INSTALL = 200
SESSION_DAYS = 400
# Everybody's screenshots together. Install ids are free to invent, so a limit per install does
# not protect the disk.
SESSION_SHOT_BYTES = 2 * 1024 ** 3


def _session_key(install: str, port: str, client_id: str) -> str:
    return hashlib.sha256(f"{install}\n{port}\n{client_id}".encode()).hexdigest()[:20]


def _session_number(body: dict, name: str, low: float, high: float) -> float:
    value = body.get(name)
    if not isinstance(value, (int, float)) or isinstance(value, bool):
        return 0.0
    return round(min(high, max(low, float(value))), 2)


def _session_int(body: dict, name: str, low: int, high: int) -> int:
    value = body.get(name)
    if not isinstance(value, (int, float)) or isinstance(value, bool):
        return 0
    return int(min(high, max(low, float(value))))


def _session_json(body: dict, name: str, limit: int) -> str:
    value = body.get(name)
    if not isinstance(value, list):
        return "[]"
    out = json.dumps(value[:limit], separators=(",", ":"))
    if len(out) > 200_000:
        raise Bad(413, f"{name} is too long")
    return out


def _decode_session_shot(raw) -> tuple[bytes, str]:
    """One base64 PNG or JPEG, under 3 MB decoded. Both are checked by their own magic bytes."""
    if not isinstance(raw, str) or not raw:
        raise Bad(400, "screenshot must be base64")
    if len(raw) > 4 * 1024 * 1024:
        raise Bad(413, "screenshot too large")
    try:
        still = base64.b64decode(raw, validate=True)
    except (binascii.Error, ValueError):
        raise Bad(400, "screenshot must be base64") from None
    if len(still) > 3 * 1024 * 1024:
        raise Bad(413, "screenshot too large")
    if still.startswith(b"\x89PNG\r\n\x1a\n"):
        return still, "image/png"
    if still.startswith(b"\xff\xd8\xff"):
        return still, "image/jpeg"
    raise Bad(400, "screenshot must be PNG or JPEG")


def share_session(conn: sqlite3.Connection, body: dict, now: int) -> dict:
    """Stores one session report, replacing the same session when it is shared again."""
    install = ident(body.get("install"), "install", minimum=6)
    known = conn.execute("SELECT 1 FROM install WHERE id = ?", (install,)).fetchone()
    if known is None:
        raise Bad(422, "this launcher has not checked in yet")

    port = ident(body.get("port"), "port", minimum=1)
    name = text(body.get("name"), 40, "name")
    if not conn.execute("SELECT 1 FROM port WHERE id = ?", (port,)).fetchone():
        raise Bad(422, "that port is not on the board yet")

    client_id = text(body.get("id"), 40, "id")
    sid = _session_key(install, port, client_id)

    os_name = text(body.get("os"), 12, "os").lower() or "windows"
    if os_name not in OSES:
        raise Bad(400, "os must be windows, linux or macos")
    whole = 1 if body.get("whole") else 0

    shot, shot_type = None, ""
    raw_shot = body.get("screenshot")
    if isinstance(raw_shot, str) and raw_shot:
        shot, shot_type = _decode_session_shot(raw_shot)

    # The gallery: the frames this player ticked in the share window. At most five; when the key
    # is present it replaces what the session carried before, so unticking everything clears it.
    gallery = body.get("screenshots")
    shots = None
    if isinstance(gallery, list):
        if len(gallery) > 5:
            raise Bad(400, "at most five screenshots")
        shots = []
        for item in gallery:
            if not isinstance(item, dict):
                raise Bad(400, "each screenshot must be an object with an image")
            shots.append((_session_number(item, "at", 0, 7 * 86400),
                          _decode_session_shot(item.get("image"))))
    elif shot is not None:
        shots = [(0.0, (shot, shot_type))]
    if shots:
        kept = conn.execute(
            "SELECT coalesce(sum(length(still)), 0) FROM session_shot WHERE sid <> ?", (sid,)).fetchone()[0]
        if kept + sum(len(still) for _, (still, _) in shots) > SESSION_SHOT_BYTES:
            raise Bad(507, "The board has no room for more screenshots. Share the report without them.")

    values = (
        sid, install, client_id, port, name,
        text(body.get("build"), 80, "build"),
        text(body.get("gpu"), 20, "gpu"),
        text(body.get("machine"), 160, "machine"),
        os_name,
        _session_int(body, "started", 0, now + 86400),
        _session_number(body, "seconds", 0, 7 * 86400),
        _session_number(body, "measured", 0, 7 * 86400),
        whole,
        _session_number(body, "avg", 0, 2000),
        _session_number(body, "median", 0, 2000),
        _session_number(body, "low5", 0, 2000),
        _session_number(body, "low1", 0, 2000),
        _session_int(body, "frames", 0, 100_000_000),
        _session_int(body, "peak_working_set", 0, 1 << 46),
        _session_number(body, "peak_ram", 0, 100),
        _session_number(body, "peak_vram", 0, 1024),
        _session_number(body, "avg_cpu", 0, 100),
        _session_json(body, "bands", 12),
        _session_json(body, "samples", 900),
        _session_json(body, "notes", 20),
        text(body.get("version"), 20, "version"),
        shot, shot_type, now,
    )
    conn.execute(
        "INSERT INTO session (sid, install_id, session_id, port, name, build, gpu, machine, os, started,"
        " seconds, measured, whole, avg, median, low5, low1, frames, peak_working_set, peak_ram, peak_vram,"
        " avg_cpu, bands, samples, notes, app_version, screenshot, shot_type, created_at)"
        " VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        " ON CONFLICT(sid) DO UPDATE SET build=excluded.build, gpu=excluded.gpu, machine=excluded.machine,"
        " os=excluded.os, started=excluded.started, seconds=excluded.seconds, measured=excluded.measured,"
        " whole=excluded.whole, avg=excluded.avg,"
        " median=excluded.median, low5=excluded.low5, low1=excluded.low1, frames=excluded.frames,"
        " peak_working_set=excluded.peak_working_set, peak_ram=excluded.peak_ram, peak_vram=excluded.peak_vram,"
        " avg_cpu=excluded.avg_cpu, bands=excluded.bands, samples=excluded.samples, notes=excluded.notes,"
        " app_version=excluded.app_version,"
        " screenshot=COALESCE(excluded.screenshot, session.screenshot),"
        " shot_type=COALESCE(NULLIF(excluded.shot_type,''), session.shot_type),"
        " created_at=excluded.created_at",
        values,
    )

    # Keep the table bounded per installation and drop the very old.
    conn.execute(
        "DELETE FROM session WHERE install_id = ? AND sid NOT IN"
        " (SELECT sid FROM session WHERE install_id = ? ORDER BY started DESC LIMIT ?)",
        (install, install, SESSION_KEEP_PER_INSTALL),
    )
    conn.execute("DELETE FROM session WHERE started < ?", (now - SESSION_DAYS * 86400,))
    if shots is not None:
        conn.execute("DELETE FROM session_shot WHERE sid = ?", (sid,))
        for index, (at, (still, kind)) in enumerate(shots):
            conn.execute("INSERT INTO session_shot (sid, idx, at, kind, still) VALUES (?,?,?,?,?)",
                         (sid, index, at, kind, still))
        # Keep the old single-screenshot column in step, so an older board page and a cleared
        # gallery agree. The first frame is stored twice; it is one small JPEG.
        first_still, first_kind = shots[0][1] if shots else (None, "")
        conn.execute("UPDATE session SET screenshot = ?, shot_type = ? WHERE sid = ?",
                     (first_still, first_kind, sid))
    # A screenshot must not outlive the session it belongs to.
    conn.execute("DELETE FROM session_shot WHERE sid NOT IN (SELECT sid FROM session)")
    conn.commit()
    return {"sid": sid, "url": "/api/session/" + sid}


def _session_port(port: str, names: dict[str, str]) -> dict:
    """Who a shared session belongs to. Private runners all go under one plain name."""
    name = names.get(port) or SHIPPED_DISPLAY.get(port)
    return {"port": port, "name": name} if name else {"port": "custom", "name": "Custom runner"}


def _session_row(row: sqlite3.Row, names: dict[str, str]) -> dict:
    return {
        "sid": row["sid"],
        **_session_port(row["port"], names),
        "build": row["build"],
        "gpu": row["gpu"],
        "machine": row["machine"],
        "os": row["os"],
        "started": row["started"],
        "seconds": row["seconds"],
        "measured": row["measured"],
        "whole": bool(row["whole"]),
        "avg": row["avg"],
        "median": row["median"],
        "low5": row["low5"],
        "low1": row["low1"],
        "frames": row["frames"],
        "peak_working_set": row["peak_working_set"],
        "peak_ram": row["peak_ram"],
        "peak_vram": row["peak_vram"],
        "avg_cpu": row["avg_cpu"],
        "version": row["app_version"],
        "has_shot": bool(row["screenshot"]) or ("shot_count" in row.keys() and row["shot_count"] > 0),
        "shot_count": int(row["shot_count"]) if "shot_count" in row.keys()
                      else (1 if row["screenshot"] else 0),
    }


def list_sessions(conn: sqlite3.Connection, port: str | None = None, limit: int = 60) -> dict:
    limit = min(200, max(1, limit))
    where = "WHERE port = ?" if port else ""
    args = (port, limit) if port else (limit,)
    rows = conn.execute(
        "SELECT *, (SELECT count(*) FROM session_shot ss WHERE ss.sid = session.sid) AS shot_count"
        " FROM session " + where + " ORDER BY started DESC LIMIT ?", args
    ).fetchall()
    names = shown_ports(conn)
    sessions = [_session_row(row, names) for row in rows]

    ports = []
    known = [*names, *SHIPPED_DISPLAY]
    for row in conn.execute(
        f"SELECT CASE WHEN port IN ({','.join('?' for _ in known)}) THEN port ELSE '' END AS pid, gpu, count(*) AS runs, sum(seconds) AS played,"
        " sum(CASE WHEN os = 'linux' THEN 1 ELSE 0 END) AS linux_runs,"
        " sum(CASE WHEN os = 'macos' THEN 1 ELSE 0 END) AS mac_runs,"
        " avg(avg) AS avg_fps, avg(low1) AS low1,"
        " max(peak_working_set) AS peak_mem, avg(peak_working_set) AS mean_mem,"
        " max(peak_ram) AS peak_ram, max(peak_vram) AS peak_vram, max(started) AS last_started"
        " FROM session GROUP BY pid ORDER BY last_started DESC", known
    ).fetchall():
        ports.append({
            **_session_port(row["pid"], names),
            "gpu": row["gpu"],
            "runs": row["runs"],
            "played": round(row["played"] or 0, 1),
            "systems": {"windows": row["runs"] - row["linux_runs"] - row["mac_runs"],
                        "linux": row["linux_runs"], "macos": row["mac_runs"]},
            "avg": round(row["avg_fps"] or 0, 1),
            "low1": round(row["low1"] or 0, 1),
            "peak_mem": int(row["peak_mem"] or 0),
            "mean_mem": int(row["mean_mem"] or 0),
            "peak_ram": round(row["peak_ram"] or 0, 1),
            "peak_vram": round(row["peak_vram"] or 0, 1),
            "last_started": row["last_started"],
        })
    total, played, linux_runs, mac_runs = conn.execute(
        "SELECT count(*), coalesce(sum(seconds), 0),"
        " coalesce(sum(CASE WHEN os = 'linux' THEN 1 ELSE 0 END), 0),"
        " coalesce(sum(CASE WHEN os = 'macos' THEN 1 ELSE 0 END), 0) FROM session " + where,
        (port,) if port else ()).fetchone()
    return {"sessions": sessions, "ports": ports, "total": total,
            "played": round(played or 0, 1),
            "systems": {"windows": total - linux_runs - mac_runs, "linux": linux_runs,
                        "macos": mac_runs}}


def session_detail(conn: sqlite3.Connection, sid: str) -> dict:
    sid = text(sid, 20, "session")
    row = conn.execute(
        "SELECT *, (SELECT count(*) FROM session_shot ss WHERE ss.sid = session.sid) AS shot_count"
        " FROM session WHERE sid = ?", (sid,)).fetchone()
    if row is None:
        raise Bad(404, "no such session")
    body = _session_row(row, shown_ports(conn))
    body["bands"] = json.loads(row["bands"] or "[]")
    body["samples"] = json.loads(row["samples"] or "[]")
    body["notes"] = json.loads(row["notes"] or "[]")
    shots = [
        {"url": f"/api/session/{sid}/shot/{item['idx']}", "at": item["at"]}
        for item in conn.execute(
            "SELECT idx, at FROM session_shot WHERE sid = ? ORDER BY idx", (sid,))
    ]
    if not shots and row["screenshot"] is not None:
        # A report shared before the gallery existed still has its one screenshot.
        shots = [{"url": f"/api/session/{sid}/shot", "at": None}]
    body["shots"] = shots
    body["shot_url"] = shots[0]["url"] if shots else None
    return body


def session_shot(conn: sqlite3.Connection, sid: str) -> tuple[bytes, str]:
    sid = text(sid, 20, "session")
    row = conn.execute(
        "SELECT still, kind FROM session_shot WHERE sid = ? ORDER BY idx LIMIT 1", (sid,)).fetchone()
    if row is not None:
        return bytes(row["still"]), row["kind"] or "image/png"
    row = conn.execute("SELECT screenshot, shot_type FROM session WHERE sid = ?", (sid,)).fetchone()
    if row is None or row["screenshot"] is None:
        raise Bad(404, "no screenshot for that session")
    return bytes(row["screenshot"]), row["shot_type"] or "image/png"


def session_shot_at(conn: sqlite3.Connection, sid: str, index: int) -> tuple[bytes, str]:
    sid = text(sid, 20, "session")
    row = conn.execute(
        "SELECT still, kind FROM session_shot WHERE sid = ? AND idx = ?", (sid, index)).fetchone()
    if row is None:
        raise Bad(404, "no screenshot at that position")
    return bytes(row["still"]), row["kind"] or "image/png"



def mod_answers(conn: sqlite3.Connection, body: dict, now: int) -> None:
    """What a player says about the mods that ran with a port."""
    install = ident(body.get("install"), "install")
    port = ident(body.get("port"), "port", minimum=1)
    if conn.execute("SELECT 1 FROM install WHERE id = ?", (install,)).fetchone() is None:
        raise Bad(422, "the board has not seen this launcher yet")
    if port not in {item["id"] for item in catalogue()}:
        raise Bad(422, "the board only carries ViceLauncher's own ports")
    answers = body.get("answers")
    if not isinstance(answers, list) or not 0 < len(answers) <= MAX_MODS:
        raise Bad(400, f"answers must be a list of 1 to {MAX_MODS}")
    build = text(body.get("build"), 60, "build")
    listed = {mod["id"] for mod in mod_list()}
    rows = []
    for answer in answers:
        if not isinstance(answer, dict) or not isinstance(answer.get("works"), bool):
            raise Bad(400, "each answer needs a mod and works")
        mod = ident(answer.get("mod"), "mod", 80, 1).lower()
        # A name that is not on the public list could be somebody's own file.
        if mod in listed:
            rows.append((install, port, mod, int(answer["works"]),
                         text(answer.get("version"), 60, "version"), build, now))
    if not rows:
        raise Bad(422, "the board does not list this mod")
    conn.executemany(
        "INSERT INTO mod_answer (install_id, port, mod, works, version, build, created_at)"
        " VALUES (?, ?, ?, ?, ?, ?, ?)"
        " ON CONFLICT(install_id, port, mod) DO UPDATE SET works = excluded.works,"
        " version = excluded.version, build = excluded.build, created_at = excluded.created_at", rows)
    conn.commit()


def mods(conn: sqlite3.Connection, now: int) -> dict:
    """The listed mods, by how many players run them and by what testers and players reported."""
    names = shown_ports(conn)
    since = now - MOD_DAYS * 86400
    players: dict[str, int] = {row["mod"]: row["n"] for row in conn.execute(
        "SELECT mod, count(DISTINCT install_id) AS n FROM install_mod WHERE last_seen >= ?"
        " GROUP BY mod", (since,))}
    by_port: dict[str, dict[str, int]] = {}
    for row in conn.execute("SELECT mod, port, count(*) AS n FROM install_mod WHERE last_seen >= ?"
                            " GROUP BY mod, port", (since,)):
        by_port.setdefault(row["mod"], {})[row["port"]] = row["n"]
    counted = conn.execute("SELECT count(DISTINCT install_id) FROM install_mod WHERE last_seen >= ?",
                           (since,)).fetchone()[0]
    said: dict[str, dict[str, tuple[int, int]]] = {}
    for row in conn.execute("SELECT mod, port, sum(works) AS yes, count(*) AS n FROM mod_answer"
                            " WHERE created_at >= ? GROUP BY mod, port",
                            (now - MOD_ANSWER_DAYS * 86400,)):
        said.setdefault(row["mod"], {})[row["port"]] = (row["yes"], row["n"])
    out = []
    for mod in mod_list():
        used = by_port.get(mod["id"], {})
        told = {port: got for port, got in said.get(mod["id"], {}).items() if port in names}
        builds = {b["id"]: {**b, "name": names.get(b["id"], b["name"]), "page": b["id"] in names,
                            "players": 0, "said_yes": 0, "said_n": 0} for b in mod["builds"]}
        for port in {*used, *told} & set(names):
            row = builds.setdefault(port, {"id": port, "name": names[port], "page": True,
                                           "yes": 0, "n": 0, "maker": False})
            row["players"] = used.get(port, 0)
            row["said_yes"], row["said_n"] = told.get(port, (0, 0))
        out.append({**mod, "players": players.get(mod["id"], 0),
                    "said_yes": sum(got[0] for got in told.values()),
                    "said_n": sum(got[1] for got in told.values()),
                    "builds": sorted(builds.values(), key=lambda b: (-b["players"], -b["n"], b["name"].lower()))})
    by = "players" if counted >= MOD_PLAYERS else "n"
    out.sort(key=lambda m: (-m[by], -m["n"], -m["stars"], m["name"].lower()))
    return {"generated_at": now, "days": MOD_DAYS, "players": counted, "by": by, "mods": out}

# ---------------------------------------------------------------- http

_cache_lock = threading.Lock()
_cache: dict[str, object] = {"at": 0, "body": None}
_hw_cache: dict[str, object] = {"at": 0, "body": None}
_answers: dict[str, tuple[float, dict]] = {}
_answer_locks: dict[str, threading.Lock] = {}


def cached(name: str, conn: sqlite3.Connection, make) -> dict:
    """One answer for everyone who asks within two minutes.

    An older one is still handed out at once while a single thread works out the next, but never one
    from before the newest five minute point.
    """
    with _cache_lock:
        lock = _answer_locks.setdefault(name, threading.Lock())
    held = _answers.get(name)
    age = time.time() - held[0] if held else None
    same = held and held[0] // SNAPSHOT_STEP == time.time() // SNAPSHOT_STEP
    if same and age < STATS_CACHE_SECONDS:
        return held[1]
    if same:
        if lock.acquire(blocking=False):
            def renew() -> None:
                try:
                    fresh = connect()
                    try:
                        _answers[name] = (time.time(), make(fresh))
                    finally:
                        fresh.close()
                except Exception as ex:  # noqa: BLE001 - the held answer stays in use
                    sys.stderr.write("%s: %r\n" % (name, ex))
                finally:
                    lock.release()
            threading.Thread(target=renew, daemon=True).start()
        return held[1]
    with lock:
        held = _answers.get(name)
        if held and held[0] // SNAPSHOT_STEP == time.time() // SNAPSHOT_STEP:
            return held[1]
        body = make(conn)
        _answers[name] = (time.time(), body)
        return body


class Handler(BaseHTTPRequestHandler):
    server_version = "viceboard"
    protocol_version = "HTTP/1.1"

    # No access log, and therefore no addresses on disk.
    def log_message(self, fmt, *args):
        return

    def log_error(self, fmt, *args):
        sys.stderr.write("%s %s\n" % (time.strftime("%Y-%m-%dT%H:%M:%SZ"), fmt % args))

    def origin(self) -> str | None:
        got = self.headers.get("Origin", "")
        if got == PAGES_ORIGIN or LOCAL_ORIGIN.match(got):
            return got
        return None

    def send(self, status: int, body: dict | None = None, extra: dict | None = None):
        payload = b"" if body is None else json.dumps(body, separators=(",", ":")).encode()
        # A month of history is a quarter of a megabyte; a browser takes it at a tenth of that.
        packed = len(payload) > 2048 and "gzip" in (self.headers.get("Accept-Encoding") or "")
        if packed:
            payload = gzip.compress(payload, 5)
        self.send_response(status)
        if packed:
            self.send_header("Content-Encoding", "gzip")
        if body is not None:
            self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        allowed = self.origin()
        if allowed:
            self.send_header("Access-Control-Allow-Origin", allowed)
        self.send_header("Vary", "Origin, Accept-Encoding")
        for key, value in (extra or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if payload:
            self.wfile.write(payload)

    def send_bytes(self, status: int, payload: bytes, content_type: str, extra: dict | None = None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "public, max-age=86400")
        self.send_header("X-Content-Type-Options", "nosniff")
        allowed = self.origin()
        if allowed:
            self.send_header("Access-Control-Allow-Origin", allowed)
            self.send_header("Vary", "Origin")
        for key, value in (extra or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if payload:
            self.wfile.write(payload)

    def body(self, limit: int | None = None) -> dict:
        length = int(self.headers.get("Content-Length") or 0)
        if length <= 0:
            return {}
        if length > (limit or MAX_BODY):
            raise Bad(413, "body too large")
        raw = self.rfile.read(length)
        try:
            got = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise Bad(400, "body must be JSON") from None
        if not isinstance(got, dict):
            raise Bad(400, "body must be a JSON object")
        return got

    def do_OPTIONS(self):
        self.send(204, None, {
            "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
            "Access-Control-Allow-Headers": "Content-Type",
            "Access-Control-Max-Age": "86400",
        })

    def do_GET(self):
        url = urlparse(self.path)
        try:
            with connect() as conn:
                if url.path == "/api/health":
                    return self.send(200, {"ok": True, "version": VERSION})
                if url.path == "/api/badge.json":
                    # shields.io's endpoint badge: one live number for the README.
                    since = int(time.time()) - ONLINE_WINDOW
                    online = conn.execute(
                        "SELECT count(*) FROM install WHERE last_seen >= ?", (since,)
                    ).fetchone()[0]
                    return self.send(200, {"schemaVersion": 1, "label": "launchers online",
                                           "message": str(online), "color": "7B5CFF"})
                if url.path == "/api/board":
                    return self.send(200, self.board_cached(conn))
                if url.path == "/api/stats":
                    return self.send(200, cached("stats", conn, lambda c: stats(c, int(time.time()))))
                if url.path == "/api/port":
                    port = ident((parse_qs(url.query).get("id") or [""])[0], "id", minimum=1)
                    return self.send(200, cached(
                        "port " + port, conn, lambda c: port_detail(c, port, int(time.time()))))
                if url.path == "/api/mods":
                    return self.send(200, cached("mods", conn, lambda c: mods(c, int(time.time()))))
                if url.path == "/api/reviews/all":
                    return self.send(200, cached("reviews", conn, lambda c: all_reviews(c, 1500)))
                if url.path == "/api/hardware":
                    return self.send(200, self.hardware_cached(conn))
                if url.path == "/api/views":
                    try:
                        days = int((parse_qs(url.query).get("days") or ["30"])[0])
                    except ValueError:
                        days = 30
                    return self.send(200, site_views(conn, int(time.time()), days))
                if url.path == "/api/history":
                    query = parse_qs(url.query)
                    raw_hours = (query.get("hours") or ["24"])[0]
                    full = (query.get("full") or [""])[0].lower() in ("1", "true", "yes", "full", "all") \
                        or raw_hours.lower() in ("full", "all")
                    try:
                        hours = int(raw_hours)
                    except ValueError:
                        hours = 24
                    # Only the full month is big enough to keep; a kept answer per length could fill the memory.
                    return self.send(200, cached(
                        "history", conn, lambda c: history(c, int(time.time()), hours, full=True))
                        if full else history(conn, int(time.time()), hours))
                if url.path == "/api/reviews":
                    port = ident((parse_qs(url.query).get("port") or [""])[0], "port", minimum=1)
                    return self.send(200, reviews(conn, port))
                if url.path == "/api/sessions":
                    query = parse_qs(url.query)
                    port = (query.get("port") or [None])[0]
                    if port:
                        port = ident(port, "port", minimum=1)
                    try:
                        limit = int((query.get("limit") or ["60"])[0])
                    except ValueError:
                        limit = 60
                    return self.send(200, list_sessions(conn, port, limit))
                if url.path.startswith("/api/session/"):
                    rest = url.path[len("/api/session/"):]
                    parts = rest.split("/")
                    if len(parts) == 3 and parts[1] == "shot":
                        try:
                            index = int(parts[2])
                        except ValueError:
                            raise Bad(404, "no such screenshot") from None
                        data, kind = session_shot_at(conn, parts[0], index)
                        return self.send_bytes(200, data, kind)
                    if rest.endswith("/shot"):
                        data, kind = session_shot(conn, rest[:-len("/shot")])
                        return self.send_bytes(200, data, kind)
                    return self.send(200, session_detail(conn, rest))
            self.send(404, {"error": "no such endpoint"})
        except Bad as bad:
            self.send(bad.status, {"error": bad.message, **bad.extra})
        except Exception as ex:  # a bug must not take the board down
            self.log_error("GET %s failed: %r", url.path, ex)
            self.send(500, {"error": "internal error"})

    def do_POST(self):
        url = urlparse(self.path)
        try:
            body = self.body(SESSION_BODY if url.path == "/api/session" else None)
            with connect() as conn:
                now = int(time.time())
                if url.path == "/api/heartbeat":
                    heartbeat(conn, body, now)
                    return self.send(204)
                if url.path == "/api/view":
                    add_view(conn, now)
                    return self.send(204)
                if url.path == "/api/review":
                    answer = review(conn, body, now)
                    return self.send(201, answer)
                if url.path == "/api/mods":
                    mod_answers(conn, body, now)
                    return self.send(204)
                if url.path == "/api/session":
                    answer = share_session(conn, body, now)
                    return self.send(201, answer)
            self.send(404, {"error": "no such endpoint"})
        except Bad as bad:
            self.send(bad.status, {"error": bad.message, **bad.extra})
        except Exception as ex:
            self.log_error("POST %s failed: %r", url.path, ex)
            self.send(500, {"error": "internal error"})

    def hardware_cached(self, conn: sqlite3.Connection) -> dict:
        now = int(time.time())
        with _cache_lock:
            if _hw_cache["body"] is not None and now - int(_hw_cache["at"]) < BOARD_CACHE_SECONDS:
                return _hw_cache["body"]  # type: ignore[return-value]
        body = hardware(conn)
        with _cache_lock:
            _hw_cache["at"] = now
            _hw_cache["body"] = body
        return body

    def board_cached(self, conn: sqlite3.Connection) -> dict:
        now = int(time.time())
        with _cache_lock:
            if _cache["body"] is not None and now - int(_cache["at"]) < BOARD_CACHE_SECONDS:
                return _cache["body"]  # type: ignore[return-value]
        body = board(conn, now)
        with _cache_lock:
            _cache["at"] = now
            _cache["body"] = body
        return body


def serve(db_path: str = DB_PATH, addr: str = ADDR, port: int = PORT) -> None:
    init_db(db_path)
    os.environ["VICEBOARD_DB"] = db_path
    server = ThreadingHTTPServer((addr, port), Handler)
    server.daemon_threads = True
    sys.stderr.write(f"viceboard {VERSION} on {addr}:{port}, database {db_path}\n")
    server.serve_forever()


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--snapshot":
        with connect() as _conn:
            made = snapshot(_conn, int(time.time()))
        sys.stderr.write("snapshot: " + ("written" if made else "already had this slot") + "\n")
    else:
        serve(*(sys.argv[1:] or []))
