"""Proton: decides whether a port needs Windows compatibility, finds Valve/GE Proton builds and the
Steam Linux Runtime they require, and builds the command + environment that runs a port with them.

Never trust a bare "proton" on $PATH: on some machines that name belongs to an unrelated tool
(for example, Python GPU profilers can ship a CLI named proton). A Proton build is only accepted
as a *directory* holding a `proton` script plus `toolmanifest.vdf` or a bundled Wine
(`files/bin/wine`, `dist/bin/wine`).
"""

from __future__ import annotations

import json
import os
import re
import shlex
import shutil
import subprocess
import tempfile
import zipfile
from dataclasses import dataclass, field
from typing import Callable, Dict, Iterable, List, Optional, Tuple

from ..model import Settings
from . import http, paths

# ------------------------------------------------------------------------------- binary detection

WINDOWS_EXTENSIONS = (".exe", ".bat", ".cmd", ".msi", ".com")


def binary_kind(path: str) -> str:
    """'pe', 'elf', 'script' or 'unknown' from the file's first bytes."""
    try:
        with open(path, "rb") as f:
            head = f.read(4)
    except OSError:
        return "unknown"
    if head[:2] == b"MZ":
        return "pe"
    if head == b"\x7fELF":
        return "elf"
    if head[:2] == b"#!":
        return "script"
    return "unknown"


def needs_proton(exe_path: str, mode: str = "auto") -> bool:
    """True when the target is a Windows program. mode 'proton'/'native' overrides detection."""
    mode = (mode or "auto").lower()
    if mode == "proton":
        return True
    if mode == "native":
        return False
    kind = binary_kind(exe_path)
    if kind == "pe":
        return True
    if kind in ("elf", "script"):
        return False
    return exe_path.lower().endswith(WINDOWS_EXTENSIONS)


def to_wine_path(path: str) -> str:
    """An absolute Linux path as Wine sees it through its Z: drive (Z: maps to /)."""
    return "Z:" + os.path.abspath(path).replace("/", "\\")


# ------------------------------------------------------------------------------- VDF

_VDF_TOKEN = re.compile(r'"((?:[^"\\]|\\.)*)"|([{}])|([^\s{}"]+)')


def parse_vdf(text: str) -> dict:
    """Valve KeyValues text: quoted or bare tokens, nested braces, // comments. Keys keep case;
    look them up with vdf_get for case-insensitive access."""
    tokens: List[Tuple[str, str]] = []
    for line in text.splitlines():
        i = 0
        while i < len(line):
            # strip // comments that are not inside quotes
            m = _VDF_TOKEN.search(line, i)
            comment = line.find("//", i)
            if comment != -1 and (m is None or comment <= m.start()):
                break
            if m is None:
                break
            if m.group(1) is not None:
                tokens.append(("s", m.group(1).replace('\\"', '"').replace("\\\\", "\\")))
            elif m.group(2) is not None:
                tokens.append((m.group(2), m.group(2)))
            else:
                tokens.append(("s", m.group(3)))
            i = m.end()

    def block(pos: int) -> Tuple[dict, int]:
        out: dict = {}
        while pos < len(tokens):
            kind, val = tokens[pos]
            if kind == "}":
                return out, pos + 1
            if kind != "s":
                pos += 1
                continue
            key = val
            pos += 1
            if pos >= len(tokens):
                break
            nkind, nval = tokens[pos]
            if nkind == "{":
                child, pos = block(pos + 1)
                out[key] = child
            elif nkind == "s":
                out[key] = nval
                pos += 1
        return out, pos

    result, _ = block(0)
    return result


def vdf_get(d, *keys):
    cur = d
    for k in keys:
        if not isinstance(cur, dict):
            return None
        match = None
        for kk in cur:
            if kk.lower() == k.lower():
                match = kk
                break
        if match is None:
            return None
        cur = cur[match]
    return cur


def _read_vdf(path: str) -> dict:
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return parse_vdf(f.read())
    except OSError:
        return {}


# ------------------------------------------------------------------------------- discovery

