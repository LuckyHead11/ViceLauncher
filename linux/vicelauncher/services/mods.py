"""Mods: PortWatch's catalogue, per-port compatibility, and install into a port's mods folder.

The catalogue (portwatch-vi.xyz/data/mods.json) lists every mod with the builds testers ran it on.
A mod's release is downloaded from its own repository; a zip is unpacked with a leading "mods/" or
one wrapper folder stripped, and a single dll/asi/luau is copied in. The files written are recorded
so Remove can take exactly those away.
"""

from __future__ import annotations

import datetime as _dt
import json
import os
import shutil
import tempfile
import time
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from typing import List, Optional, Tuple

from .. import resource
from . import fs_util, http, paths, transfer_eta

URL = "https://portwatch-vi.xyz/data/mods.json"
CACHE_SECONDS = 1800


@dataclass
class ModAnswer:
    build: str = ""
    name: str = ""
    yes: int = 0
    n: int = 0
    dev: bool = False

    @property
    def share(self) -> float:
        return self.yes / self.n if self.n else 0.0

    @property
    def works(self) -> bool:
        return self.n > 0 and self.share >= 0.75

    @property
    def broken(self) -> bool:
        return self.n > 0 and self.share <= 0.5

    @property
    def confirmed(self) -> bool:
        return self.n >= 3


@dataclass
class Mod:
    id: str = ""
    name: str = ""
    repo: str = ""
    category: str = ""
    summary: str = ""
    lead: str = ""
    image: str = ""
    licence: str = ""
    language: str = ""
    stars: int = 0
    release: str = ""
    listed: float = 0.0
    ports: List[ModAnswer] = field(default_factory=list)

    @property
    def blurb(self) -> str:
        return self.summary or self.lead

    @property
    def installable(self) -> bool:
        return self.category in ("menus", "fun", "hooks", "graphics", "fixes", "multiplayer", "other")

    def for_build(self, build: str) -> Optional[ModAnswer]:
        return next((p for p in self.ports if p.build.lower() == (build or "").lower()), None)


def _cache_path() -> str:
    return os.path.join(paths.local_root(), "cache", "mods.json")


def _listed(value) -> float:
    """The catalogue's ISO listedAt as a timestamp, for the Newest sort."""
    try:
        text = str(value or "").replace("Z", "+00:00")
        return _dt.datetime.fromisoformat(text).timestamp() if text else 0.0
    except ValueError:
        return 0.0


def _parse(text: str) -> List[Mod]:
    data = json.loads(text.lstrip("\ufeff"))
    mods = []
    for item in data.get("mods") or []:
        if not isinstance(item, dict) or item.get("hidden"):
            continue
        gh = item.get("gh") or {}
        release = (gh.get("release") or {}).get("tag") or ""
        if not release and item.get("releases"):
            first = (item["releases"] or [{}])[0]
            release = first.get("version") or ""
        works = []
        for work in item.get("works") or []:
            if not isinstance(work, dict) or not work.get("build"):
                continue
            works.append(ModAnswer(build=str(work.get("build")), name=str(work.get("name") or ""),
                                   yes=int(work.get("yes") or 0), n=int(work.get("n") or 0),
                                   dev=bool(work.get("dev"))))
        mods.append(Mod(
            id=str(item.get("id") or ""), name=str(item.get("name") or ""),
            repo=str(item.get("repo") or ""), category=str(item.get("category") or ""),
            summary=str(gh.get("description") or ""), lead=str(gh.get("lead") or ""),
            image=str(gh.get("image") or ""), licence=str(gh.get("licence") or ""),
            language=str(gh.get("language") or ""), stars=int(gh.get("stars") or 0),
            release=str(release), listed=_listed(item.get("listedAt")), ports=works))
    return [m for m in mods if m.id]


_memory = None
_memory_at = 0.0


def load(force: bool = False) -> Tuple[List[Mod], bool, str]:
    """(mods, offline, error). Live first, then the cache, then the copy shipped in the app."""
    global _memory, _memory_at
    if not force and _memory is not None and time.time() - _memory_at < CACHE_SECONDS:
        return _memory
    cache = _cache_path()
    fresh = os.path.isfile(cache) and time.time() - os.path.getmtime(cache) < CACHE_SECONDS
    if not force and fresh:
        try:
            mods = _parse(open(cache, encoding="utf-8").read())
            if mods:
                _memory = (mods, False, "")
                _memory_at = time.time()
                return _memory
        except (OSError, ValueError):
            pass
    try:
        text = http.get_text(URL, timeout=30)
        mods = _parse(text)
        if not mods:
            raise RuntimeError("the catalogue carried no mods")
        os.makedirs(os.path.dirname(cache), exist_ok=True)
        open(cache, "w", encoding="utf-8").write(text)
        _memory = (mods, False, "")
        _memory_at = time.time()
        return _memory
    except Exception as ex:  # noqa: BLE001 - any failure falls back to a saved copy
        for path in (cache, resource("Data", "mods-fallback.json")):
            try:
                mods = _parse(open(path, encoding="utf-8").read())
                if mods:
                    return mods, True, str(ex)
            except (OSError, ValueError):
                continue
        return [], True, str(ex)


# ---------------------------------------------------------------- rules & layout

_rules = None


def rules():
    """Data/mod-rules.json: per-mod install recipes derived from each mod's README/release."""
    global _rules
    if _rules is None:
        try:
            data = json.load(open(resource("Data", "mod-rules.json"), encoding="utf-8"))
            _rules = {str(k).lower(): v for k, v in (data.get("mods") or {}).items() if isinstance(v, dict)}
        except (OSError, ValueError):
            _rules = {}
    return _rules


def rule_for(mod_id) -> Optional[dict]:
    return rules().get(str(mod_id or "").lower())


_FAMILY_LABELS = {"larp": "larp / LarpCity", "dilih": "DILIH", "vodka": "Vodka", "whiskey": "Whiskey",
                  "minixs": "MiniXS", "shadder": "SHADDER", "victory": "VIctory", "darner": "Darner",
                  "pengvin": "PengVIn"}


def native_mods_dir() -> str:
    """PengVIn's native Linux mods folder, shared with its own launcher."""
    return os.path.join(paths.data_home(), "PengVIn", "mods")


def _native_mod_count(root: str) -> int:
    try:
        names = os.listdir(root)
    except OSError:
        return 0
    count = 0
    for name in names:
        if name.startswith("."):
            continue
        full = os.path.join(root, name)
        if name.lower().endswith(".so") and os.path.isfile(full):
            count += 1
        elif os.path.isdir(full) and os.path.isfile(os.path.join(full, "mod.toml")):
            count += 1
    return count


def family_label(family: str) -> str:
    return _FAMILY_LABELS.get(family, "this port")


