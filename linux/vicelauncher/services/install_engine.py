"""InstallEngine: links the game, fetches the port (release, git), and runs its build step."""

from __future__ import annotations

import glob as _glob
import hashlib
import json
import os
import re
import shlex
import shutil
import stat
import tempfile
import time
import urllib.parse
from dataclasses import dataclass
from typing import Callable, List, Optional

from ..model import Effort, PortState, Recipe, Settings, utc_iso
from . import fs_util, hardlinker, http, paths, proton, system_info, toolchain, transfer_eta
from .cancel import CancelToken
from .launcher import run, run_capture, tool_path
from .proton import binary_kind, to_wine_path

PHASES = ("NotInstalled", "Fetching", "Extracting", "Linking", "Building", "Ready", "Running", "Failed", "Cancelled")
KNOWN_GAME_EXES = ("game_scarlett_master.exe", "GTA6.exe", "Default.exe")
KNOWN_PORT_EXES = frozenset({"victory.exe", "victory-play.exe", "kelvaroq.exe", "kelvaroq-engine.exe"})


@dataclass
class InstallProgress:
    phase: str
    percent: Optional[float]
    detail: str


@dataclass
class ReleaseAsset:
    name: str
    url: str
    size: int
    tag: str
    digest: str = ""
    notes: str = ""
    html_url: str = ""


def verify_asset(file: str, asset: ReleaseAsset, log: Callable[[str], None]) -> None:
    """A downloaded release asset must match the digest GitHub published for it."""
    digest = (asset.digest or "").strip().lower()
    expected = digest[len("sha256:"):] if digest.startswith("sha256:") else ""
    if len(expected) == 64:
        if "sha256:" + fs_util.sha256_file(file) != digest:
            fs_util.delete_tree(file)
            raise RuntimeError(f"The downloaded {asset.name} does not match the SHA-256 GitHub published for it. "
                               "The file was deleted and nothing was installed.")
        log("SHA-256 matches the published digest.")
    else:
        log("GitHub published no digest for this asset; its size and source are checked instead.")


def megabytes(n: int) -> str:
    if n >= 1024 ** 3:
        return f"{n / 1024 ** 3:.1f} GB"
    return f"{n / 1024 ** 2:.1f} MB"


# VODKA's linux/setup.sh pins the same Microsoft Windows SDK cabinet and d3dcompiler_47.dll.
D3DCOMPILER_DLL_SHA256 = "3e56c1a0867aa04cbca948b3664fcac5d51275865cd044a45a3fd6ce636ee914"
D3DCOMPILER_CAB_URL = (
    "https://download.microsoft.com/download/38ab8f6d-3676-4860-ae84-3361308b9d7f/"
    "KIT_BUNDLE_WINDOWSSDK_MEDIACREATION/Installers/61d57a7a82309cd161a854a6f4619e52.cab")
D3DCOMPILER_CAB_SHA256 = "d951f1eefc051643ed28a0ba8bee804097bb9d6e7ee309d5c1be04f8272c0486"
D3DCOMPILER_CAB_MEMBER = "fil3585cb2ea5db13cc0838f8d06b5c9679"


def _d3dcompiler_target(app: str) -> str:
    try:
        for name in os.listdir(app):
            if name.lower() == "d3dcompiler_47.dll":
                return os.path.join(app, name)
    except OSError:
        pass
    return os.path.join(app, "d3dcompiler_47.dll")


def d3dcompiler_ready(app: str) -> bool:
    path = _d3dcompiler_target(app)
    return os.path.isfile(path) and fs_util.sha256_file(path) == D3DCOMPILER_DLL_SHA256


def ensure_linux_d3dcompiler(app: str, log: Callable[[str], None],
                             cancel: Optional[CancelToken] = None) -> None:
    """Install Microsoft's verified x64 d3dcompiler_47.dll beside the port exe for ray tracing."""
    if d3dcompiler_ready(app):
        return
    toolchain.ensure_setup_tools(["cabextract"], log, cancel)
    cabextract = toolchain.which("cabextract")
    if not cabextract:
        raise RuntimeError("cabextract is needed to unpack Microsoft's d3dcompiler_47.dll for VODKA's "
                           "ray tracing. Install it with your package manager (apt install cabextract, "
                           "dnf install -y cabextract, or pacman -S cabextract), then launch again.")
    temp = tempfile.mkdtemp(prefix="vl-d3dcompiler-")
    try:
        cab = os.path.join(temp, "sdk.cab")
        log("Downloading Microsoft's Windows SDK cabinet for the shader compiler…")
        http.download(D3DCOMPILER_CAB_URL, cab, 0, None, cancel, timeout=120)
        if fs_util.sha256_file(cab) != D3DCOMPILER_CAB_SHA256:
            raise RuntimeError("Microsoft's SDK cabinet did not match its pinned SHA-256. "
                               "Nothing was installed.")
        code = run([cabextract, "-q", "-L", "-F", D3DCOMPILER_CAB_MEMBER, "-d", temp, cab],
                   temp, None, log, cancel)
        member = os.path.join(temp, D3DCOMPILER_CAB_MEMBER)
        if code != 0 or not os.path.isfile(member):
            raise RuntimeError("cabextract could not unpack Microsoft's d3dcompiler_47.dll (exit "
                               f"{code}). Nothing was installed.")
        if fs_util.sha256_file(member) != D3DCOMPILER_DLL_SHA256:
            raise RuntimeError("The unpacked d3dcompiler_47.dll did not match its pinned SHA-256. "
                               "Nothing was installed.")
        target = _d3dcompiler_target(app)
        try:
            os.remove(target)
        except OSError:
            pass
        shutil.copy2(member, target)
        log("Installed Microsoft's verified d3dcompiler_47.dll beside the port executable.")
    finally:
        fs_util.delete_tree(temp)


def resolve_path(settings: Settings, pid: str, relative: str) -> Optional[str]:
    """A recipe path ("app\\x.exe") against the port's folder; None when the recipe leaves it empty."""
    if not relative or not relative.strip():
        return None
    port = paths.port_dir(settings, pid)
    replaced = paths.normalize_rel(relative.replace("{port}", port).replace("{app}", paths.app_dir(settings, pid)))
    return os.path.normpath(replaced if os.path.isabs(replaced) else os.path.join(port, replaced))


EXPECTED_GAME_EXE_BYTES = 120181760
MIN_GAME_EXE_BYTES = 50 << 20


def pe_is_64bit(path: str) -> Optional[bool]:
    """True for PE32+, False for PE32 (a 32-bit installer/shortcut), None when not a readable PE."""
    try:
        with open(path, "rb") as f:
            head = f.read(0x40)
            if len(head) < 0x40 or head[:2] != b"MZ":
                return None
            offset = int.from_bytes(head[0x3C:0x40], "little")
            if offset <= 0 or offset > (1 << 30):
                return None
            f.seek(offset)
            pe = f.read(26)
            if len(pe) < 26 or pe[:4] != b"PE\0\0":
                return None
            magic = int.from_bytes(pe[24:26], "little")
            if magic == 0x20B:
                return True
            if magic == 0x10B:
                return False
            return None
    except OSError:
        return None