KNOWN_RUNTIMES = {
    "1070560": "SteamLinuxRuntime",
    "1391110": "SteamLinuxRuntime_soldier",
    "1628350": "SteamLinuxRuntime_sniper",
    "4183110": "SteamLinuxRuntime_4",
}

SYSTEM_COMPAT_DIRS = (
    "/usr/share/steam/compatibilitytools.d",
    "/usr/local/share/steam/compatibilitytools.d",
)


@dataclass
class SteamRuntime:
    appid: str
    name: str
    path: str
    entry_point: Optional[str]

    @property
    def present(self) -> bool:
        return bool(self.entry_point) and os.path.isfile(self.entry_point)


@dataclass
class ProtonInstall:
    name: str
    path: str
    script: str
    version: str = ""
    source: str = ""                    # "steam", "compatibilitytools.d", "system"
    require_appid: Optional[str] = None
    runtime: Optional[SteamRuntime] = None
    wine: Optional[str] = None
    wineserver: Optional[str] = None
    steam_root: Optional[str] = None

    @property
    def noop_exe(self) -> Optional[str]:
        """Proton's own cmd.exe: a harmless Windows program for the prefix-setup step."""
        for rel in ("files/lib/wine/x86_64-windows/cmd.exe", "files/lib64/wine/x86_64-windows/cmd.exe",
                    "dist/lib64/wine/x86_64-windows/cmd.exe", "files/lib64/wine/cmd.exe", "dist/lib64/wine/cmd.exe"):
            p = os.path.join(self.path, rel)
            if os.path.isfile(p):
                return p
        return None

    @property
    def runtime_ok(self) -> bool:
        return self.require_appid is None or (self.runtime is not None and self.runtime.present)

    @property
    def runtime_label(self) -> str:
        if self.require_appid is None:
            return "no runtime needed"
        if self.runtime is not None and self.runtime.present:
            return self.runtime.name
        name = KNOWN_RUNTIMES.get(self.require_appid, f"app {self.require_appid}")
        return f"{name} missing"

    def rank_key(self):
        n = self.name.lower()
        ver = _version_numbers(self.version) or _version_numbers(self.name)
        if "experimental" in n or self.version.lower().startswith("experimental"):
            tier = 3
        elif n.startswith("ge-proton") or self.version.lower().startswith("ge-proton"):
            tier = 2
        elif "hotfix" in n or self.version.lower().startswith("hotfix"):
            # Hotfix tracks the current stable: below the newest numbered build, above the previous.
            tier = 1
            ver = (9, 99)
        elif n.startswith("proton"):
            tier = 1
        else:
            tier = 0
        beta = 1 if "beta" in n else 0
        return (1 if self.runtime_ok else 0, tier, ver, -beta)


def _version_numbers(text: str) -> tuple:
    """'proton-10.0-4b' -> (10, 0, 4); 'GE-Proton10-34' -> (10, 34); 'experimental-11.0-2026…' -> (11, 0)."""
    if not text:
        return ()
    t = text.strip().split()[-1] if text.strip() else ""
    m = re.search(r"(\d+)(?:[.-](\d+))?(?:[.-](\d+))?", t)
    if not m:
        return ()
    nums = tuple(int(g) for g in m.groups() if g is not None)
    # 'experimental-11.0-20261112' -> drop the date-like third part
    return tuple(x for x in nums if x < 100000)


def steam_roots() -> List[str]:
    home = os.path.expanduser("~")
    candidates = [
        os.path.join(home, ".local", "share", "Steam"),
        os.path.join(home, ".steam", "steam"),
        os.path.join(home, ".steam", "root"),
        os.path.join(home, ".steam", "debian-installation"),
        os.path.join(home, ".var", "app", "com.valvesoftware.Steam", ".local", "share", "Steam"),
        os.path.join(home, ".var", "app", "com.valvesoftware.Steam", "data", "Steam"),
        os.path.join(home, "snap", "steam", "common", ".local", "share", "Steam"),
        os.path.join(os.environ.get("XDG_DATA_HOME") or os.path.join(home, ".local", "share"), "Steam"),
    ]
    extra = os.environ.get("VICELAUNCHER_STEAM_ROOTS")
    if extra is not None:
        candidates = [p for p in extra.split(os.pathsep) if p]
    seen = set()
    roots = []
    for c in candidates:
        try:
            real = os.path.realpath(c)
        except OSError:
            continue
        if real in seen:
            continue
        if os.path.isdir(os.path.join(real, "steamapps")) or os.path.isdir(os.path.join(real, "compatibilitytools.d")):
            seen.add(real)
            roots.append(real)
    return roots