def family_allowed(rule: Optional[dict], family: str) -> bool:
    fams = (rule or {}).get("families") or []
    return not fams or family in [str(f).lower() for f in fams]


def blocked_reason(rule: dict) -> str:
    if rule.get("note"):
        return str(rule["note"])
    return {"no-release": "No GitHub release file to download; see the repository.",
            "external": "This is a separate program or installer, not a mod for a port's mods folder."}.get(
                str(rule.get("kind")), "This mod has to be installed following its own instructions on GitHub.")


def _ci(base: str, *parts: str) -> Optional[str]:
    """Resolve a relative path case-insensitively (ports unpack Windows names on case-sensitive disks)."""
    cur = base
    for part in parts:
        if not os.path.isdir(cur):
            return None
        try:
            names = os.listdir(cur)
        except OSError:
            return None
        hit = next((n for n in names if n.lower() == part.lower()), None)
        if hit is None:
            return None
        cur = os.path.join(cur, hit)
    return cur if os.path.exists(cur) else None


@dataclass
class Layout:
    port_id: str
    family: str
    port_dir: str
    app_dir: str
    exe_dir: str
    mods_dir: str
    loader_dir: Optional[str]
    vise_dir: str
    dilih: bool = False

    @property
    def vise_plugins_dir(self) -> str:
        return os.path.join(self.vise_dir, "plugins")

    @property
    def vise_scripts_dir(self) -> str:
        return os.path.join(self.vise_dir, "scripts")

    @property
    def local_appdata(self) -> str:
        # The Windows game sees %LOCALAPPDATA% inside this port's Proton prefix.
        return os.path.join(self.port_dir, "compatdata", "pfx", "drive_c", "users", "steamuser", "AppData", "Local")

    @property
    def has_vise(self) -> bool:
        return os.path.isfile(os.path.join(self.vise_dir, "vise_core.dll"))

    @property
    def has_vicehook(self) -> bool:
        return os.path.isfile(os.path.join(self.mods_dir, "ViceHook.dll"))

    @property
    def has_kerosene(self) -> bool:
        return os.path.isfile(os.path.join(self.mods_dir, "Kerosene.asi"))

    def dir_for(self, dest: str) -> Optional[str]:
        dest = str(dest or "").lower()
        if dest == "mods":
            return self.mods_dir
        if dest == "exemods":
            return self.mods_dir if self.loader_dir is None else os.path.join(self.loader_dir, "mods")
        if dest == "loader":
            return self.loader_dir
        if dest == "plugins":
            return self.vise_plugins_dir
        if dest == "scripts":
            return self.vise_scripts_dir
        if dest == "vise":
            return self.vise_dir
        return None

    def legacy_mods_dirs(self) -> List[str]:
        return [os.path.join(self.app_dir, "bin", "mods"), os.path.join(self.app_dir, "mods"),
                os.path.join(self.app_dir, "game", "mods")]


def layout_for(settings, port_id: str) -> Layout:
    app = paths.app_dir(settings, port_id)
    port_dir = paths.port_dir(settings, port_id)
    local = os.path.join(port_dir, "compatdata", "pfx", "drive_c", "users", "steamuser", "AppData", "Local")
    pid = (port_id or "").lower()
    game = os.path.join(port_dir, "game")
    family = "unknown"
    exe_dir = app
    mods_dir = os.path.join(app, "mods")
    loader_dir: Optional[str] = None
    dilih = False

    if pid == "pengvin":
        # PengVIn has its own native .so mod loader and builds its mods from source.
        exe_dir, family, mods_dir = app, "pengvin", native_mods_dir()
    elif _ci(app, "bin", "larp.exe"):
        exe_dir = os.path.join(app, "bin")
        family = "dilih" if pid == "larp-dilih" or _ci(app, "dilih-stable.exe") else "larp"
        mods_dir = os.path.join(app, "mods")
        loader_dir = exe_dir
    elif _ci(app, "vodka.exe"):
        exe_dir, family, mods_dir, loader_dir = app, "vodka", os.path.join(app, "mods"), app
    elif _ci(app, "whiskey.exe"):
        exe_dir, family, mods_dir, loader_dir = app, "whiskey", os.path.join(app, "mods"), app
    elif _ci(app, "MiniXS.exe"):
        exe_dir, family, mods_dir = app, "minixs", os.path.join(local, "larp", "mods")
    elif os.path.isdir(os.path.join(app, "engine")) and any(
            n.lower().endswith(".exe") for n in os.listdir(os.path.join(app, "engine"))):
        exe_dir = os.path.join(app, "engine")
        family, mods_dir, loader_dir = "shadder", os.path.join(exe_dir, "mods"), exe_dir
    elif _ci(game, "darner.exe"):
        exe_dir, family, mods_dir = game, "darner", os.path.join(local, "darner", "mods")
    elif _victory_exe(port_dir, app):
        victory = _victory_exe(port_dir, app)
        exe_dir, family, mods_dir = os.path.dirname(victory), "victory", os.path.join(local, "victory", "mods")
    elif "darner" in pid:
        exe_dir = game if os.path.isdir(game) else app
        family, mods_dir = "darner", os.path.join(local, "darner", "mods")
    elif any(k in pid for k in ("victory", "foxhound", "dexnom", "oceandrive", "revictory")):
        exe_dir = game if os.path.isdir(game) else app
        family, mods_dir = "victory", os.path.join(local, "victory", "mods")
    elif pid.startswith("minixs"):
        exe_dir, family, mods_dir = app, "minixs", os.path.join(local, "larp", "mods")
    elif _ci(app, "larp.exe"):
        exe_dir, family, mods_dir, loader_dir = app, "larp", os.path.join(app, "mods"), app
    elif pid == "cnf" or pid.startswith("cnf") or "gimzzy" in pid or "larp" in pid or pid in ("bandaid",) or "justcity" in pid:
        exe_dir = os.path.join(app, "bin") if os.path.isdir(os.path.join(app, "bin")) else app
        family = "dilih" if pid == "larp-dilih" else "larp"
        mods_dir = os.path.join(app, "mods")
        loader_dir = exe_dir if family == "larp" else None
    else:
        exe_dir = os.path.join(app, "bin") if os.path.isdir(os.path.join(app, "bin")) else app
        mods_dir = os.path.join(app, "mods")

    dilih = family == "dilih"
    vise_dir = exe_dir
    if dilih:
        dv = _ci(app, "bin", "vise")
        if dv and os.path.isdir(dv):
            vise_dir = dv
    return Layout(port_id=port_id, family=family, port_dir=port_dir, app_dir=app, exe_dir=exe_dir,
                  mods_dir=mods_dir, loader_dir=loader_dir, vise_dir=vise_dir, dilih=dilih)