def _game_exe_rank(path: str):
    is64 = pe_is_64bit(path)
    try:
        size = os.path.getsize(path)
    except OSError:
        size = 0
    return (2 if is64 is True else 1 if is64 is None else 0,
            size == EXPECTED_GAME_EXE_BYTES, size)


def find_game_exe(game_dir: str, exclude: Optional[str] = None) -> Optional[str]:
    """The game's executable; a 64-bit image beats a 32-bit installer/shortcut of the same name."""
    if not os.path.isdir(game_dir):
        return None
    excl = os.path.realpath(exclude) if exclude else None
    files = [f for f in hardlinker.all_files(game_dir)
             if not excl or os.path.realpath(f) != excl]
    fallback = None
    for name in KNOWN_GAME_EXES:
        same = [f for f in files if os.path.basename(f).lower() == name.lower()]
        if not same:
            continue
        pick = max(same, key=_game_exe_rank)
        if pe_is_64bit(pick) is True:
            return pick
        fallback = fallback or pick
    others = [f for f in files if f.lower().endswith(".exe")
              and os.path.basename(f).lower() not in KNOWN_PORT_EXES]
    if others:
        pick = max(others, key=_game_exe_rank)
        if pe_is_64bit(pick) is True:
            return pick
        fallback = fallback or pick
    return fallback


# PengVIn's native loader and plan check these names with exact lowercase at the top of its game
# folder. Windows dumps can carry them in another case (or the executable below a subfolder).
PENGVIN_GAME_NAMES = (
    "game_scarlett_master.exe", "shaders.rpf", "msvcp140.dll", "vcruntime140.dll",
    "vcruntime140_1.dll", "libHttpClient.GDK.dll", "Bink2Scarlett.dll",
    "amd_fidelityfx_upscaler_xbox.dll",
)
PENGVIN_RADV_REL = ("deps", "mesa-inst", "share", "vulkan", "icd.d", "radeon_icd.x86_64.json")


def _file_size(path: str) -> int:
    try:
        return os.path.getsize(path)
    except OSError:
        return 0


def link_game_exe_into(game_dir: str, exe_path: str,
                        log: Optional[Callable[[str], None]] = None) -> Optional[str]:
    """Link an executable found outside the game tree into the port workspace root (never the source)."""
    target = os.path.join(game_dir, "game_scarlett_master.exe")
    if os.path.isfile(target):
        return target
    try:
        os.makedirs(game_dir, exist_ok=True)
        if os.path.lexists(target):
            os.unlink(target)
        try:
            os.link(exe_path, target)
        except OSError:
            os.symlink(os.path.realpath(exe_path), target)
        if log is not None:
            log(f"Auto-fix: linked game_scarlett_master.exe from {exe_path} into the port workspace.")
        return target
    except OSError as ex:
        if log is not None:
            log(f"Could not link game_scarlett_master.exe from {exe_path}: {ex}")
        return None


def ensure_pengvin_game_names(game_dir: str, log: Optional[Callable[[str], None]] = None) -> List[str]:
    """Give PengVIn's workspace the exact lowercase top-level game names it checks, via aliases.

    Aliases live only in the port's hardlinked workspace; the user's game folder and the
    original workspace names are untouched. Returns the alias names that were created.
    """
    if not os.path.isdir(game_dir):
        return []
    files = hardlinker.all_files(game_dir)
    root = os.path.abspath(game_dir)
    made: List[str] = []
    for name in PENGVIN_GAME_NAMES:
        target = os.path.join(game_dir, name)
        if os.path.isfile(target):
            continue
        if name == "game_scarlett_master.exe":
            src = find_game_exe(game_dir)
        else:
            candidates = [f for f in files
                          if os.path.basename(f).lower() == name.lower()
                          and os.path.realpath(f) != os.path.realpath(target)]
            candidates = [f for f in candidates if os.path.isfile(f)]
            src = max(candidates, key=lambda f: (os.path.abspath(os.path.dirname(f)) == root,
                                                 _file_size(f)), default=None)
        if not src:
            continue
        try:
            if os.path.lexists(target):
                os.unlink(target)
            try:
                os.symlink(os.path.relpath(src, game_dir), target)
            except OSError:
                os.link(src, target)
            made.append(name)
            if log is not None:
                log(f"PengVIn game file alias: {name} -> {os.path.relpath(src, game_dir)}")
        except OSError as ex:
            if log is not None:
                log(f"Could not alias {name} for PengVIn: {ex}")
    return made


def pengvin_radv_path() -> str:
    return os.path.join(paths.data_home(), "PengVIn", *PENGVIN_RADV_REL)


def pengvin_runtime_ready() -> bool:
    return os.path.isfile(pengvin_radv_path())


def ensure_pengvin_runtime(recipe: Recipe, exe: str, workdir: str,
                           log: Callable[[str], None], cancel: Optional[CancelToken] = None) -> None:
    """Finish an existing PengVIn install whose one-time patched RADV / SDK setup never ran."""
    icd = pengvin_radv_path()
    if pengvin_runtime_ready() or not os.path.isfile(exe):
        return
    log("PengVIn's patched RADV is missing; running pengvin setup (builds Mesa once, can take a while)…")
    error = toolchain.immutable_setup_error(recipe.setup_tools, recipe.setup_pkgconfig)
    if error:
        raise RuntimeError(error)
    toolchain.ensure_setup_tools(list(recipe.setup_tools or []), log, cancel)
    toolchain.ensure_pkgconfig(list(recipe.setup_pkgconfig or []), log, cancel)
    code = run([exe, "setup"], workdir or os.path.dirname(exe), None, log, cancel)
    if code != 0:
        raise RuntimeError(f"pengvin setup exited with {code}. It names the missing tool or package in the log; "
                           "install that, then launch again.")
    if not os.path.isfile(icd):
        raise RuntimeError("pengvin setup finished but left no patched RADV at " + icd)
    log("PengVIn's patched RADV is ready.")