def library_folders(root: str) -> List[str]:
    libs = [root]
    vdf = _read_vdf(os.path.join(root, "steamapps", "libraryfolders.vdf"))
    folders = vdf_get(vdf, "libraryfolders") or vdf_get(vdf, "LibraryFolders") or {}
    if isinstance(folders, dict):
        for _k, v in folders.items():
            p = vdf_get(v, "path") if isinstance(v, dict) else (v if isinstance(v, str) and "/" in v else None)
            if isinstance(p, str) and p:
                libs.append(p)
    out, seen = [], set()
    for lib in libs:
        real = os.path.realpath(lib)
        if real not in seen and os.path.isdir(os.path.join(real, "steamapps")):
            seen.add(real)
            out.append(real)
    return out


def is_valid_proton_dir(d: str) -> bool:
    script = os.path.join(d, "proton")
    if not os.path.isfile(script):
        return False
    return (os.path.isfile(os.path.join(d, "toolmanifest.vdf"))
            or os.path.isfile(os.path.join(d, "files", "bin", "wine"))
            or os.path.isfile(os.path.join(d, "dist", "bin", "wine")))


def _first_existing(*paths_: str) -> Optional[str]:
    for p in paths_:
        if os.path.isfile(p):
            return p
    return None


def resolve_runtime(appid: str, libraries: Iterable[str]) -> SteamRuntime:
    libs = list(libraries)
    for lib in libs:
        acf = _read_vdf(os.path.join(lib, "steamapps", f"appmanifest_{appid}.acf"))
        installdir = vdf_get(acf, "AppState", "installdir")
        if isinstance(installdir, str) and installdir:
            path = os.path.join(lib, "steamapps", "common", installdir)
            entry = os.path.join(path, "_v2-entry-point")
            if os.path.isfile(entry):
                return SteamRuntime(appid, installdir, path, entry)
    folder = KNOWN_RUNTIMES.get(appid)
    if folder:
        for lib in libs:
            path = os.path.join(lib, "steamapps", "common", folder)
            entry = os.path.join(path, "_v2-entry-point")
            if os.path.isfile(entry):
                return SteamRuntime(appid, folder, path, entry)
    return SteamRuntime(appid, KNOWN_RUNTIMES.get(appid, f"app {appid}"), "", None)


def _read_version_file(d: str) -> str:
    try:
        with open(os.path.join(d, "version"), encoding="utf-8", errors="replace") as f:
            text = f.read().strip()
        # "1794497090 experimental-11.0-20261112-x86_64": the timestamp comes first
        parts = text.split()
        return parts[-1] if parts else ""
    except OSError:
        return ""


def _display_name(d: str) -> str:
    vdf = _read_vdf(os.path.join(d, "compatibilitytool.vdf"))
    tools = vdf_get(vdf, "compatibilitytools", "compat_tools")
    if isinstance(tools, dict):
        for _k, v in tools.items():
            name = vdf_get(v, "display_name") if isinstance(v, dict) else None
            if isinstance(name, str) and name.strip():
                return name.strip()
    return os.path.basename(d.rstrip("/"))


def _make_install(d: str, source: str, libraries: List[str], steam_root: Optional[str]) -> ProtonInstall:
    manifest = _read_vdf(os.path.join(d, "toolmanifest.vdf"))
    appid = vdf_get(manifest, "manifest", "require_tool_appid")
    appid = str(appid) if appid else None
    runtime = resolve_runtime(appid, libraries) if appid else None
    return ProtonInstall(
        name=_display_name(d), path=d, script=os.path.join(d, "proton"),
        version=_read_version_file(d), source=source, require_appid=appid, runtime=runtime,
        wine=_first_existing(os.path.join(d, "files", "bin", "wine"), os.path.join(d, "dist", "bin", "wine")),
        wineserver=_first_existing(os.path.join(d, "files", "bin", "wineserver"),
                                   os.path.join(d, "dist", "bin", "wineserver")),
        steam_root=steam_root)