def _victory_exe(port_dir: str, app: str) -> Optional[str]:
    cands = [os.path.join(app, "target", "foxhound-windows-x64", "Foxhound.exe"),
             os.path.join(port_dir, "runtime", "victory-play.exe"),
             os.path.join(port_dir, "runtime", "victory.exe"),
             os.path.join(port_dir, "game", "victory.exe"),
             os.path.join(port_dir, "game", "Foxhound.exe"),
             os.path.join(port_dir, "game", "OceanDrive.exe"),
             os.path.join(port_dir, "game", "revictory.exe"),
             os.path.join(app, "victory.exe"), os.path.join(app, "revictory.exe"),
             os.path.join(app, "Foxhound.exe"), os.path.join(app, "OceanDrive.exe")]
    for c in cands:
        if os.path.isfile(c):
            return c
    for base, name in ((app, "target"), (port_dir, "runtime"), (port_dir, "game")):
        hit = _ci(base, name)
        if hit and name == "runtime":
            for exe in ("victory-play.exe", "victory.exe", "revictory.exe"):
                h = _ci(hit, exe)
                if h and os.path.isfile(h):
                    return h
    return None


# ---------------------------------------------------------------- installed

def _manifest() -> str:
    return os.path.join(paths.local_root(), "mods", "installed.json")


_installed = None
_installed_at = 0.0


def installed() -> List[dict]:
    """The manifest is read once per change: every card asks for it, per port."""
    global _installed, _installed_at
    path = _manifest()
    try:
        stamp = os.path.getmtime(path)
    except OSError:
        _installed = []
        _installed_at = 0.0
        return _installed
    if _installed is not None and stamp == _installed_at:
        return _installed
    try:
        items = json.load(open(path, encoding="utf-8"))
        _installed = items if isinstance(items, list) else []
    except (OSError, ValueError):
        _installed = []
    _installed_at = stamp
    return _installed


def _save(items: List[dict]) -> None:
    path = _manifest()
    os.makedirs(os.path.dirname(path), exist_ok=True)
    # Written beside and moved over: a crash mid-write must not lose every installed record.
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(items, f, indent=2)
    os.replace(tmp, path)
    global _installed, _installed_at
    _installed = items
    try:
        _installed_at = os.path.getmtime(path)
    except OSError:
        _installed_at = 0.0


def count_for_port(port_id: str) -> int:
    if (port_id or "").lower() == "pengvin":
        return _native_mod_count(native_mods_dir())
    return sum(1 for m in installed() if str(m.get("port", "")).lower() == port_id.lower())


def is_installed(port_id: str, mod_id: str) -> bool:
    return any(str(m.get("port", "")).lower() == port_id.lower()
               and str(m.get("mod", "")).lower() == mod_id.lower() for m in installed())


def mods_dir(settings, port_id: str) -> str:
    return layout_for(settings, port_id).mods_dir


def _norm(rel: str) -> str:
    return str(rel or "").replace("\\", "/").strip("/")


def _key(dest: str, rel: str) -> str:
    return str(dest).lower() + "|" + _norm(rel).lower()


def _combine(first: Optional[str], second: str) -> str:
    a, b = _norm(first or ""), _norm(second)
    if not a:
        return b
    if not b:
        return a
    return a + "/" + b


def _keys_of(entry: dict):
    fm = entry.get("file_map") or {}
    if int(entry.get("layout") or 1) >= 2 and isinstance(fm, dict):
        for dest, rels in fm.items():
            for rel in rels or []:
                yield _key(dest, rel)
    else:
        for rel in entry.get("files") or []:
            yield _key("mods", rel)


def _remove_empty(full: str, stop_at: str) -> None:
    try:
        root = os.path.abspath(stop_at).rstrip("/\\")
        cur = os.path.dirname(os.path.abspath(full))
        while cur and len(cur) > len(root) and os.path.abspath(cur).lower().startswith(root.lower()):
            if os.path.isdir(cur) and not os.listdir(cur):
                os.rmdir(cur)
                cur = os.path.dirname(cur)
            else:
                break
    except OSError:
        pass


def _delete_entry(settings, layout: Layout, entry: dict, keep) -> None:
    if int(entry.get("layout") or 1) >= 2 and isinstance(entry.get("file_map"), dict):
        for dest, rels in entry["file_map"].items():
            base = layout.dir_for(dest)
            if not base:
                continue
            for rel in rels or []:
                if _key(dest, rel) in keep:
                    continue
                full = os.path.join(base, _norm(rel).replace("/", os.sep))
                try:
                    if os.path.isfile(full):
                        os.remove(full)
                        _remove_empty(full, base)
                except OSError:
                    pass
        return
    # Legacy entries were written relative to whichever mods folder the old launcher guessed.
    for base in layout.legacy_mods_dirs():
        for rel in entry.get("files") or []:
            r = _norm(rel)
            if base.rstrip("/\\").lower() == layout.mods_dir.rstrip("/\\").lower() and _key("mods", r) in keep:
                continue
            full = os.path.join(base, r.replace("/", os.sep))
            try:
                if os.path.isfile(full):
                    os.remove(full)
                    _remove_empty(full, base)
            except OSError:
                pass


def verify(settings, port_id: str, entry: dict) -> Tuple[bool, str]:
    """Whether an installed entry's files are still on disk where this port loads them."""
    layout = layout_for(settings, port_id)
    rule = rule_for(entry.get("mod", ""))
    if int(entry.get("layout") or 1) < 2:
        if rule and (rule.get("kind") in ("kerosene", "vise-bundle", "vise") or rule.get("requires")
                     or rule.get("copy") or rule.get("variants")):
            return False, "installed by an older version with the wrong layout — reinstall it"
        if layout.family in ("victory", "darner", "minixs"):
            return False, "installed by an older version into the wrong folder — reinstall it"
        missing = sum(1 for f in (entry.get("files") or [])
                      if not any(os.path.isfile(os.path.join(d, _norm(f).replace("/", os.sep)))
                                 for d in layout.legacy_mods_dirs()))
        return (True, "") if missing == 0 else (False, f"{missing} file(s) missing")
    gone = []
    for dest, rels in (entry.get("file_map") or {}).items():
        base = layout.dir_for(dest)
        if not base:
            gone.extend(rels or [])
            continue
        for rel in rels or []:
            if not os.path.isfile(os.path.join(base, _norm(rel).replace("/", os.sep))):
                gone.append(f"{dest}:{rel}")
    if not gone:
        return True, ""
    return False, f"{len(gone)} file(s) missing ({', '.join(gone[:2])})"


# ---------------------------------------------------------------- glob / plans