def find_real_game_exe(game_folder: str, min_bytes: int = MIN_GAME_EXE_BYTES) -> Optional[str]:
    """When the chosen folder holds a 32-bit repack installer/shortcut, look nearby for the real 64-bit exe.

    Searches the chosen folder (up to 3 levels) and its parent (2 levels), preferring the
    supported 1.0.2.1 executable size. Returns the executable path, or None.
    """
    if not game_folder or not os.path.isdir(game_folder):
        return None
    roots = [(os.path.abspath(game_folder), 3)]
    parent = os.path.dirname(roots[0][0])
    if parent and parent != roots[0][0]:
        roots.append((parent, 2))
    best = None
    best_size = -1
    seen = set()
    for root, max_depth in roots:
        queue = [(root, 0)]
        while queue:
            folder, depth = queue.pop(0)
            key = os.path.normcase(folder)
            if key in seen:
                continue
            seen.add(key)
            try:
                with os.scandir(folder) as it:
                    entries = list(it)
            except OSError:
                continue
            for entry in entries:
                try:
                    if entry.is_dir(follow_symlinks=False):
                        if depth < max_depth and not hardlinker.is_protected(entry.name):
                            queue.append((entry.path, depth + 1))
                        continue
                    if entry.name.lower() != "game_scarlett_master.exe" or not entry.is_file():
                        continue
                    size = entry.stat().st_size
                    if size < min_bytes or pe_is_64bit(entry.path) is not True:
                        continue
                    if size == EXPECTED_GAME_EXE_BYTES:
                        return entry.path
                    if size > best_size:
                        best, best_size = entry.path, size
                except OSError:
                    continue
        if best is not None:
            return best
    return best


def launch_game_exe(settings: Settings, port_id: str, exclude: Optional[str] = None) -> Optional[str]:
    """Game executable in the port's workspace, falling back to the chosen game folder (#328)."""
    found = find_game_exe(paths.game_dir(settings, port_id), exclude=exclude)
    if found is not None:
        return found
    folder = (getattr(settings, "game_folder", "") or "").strip()
    if folder and os.path.isdir(folder):
        return find_real_game_exe(folder) or find_game_exe(folder, exclude=exclude)
    return None


def is_game_asset(relative: str) -> bool:
    """A file whose change could be the port writing through a hardlink: the game's data or code."""
    name = relative.replace("/", "\\").lower()
    return name.endswith(".rpf") or name.endswith(".exe")


def verify_game_folder(state: PortState) -> List[str]:
    if not state.game_root or not state.snapshot:
        return []
    return hardlinker.verify(state.game_root, state.snapshot)