def discover_protons(roots: Optional[List[str]] = None,
                     system_dirs: Iterable[str] = SYSTEM_COMPAT_DIRS) -> List[ProtonInstall]:
    """Every valid Proton build on this machine, best first."""
    roots = steam_roots() if roots is None else roots
    libraries: List[str] = []
    for r in roots:
        for lib in library_folders(r):
            if lib not in libraries:
                libraries.append(lib)

    found: Dict[str, ProtonInstall] = {}
    primary_root = roots[0] if roots else None

    def consider(d: str, source: str, root: Optional[str]):
        try:
            real = os.path.realpath(d)
        except OSError:
            return
        if real in found or not os.path.isdir(real) or not is_valid_proton_dir(real):
            return
        found[real] = _make_install(real, source, libraries, root or primary_root)

    for r in roots:
        compat = os.path.join(r, "compatibilitytools.d")
        for name in _listdir(compat):
            consider(os.path.join(compat, name), "compatibilitytools.d", r)
    for sysdir in system_dirs:
        sysdir = sysdir.rstrip("/")
        for name in _listdir(sysdir):
            consider(os.path.join(sysdir, name), "system", os.path.dirname(sysdir) or primary_root)
    for lib in libraries:
        common = os.path.join(lib, "steamapps", "common")
        owner = next((r for r in roots if lib in library_folders(r)), primary_root)
        for name in _listdir(common):
            consider(os.path.join(common, name), "steam", owner)

    return sorted(found.values(), key=lambda p: p.rank_key(), reverse=True)


def _listdir(d: str) -> List[str]:
    try:
        return sorted(os.listdir(d))
    except OSError:
        return []


def find_tool(name: str) -> Optional[str]:
    """A helper binary on PATH. Never used for 'proton' (see module docstring)."""
    if name == "proton":
        return None
    return shutil.which(name)


def pick_proton(settings: Settings, protons: Optional[List[ProtonInstall]] = None) -> Optional[ProtonInstall]:
    protons = discover_protons() if protons is None else protons
    want = (settings.proton_version or "auto").strip()
    if want and want.lower() != "auto":
        real = os.path.realpath(os.path.expanduser(want))
        for p in protons:
            if p.path == real or p.name == want:
                return p
        if os.path.isdir(real) and is_valid_proton_dir(real):
            roots = steam_roots()
            libs = [lib for r in roots for lib in library_folders(r)]
            return _make_install(real, "manual", libs, roots[0] if roots else None)
    return protons[0] if protons else None


def candidate_protons(settings: Settings,
                      protons: Optional[List[ProtonInstall]] = None) -> List[ProtonInstall]:
    """Protons to try in order. An explicit choice in Settings gets only that build."""
    protons = discover_protons() if protons is None else protons
    want = (settings.proton_version or "auto").strip()
    if want and want.lower() != "auto":
        picked = pick_proton(settings, protons)
        return [picked] if picked is not None else []
    return list(protons)


# ------------------------------------------------------------------------------- GPU

def has_nvidia_gpu() -> bool:
    if os.path.exists("/proc/driver/nvidia/version"):
        return True
    try:
        for card in os.listdir("/sys/class/drm"):
            vendor = os.path.join("/sys/class/drm", card, "device", "vendor")
            if os.path.isfile(vendor):
                with open(vendor) as f:
                    if f.read().strip().lower() == "0x10de":
                        return True
    except OSError:
        pass
    return False


# ------------------------------------------------------------------------------- command

class PrefixSetupError(RuntimeError):
    """Proton's own prefix preparation failed; another installed Proton may still work."""

    def __init__(self, proton_name: str, code: int) -> None:
        super().__init__(
            f"{proton_name} could not create its prefix (exit code {code}). Its Proton files may be "
            "incomplete: verify or reinstall it in Steam, or pick another Proton in "
            "Settings → Proton & compatibility. See the log.")
        self.proton_name = proton_name
        self.code = code