def _glob_match(pattern: str, text: str) -> bool:
    import re as _re
    out = ["^"]
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if c == "*":
            if i + 1 < len(pattern) and pattern[i + 1] == "*":
                out.append(".*")
                i += 1
            else:
                out.append("[^/]*")
        elif c == "?":
            out.append("[^/]")
        else:
            out.append(_re.escape(c))
        i += 1
    out.append("$")
    return _re.match("".join(out), text, _re.I | _re.S) is not None


def _files_under(root: str) -> List[str]:
    out = []
    for base, _dirs, files in os.walk(root):
        for name in files:
            out.append(os.path.join(base, name))
    return out


def _rel(root: str, full: str) -> str:
    return os.path.relpath(full, root).replace(os.sep, "/")


def _extract(zip_path: str, temp: str) -> str:
    x = os.path.join(temp, "x")
    if os.path.isdir(x):
        shutil.rmtree(x, ignore_errors=True)
    os.makedirs(x, exist_ok=True)
    fs_util.extract_zip(zip_path, x)
    entries = [os.path.join(x, n) for n in os.listdir(x)]
    if len(entries) == 1 and os.path.isdir(entries[0]):
        if os.path.basename(entries[0]).lower() not in ("mods", "bin", "plugins", "scripts"):
            return entries[0]
    return x


def _wildcard_base(pattern: str) -> str:
    star = min((pattern.find(c) for c in "*?" if c in pattern), default=-1)
    if star < 0:
        return ""
    slash = pattern.rfind("/", 0, star)
    return "" if slash < 0 else pattern[:slash]


def _add_copy(root: str, entry: dict, plan: list) -> None:
    src = _norm(entry.get("src", ""))
    dest = str(entry.get("dest") or "mods")
    to = _norm(entry.get("to") or "")
    files = [os.path.join(b, n) for b, _d, ns in os.walk(root) for n in ns]
    rels = [(f, _rel(root, f)) for f in files]
    matched = [(f, r) for f, r in rels if _glob_match(src, r)]
    has_wild = "*" in src or "?" in src
    if not has_wild:
        if not matched:
            raise RuntimeError(f"The release file '{src}' is missing from the archive.")
        plan.append((matched[0][0], dest, to or os.path.basename(src)))
        return
    if not matched:
        raise RuntimeError(f"The release carries no files matching '{src}'.")
    base = _wildcard_base(src)
    for full, r in matched:
        rel = r[len(base) + 1:] if base and r.lower().startswith((base + "/").lower()) else r
        plan.append((full, dest, _combine(to, rel) if to else rel))


_JUNK_DIRS = {"source", "src", "tests", "test", "tools", "docs", "doc", "screenshots", "assets", "setup",
              "patches", ".github", ".git", "licenses", "licence", "license", "examples", "__pycache__",
              "sdk", "upstream"}


def _is_junk_file(name: str) -> bool:
    l = name.lower()
    if l.endswith((".md", ".pdb")):
        return True
    if l.endswith((".txt", ".cmd", ".bat", ".ps1", ".sh")):
        stem = os.path.splitext(l)[0]
        return stem.startswith(("readme", "license", "licence", "changelog", "notice", "credits", "third",
                                "contributing", "install", "uninstall", "build", "playtest", "testing",
                                "security", "support"))
    return l.startswith(("license", "licence", "notice", "readme", "changelog"))


def _auto_mods_plan(root: str, plan: list) -> None:
    mods = next((os.path.join(root, n) for n in os.listdir(root)
                 if n.lower() == "mods" and os.path.isdir(os.path.join(root, n))), None)
    if mods:
        for f in _files_under(mods):
            plan.append((f, "mods", _rel(mods, f)))
        return
    for name in os.listdir(root):
        entry = os.path.join(root, name)
        if os.path.isdir(entry):
            if name.lower() in _JUNK_DIRS:
                continue
            for f in _files_under(entry):
                plan.append((f, "mods", name + "/" + _rel(entry, f)))
        elif not _is_junk_file(name):
            plan.append((entry, "mods", name))


def _has_vise_shape(root: str) -> bool:
    return any(os.path.isdir(os.path.join(root, p)) for p in
               ("plugins", "scripts", os.path.join("bin", "plugins"), os.path.join("bin", "scripts")))


def _auto_vise_plan(root: str, plan: list) -> None:
    plugins = scripts = 0
    for prefix, dest in (("plugins", "plugins"), ("scripts", "scripts"),
                         (os.path.join("bin", "plugins"), "plugins"), (os.path.join("bin", "scripts"), "scripts")):
        d = os.path.join(root, prefix)
        if not os.path.isdir(d):
            continue
        for f in _files_under(d):
            plan.append((f, dest, _rel(d, f)))
            if dest == "plugins":
                plugins += 1
            else:
                scripts += 1
    mods = os.path.join(root, "mods")
    if os.path.isdir(mods):
        for f in _files_under(mods):
            plan.append((f, "vise", "mods/" + _rel(mods, f)))
    b = os.path.join(root, "bin")
    if os.path.isdir(b):
        for name in os.listdir(b):
            f = os.path.join(b, name)
            if os.path.isfile(f) and name.lower() == "vise.ini":
                plan.append((f, "vise", "vise.ini"))
    for name in os.listdir(root):
        f = os.path.join(root, name)
        if not os.path.isfile(f):
            continue
        l = name.lower()
        if l.endswith((".asi", ".dll")):
            plan.append((f, "plugins", name)); plugins += 1
        elif l.endswith(".luau"):
            plan.append((f, "scripts", name)); scripts += 1
        elif l.endswith(".ini") and plugins:
            plan.append((f, "plugins", name))
    if not plan or (plugins == 0 and scripts == 0):
        raise RuntimeError("This release does not contain VISE plugins or scripts in a known layout.")


def _vise_bundle_plan(root: str, plan: list) -> None:
    for f in _files_under(root):
        rel = _rel(root, f)
        lower = rel.lower()
        if lower.startswith("install-vise.") or lower in ("readme.md", "sha256sums.txt"):
            continue
        if "/.disabled/" in lower or lower.endswith("/readme.txt"):
            continue
        top = lower.split("/")[0]
        if top in ("xinput1_4.dll", "vise_core.dll", "vise.ini", "vicehook.dll", "vise-bundle.json",
                   "profiles", "plugins", "scripts", "mods"):
            plan.append((f, "vise", rel))