def _make_executable_if_native(path: str) -> None:
    """chmod +x a file *we placed* when it is a Linux binary or script. Never called on linked game files."""
    try:
        st = os.lstat(path)
        if not stat.S_ISREG(st.st_mode) or st.st_nlink > 1:
            return
        if binary_kind(path) in ("elf", "script"):
            os.chmod(path, stat.S_IMODE(st.st_mode) | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    except OSError:
        pass


def _release_parts(repo: str):
    """(api_url, is_gitea) for 'owner/name' or 'host/owner/name' (any scheme)."""
    text = (repo or "").strip()
    if "://" in text:
        text = text.split("://", 1)[1]
    parts = text.strip("/").split("/")
    if len(parts) == 2:
        return f"https://api.github.com/repos/{parts[0]}/{parts[1]}/releases?per_page=50", False
    if len(parts) >= 3:
        host, owner, name = parts[0].lower(), parts[1], parts[2]
        if name.endswith(".git"):
            name = name[:-4]
        if host in ("git.gtahub.st", "git.larpcity.xyz", "codeberg.org"):
            return f"https://{host}/api/v1/repos/{owner}/{name}/releases?limit=50", True
        return f"https://api.github.com/repos/{owner}/{name}/releases?per_page=50", False
    return "", False


def asset_affinity(name: str, preferred: str) -> int:
    """How many words two asset names share, ignoring version numbers."""
    def words(value: str) -> set:
        return {w for w in re.split(r"[-_. ()+\[\]]+", value.lower())
                if len(w) > 1 and not w.isdigit()}
    return len(words(name) & words(preferred))


def asset_kind(name: str) -> str:
    """The vendor and OS an asset names: "amd|windows", "|windows" for the generic build.

    Picking a build keeps this kind from one release to the next, so the AMD variant stays the
    AMD variant when the version number in the file name changes.
    """
    n = (name or "").lower()
    vendor = ("nvidia" if "nvidia" in n
              else "amd" if "amd" in n and "amd64" not in n
              else "intel-arc" if "arc" in n
              else "intel" if "intel" in n
              else "")
    system = ("linux" if "linux" in n
              else "windows" if ("windows" in n or "win64" in n or "win32" in n)
              else "")
    return vendor + "|" + system


def _github_api_fallback(list_url: str) -> str:
    """The original GitHub releases API for a Gitea mirror path such as .../github/owner--name/..."""
    m = re.match(r"https://([^/]+)/api/v1/repos/([^/]+)/([^/?]+)/releases", list_url or "")
    if not m:
        return ""
    host, owner, name = m.group(1).lower(), m.group(2), m.group(3)
    if host not in ("git.gtahub.st", "git.larpcity.xyz"):
        return ""
    if owner.lower() == "github" and "--" in name:
        owner, name = name.split("--", 1)
    return f"https://api.github.com/repos/{owner}/{name}/releases?per_page=50"


def resolve_release(repo: str, pattern: str, tag_glob: str = "", preferred: str = "") -> ReleaseAsset:
    """The release asset a recipe names.

    ``tag_glob`` selects a channel that ships on its own prerelease tag (e.g. ``*-linux``),
    which GitHub's "latest" endpoint never returns; empty means the latest stable release.
    A Forgejo/Gitea host (git.gtahub.st) has no /latest endpoint, so its list is walked too.

    ``preferred`` is the asset the user picked when a release carries several builds (AMD/NVIDIA,
    Windows/Linux). The candidate sharing the most words with it wins, so a newer release with a
    different version number still resolves to the same variant.
    """
    wanted = (tag_glob or "").strip()
    list_url, gitea = _release_parts(repo)
    if not list_url:
        raise RuntimeError(f"Could not work out the release host for {repo}.")
    list_mode = bool(wanted) or gitea
    url = list_url if list_mode else f"https://api.github.com/repos/{repo}/releases/latest"
    urls = [url]
    if gitea:
        fallback = _github_api_fallback(list_url)
        if fallback:
            urls.append(fallback)
    first_error = None
    status, raw = 0, b""
    for i, candidate in enumerate(urls):
        try:
            status, _h, raw = http.request(candidate, {"Accept": "application/vnd.github+json"}, timeout=25)
        except Exception as ex:  # noqa: BLE001 - a mirror can be blocked while GitHub answers
            if first_error is None:
                first_error = ex
            if i + 1 < len(urls):
                continue
            raise
        if status >= 400 and first_error is not None:
            if i + 1 < len(urls):
                continue
            raise RuntimeError(f"The release mirror failed ({first_error}); GitHub answered HTTP {status}.")
        if status in (404, 451) and i + 1 < len(urls) and first_error is None:
            continue
        break
    if status == 404:
        raise RuntimeError("This project or its latest release is gone — repositories like these get taken down. "
                           "Nothing was installed.")
    if status >= 400:
        raise RuntimeError(f"The release host answered {status} for {repo}'s releases.")
    root = json.loads(raw.decode("utf-8", errors="replace"))

    if not list_mode:
        release = root
    else:
        if isinstance(root, dict):
            root = [root]
        if not isinstance(root, list):
            raise RuntimeError(f"The release host did not return a list for {repo}.")
        tags = []
        release = None
        stable = None
        fallback = None
        # A build that renamed its zip (larp-dilih's Larp-dilih-*.zip became dilih-stable-*.zip)
        # no longer matches the recipe's pattern. A release with exactly one zip is still the build
        # (#211); keep it in reserve in case nothing matches by name.
        zip_stable = None
        zip_fallback = None
        for item in root:
            if not isinstance(item, dict) or item.get("draft"):
                continue
            name = item.get("tag_name") or ""
            if not name:
                continue
            tags.append(name)
            if wanted and not hardlinker.glob_match(name, wanted):
                continue
            assets = [a for a in (item.get("assets") or [])
                      if isinstance(a, dict) and a.get("name") and a.get("browser_download_url")]
            # A release only counts if it carries the file this recipe installs: the newest
            # Larpcity build is an UPDATE-only release with no FULL package, and the channel
            # has to fall through to the newest release that does have one.
            carries = any(hardlinker.glob_match(a["name"], pattern) for a in assets)
            if not carries:
                if len([a for a in assets if a["name"].lower().endswith(".zip")]) == 1:
                    if not item.get("prerelease") and zip_stable is None:
                        zip_stable = item
                    zip_fallback = zip_fallback or item
                continue
            if wanted:
                release = item
                break
            if not item.get("prerelease") and stable is None:
                stable = item
            if fallback is None:
                fallback = item
            if stable is not None:
                break
        if not tags:
            raise RuntimeError(f"The release host returned no releases for {repo}. Try again in a moment.")
        release = release or stable or fallback or zip_stable or zip_fallback
        if release is None:
            raise RuntimeError(f'No release of {repo} has a file matching "{pattern}"'
                               + (f' on "{wanted}"' if wanted else "")
                               + ". The newest are: " + ", ".join(tags[:8]) + ".")

    assets = release.get("assets")
    if not isinstance(assets, list):
        raise RuntimeError("This release has no downloadable files.")
    tag = release.get("tag_name") or ""
    notes = release.get("body") or ""
    page = release.get("html_url") or ""
    candidates = [ReleaseAsset(a.get("name") or "", a.get("browser_download_url") or "", int(a.get("size") or 0), tag,
                               a.get("digest") or "", notes, page)
                  for a in assets if isinstance(a, dict)]
    candidates = [c for c in candidates if c.name and c.url]
    if not candidates:
        raise RuntimeError("This release has no downloadable files.")
    same = [c for c in candidates if hardlinker.glob_match(c.name, pattern)]
    # A drop-in update patch beside the full package is never the build to install from scratch.
    full = [c for c in same if "dropin" not in c.name.lower()]
    if full:
        same = full
    match = same[0] if same else None
    if match is None:
        # The single zip is the renamed build; several zips stay ambiguous and still refuse, since
        # picking one could install a different build (CNF's Linux package, #114).
        zips = [c for c in candidates if c.name.lower().endswith(".zip")]
        if len(zips) == 1:
            match = zips[0]
    if match is None:
        raise RuntimeError(f'Release {tag} of {repo} has no asset matching "{pattern}". It has: '
                           + ", ".join(c.name for c in candidates) + ".")
    # A release can carry several builds (AMD/NVIDIA, Windows/Linux). Keep the user's variant: the
    # asset sharing the most words with it, ignoring version numbers.
    wanted_asset = (preferred or "").strip()
    if wanted_asset and len(same) > 1:
        kind = asset_kind(wanted_asset)
        match = sorted(same, key=lambda c: (-(asset_kind(c.name) == kind),
                                            -asset_affinity(c.name, wanted_asset),
                                            c.name.lower()))[0]
    return match


def is_stale_toolchain(lines) -> bool:
    """True when cargo refused cached artifacts because they were made by a different rustc.

    That happens whenever stable updates between two install attempts: the target folder still holds
    `.rmeta` from the previous compiler and cargo stops with E0514 instead of rebuilding.
    """
    return any(("incompatible version of rustc" in line
                or "unknown rustc version" in line
                or "E0514" in line) for line in lines)


class InstallEngine:
    def __init__(self, settings: Settings, effort: Effort, recipe: Recipe) -> None:
        self.settings = settings
        self.effort = effort
        self.recipe = recipe
        # The release just installed, for the "What's new in ..." popup after an update.
        self.release_tag = ""
        self.release_notes = ""
        self.release_url = ""

    @property
    def port_dir(self) -> str:
        return paths.port_dir(self.settings, self.effort.id)

    def resolve_exe(self, relative: str) -> Optional[str]:
        return resolve_path(self.settings, self.effort.id, relative)

    # ---------------------------------------------------------------------------------- install

    def install(self, state: PortState, progress: Callable[[InstallProgress], None],
                log: Callable[[str], None], cancel: CancelToken) -> PortState:
        pid = self.effort.id
        game_root = self.settings.game_folder
        if not game_root or not os.path.isdir(game_root):
            raise RuntimeError("No GTA VI folder selected.")
        if getattr(self.effort, "repo_gone", False):
            raise RuntimeError(
                "This port's repository has been taken down, so it cannot be installed. An "
                "install already on disk still runs.")
        # A private build, or one hosted without a repository, has nothing to fetch. Refusing here
        # stops the install before thousands of game files are linked into a port folder that can
        # never be finished (#193).
        if ((self.recipe.source.type or "") in ("git", "release")
                and not (self.recipe.repo or "").strip()):
            raise RuntimeError(
                "This build is private: its author publishes no repository or download, so the "
                "launcher cannot install it. Open its page for a link the author offers.")

        paths.ensure_port_dirs(self.settings, pid)
        game_dir = paths.game_dir(self.settings, pid)

        # 1. the game tree, hardlinked into the workspace
        empty = not state.snapshot or not os.path.isdir(game_dir) or not os.listdir(game_dir)
        if empty or state.game_root != game_root:
            progress(InstallProgress("Linking", None, "Linking game files"))
            state.game_root = game_root
            state.snapshot = []
            if os.path.isdir(game_dir):
                for entry in os.listdir(game_dir):
                    fs_util.delete_tree(os.path.join(game_dir, entry))
            os.makedirs(game_dir, exist_ok=True)

            result = hardlinker.link(
                game_root, game_dir, self.recipe.writable,
                lambda n: progress(InstallProgress("Linking", None, f"Linking game files · {n}")), cancel, log)
            log(f"Linked {result.linked} files, copied {result.copied} of {result.total}.")
            if result.symlinked:
                log(f"Symlinked {result.symlinked} file(s): this filesystem cannot hardlink. No space is used, but "
                    "keep the game folder where it is.")
            if result.copied > 0:
                log(f"Copied {result.copied} file(s) instead of linking — that uses real disk space.")
            if result.skipped > 0:
                log(f"Skipped {result.skipped} file(s) this user cannot read.")
            state.snapshot = hardlinker.snapshot(game_root)
        if (self.effort.id or "").lower() == "pengvin":
            if find_game_exe(game_dir) is None:
                real = find_real_game_exe(game_root, min_bytes=0)
                if real:
                    link_game_exe_into(game_dir, real, log)
            ensure_pengvin_game_names(game_dir, log)

        # 2. the port itself
        src = self.recipe.source.type
        if src == "release":
            state.ref_kind = "release"
            state.installed_ref = self._install_release(progress, log, cancel)
        elif src == "url":
            state.ref_kind = "url"
            state.installed_ref = self._install_url(progress, log, cancel)
        elif src == "git":
            self._install_git(progress, log, cancel)
            state.ref_kind = "git"
            state.installed_ref = run_capture(["git", "rev-parse", "HEAD"], paths.app_dir(self.settings, pid))
        elif src == "manual":
            raise RuntimeError("This port has no automatic install; open its repository.")

        # 3. whatever the project needs before it runs
        self._prep(progress, log, cancel)
        if getattr(self.recipe, "linux_compiler", False):
            progress(InstallProgress("Preparing", None, "Installing the shader compiler"))
            ensure_linux_d3dcompiler(paths.app_dir(self.settings, pid), log, cancel)

        # A port that rewrote one of the linked game files did so through the link: report it once, here.
        # Other programs write to the game folder too (mods keep .ini and .json state beside the game),
        # so only a game archive or executable counts as damage.
        changed = verify_game_folder(state)
        damaged = [rel for rel in changed if is_game_asset(rel)]
        if damaged:
            # A setup script that rewrites an archive is doing something the port means to do; anything
            # else is another program writing through a link. Report that, do not fail the install.
            if (self.recipe.prep.type or "") == "setup-cmd":
                raise RuntimeError(f"The port's own setup changed {len(damaged)} of your game files: "
                                   f"{', '.join(damaged[:3])}. Check them before playing.")
            log(f"WARNING: {len(damaged)} game file(s) changed while installing "
                f"({', '.join(damaged[:3])}). The launcher only links the game files, so another program "
                "wrote them: the game running in another port, a backup or antivirus tool, or a script "
                "you ran. Check them if that was not you.")
            state.snapshot = hardlinker.snapshot(state.game_root or "")
        if changed:
            log(f"Note: {len(changed)} other file(s) in the game folder changed while installing "
                f"({', '.join(changed[:3])}). None is a game archive or executable, so this is another "
                "program writing there, usually a mod.")

        state.exe = self.resolve_exe(self.recipe.run.exe)
        state.work_dir = self.resolve_exe(self.recipe.run.working_dir)
        state.installed_at = utc_iso()
        state.last_error = None
        state.phase = "Ready"
        progress(InstallProgress("Ready", 100, "Ready"))
        log("Install finished.")
        return state

    # ---------------------------------------------------------------------------------- release

    def _install_url(self, progress, log, cancel) -> Optional[str]:
        """A file the launcher hosts itself: the recipe carries the address and its SHA-256."""
        address = (self.recipe.source.url or "").strip()
        if not address:
            raise RuntimeError("This port has no download address in its recipe.")

        name = os.path.basename(urllib.parse.urlparse(address).path) or (self.effort.id + ".zip")
        expected = (self.recipe.source.sha256 or "").strip().lower()
        archive = paths.archive_dir(self.settings, self.effort.id)
        os.makedirs(archive, exist_ok=True)
        file = os.path.join(archive, name)

        def digest_ok(path: str) -> bool:
            if not expected:
                return True
            sha = hashlib.sha256()
            with open(path, "rb") as f:
                for chunk in iter(lambda: f.read(1024 * 1024), b""):
                    sha.update(chunk)
            return sha.hexdigest().lower() == expected

        if os.path.isfile(file) and digest_ok(file):
            log("Using the archived copy.")
        else:
            progress(InstallProgress("Fetching", 0, "Downloading " + name))
            last = [-5.0]
            started = time.monotonic()

            def report(read, total):
                pct = read * 100.0 / total if total > 0 else 0
                if pct - last[0] >= 1:
                    last[0] = pct
                    eta = transfer_eta.suffix(read, total, time.monotonic() - started)
                    progress(InstallProgress("Fetching", pct,
                                             f"Downloading · {megabytes(read)} of {megabytes(total)}{eta}"))

            http.download(address, file, 0, report, cancel, timeout=120)

        if not digest_ok(file):
            try:
                os.remove(file)
            except OSError:
                pass
            raise RuntimeError(
                "The download does not match the checksum its recipe carries. Nothing was installed.")
        log("SHA-256 matches the recipe." if expected else "Downloaded; the recipe carries no checksum.")

        dest = (paths.game_dir if self.recipe.source.dest.lower() == "game" else paths.app_dir)(
            self.settings, self.effort.id)
        os.makedirs(dest, exist_ok=True)

        if file.lower().endswith(".zip"):
            progress(InstallProgress("Extracting", None, "Extracting " + name))
            from . import mods as _mods
            kept = _mods.stash_port_files(self.settings, self.effort.id)
            try:
                self._extract_flat(file, dest, log)
            finally:
                _mods.restore_port_files(self.settings, self.effort.id, kept)
        else:
            progress(InstallProgress("Extracting", None, "Placing " + name))
            target = os.path.join(dest, os.path.basename(name))
            if os.path.lexists(target):
                fs_util.delete_tree(target)
            shutil.copy2(file, target)
            _make_executable_if_native(target)
        return "board:" + name

    def _install_release(self, progress, log, cancel) -> Optional[str]:
        # A version the user picked wins over the recipe's latest/stable rule; "Latest" is the
        # recipe again. The tag is matched exactly, so an older or pre-release build is installable.
        pinned = str((self.settings.port_versions or {}).get(self.effort.id, "")).strip()
        # A pinned tag must still be on the recipe's channel. Larpcity's Linux build lives on its
        # own -linux tags; a Windows tag here would replace the Linux install with a Windows zip.
        if pinned and self.recipe.source.tag and not hardlinker.glob_match(pinned, self.recipe.source.tag):
            pinned = ""
        preferred = str((self.settings.port_assets or {}).get(self.effort.id, "")).strip()
        asset = resolve_release(self.recipe.repo, self.recipe.source.asset,
                                pinned or self.recipe.source.tag, preferred)
        self.release_tag = asset.tag
        self.release_notes = asset.notes
        self.release_url = asset.html_url
        log(f"Release asset: {asset.name} ({megabytes(asset.size)})")
        archive = paths.archive_dir(self.settings, self.effort.id)
        os.makedirs(archive, exist_ok=True)

        # Clearing room for the archive + extracted tree beats a half-written folder.
        free = fs_util.free_gb(archive)
        needed = (asset.size * 2.2) / 1024 ** 3
        if 0 <= free < needed:
            raise RuntimeError(
                f"{asset.name} needs about {needed:.1f} GB here and the disk has {free:.1f} GB. "
                "Free some space, or move the ports folder in Settings, then press Retry install.")
        file = os.path.join(archive, os.path.basename(asset.name))

        if not os.path.isfile(file) or os.path.getsize(file) != asset.size:
            progress(InstallProgress("Fetching", 0, "Downloading " + asset.name))
            last = [-5.0]
            started = time.monotonic()

            def report(read, total):
                pct = read * 100.0 / total if total > 0 else 0
                if pct - last[0] >= 1:
                    last[0] = pct
                    eta = transfer_eta.suffix(read, total, time.monotonic() - started)
                    progress(InstallProgress("Fetching", pct,
                                             f"Downloading · {megabytes(read)} of {megabytes(total)}{eta}"))

            http.download(asset.url, file, asset.size, report, cancel, timeout=60)
        else:
            log("Using the archived copy.")

        # Every release asset is checked against the digest GitHub published for it, so a proxy,
        # a mirror or a bad download cannot install something the project never published.
        verify_asset(file, asset, log)

        dest = (paths.game_dir if self.recipe.source.dest.lower() == "game" else paths.app_dir)(
            self.settings, self.effort.id)
        os.makedirs(dest, exist_ok=True)

        if file.lower().endswith(".zip"):
            progress(InstallProgress("Extracting", None, "Extracting " + asset.name))
            from . import mods as _mods
            kept = _mods.stash_port_files(self.settings, self.effort.id)
            try:
                self._extract_flat(file, dest, log)
            finally:
                _mods.restore_port_files(self.settings, self.effort.id, kept)
        else:
            progress(InstallProgress("Extracting", None, "Placing " + asset.name))
            target = os.path.join(dest, os.path.basename(asset.name))
            # Never write through an existing name: in game/ it may be a hardlink to the user's file.
            if os.path.lexists(target):
                fs_util.delete_tree(target)
            shutil.copy2(file, target)
            _make_executable_if_native(target)
        return asset.tag

    @staticmethod
    def _extract_flat(zip_path: str, dest: str, log) -> None:
        temp = dest.rstrip("/") + ".extract"
        try:
            if os.path.lexists(temp):
                fs_util.delete_tree(temp)
            skipped = fs_util.extract_zip(zip_path, temp)
            if skipped:
                log(f"Skipped {skipped} unsafe path(s) in the archive.")
            for root, _dirs, files in os.walk(temp):
                for name in files:
                    _make_executable_if_native(os.path.join(root, name))

            # A zip that wraps everything in one folder gets flattened, so exe paths in recipes stay true.
            entries = os.listdir(temp)
            source = temp
            if len(entries) == 1 and os.path.isdir(os.path.join(temp, entries[0])):
                source = os.path.join(temp, entries[0])
                log("Flattening " + entries[0] + " into the port folder.")
            for name in os.listdir(source):
                entry = os.path.join(source, name)
                target = os.path.join(dest, name)
                if os.path.lexists(target):
                    fs_util.delete_tree(target)
                shutil.move(entry, target)
        finally:
            if os.path.lexists(temp):
                fs_util.delete_tree(temp)

    # ---------------------------------------------------------------------------------- git

    def _install_git(self, progress, log, cancel) -> None:
        progress(InstallProgress("Building", None, "Checking git"))
        git = toolchain.ensure_git(log, cancel)

        app = paths.app_dir(self.settings, self.effort.id)
        os.makedirs(app, exist_ok=True)
        if not (self.recipe.repo or "").strip():
            raise RuntimeError(
                "This port has no repository to clone. Open its page, or set a repository link in Tools.")
        url = self.recipe.clone_url
        if url.rstrip("/").endswith("github.com/.git"):
            raise RuntimeError(
                "This port has no repository to clone. Open its page, or set a repository link in Tools.")
        # A clone that died halfway leaves a .git without HEAD; treating that as a checkout makes every
        # later attempt run "git pull" and fail instead of cloning.
        has_git = os.path.isdir(os.path.join(app, ".git")) and os.path.isfile(os.path.join(app, ".git", "HEAD"))
        progress(InstallProgress("Fetching", None, "Updating source" if has_git else "Cloning " + self.recipe.repo))

        if has_git:
            # The checkout belongs to the launcher and a project's own setup can leave edits in
            # tracked files (issue #265); restore them so the update merges cleanly.
            run([git, "reset", "--hard", "-q", "HEAD"], app, {"GIT_TERMINAL_PROMPT": "0"}, log, cancel)
            argv, cwd = [git, "pull", "--ff-only"], app
        else:
            for entry in os.listdir(app):
                fs_util.delete_tree(os.path.join(app, entry))
            argv, cwd = [git, "clone", "--depth", "1", "--branch", self.recipe.branch, url, app], self.port_dir

        code = run(argv, cwd, {"GIT_TERMINAL_PROMPT": "0"}, log, cancel)
        if code != 0:
            # A half-finished clone leaves a .git that makes every later "pull" fail: start clean next time.
            try:
                for entry in os.listdir(app):
                    fs_util.delete_tree(os.path.join(app, entry))
            except OSError as ex:
                log("Could not clear the checkout: " + str(ex))
            raise RuntimeError(f"git exited with {code}. The checkout was cleared; Retry starts clean.")

    # ---------------------------------------------------------------------------------- prep

    def _clear_if_toolchain_changed(self, app: str, cargo: str, log) -> None:
        """A rustup update between two attempts leaves artifacts cargo will not reuse (E0514).

        Cargo only notices after it has compiled for a while, so the version is remembered in the
        port folder and the stale target is dropped before the build starts.
        """
        current = toolchain.rustc_version(cargo, app)
        if not current:
            return
        marker = os.path.join(self.port_dir, "build-rustc.txt")
        previous = ""
        try:
            if os.path.isfile(marker):
                with open(marker, encoding="utf-8") as f:
                    previous = f.read().strip()
        except OSError:
            previous = ""
        target = os.path.join(app, "target")
        if not os.path.isdir(target):
            pass
        elif not previous:
            # A cache from a build this version never recorded: its compiler is unknown, and cargo
            # refuses such artifacts ("compiled by an incompatible version of rustc"). One clean
            # rebuild is cheaper than the failure it causes.
            log("Clearing a build cache left by an older launcher, so the toolchain is known.")
            fs_util.delete_tree(target)
        elif previous != current:
            log(f"Rust changed from {previous} to {current}; clearing the old build cache first.")
            fs_util.delete_tree(target)
        try:
            with open(marker, "w", encoding="utf-8") as f:
                f.write(current + "\n")
        except OSError:
            pass

    def _fetch_prep_files(self, app: str, progress, log, cancel) -> None:
        """Files a port needs at build time but does not ship (some keep a separately licensed table out).

        The checksum is the point: a download that does not match is deleted and the install stops.
        """
        for spec in self.recipe.prep.files:
            rel = paths.normalize_rel(spec.path)
            if not rel or os.path.isabs(rel) or not spec.url:
                continue
            # A file the port's docs call Windows-only is skipped here (VODKA's Agility runtime).
            if getattr(spec, "windows_only", False):
                continue
            target = os.path.normpath(os.path.join(app, rel))
            if not paths.is_inside(target, app):
                continue
            name = os.path.basename(target)
            want = (spec.sha256 or "").strip().lower()
            if want and os.path.isfile(target) and fs_util.sha256_file(target) == want:
                log(name + " is already there and matches its checksum.")
                continue
            progress(InstallProgress("Fetching", None, "Fetching " + name))
            log("Fetching " + name + ", which this port supplies separately from its source.")
            os.makedirs(os.path.dirname(target), exist_ok=True)
            http.download(spec.url, target, 0, None, cancel, timeout=60)
            if want and fs_util.sha256_file(target) != want:
                fs_util.delete_tree(target)
                raise RuntimeError(name + " did not match the checksum this port publishes for it. "
                                   "The file was deleted.")
            log("SHA-256 matches the published digest.")

    def _proton_wine_bin(self, log: Callable[[str], None]) -> str:
        """The bin folder of the selected Proton's wine, or "" when there is none."""
        try:
            chosen = proton.pick_proton(self.settings)
            if chosen is None or not chosen.wine:
                for item in proton.discover_protons():
                    if item.wine:
                        chosen = item
                        break
            if chosen is not None and chosen.wine:
                folder = os.path.dirname(chosen.wine)
                log("Using Proton's Wine for this port's setup: " + folder)
                return folder
        except Exception:  # noqa: BLE001 - no Proton is not a reason to fail the install here
            return ""
        return ""

    def _prep(self, progress, log, cancel) -> None:
        app = paths.app_dir(self.settings, self.effort.id)
        game_dir = paths.game_dir(self.settings, self.effort.id)
        game_exe = find_game_exe(game_dir)

        # Small launcher-supplied files (run-vicelauncher.cmd, run.conf) are written for every
        # prep type, matching the Windows client; the setup-cmd branch used to be the only one.
        for item in (self.recipe.files or []):
            if not isinstance(item, dict):
                continue
            rel = (item.get("path") or "").strip()
            if not rel:
                continue
            text = (item.get("text") or "")
            for key, value in (("{game}", game_dir), ("{gameExe}", game_exe or ""),
                               ("{port}", self.port_dir)):
                text = text.replace(key, value)
            target = os.path.join(app, rel)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with open(target, "w", encoding="utf-8") as f:
                f.write(text)

        self._fetch_prep_files(app, progress, log, cancel)

        kind = self.recipe.prep.type
        if kind not in ("cargo", "setup-cmd"):
            return

        # A source build of a port like victory needs several GB of target/ before it links.
        free = fs_util.free_gb(self.port_dir)
        if kind in ("cargo", "setup-cmd") and 0 <= free < 15:
            raise RuntimeError(
                f"A release build of this port needs about 15 GB of free space and {self.port_dir} has "
                f"{free:.1f} GB. Free some space, or move the ports folder in Settings, then press Retry "
                "install. A build that runs out of space leaves a half-written cache behind, which is "
                "what the next attempt trips over.")

        progress(InstallProgress("Building", None, "Checking Rust"))
        # A project that ships its own setup.sh builds with its own toolchain; the launcher's
        # cross-compile environment would fight it.
        has_setup = any(os.path.isfile(os.path.join(app, name)) for name in ("setup.sh", "Setup.sh"))
        windows = (not has_setup) and toolchain.is_windows_target(app, self.recipe.run.exe)

        cargo = toolchain.ensure_rust(log, cancel)
        env = {}
        if windows:
            # Build with the toolchain the port pins, which is the one the target was added to.
            cargo = toolchain.cargo_for_windows(app, cargo) or cargo
            env = toolchain.prepare_windows_target(log, cancel, app)
        env = toolchain.clean_build_env(env, log)
        target_args = ["--target", toolchain.WINDOWS_TARGET] if windows else []
        toolchain.log_build_environment(log, cargo, app,
                                        toolchain.active_toolchain(app) if windows else None)
        self._clear_if_toolchain_changed(app, cargo, log)
        target_root = os.path.join(app, "target")
        fs_kind = fs_util.fs_type(target_root)
        fs_free = fs_util.free_gb(target_root)
        log(f"Build folder: {target_root} ({fs_kind or 'filesystem unknown'}"
            + (f", {fs_free:.1f} GB free)" if fs_free >= 0 else ")"))
        fs_problem = fs_util.fs_warning(fs_kind)
        if fs_problem:
            log("Warning: " + fs_problem)

        last_lines: List[str] = []

        def build(args: List[str]) -> int:
            last_lines.clear()
            log("cargo " + " ".join(args))

            def line_cb(line: str):
                last_lines.append(line)
                del last_lines[:-200]
                log(line)
                progress(InstallProgress("Building", None, line[:90]))
            return run([cargo, *args], app, env, line_cb, cancel)

        def build_or_clear(args: List[str]) -> int:
            """A cache cargo refuses — another compiler, or one it cannot read — is dropped and retried once."""
            nonlocal target_root

            code = build(args)
            if code != 0 and is_stale_toolchain(last_lines):
                # "compiled by <unknown rustc version>" is not a version mismatch: the .rmeta is
                # unreadable, which is what a build that ran out of space leaves behind.
                corrupt = any("unknown rustc version" in line for line in last_lines)
                cause = ("the cache is unreadable, which a build that ran out of space leaves behind"
                         if corrupt else "its artifacts are from another compiler")
                log(f"Cargo will not reuse this build cache: {cause}. Clearing it and trying once more.")
                crate = ""
                for line in last_lines:
                    named = re.search(r"found crate `([^`]+)`", line)
                    if named:
                        crate = named.group(1)
                        break
                toolchain.log_artifact_evidence(log, target_root, crate)
                fs_util.delete_tree(target_root)

                free = fs_util.free_gb(self.port_dir)
                if 0 <= free < 10:
                    raise RuntimeError(
                        f"After clearing the build cache {self.port_dir} has {free:.1f} GB free, and a "
                        "release build of this port needs about 15 GB. Nothing was lost; free some space "
                        "or move the ports folder in Settings, then press Retry install.")

                # A cache can survive being cleared — a link, an odd mount, a file that could not be
                # removed — so the retry writes somewhere that never held these artifacts at all.
                fresh = os.path.join(self.port_dir, "build-target")
                if os.path.isdir(fresh):
                    fs_util.delete_tree(fresh)
                os.makedirs(fresh, exist_ok=True)
                env["CARGO_TARGET_DIR"] = fresh
                target_root = fresh
                log("Building in a new target folder: " + fresh)

                code = build(args)
                if code != 0 and is_stale_toolchain(last_lines):
                    now = fs_util.free_gb(self.port_dir)
                    space = f" Free space now: {now:.1f} GB." if now >= 0 else ""
                    if corrupt:
                        raise RuntimeError(
                            "Cargo still reports an unreadable cache after a clean build in a new folder, "
                            "so the Rust installation is the problem rather than the port."
                            f"{space} {toolchain.build_env_note(cargo, app)}. Run "
                            "`rustup toolchain install stable --force`, delete "
                            f"{os.path.join(app, 'target')}, then press Retry install.")
                    raise RuntimeError(
                        "Cargo still found artifacts from another compiler after a clean build in a new "
                        f"folder.{space} {toolchain.build_env_note(cargo, app)}. Run "
                        "`rustup toolchain install stable --force` and press Retry install.")
            return code

        if kind == "cargo":
            extra = shlex.split(self.recipe.prep.args or "")
            progress(InstallProgress("Building", None, "Building with cargo"))
            # A recipe that names its own profile cannot also be given --release: cargo refuses both.
            build_args = ["build"] if any(part == "--profile" for part in extra) else ["build", "--release"]
            if not any(part in ("--jobs", "-j") for part in extra):
                build_args += ["--jobs", str(system_info.cargo_jobs())]
            code = build_or_clear([*build_args, *extra, *target_args])
            if code != 0:
                raise RuntimeError(f"cargo exited with {code}. See the log.")
            if windows:
                self._publish_windows_build(target_root, os.path.join(app, "target", "release"), log)
            return

        # setup-cmd: the Windows recipe runs Setup.cmd. On Linux a setup.sh wins; otherwise do what
        # Setup.cmd does for a Rust project: build the runtime and install it into <port>/runtime.
        setup_sh = next((p for p in (os.path.join(app, "setup.sh"), os.path.join(app, "Setup.sh"))
                         if os.path.isfile(p)), None)
        if setup_sh is not None:
            tools = list(self.recipe.setup_tools or [])
            proton_bin = ""
            if any(str(tool).lower() == "wine" for tool in tools):
                # xmem's setup.sh calls wine to build its Windows pieces. Proton already carries a
                # tested wine; use that before asking for a distribution package (and a reboot on
                # an immutable image).
                proton_bin = self._proton_wine_bin(log)
                if proton_bin:
                    tools = [tool for tool in tools if str(tool).lower() != "wine"]
            error = toolchain.immutable_setup_error(tools, self.recipe.setup_pkgconfig)
            if error:
                raise RuntimeError(error)
            toolchain.ensure_setup_tools(tools, log, cancel)
            toolchain.ensure_pkgconfig(self.recipe.setup_pkgconfig, log, cancel)
            # Rustup's cargo honours the project's rust-toolchain.toml (and installs the pinned
            # toolchain); a distribution cargo on PATH would ignore it.
            extra = [os.path.join(os.path.expanduser("~"), ".cargo", "bin")]
            if proton_bin:
                extra.insert(0, proton_bin)
            extra += [folder for folder in toolchain.portable_bins() if os.path.isdir(folder)]
            env["PATH"] = os.pathsep.join(extra + [env.get("PATH") or tool_path()])  # ~/.local/bin holds widl, which the desktop PATH often lacks
            tokens = shlex.split(self.recipe.prep.args or "")
            subs = {"{game}": game_dir, "{gameExe}": game_exe or "", "{port}": self.port_dir}
            args = []
            for t in tokens:
                for k, v in subs.items():
                    t = t.replace(k, v)
                args.append(paths.normalize_rel(t))
            progress(InstallProgress("Building", None, "Running setup.sh"))
            log("setup.sh " + " ".join(shlex.quote(a) for a in args))
            seen = []

            def capture(line: str) -> None:
                seen.append(line)
                log(line)

            code = run(["bash", setup_sh, *args], app, env, capture, cancel)
            if code != 0:
                # The project keeps fetched sources (Mesa, Wine, ...) in deps/ and patches them.
                # A setup that was interrupted, or a newer checkout of the project's patches,
                # leaves changes the script refuses; fetching deps again is the clean answer.
                if any("has changes the patch does not" in line for line in seen):
                    log("The fetched sources in deps/ carry changes from an earlier attempt; "
                        "fetching them again cleanly.")
                    fs_util.delete_tree(os.path.join(app, "deps"))
                    code = run(["bash", setup_sh, *args], app, env, log, cancel)
                if code != 0:
                    raise RuntimeError(f"setup.sh exited with {code}. See the log.")
            return

        if not os.path.isfile(os.path.join(app, "Cargo.toml")):
            raise RuntimeError("Setup.cmd is Windows-only and this source has no setup.sh or Cargo.toml to build "
                               "from on Linux.")

        progress(InstallProgress("Building", None, "Building the runtime with cargo"))
        attempts = [
            ["build", "--locked", "--release", "-p", "victory", "--features", "diagnostics", "--bins"],
            ["build", "--locked", "--release", "-p", "victory", "--bins"],
            ["build", "--release", "--bins"],
        ]
        code = 1
        for i, args in enumerate(attempts):
            code = build_or_clear(args + target_args)
            if code == 0:
                break
            if i + 1 < len(attempts):
                log("That build profile failed; trying a simpler one.")
        if code != 0:
            raise RuntimeError(f"cargo exited with {code}. See the log.")

        runtime = os.path.join(self.port_dir, "runtime")
        out_dir = os.path.join(target_root, toolchain.WINDOWS_TARGET if windows else "", "release")
        copied = self._publish_windows_build(target_root, runtime, log) if windows else self._copy_native(out_dir, runtime)
        if not copied:
            raise RuntimeError("The build finished but produced no executables to install.")
        if game_exe:
            with open(os.path.join(runtime, "game-path.txt"), "w", encoding="utf-8") as f:
                f.write(to_wine_path(game_exe) + "\n")
            log("Game path for the runtime: " + to_wine_path(game_exe))

    def _publish_windows_build(self, target_root: str, dest: str, log) -> int:
        """Cargo puts --target builds in target/<triple>/release; recipes point at target/release."""
        built = os.path.join(target_root, toolchain.WINDOWS_TARGET, "release")
        os.makedirs(dest, exist_ok=True)
        count = 0
        for exe in _glob.glob(os.path.join(built, "*.exe")) + _glob.glob(os.path.join(built, "*.dll")):
            target = os.path.join(dest, os.path.basename(exe))
            if os.path.lexists(target):
                os.unlink(target)
            shutil.copy2(exe, target)
            count += 1
        if count:
            log(f"Installed {count} Windows binar{'y' if count == 1 else 'ies'} into {dest}.")
        return count

    @staticmethod
    def _copy_native(built: str, dest: str) -> int:
        os.makedirs(dest, exist_ok=True)
        count = 0
        for f in os.listdir(built) if os.path.isdir(built) else []:
            p = os.path.join(built, f)
            if os.path.isfile(p) and binary_kind(p) == "elf":
                shutil.copy2(p, os.path.join(dest, f))
                count += 1
        return count