@dataclass
class LaunchPlan:
    argv: List[str]
    env: Dict[str, str]
    uses_proton: bool
    proton: Optional[ProtonInstall] = None
    compatdata: Optional[str] = None
    wineserver: Optional[str] = None
    runner: str = "native"            # "native", "slr", "proton", "umu", "wine"
    notes: List[str] = field(default_factory=list)
    setup_argv: Optional[List[str]] = None   # one-off Proton prefix preparation, run before argv
    classic_argv: Optional[List[str]] = None  # the Steam-style command, if the prepared overrides are unusable
    signature: str = ""

    @property
    def target_argv(self) -> List[str]:
        """The part of argv that is the port itself (exe and its arguments), for logs."""
        for verb in ("runinprefix", "waitforexitandrun"):
            if self.runner in ("slr", "proton") and verb in self.argv[1:]:
                return self.argv[self.argv.index(verb, 1) + 1:]
        return list(self.argv)

    @property
    def label(self) -> str:
        if not self.uses_proton:
            return "Native Linux"
        if self.runner == "umu":
            return "Proton · umu-run"
        if self.runner == "wine":
            return "Wine · " + (self.argv[0] if self.argv else "wine")
        name = self.proton.name if self.proton else "Proton"
        return f"Proton · {name}" + (" · SLR" if self.runner == "slr" else "")

    @property
    def wineprefix(self) -> Optional[str]:
        return os.path.join(self.compatdata, "pfx") if self.compatdata else None


def parse_env_pairs(text: str) -> Dict[str, str]:
    out: Dict[str, str] = {}
    try:
        items = shlex.split(text or "")
    except ValueError:
        items = (text or "").split()
    for item in items:
        if "=" not in item:
            continue
        k, v = item.split("=", 1)
        k = k.strip()
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*$", k):
            out[k] = v
    return out


def _unique(paths_: Iterable[Optional[str]]) -> List[str]:
    seen, out = set(), []
    for p in paths_:
        if not p:
            continue
        a = os.path.abspath(p)
        if a not in seen:
            seen.add(a)
            out.append(a)
    return out


def _client_install_path(proton: Optional[ProtonInstall]) -> str:
    """The Steam directory Proton expects in STEAM_COMPAT_CLIENT_INSTALL_PATH."""
    root = (proton.steam_root if proton else None) or (steam_roots() or [None])[0]
    if root:
        return root
    if proton:
        parent = os.path.dirname(os.path.realpath(proton.path))
        if os.path.basename(parent) == "compatibilitytools.d":
            return os.path.dirname(parent)
    return ""