def _apply_variant(rule: dict, layout: Layout, plan: list, root: Optional[str] = None, direct: Optional[str] = None) -> None:
    variants = rule.get("variants") or {}
    v = variants.get(layout.family)
    if not v:
        names = ", ".join(family_label(f) for f in variants.keys())
        raise RuntimeError(f"This mod is built for {names} only; {family_label(layout.family)} is not one of them.")
    src = _norm(v.get("src", ""))
    full = direct or os.path.join(root or "", src.replace("/", os.sep))
    if not os.path.isfile(full):
        raise RuntimeError(f"The release file '{src}' is missing from the archive.")
    plan.append((full, str(v.get("dest") or "mods"), _norm(v.get("to") or "") or os.path.basename(src)))


def _build_zip_plan(rule: Optional[dict], kind: str, layout: Layout, root: str, plan: list) -> None:
    if kind == "kerosene":
        mods = os.path.join(root, "mods")
        if os.path.isdir(mods):
            for f in _files_under(mods):
                plan.append((f, "mods", _rel(mods, f)))
        if layout.loader_dir and layout.family not in ("minixs", "victory", "darner"):
            b = os.path.join(root, "bin")
            if os.path.isdir(b):
                for name in os.listdir(b):
                    f = os.path.join(b, name)
                    if os.path.isfile(f):
                        plan.append((f, "loader", name))
        return
    if kind == "vise-bundle":
        _vise_bundle_plan(root, plan)
        return
    if rule and rule.get("variants"):
        _apply_variant(rule, layout, plan, root)
        return
    if rule and rule.get("copy"):
        for c in rule["copy"]:
            _add_copy(root, c, plan)
        return
    if kind == "vise":
        _auto_vise_plan(root, plan)
        return
    if kind == "mods":
        _auto_mods_plan(root, plan)
        return
    if _has_vise_shape(root):
        _auto_vise_plan(root, plan)
        return
    _auto_mods_plan(root, plan)


# ---------------------------------------------------------------- releases / assets

def _rate_limit(ex) -> str:
    headers = ex.headers or {}
    reset = headers.get("X-RateLimit-Reset") or ""
    when = (" It resets at " + time.strftime("%H:%M", time.localtime(int(reset))) + "."
            if reset.isdigit() else "")
    retry = headers.get("Retry-After") or ""
    if not when and retry.isdigit():
        when = f" Try again in {max(1, int(retry) // 60)} min."
    return ("GitHub's hourly request limit is used up (60 requests an hour, shared by the whole "
            "connection)." + when + " Try again then.")


def _resolve_release(repo: str) -> Tuple[str, List[dict]]:
    if not repo:
        raise RuntimeError("This mod has no repository to download from.")
    req = urllib.request.Request(f"https://api.github.com/repos/{repo}/releases/latest",
                                 headers={"User-Agent": "ViceLauncher/2.4", "Accept": "application/vnd.github+json"})
    try:
        with urllib.request.urlopen(req, timeout=30) as res:
            data = json.loads(res.read().decode("utf-8"))
    except urllib.error.HTTPError as ex:
        headers = ex.headers or {}
        if ex.code == 429 or headers.get("X-RateLimit-Remaining") == "0":
            raise RuntimeError(_rate_limit(ex)) from ex
        if ex.code == 404:
            raise RuntimeError(f"{repo} has no published GitHub release.") from ex
        raise RuntimeError(f"GitHub returned {ex.code} for {repo}'s latest release.") from ex
    assets = [a for a in data.get("assets") or []
              if isinstance(a, dict) and a.get("name") and a.get("browser_download_url")]
    if not assets:
        raise RuntimeError("That release has no files to install.")
    return str(data.get("tag_name") or ""), assets


def _pick_asset(assets: List[dict], pattern: str, tag: str) -> dict:
    for a in assets:
        if _glob_match(pattern, str(a.get("name") or "")):
            return a
    names = ", ".join(str(a.get("name")) for a in assets[:12])
    raise RuntimeError(f"Release {tag} has no file matching '{pattern}'. Files: {names}")


def _pick_kerosene_asset(assets: List[dict], tag: str, family: str) -> dict:
    suffix = "-victory-darner.zip" if family in ("victory", "darner") else "-larp.zip"
    for a in assets:
        n = str(a.get("name") or "")
        if n.lower().endswith(suffix.lower()):
            return a
    raise RuntimeError(f"Release {tag} has no {suffix.lstrip('-')} file.")


def _pick_main_asset(mod: Mod, rule: Optional[dict], family: str, tag: str, assets: List[dict]) -> dict:
    if rule:
        amap = rule.get("assets") or {}
        if amap:
            pat = amap.get("victory" if family in ("victory", "darner") else "larp") or next(iter(amap.values()))
            return _pick_asset(assets, pat, tag)
        if rule.get("asset"):
            return _pick_asset(assets, str(rule["asset"]), tag)
        if rule.get("variants") and family not in rule["variants"]:
            _apply_variant(rule, Layout(mod.id, family, "", "", "", "", None, ""), [])
    zips = [a for a in assets if str(a["name"]).lower().endswith(".zip")]
    zips.sort(key=lambda a: (("mod" in str(a["name"]).lower()), int(a.get("size") or 0)), reverse=True)
    singles = [a for a in assets if str(a["name"]).lower().endswith((".dll", ".asi", ".luau"))]
    pick = (zips or singles or [None])[0]
    if pick is None:
        raise RuntimeError("That release has no zip, dll, asi or luau file.")
    return pick


def _report(progress, detail: str, percent: Optional[float] = None) -> None:
    if progress is not None:
        try:
            progress(detail, percent)
        except Exception:  # noqa: BLE001 - UI progress must not break an install
            pass


def _download(url: str, path: str, timeout: int = 240, progress=None, label: Optional[str] = None) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": "ViceLauncher/2.4"})
    with urllib.request.urlopen(req, timeout=timeout) as res, open(path, "wb") as out:
        total = int(res.headers.get("Content-Length") or 0)
        name = label or os.path.basename(path)
        read = 0
        last = 0.0
        started = time.monotonic()
        _report(progress, f"Downloading {name}…", None)
        while True:
            chunk = res.read(64 * 1024)
            if not chunk:
                break
            out.write(chunk)
            read += len(chunk)
            now = time.monotonic()
            if now - last >= 0.12:
                last = now
                pct = min(100.0, read * 100.0 / total) if total > 0 else None
                eta = transfer_eta.suffix(read, total, now - started) if total > 0 else ""
                detail = (f"{name} - {read / 1048576:.1f} of {total / 1048576:.1f} MB{eta}"
                          if total > 0 else f"{name} - {read / 1048576:.1f} MB")
                _report(progress, detail, pct)
        _report(progress, f"{name} — {read / 1048576:.1f} MB", 100.0 if total > 0 else None)


# ---------------------------------------------------------------- dependencies

