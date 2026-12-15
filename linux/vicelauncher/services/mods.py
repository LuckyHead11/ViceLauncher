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
import zipfile
from dataclasses import dataclass, field
from typing import List, Optional, Tuple

from .. import resource
from . import http, paths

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
    return sum(1 for m in installed() if str(m.get("port", "")).lower() == port_id.lower())


def is_installed(port_id: str, mod_id: str) -> bool:
    return any(str(m.get("port", "")).lower() == port_id.lower()
               and str(m.get("mod", "")).lower() == mod_id.lower() for m in installed())


def mods_dir(settings, port_id: str) -> str:
    app = paths.app_dir(settings, port_id)
    for folder in (os.path.join(app, "bin"), app, os.path.join(app, "game")):
        if not os.path.isdir(folder):
            continue
        try:
            names = [n.lower() for n in os.listdir(folder) if n.lower().endswith(".exe")]
        except OSError:
            names = []
        if any(n in ("larp.exe", "vodka.exe", "victory.exe", "dilih-stable.exe")
               or n.startswith("larp") or n.startswith("vise") for n in names):
            return os.path.join(folder, "mods")
    for folder in (os.path.join(app, "bin"), app, os.path.join(app, "game")):
        if os.path.isdir(os.path.join(folder, "mods")):
            return os.path.join(folder, "mods")
    return os.path.join(app, "mods")


# ---------------------------------------------------------------- download

def _asset(mod: Mod) -> Tuple[str, str, str]:
    if not mod.repo:
        raise RuntimeError("This mod has no repository to download from.")
    req = urllib.request.Request(
        f"https://api.github.com/repos/{mod.repo}/releases/latest",
        headers={"User-Agent": "ViceLauncher/2.4", "Accept": "application/vnd.github+json"})
    try:
        with urllib.request.urlopen(req, timeout=30) as res:
            data = json.loads(res.read().decode("utf-8"))
    except urllib.error.HTTPError as ex:
        headers = ex.headers or {}
        if ex.code == 429 or headers.get("X-RateLimit-Remaining") == "0":
            reset = headers.get("X-RateLimit-Reset") or ""
            when = (" It resets at " + time.strftime("%H:%M", time.localtime(int(reset))) + "."
                    if reset.isdigit() else "")
            retry = headers.get("Retry-After") or ""
            if not when and retry.isdigit():
                when = f" Try again in {max(1, int(retry) // 60)} min."
            raise RuntimeError(
                "GitHub's hourly request limit is used up (60 requests an hour, shared by the whole "
                "connection)." + when + " Try again then.") from ex
        raise RuntimeError(f"GitHub returned {ex.code} for {mod.repo}'s latest release.") from ex
    tag = data.get("tag_name") or ""
    assets = [a for a in data.get("assets") or []
              if isinstance(a, dict) and a.get("name") and a.get("browser_download_url")]
    zips = [a for a in assets if a["name"].lower().endswith(".zip")]
    zips.sort(key=lambda a: (("mod" in a["name"].lower()), int(a.get("size") or 0)), reverse=True)
    singles = [a for a in assets if a["name"].lower().endswith((".dll", ".asi", ".luau"))]
    pick = (zips or singles or [None])[0]
    if pick is None:
        raise RuntimeError("That release has no zip, dll, asi or luau file.")
    return pick["name"], pick["browser_download_url"], tag


def _delete_files(folder: str, rels) -> None:
    root = os.path.abspath(folder)
    for rel in rels or []:
        full = os.path.abspath(os.path.join(folder, rel))
        if not full.startswith(root):
            continue
        try:
            if os.path.isfile(full):
                os.remove(full)
        except OSError:
            pass


def _extract(zip_path: str, folder: str, claimed) -> Tuple[List[str], List[str]]:
    temp = tempfile.mkdtemp(prefix="vice-mod-")
    saved: List[str] = []
    skipped: List[str] = []
    try:
        with zipfile.ZipFile(zip_path) as z:
            z.extractall(temp)
        root = temp
        entries = [os.path.join(temp, n) for n in os.listdir(temp)]
        if len(entries) == 1 and os.path.isdir(entries[0]):
            root = entries[0]
            inner = [os.path.join(root, n) for n in os.listdir(root)]
            if len(inner) == 1 and os.path.isdir(inner[0]) and os.path.basename(inner[0]).lower() == "mods":
                root = inner[0]
        else:
            mods = next((e for e in entries if os.path.isdir(e) and os.path.basename(e).lower() == "mods"), None)
            if mods:
                root = mods
        for name in os.listdir(root):
            _copy_tree(os.path.join(root, name), folder, "", saved, skipped, claimed)
        return saved, skipped
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def _copy_tree(source: str, folder: str, prefix: str, saved: List[str],
               skipped: List[str], claimed) -> None:
    rel = os.path.join(prefix, os.path.basename(source))
    target = os.path.join(folder, rel)
    if os.path.isdir(source):
        for name in os.listdir(source):
            _copy_tree(os.path.join(source, name), folder, rel, saved, skipped, claimed)
        return
    if rel in claimed:
        skipped.append(rel)
        return
    os.makedirs(os.path.dirname(target), exist_ok=True)
    shutil.copy2(source, target)
    saved.append(rel)