def build_proton_command(exe_path: str, argv: List[str], *, settings: Settings, port_dir: str,
                         workdir: str, game_folder: Optional[str], workspace_root: Optional[str],
                         flag_env: Optional[Dict[str, str]] = None,
                         protons: Optional[List[ProtonInstall]] = None,
                         nvidia: Optional[bool] = None,
                         base_env: Optional[Dict[str, str]] = None,
                         proton_override: Optional[ProtonInstall] = None) -> LaunchPlan:
    """The command and environment that run a Windows exe with Proton in an isolated prefix."""
    compatdata = os.path.join(port_dir, "compatdata")
    os.makedirs(compatdata, exist_ok=True)

    proton = proton_override or pick_proton(settings, protons)
    env: Dict[str, str] = dict(base_env if base_env is not None else os.environ)
    notes: List[str] = []

    steam_root = _client_install_path(proton)
    env["STEAM_COMPAT_DATA_PATH"] = compatdata
    # Proton's setup_prefix reads this unconditionally; on a Steam-less machine use its own
    # root when discovered from /usr/share/steam, otherwise an existing fallback directory (#323).
    env["STEAM_COMPAT_CLIENT_INSTALL_PATH"] = steam_root or compatdata
    env["STEAM_COMPAT_INSTALL_PATH"] = os.path.abspath(workdir)
    env["STEAM_COMPAT_APP_ID"] = "0"
    env["SteamAppId"] = "0"
    env["SteamGameId"] = "0"

    home = os.path.realpath(os.path.expanduser("~"))
    mounts = [game_folder, os.path.realpath(game_folder) if game_folder else None,
              workspace_root, port_dir, compatdata, os.path.abspath(workdir)]
    if proton and not proton.path.startswith(home + "/"):
        mounts.append(proton.path)
    env["STEAM_COMPAT_MOUNTS"] = ":".join(_unique(mounts))

    if nvidia is None:
        nvidia = has_nvidia_gpu()
    if nvidia:
        if settings.proton_enable_nvapi:
            env["PROTON_ENABLE_NVAPI"] = "1"
            env["PROTON_HIDE_NVIDIA_GPU"] = "0"
        # Known NVIDIA + vkd3d-proton Linux stability & 4 GiB persistent shader cache defaults
        # (user extra env / port flags applied below can override any of these).
        env.setdefault("VKD3D_DISABLE_EXTENSIONS", "VK_NV_raw_access_chains")
        env.setdefault("VKD3D_CONFIG", "no_descriptor_heap")
        env.setdefault("__GL_SHADER_DISK_CACHE", "1")
        env.setdefault("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1")
        env.setdefault("__GL_SHADER_DISK_CACHE_SIZE", "4294967296")

    env.update(parse_env_pairs(settings.proton_extra_env))
    if flag_env:
        env.update(flag_env)

    if proton is not None and os.path.isfile(proton.script):
        slr = proton.runtime if (proton.runtime and proton.runtime.present) else None
        tool_paths = [proton.path] + ([slr.path] if slr else [])
        env["STEAM_COMPAT_TOOL_PATHS"] = ":".join(tool_paths)
        if slr is not None and settings.proton_use_slr:
            base = [slr.entry_point, "--verb=waitforexitandrun", "--", proton.script]
            runner = "slr"
        else:
            if proton.require_appid and slr is None:
                notes.append(f"{proton.name} wants {proton.runtime_label}; running it without the container. "
                             "Install the runtime in Steam (it installs with any game that uses this Proton).")
            base = [proton.script]
            runner = "proton"

        # Proton's normal verbs start the program through its steam.exe helper, which drops the program's
        # stdout/stderr. To show the port's output, run it with `runinprefix` (Wine in the same prefix and
        # Proton environment). runinprefix skips Proton's prefix setup, and that setup is also where Proton
        # adds the DXVK/VKD3D/NVAPI DLL overrides. So a setup step goes through the normal path first and
        # dumps the environment Proton built (`set > file`); its WINEDLLOVERRIDES is reused for every
        # runinprefix launch until Proton, its version or the Proton/DXVK settings change.
        classic = base + ["waitforexitandrun", exe_path, *argv]
        noop = proton.noop_exe
        capture = settings.proton_capture_output and noop is not None
        signature = prefix_signature(proton, env)
        setup = None
        if capture:
            overrides = prefix_overrides(compatdata, signature)
            if overrides is None:
                setup = base + ["waitforexitandrun", noop, "/c", "set", ">", to_wine_path(_env_dump(compatdata))]
            else:
                env["WINEDLLOVERRIDES"] = overrides
            cmd = base + ["runinprefix", exe_path, *argv]
        else:
            if settings.proton_capture_output:
                notes.append(f"{proton.name} has no built-in cmd.exe; running through steam.exe, so the port's "
                             "own output is not shown.")
            cmd = classic
        return LaunchPlan(cmd, env, True, proton, compatdata, proton.wineserver, runner, notes, setup,
                          classic_argv=classic, signature=signature)

    umu = find_tool("umu-run")
    if umu:
        env["WINEPREFIX"] = os.path.join(compatdata, "pfx")
        env.setdefault("GAMEID", "0")
        return LaunchPlan([umu, exe_path, *argv], env, True, None, compatdata, None, "umu",
                          ["No Steam Proton found; using umu-run."])

    wine = find_tool("wine")
    if wine:
        env["WINEPREFIX"] = os.path.join(compatdata, "pfx")
        os.makedirs(env["WINEPREFIX"], exist_ok=True)
        return LaunchPlan([wine, exe_path, *argv], env, True, None, compatdata, find_tool("wineserver"),
                          "wine", ["No Steam Proton found; using the system Wine."])

    raise RuntimeError(
        "This port is a Windows program and needs Proton, but no Proton was found. In Steam, open "
        "Library, search for \"Proton Experimental\" (or any Proton) and install it, then launch again. "
        "A Proton you installed elsewhere (e.g. GE-Proton in ~/.steam/root/compatibilitytools.d) can be "
        "picked in Settings → Proton & compatibility.")