def _ensure_darner_setting(layout: Layout) -> None:
    try:
        d = os.path.join(layout.local_appdata, "darner")
        os.makedirs(d, exist_ok=True)
        path = os.path.join(d, "darner-settings.txt")
        text = open(path, encoding="utf-8", errors="replace").read() if os.path.isfile(path) else ""
        if any(line.strip().upper() == "DARNER_MODS=1" for line in text.splitlines()):
            return
        sep = "\n" if text and not text.endswith("\n") else ""
        with open(path, "w", encoding="utf-8") as f:
            f.write(text + sep + "DARNER_MODS=1\n")
    except OSError:
        pass


def _ensure_vise(settings, port_id: str, layout: Layout, progress=None) -> None:
    _report(progress, "Finding the VISE loader release…")
    tag, assets = _resolve_release("letilav0/VISE")
    info = _pick_asset(assets, "VISE-Runner-Bundle-*-windows-x64.zip", tag)
    temp = tempfile.mkdtemp(prefix="vice-vise-")
    try:
        file = os.path.join(temp, info["name"])
        _download(info["browser_download_url"], file, progress=progress, label=str(info["name"]))
        _report(progress, "Extracting " + str(info["name"]) + "…")
        root = _extract(file, temp)
        plan: list = []
        _vise_bundle_plan(root, plan)
        if not plan:
            raise RuntimeError("The VISE bundle was empty.")
        os.makedirs(layout.vise_dir, exist_ok=True)
        items = installed()
        previous = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                         and str(m.get("mod", "")).lower() == "vise"), None)
        claimed = {k for m in items
                   if str(m.get("port", "")).lower() == port_id.lower() and m is not previous
                   and str(m.get("mod", "")).lower() != "vise" for k in _keys_of(m)}
        rels: List[str] = []
        keep = set()
        for full, dest, rel in plan:
            rel = _norm(rel)
            if dest != "vise":
                continue
            key = _key("vise", rel)
            target = os.path.join(layout.vise_dir, rel.replace("/", os.sep))
            if rel.lower() == "vise.ini" and os.path.isfile(target):
                keep.add(key)
                continue
            if key in claimed:
                continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy2(full, target)
            rels.append(rel)
            keep.add(key)
        if previous is not None:
            _delete_entry(settings, layout, previous, keep)
            items.remove(previous)
        items.append({"mod": "vise", "name": "VISE", "version": tag, "port": port_id,
                      "source": "letilav0/VISE", "files": ["vise:" + r for r in rels],
                      "installed": int(time.time()), "layout": 2, "file_map": {"vise": rels}})
        _save(items)
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def _ensure_vicehook(settings, port_id: str, layout: Layout, progress=None) -> None:
    _report(progress, "Finding the ViceHook release…")
    tag, assets = _resolve_release("ACDevkit/Kerosene")
    info = _pick_kerosene_asset(assets, tag, layout.family)
    temp = tempfile.mkdtemp(prefix="vice-hook-")
    try:
        file = os.path.join(temp, info["name"])
        _download(info["browser_download_url"], file, progress=progress, label=str(info["name"]))
        _report(progress, "Extracting " + str(info["name"]) + "…")
        root = _extract(file, temp)
        hook = os.path.join(root, "mods", "ViceHook.dll")
        if not os.path.isfile(hook):
            raise RuntimeError("The ViceHook download did not contain ViceHook.dll.")
        os.makedirs(layout.mods_dir, exist_ok=True)
        shutil.copy2(hook, os.path.join(layout.mods_dir, "ViceHook.dll"))
        if layout.loader_dir and layout.family not in ("minixs", "victory", "darner"):
            loader = os.path.join(root, "bin", "xinput1_4.dll")
            if os.path.isfile(loader):
                os.makedirs(layout.loader_dir, exist_ok=True)
                shutil.copy2(loader, os.path.join(layout.loader_dir, "xinput1_4.dll"))
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def _ensure_vicehook_loader(layout: Layout, progress=None) -> None:
    if not layout.loader_dir:
        return
    _report(progress, "Finding the ViceHook loader release…")
    tag, assets = _resolve_release("ACDevkit/Kerosene")
    info = _pick_kerosene_asset(assets, tag, layout.family)
    temp = tempfile.mkdtemp(prefix="vice-hook-l-")
    try:
        file = os.path.join(temp, info["name"])
        _download(info["browser_download_url"], file, progress=progress, label=str(info["name"]))
        _report(progress, "Extracting " + str(info["name"]) + "…")
        root = _extract(file, temp)
        loader = os.path.join(root, "bin", "xinput1_4.dll")
        if os.path.isfile(loader):
            os.makedirs(layout.loader_dir, exist_ok=True)
            shutil.copy2(loader, os.path.join(layout.loader_dir, "xinput1_4.dll"))
    finally:
        shutil.rmtree(temp, ignore_errors=True)


# ---------------------------------------------------------------- install / remove