def install(settings, mod: Mod, port_id: str) -> Tuple[int, int, str, str]:
    """(files added, files skipped because another mod owns them, folder, version)."""
    folder = mods_dir(settings, port_id)
    os.makedirs(folder, exist_ok=True)
    name, url, tag = _asset(mod)
    temp = tempfile.mkdtemp(prefix="vice-mod-")
    try:
        file = os.path.join(temp, name)
        http.download(url, file, timeout=180)
        items = installed()
        previous = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                         and str(m.get("mod", "")).lower() == mod.id.lower()), None)
        claimed = {rel for m in items if m is not previous for rel in (m.get("files") or [])}
        if name.lower().endswith(".zip"):
            files, skipped = _extract(file, folder, claimed)
        else:
            base = os.path.basename(file)
            if base in claimed:
                files, skipped = [], [base]
            else:
                shutil.copy2(file, os.path.join(folder, base))
                files, skipped = [base], []
        # A new version may not ship every file the old one did; those would otherwise be orphaned.
        if previous is not None:
            _delete_files(folder, [f for f in previous.get("files") or [] if f not in files])
            items.remove(previous)
        items.append({"mod": mod.id, "name": mod.name, "version": tag, "port": port_id,
                      "source": mod.repo, "files": files, "installed": int(time.time())})
        _save(items)
        return len(files), len(skipped), folder, tag
    finally:
        shutil.rmtree(temp, ignore_errors=True)


def install_custom(settings, port_id: str, source: str, name: str) -> Tuple[int, int, str, str]:
    folder = mods_dir(settings, port_id)
    os.makedirs(folder, exist_ok=True)
    mod_id = "custom-" + os.path.splitext(os.path.basename(source))[0].lower()
    items = installed()
    previous = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                     and str(m.get("mod", "")).lower() == mod_id), None)
    claimed = {rel for m in items if m is not previous for rel in (m.get("files") or [])}
    if source.lower().endswith(".zip"):
        files, skipped = _extract(source, folder, claimed)
    else:
        base = os.path.basename(source)
        if base in claimed:
            files, skipped = [], [base]
        else:
            target = os.path.join(folder, base)
            if os.path.abspath(source) != os.path.abspath(target):
                shutil.copy2(source, target)
            files, skipped = [base], []
    if previous is not None:
        _delete_files(folder, [f for f in previous.get("files") or [] if f not in files])
        items.remove(previous)
    items.append({"mod": mod_id, "name": name, "version": "custom", "port": port_id,
                  "source": source, "files": files, "installed": int(time.time())})
    _save(items)
    return len(files), len(skipped), folder, "custom"


def remove(settings, port_id: str, mod_id: str) -> int:
    items = installed()
    entry = next((m for m in items if str(m.get("port", "")).lower() == port_id.lower()
                  and str(m.get("mod", "")).lower() == mod_id.lower()), None)
    if entry is None:
        return 0
    folder = mods_dir(settings, port_id)
    before = sum(1 for rel in entry.get("files") or []
                 if os.path.isfile(os.path.join(folder, rel)))
    _delete_files(folder, entry.get("files") or [])
    _save([m for m in items if m is not entry])
    return before

def park(settings, port_id: str) -> Optional[str]:
    """Move the port's mods folder aside for one run. None when there is nothing to move."""
    folder = mods_dir(settings, port_id)
    if not os.path.isdir(folder):
        return None
    parked = folder + ".off"
    try:
        if os.path.isdir(parked):
            shutil.rmtree(parked)
        os.rename(folder, parked)
        return parked
    except OSError:
        return None


def unpark(parked: Optional[str]) -> None:
    """Put the folder back after a run started with no mods."""
    if not parked:
        return
    folder = parked[:-4]
    try:
        if os.path.isdir(parked) and not os.path.exists(folder):
            os.rename(parked, folder)
    except OSError:
        pass