PREFIX_MARKER = ".vicelauncher-prefix.json"
_SIGNATURE_PREFIXES = ("PROTON_", "DXVK_", "VKD3D_", "WINEDLLOVERRIDES", "STEAM_COMPAT_CONFIG")


def prefix_signature(proton: ProtonInstall, env: Dict[str, str]) -> str:
    """What decides Proton's prefix setup: the build, and every Proton/DXVK switch in the environment."""
    import json
    keys = sorted(k for k in env if k.startswith(_SIGNATURE_PREFIXES))
    return json.dumps({"proton": proton.path, "version": proton.version, "env": {k: env[k] for k in keys}},
                      sort_keys=True)


def _env_dump(compatdata: str) -> str:
    return os.path.join(compatdata, "vicelauncher-env.txt")


def prefix_overrides(compatdata: str, signature: str) -> Optional[str]:
    """The DLL overrides recorded when this prefix was prepared with this signature; None means 'prepare'."""
    import json
    try:
        if not os.path.isdir(os.path.join(compatdata, "pfx")):
            return None
        with open(os.path.join(compatdata, PREFIX_MARKER), encoding="utf-8") as f:
            data = json.load(f)
        if data.get("signature") != signature or not isinstance(data.get("overrides"), str):
            return None
        return data["overrides"]
    except (OSError, ValueError):
        return None


def parse_env_dump(text: str) -> Dict[str, str]:
    out: Dict[str, str] = {}
    for line in text.replace("\r", "").split("\n"):
        if "=" in line and not line.startswith("="):
            k, v = line.split("=", 1)
            out[k.strip().upper()] = v
    return out


def mark_prefix_ready(plan: LaunchPlan) -> bool:
    """After the setup step: read the environment Proton built, record its DLL overrides, apply them to plan.

    False when the dump is missing or has no overrides; the caller then launches the classic way."""
    import json
    if plan.proton is None or not plan.compatdata:
        return False
    dump = _env_dump(plan.compatdata)
    try:
        with open(dump, encoding="utf-8", errors="replace") as f:
            env = parse_env_dump(f.read())
    except OSError:
        return False
    finally:
        try:
            os.remove(dump)
        except OSError:
            pass
    overrides = env.get("WINEDLLOVERRIDES", "")
    if not overrides.strip():
        return False
    try:
        with open(os.path.join(plan.compatdata, PREFIX_MARKER), "w", encoding="utf-8") as f:
            json.dump({"signature": plan.signature, "overrides": overrides}, f, indent=2)
    except OSError:
        pass
    plan.env["WINEDLLOVERRIDES"] = overrides
    return True


DXC_FILES = ("dxcompiler.dll", "dxil.dll")


def _dxc_cache_dir() -> str:
    return os.path.join(paths.local_root(), "cache", "dxc")