def install(settings, mod: Mod, port_id: str, progress=None) -> Tuple[int, int, str, str, str]:
    """(files added, files skipped, folder, version, note). Raises with a readable reason."""
    _report(progress, "Preparing " + mod.name + "…")
    rule = rule_for(mod.id)
    if rule and rule.get("kind") in ("manual", "external", "no-release"):
        raise RuntimeError(blocked_reason(rule))
    layout = layout_for(settings, port_id)
    if layout.family == "pengvin":
        raise RuntimeError("PengVIn loads its own native Linux .so mods from " + layout.mods_dir
                           + " (the Mods page in PengVIn). Windows .dll/.asi mods do not work in PengVIn.")
    if rule and not family_allowed(rule, layout.family):
        names = ", ".join(family_label(f) for f in (rule.get("families") or []))
        raise RuntimeError(f"This mod is built for {names} only; {family_label(layout.family)} is not one of them.")

    notes: List[str] = []
    kind = str((rule or {}).get("kind") or "auto")
    requires = str((rule or {}).get("requires") or "")
    if (kind == "vise" or requires == "vise") and not layout.has_vise:
        _report(progress, "Installing the VISE mod loader…")
        _ensure_vise(settings, port_id, layout, progress)
        notes.append("VISE mod loader installed on this port")
    if requires == "vicehook" and not layout.has_vicehook:
        _report(progress, "Installing ViceHook…")
        _ensure_vicehook(settings, port_id, layout, progress)
        notes.append("ViceHook installed on this port")
    if (requires == "vicehook" and layout.loader_dir and layout.family != "minixs"
            and not os.path.isfile(os.path.join(layout.loader_dir, "xinput1_4.dll"))):
        _report(progress, "Installing the ViceHook loader…")
        _ensure_vicehook_loader(layout, progress)
    if requires == "kerosene" and not layout.has_kerosene:
        raise RuntimeError(
            "This is a Kerosene addon: install Kerosene on this port first (Mods > Kerosene), then add this.")
    if layout.family == "darner":
        _ensure_darner_setting(layout)

    _report(progress, f"Finding the latest release of {mod.name}…")
    tag, assets = _resolve_release(mod.repo)
    if kind == "kerosene":
        asset = _pick_kerosene_asset(assets, tag, layout.family)
    elif kind == "vise-bundle":
        asset = _pick_asset(assets, str((rule or {}).get("asset") or "VISE-Runner-Bundle-*-windows-x64.zip"), tag)
    else:
        asset = _pick_main_asset(mod, rule, layout.family, tag, assets)
    temp = tempfile.mkdtemp(prefix="vice-mod-")
    try:
        asset_name = str(asset["name"])
        file = os.path.join(temp, os.path.basename(asset_name))
        _report(progress, f"Downloading {asset_name}…")
        _download(str(asset["browser_download_url"]), file, progress=progress, label=asset_name)
        plan: list = []
        if file.lower().endswith(".zip"):
            _report(progress, f"Extracting {asset_name}…")
            root = _extract(file, temp)
            if kind == "auto" and not requires and not layout.has_vise and _has_vise_shape(root):
                _report(progress, "Installing the VISE mod loader…")
                _ensure_vise(settings, port_id, layout, progress)
                notes.append("VISE mod loader installed on this port")
            _build_zip_plan(rule, kind, layout, root, plan)
        else:
            name = os.path.basename(file)
            if kind == "vise":
                plan.append((file, "scripts" if name.lower().endswith(".luau") else "plugins", name))
            elif kind in ("mods", "auto"):
                plan.append((file, "mods", name))
            elif rule and rule.get("variants"):
                _apply_variant(rule, layout, plan, direct=file)
            else:
                raise RuntimeError("That release file is not a zip or a mod file.")
        for extra in (rule or {}).get("extraAssets") or []:
            einfo = _pick_asset(assets, str(extra.get("asset") or ""), tag)
            efile = os.path.join(temp, "extra-" + os.path.basename(str(einfo["name"])))
            _report(progress, f"Downloading {einfo['name']}…")
            _download(str(einfo["browser_download_url"]), efile, progress=progress, label=str(einfo["name"]))
            plan.append((efile, str(extra.get("dest") or "mods"), _norm(extra.get("to") or "") or os.path.basename(efile)))
        if not plan:
            raise RuntimeError("No installable files were found in that release for this port.")

        replace_ids = {mod.id.lower()} | {str(x).lower() for x in (rule or {}).get("replaces") or []}
        items = installed()
        previous = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                         and str(m.get("mod", "")).lower() == mod.id.lower()), None)
        replaced = [m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                    and m is not previous and str(m.get("mod", "")).lower() in replace_ids]
        claimed = {}
        for other in items:
            if str(other.get("port", "")).lower() != port_id.lower() or other is previous:
                continue
            if str(other.get("mod", "")).lower() in replace_ids:
                continue
            for key in _keys_of(other):
                claimed[key] = str(other.get("mod", ""))
        overwrite = bool((rule or {}).get("overwrite"))
        file_map: dict = {}
        copied: list = []
        skipped: list = []
        planned = len(plan)
        for index, (src, dest, rel) in enumerate(plan):
            if index == 0 or index % 8 == 0 or index == planned - 1:
                _report(progress, f"Copying files — {index + 1} of {planned}",
                        (index + 1) * 100.0 / planned if planned else 100.0)
            base = layout.dir_for(dest)
            if not base:
                raise RuntimeError(f"This port has no {dest} folder for {os.path.basename(_norm(rel))}.")
            rel = _norm(rel)
            if not rel or rel.startswith("..") or os.path.isabs(rel):
                raise RuntimeError("The release carries an unsafe file path: " + str(rel))
            key = _key(dest, rel)
            target = os.path.join(base, rel.replace("/", os.sep))
            if dest == "vise" and rel.lower() == "vise.ini" and os.path.isfile(target):
                skipped.append(rel)
                continue
            if key in claimed and not overwrite:
                skipped.append(f"{rel} (owned by {claimed[key]})")
                continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy2(src, target)
            file_map.setdefault(dest, [])
            if rel.lower() not in [r.lower() for r in file_map[dest]]:
                file_map[dest].append(rel)
            copied.append((dest, rel))
        if not copied:
            raise RuntimeError("Nothing was copied: " + ("; ".join(skipped[:4]) if skipped else "the release had no files for this port."))

        if kind == "kerosene":
            mod_files = file_map.get("mods") or []
            has_menu = any(f.lower().endswith(".asi") and "/" not in f for f in mod_files)
            has_hook = any(f.lower() == "vicehook.dll" for f in mod_files)
            if not has_menu or not has_hook:
                raise RuntimeError("The Kerosene package did not contain its menu and ViceHook.dll.")
            if layout.loader_dir and layout.family not in ("minixs", "victory", "darner"):
                loader_ok = any(d == "loader" and os.path.basename(r).lower() == "xinput1_4.dll" for d, r in copied) \
                    or os.path.isfile(os.path.join(layout.loader_dir, "xinput1_4.dll"))
                if not loader_ok:
                    raise RuntimeError("The Kerosene package did not contain its xinput1_4.dll loader.")

        keep = {_key(d, r) for d, r in copied}
        if previous is not None or replaced:
            _report(progress, "Removing old files…")
        if previous is not None:
            _delete_entry(settings, layout, previous, keep)
            items.remove(previous)
        for old in replaced:
            _delete_entry(settings, layout, old, keep)
            items.remove(old)
        flat = [dest + ":" + r for dest, rels in file_map.items() for r in rels]
        items.append({"mod": mod.id, "name": mod.name, "version": tag, "port": port_id,
                      "source": mod.repo, "files": flat, "installed": int(time.time()),
                      "layout": 2, "file_map": file_map})
        _save(items)
        note = " · ".join(notes)
        if (rule or {}).get("note"):
            note = str(rule["note"]) if not note else str(rule["note"]) + " · " + note
        _report(progress, "Done", 100.0)
        return len(copied), len(skipped), layout.mods_dir, tag, note
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def install_custom(settings, port_id: str, source: str, name: str, progress=None) -> Tuple[int, int, str, str]:
    _report(progress, "Preparing the mod file…")
    layout = layout_for(settings, port_id)
    if layout.family == "pengvin":
        raise RuntimeError("PengVIn loads its own native Linux .so mods from " + layout.mods_dir
                           + " (the Mods page in PengVIn). Windows .dll/.asi mods do not work in PengVIn.")
    folder = layout.mods_dir
    os.makedirs(folder, exist_ok=True)
    mod_id = "custom-" + os.path.splitext(os.path.basename(source))[0].lower()
    items = installed()
    previous = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                     and str(m.get("mod", "")).lower() == mod_id), None)
    claimed = {k for m in items if str(m.get("port", "")).lower() == port_id.lower()
               and m is not previous for k in _keys_of(m)}
    plan: list = []
    temp: Optional[str] = None
    try:
        if source.lower().endswith(".zip"):
            _report(progress, f"Extracting {os.path.basename(source)}…")
            temp = tempfile.mkdtemp(prefix="vice-mod-c-")
            root = _extract(source, temp)
            _auto_mods_plan(root, plan)
        else:
            plan.append((source, "mods", os.path.basename(source)))
        files: List[str] = []
        skipped: List[str] = []
        planned = len(plan)
        for index, (src, _dest, rel) in enumerate(plan):
            if index == 0 or index % 8 == 0 or index == planned - 1:
                _report(progress, f"Copying files — {index + 1} of {planned}",
                        (index + 1) * 100.0 / planned if planned else 100.0)
            rel = _norm(rel)
            if _key("mods", rel) in claimed:
                skipped.append(rel)
                continue
            target = os.path.join(folder, rel.replace("/", os.sep))
            os.makedirs(os.path.dirname(target), exist_ok=True)
            if os.path.abspath(src) != os.path.abspath(target):
                shutil.copy2(src, target)
            files.append(rel)
        if not files and not skipped:
            raise RuntimeError("No files found to add.")
        if previous is not None:
            _report(progress, "Removing old files…")
            _delete_entry(settings, layout, previous, {_key("mods", f) for f in files})
            items.remove(previous)
        items.append({"mod": mod_id, "name": name, "version": "custom", "port": port_id, "source": source,
                      "files": ["mods:" + f for f in files], "installed": int(time.time()), "layout": 2,
                      "file_map": {"mods": files}})
        _save(items)
        _report(progress, "Done", 100.0)
        return len(files), len(skipped), folder, "custom"
    finally:
        if temp:
            shutil.rmtree(temp, ignore_errors=True)


def remove(settings, port_id: str, mod_id: str, progress=None) -> int:
    _report(progress, "Finding the mod's files…")
    items = installed()
    entry = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                  and str(m.get("mod", "")).lower() == mod_id.lower()), None)
    if entry is None:
        return 0
    layout = layout_for(settings, port_id)
    targets: List[tuple] = []
    if int(entry.get("layout") or 1) >= 2 and isinstance(entry.get("file_map"), dict):
        for dest, rels in entry["file_map"].items():
            base = layout.dir_for(dest)
            if not base:
                continue
            for rel in rels or []:
                targets.append((os.path.join(base, _norm(rel).replace("/", os.sep)), base))
    else:
        for base in layout.legacy_mods_dirs():
            for rel in entry.get("files") or []:
                targets.append((os.path.join(base, _norm(rel).replace("/", os.sep)), base))
    total = len(targets)
    done = 0
    removed = 0
    last = 0.0
    _report(progress, f"Removing files — 0 of {total}", 0.0 if total else None)
    for full, base in targets:
        if os.path.isfile(full):
            try:
                os.remove(full)
                _remove_empty(full, base)
                removed += 1
            except OSError:
                pass
        done += 1
        now = time.monotonic()
        if done == total or now - last >= 0.09 or done % 32 == 0:
            last = now
            _report(progress, f"Removing files — {done} of {total}",
                    done * 100.0 / total if total else None)
    _save([m for m in items if m is not entry])
    _report(progress, f"Removed {removed} file(s)", 100.0)
    return removed


def park(settings, port_id: str) -> Optional[List[str]]:
    """Move the port's mods (and VISE plugin/script folders) aside for one run. None when nothing exists."""
    layout = layout_for(settings, port_id)
    dirs = [layout.mods_dir]
    if layout.has_vise:
        dirs.extend([layout.vise_plugins_dir, layout.vise_scripts_dir])
    parked: List[str] = []
    seen = set()
    for folder in dirs:
        low = os.path.abspath(folder).lower()
        if low in seen or not os.path.isdir(folder):
            continue
        seen.add(low)
        off = folder + ".off"
        try:
            if os.path.isdir(off):
                shutil.rmtree(off)
            os.rename(folder, off)
            parked.append(off)
        except OSError:
            pass
    return parked or None


def unpark(parked) -> None:
    """Put parked folders back after a run started with no mods."""
    if not parked:
        return
    for off in parked if isinstance(parked, (list, tuple)) else [parked]:
        folder = off[:-4] if str(off).endswith(".off") else None
        try:
            if folder and os.path.isdir(off) and not os.path.exists(folder):
                os.rename(off, folder)
        except OSError:
            pass


# ---------------------------------------------------------------- port updates

def _recorded_files(layout: Layout):
    for entry in installed():
        if str(entry.get("port", "")).lower() != layout.port_id.lower():
            continue
        if int(entry.get("layout") or 1) >= 2 and isinstance(entry.get("file_map"), dict):
            for dest, rels in entry["file_map"].items():
                base = layout.dir_for(dest)
                if base:
                    for rel in rels or []:
                        yield os.path.join(base, _norm(rel).replace("/", os.sep))
        else:
            for base in layout.legacy_mods_dirs():
                for rel in entry.get("files") or []:
                    yield os.path.join(base, _norm(rel).replace("/", os.sep))


def stash_port_files(settings, port_id: str) -> Optional[str]:
    """Keep loader/VISE files that live inside the port folder before an update re-extracts it."""
    layout = layout_for(settings, port_id)
    root = os.path.abspath(layout.port_dir).rstrip(os.sep) + os.sep
    stash = tempfile.mkdtemp(prefix="vice-mod-stash-")
    copied = 0
    try:
        for full in _recorded_files(layout):
            ap = os.path.abspath(full)
            if not ap.lower().startswith(root.lower()) or not os.path.isfile(ap):
                continue
            dest = os.path.join(stash, os.path.relpath(ap, root))
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            shutil.copy2(ap, dest)
            copied += 1
    except OSError:
        pass
    if not copied:
        shutil.rmtree(stash, ignore_errors=True)
        return None
    return stash


def restore_port_files(settings, port_id: str, stash: Optional[str]) -> None:
    if not stash:
        return
    try:
        layout = layout_for(settings, port_id)
        for full in _recorded_files(layout):
            if os.path.isfile(full):
                continue
            rel = os.path.relpath(os.path.abspath(full), os.path.abspath(layout.port_dir))
            if rel.startswith(".."):
                continue
            saved = os.path.join(stash, rel)
            if os.path.isfile(saved):
                os.makedirs(os.path.dirname(full), exist_ok=True)
                shutil.copy2(saved, full)
    except OSError:
        pass
    finally:
        shutil.rmtree(stash, ignore_errors=True)