def _download_dxc_to_cache(cache_dir: str, log: Optional[Callable[[str], None]] = None) -> bool:
    """Fetch Microsoft's x64 dxcompiler.dll + dxil.dll once into ViceLauncher's cache."""
    try:
        status, _h, raw = http.request(
            "https://api.github.com/repos/microsoft/DirectXShaderCompiler/releases/latest",
            {"Accept": "application/vnd.github+json"}, timeout=15)
        if status != 200:
            return False
        assets = json.loads(raw.decode("utf-8", errors="replace")).get("assets") or []
        zip_asset = next(
            (a for a in assets if isinstance(a, dict)
             and (a.get("name") or "").lower().startswith("dxc_")
             and (a.get("name") or "").lower().endswith(".zip")
             and a.get("browser_download_url")),
            None,
        )
        if zip_asset is None:
            return False
        if log:
            log(f"Downloading Microsoft DXC ({zip_asset['name']}) for Proton shader compilation…")
        os.makedirs(cache_dir, exist_ok=True)
        with tempfile.NamedTemporaryFile(suffix=".zip", delete=False) as tf:
            tmp_zip = tf.name
        try:
            http.download(zip_asset["browser_download_url"], tmp_zip, timeout=60)
            extracted = 0
            with zipfile.ZipFile(tmp_zip) as zf:
                for member in zf.namelist():
                    norm = member.replace("\\", "/").lower()
                    for dll in DXC_FILES:
                        if norm == f"bin/x64/{dll}":
                            with open(os.path.join(cache_dir, dll), "wb") as out:
                                out.write(zf.read(member))
                            extracted += 1
            return extracted == len(DXC_FILES)
        finally:
            try:
                os.unlink(tmp_zip)
            except OSError:
                pass
    except Exception as ex:
        if log:
            log(f"Note: could not fetch Microsoft DXC ({ex}); continuing without it.")
        return False


def ensure_dxc_in_prefix(compatdata: str, log: Optional[Callable[[str], None]] = None) -> bool:
    """Install Microsoft's x64 dxcompiler.dll + dxil.dll into the prefix's system32 when missing.

    Wine's built-in d3dcompiler_47 omits [RootSignature] attributes, which leaves two-plane
    composers black under Proton unless dxcompiler.dll is present.
    """
    sys32 = os.path.join(compatdata, "pfx", "drive_c", "windows", "system32")
    if not os.path.isdir(sys32):
        return False
    if all(os.path.isfile(os.path.join(sys32, f)) for f in DXC_FILES):
        return True
    cache = _dxc_cache_dir()
    if not all(os.path.isfile(os.path.join(cache, f)) for f in DXC_FILES):
        if not _download_dxc_to_cache(cache, log):
            return False
    try:
        for dll in DXC_FILES:
            shutil.copy2(os.path.join(cache, dll), os.path.join(sys32, dll))
        if log:
            log("Installed dxcompiler.dll and dxil.dll into Proton prefix.")
        return True
    except OSError as ex:
        if log:
            log(f"Note: could not copy DXC into prefix ({ex}).")
        return False


def kill_wineserver(plan: LaunchPlan, timeout: float = 10) -> bool:
    """`wineserver -k` for the port's prefix, so no Wine process outlives Stop."""
    if not plan.uses_proton or not plan.wineprefix:
        return False
    server = plan.wineserver
    if not server or not os.path.isfile(server):
        return False
    env = dict(plan.env)
    env["WINEPREFIX"] = plan.wineprefix
    try:
        subprocess.run([server, "-k"], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=timeout, check=False)
        return True
    except (OSError, subprocess.TimeoutExpired):
        return False


def native_tool_path(protons: List, path: Optional[str] = None) -> str:
    """Add a Proton's Wine bin to a native port's PATH when the host has no wine/wineserver.

    A native Linux port can still call `wine` for one helper (Larpcity installs a Windows
    d3dcompiler into its prefix). SteamOS and Bazzite ship Proton but not a distribution Wine,
    so the call died with "wineserver not found" (#178).
    """
    current = path if path is not None else (os.environ.get("PATH") or "")

    def has(name: str) -> bool:
        return any(folder and os.path.isfile(os.path.join(folder, name))
                   for folder in current.split(os.pathsep))

    if has("wine") and has("wineserver"):
        return current
    for item in protons or []:
        wine = getattr(item, "wine", None) or ""
        server = getattr(item, "wineserver", None) or ""
        if wine and server and os.path.isfile(wine) and os.path.isfile(server):
            return os.path.dirname(wine) + os.pathsep + current
    return current


def describe(protons: List[ProtonInstall]) -> List[str]:
    return [f"{p.name} [{p.version or '?'}] · {p.source} · needs {p.require_appid or '-'} → "
            f"{p.runtime_label} · {p.path}" for p in protons]
