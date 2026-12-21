"""Data model mirroring Model/*.cs, serialised with the same camelCase JSON the C# app writes.

Unknown keys are kept on round-trip so a settings.json written by a newer (or the Windows) build is
never silently trimmed.
"""

from __future__ import annotations

import dataclasses
import datetime as _dt
import os
import re
from dataclasses import dataclass, field
from typing import Any, Optional


def camel(name: str) -> str:
    head, *rest = name.split("_")
    return head + "".join(p[:1].upper() + p[1:] for p in rest)


class JsonModel:
    """Dataclass mixin: camelCase (de)serialisation, case-insensitive on read, extras preserved."""

    # attributes that are derived and written for compatibility, never read back
    _computed: tuple = ()

    def to_json(self) -> dict:
        out: dict = dict(getattr(self, "_extra", {}) or {})
        for f in dataclasses.fields(self):
            if f.name.startswith("_"):
                continue
            out[camel(f.name)] = _encode(getattr(self, f.name))
        for name in self._computed:
            out[camel(name)] = getattr(self, name)
        return out

    @classmethod
    def from_json(cls, data: Any):
        obj = cls()
        if not isinstance(data, dict):
            return obj
        lookup = {k.lower(): k for k in data}
        known = set()
        for f in dataclasses.fields(cls):
            if f.name.startswith("_"):
                continue
            key = lookup.get(camel(f.name).lower())
            if key is None:
                continue
            known.add(key)
            setattr(obj, f.name, _decode(cls, f, data[key], getattr(obj, f.name)))
        computed = {camel(n).lower() for n in cls._computed}
        obj._extra = {k: v for k, v in data.items() if k not in known and k.lower() not in computed}
        return obj


def _encode(value):
    if isinstance(value, JsonModel):
        return value.to_json()
    if isinstance(value, list):
        return [_encode(v) for v in value]
    return value


def _decode(cls, f, raw, default):
    hint = _ITEM_TYPES.get((cls.__name__, f.name))
    if hint is not None:
        if not isinstance(raw, list):
            return []
        return [hint.from_json(x) for x in raw if isinstance(x, dict)]
    sub = _SUB_TYPES.get((cls.__name__, f.name))
    if sub is not None:
        return sub.from_json(raw) if isinstance(raw, dict) else sub()
    if raw is None:
        return None if f.default is None else default
    if isinstance(default, bool):
        return bool(raw)
    if isinstance(default, int) and not isinstance(default, bool):
        try:
            return int(raw)
        except (TypeError, ValueError):
            return default
    if isinstance(default, list):
        return list(raw) if isinstance(raw, list) else default
    return raw


# ---------------------------------------------------------------------------------------- settings

@dataclass
class Settings(JsonModel):
    game_folder: Optional[str] = None
    workspace_root: Optional[str] = None
    theme: str = "dark"
    christmas_decorations: bool = True   # off automatically from Jan 2; toggle also turns them off
    reduced_motion: bool = False         # turn off decorative tab, hover and page transitions
    selected_port: Optional[str] = None
    favorite_port: Optional[str] = None   # the one port pinned to the Play screen
    recent_ports: list = field(default_factory=list)  # newest first, the Play screen reads the first four
    last_tab: str = "play"                # the tab currently open
    start_tab: str = "play"               # "play" or "ports": the one to open on
    check_interval_minutes: int = 60
    check_on_start: bool = True
    auto_update_ports: bool = False
    auto_update_app: bool = False
    minimise_on_launch: bool = False
    show_console: bool = True
    auto_save_backups: bool = True         # zip each port's saves automatically
    auto_save_before: bool = True          # before each play
    auto_save_after: bool = False          # after each session
    auto_save_keep: int = 5                # automatic backups kept per port
    session_reports: bool = True           # keep a frame-rate report for each play
    session_system: bool = True            # sample CPU/RAM/VRAM during a session
    session_screenshots: bool = True       # take screenshots while a port runs
    session_shot_minutes: float = 12.0     # how often one is taken, in minutes
    keep_in_tray: bool = False             # closing the window keeps checks running in the tray
    gpu_adapter: Optional[str] = None      # fixed GPU for fit scores; None uses automatic
    notify_new_ports: bool = True
    seen_hardlink_notice: bool = False
    known_ports: list = field(default_factory=list)
    last_check_utc: str = ""

    # --- 1.1 settings (the Windows build writes the same names)
    output_folder: Optional[str] = None   # reports, save exports, diagnostics; empty means the data folder
    cache_folder: Optional[str] = None    # port cache (Larp shaders, pipelines); empty means ~/.cache/larp
    shared_saves: bool = False            # one save folder for every port
    log_level: str = "normal"             # RUST_LOG level handed to Rust ports
    star_asked: bool = False              # the one-time "leave a star" question was asked
    table_height: int = 0                 # width of the port rail in pixels; 0 keeps the default

    # --- 1.2 settings: the public board (the Windows build writes the same names)
    # --- PortWatch-only migration (source switches were removed from the UI; old settings keys are ignored)
    portwatch_migration_done: bool = False
    legacy_ports_enabled: bool = False    # show old PortWatch/legacy ports; installed ones always stay
    hide_buildwatch_ports: bool = False   # hide every outdated Build Watch-only port except installed ones
    old_ports_reset_done: bool = False    # one-time switch-off of both old lists for existing installs
    show_buildwatch_ports: bool = False   # show the saved 2026-12-17 Build Watch ports, deduplicated against PortWatch

    # A repository link that replaces the shipped one, per port: owner/name or a full URL.
    repo_overrides: dict = field(default_factory=dict)

    # A save folder the user chose for a port, replacing the one its recipe names.
    save_overrides: dict = field(default_factory=dict)

    # Warning cards dismissed per port, keyed by warning kind and text. A changed warning shows again.
    dismissed_notices: dict = field(default_factory=dict)

    # A release tag the user chose for a port; empty means the recipe's newest/stable rule.
    port_versions: dict = field(default_factory=dict)

    # The asset the user chose for a port (AMD/NVIDIA, Windows/Linux), by file name. A release can
    # carry several builds; installs keep picking this one. Empty means the recipe's own rule.
    port_assets: dict = field(default_factory=dict)

    share_data: Optional[bool] = None     # None = never asked, True = sharing, False = refused
    share_asked_version: Optional[str] = None   # the version that last asked, so it asks once per update
    appimage_notice_version: Optional[str] = None  # the AppImage update note was shown for this version
    install_id: Optional[str] = None      # the random id this install is counted by
    board_url: Optional[str] = None       # empty means the real board; a test build points elsewhere

    # A proxy for the launcher's requests and the tools an install runs. The Windows build writes
    # the same names.
    proxy_enabled: bool = False
    proxy_url: str = ""

    # Local MCP server for Claude Code / OpenCode (off by default, loopback only).
    mcp_enabled: bool = False
    mcp_port: int = 8765

    # --- Linux / Proton additions (safe defaults; the Windows build ignores them)
    proton_version: str = "auto"          # "auto" or an absolute Proton directory
    proton_use_slr: bool = True           # run inside the Steam Linux Runtime container
    proton_enable_nvapi: bool = True      # DLSS / NVAPI on NVIDIA cards
    proton_extra_env: str = ""            # KEY=VALUE pairs, shell-split
    proton_capture_output: bool = True    # runinprefix after a prefix-setup step, so output reaches the console

    # --- Steam Deck (None = automatic on a Deck; True/False pins the layout on or off)
    deck_layout: Optional[bool] = None

    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class FileStamp(JsonModel):
    rel: str = ""
    size: int = 0
    mtime: int = 0
    _extra: dict = field(default_factory=dict, repr=False)


READY_PHASES = ("Ready", "Running", "Stopped")


def looks_private(name: str) -> bool:
    """A build its author has not published. The tracker marks it "kelvaroq (private)"."""
    return "(private)" in (name or "").lower()


@dataclass
class PortState(JsonModel):
    phase: str = "NotInstalled"
    last_error: Optional[str] = None
    installed_at: Optional[str] = None     # ISO-8601 UTC, as System.Text.Json writes DateTime
    game_root: Optional[str] = None
    exe: Optional[str] = None
    work_dir: Optional[str] = None
    installed_ref: Optional[str] = None
    ref_kind: str = ""
    shaders_prepared_for: Optional[str] = None   # the installed build the warm-up was last run for
    shaders_prepared_at: Optional[str] = None    # ISO-8601 UTC
    snapshot: list = field(default_factory=list)
    runs: int = 0                          # times this port was started from the launcher
    playtime_seconds: int = 0              # total time this port has run from the launcher
    last_run_utc: Optional[str] = None     # ISO-8601 UTC, set when the launcher starts it
    review_asked: bool = False             # the "you have run this three times" question was asked
    _extra: dict = field(default_factory=dict, repr=False)

    _computed = ("is_ready", "can_launch")

    @property
    def is_ready(self) -> bool:
        return self.phase in READY_PHASES

    @property
    def can_launch(self) -> bool:
        return self.is_ready and bool(self.exe) and os.path.isfile(self.exe)

    def fail_install(self, error: str, previous_phase: str) -> None:
        """A failed update must not take Play away from a port that still has a runnable build."""
        self.last_error = error
        self.phase = previous_phase
        if self.can_launch:
            return
        self.phase = "Failed"

    def installed_at_dt(self) -> Optional[_dt.datetime]:
        return parse_utc(self.installed_at)


# ---------------------------------------------------------------------------------------- recipe

FLAG_KINDS = ("Switch", "Value", "Env")


@dataclass
class FlagOption(JsonModel):
    key: str = ""
    label: str = ""
    desc: str = ""
    kind: str = "Switch"
    default: Optional[str] = None
    is_checked: bool = False
    value: Optional[str] = None
    off_value: Optional[str] = None
    section: str = "Options"
    _extra: dict = field(default_factory=dict, repr=False)

    @classmethod
    def from_json(cls, data):
        obj = super().from_json(data)
        k = obj.kind
        if isinstance(k, int):
            obj.kind = FLAG_KINDS[k] if 0 <= k < len(FLAG_KINDS) else "Switch"
        else:
            match = [x for x in FLAG_KINDS if x.lower() == str(k).lower()]
            obj.kind = match[0] if match else "Switch"
        if obj.default is not None and not isinstance(obj.default, str):
            obj.default = str(obj.default)
        return obj


@dataclass
class SourceSpec(JsonModel):
    type: str = "git"
    asset: str = "*"
    dest: str = "app"
    tag: str = ""          # for type "release": a tag glob for its own channel, e.g. *-linux
    url: str = ""          # for type "url": a file the launcher hosts itself
    sha256: str = ""       # for type "url": the file's hash, checked before anything uses it
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class PrepFile(JsonModel):
    """A file the port needs at build time but does not ship (its asset policy forbids it)."""
    path: str = ""
    url: str = ""
    sha256: str = ""
    windows_only: bool = False   # VODKA's Agility runtime: Linux uses vkd3d-proton instead
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class PrepSpec(JsonModel):
    type: str = "none"
    args: str = ""
    files: list = field(default_factory=list)
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class RunSpec(JsonModel):
    exe: str = ""
    args: str = ""
    working_dir: str = ""
    stdin: str = ""
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class ShaderPrepSpec(JsonModel):
    """The optional "warm the shader cache" command from a recipe (Windows: ShaderPrepSpec)."""
    exe: str = ""
    args: str = ""
    env: str = ""
    label: str = "Prepare shaders"
    _extra: dict = field(default_factory=dict, repr=False)

    @property
    def is_configured(self) -> bool:
        return bool((self.exe or "").strip())


@dataclass
class RecipeNotice(JsonModel):
    """A known-issue caution with a page that has the fixes (Windows: RecipeNotice)."""
    title: str = ""
    text: str = ""
    url: str = ""
    link: str = ""
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class LaunchPreset(JsonModel):
    """A named set of environment variables and extra arguments (Windows: LaunchPreset)."""
    name: str = ""
    env: dict = field(default_factory=dict)
    args: str = ""
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class Recipe(JsonModel):
    id: str = ""
    buildwatch: str = ""    # the name Build Watch uses, for a recipe with no repository of its own
    display: str = ""       # the name the launcher shows, when it differs from the tracker's
    buildwatch_alias: list = field(default_factory=list)  # old Build Watch names for the same build
    repo: str = ""
    homepage: str = ""      # where the project lives when it is not on GitHub
    clone: str = ""         # the URL git clones, when the repository is a mirror
    branch: str = "main"
    readme: str = "README.md"
    source: SourceSpec = field(default_factory=SourceSpec)
    prep: PrepSpec = field(default_factory=PrepSpec)
    run: RunSpec = field(default_factory=RunSpec)
    flags: list = field(default_factory=list)
    writable: list = field(default_factory=list)
    files: list = field(default_factory=list)   # [{path, text}] written before the build
    setup_tools: list = field(default_factory=list)  # commands the project's setup.sh needs
    setup_pkgconfig: list = field(default_factory=list)  # pkg-config modules its setup.sh checks
    linux_compiler: bool = False  # Linux: install Microsoft's verified d3dcompiler_47.dll for ray tracing
    linux_env: dict = field(default_factory=dict)  # Linux-only environment variables for every launch
    gpu_env: str = ""  # env variable the launcher sets when the user picked a specific GPU adapter

    # A port that ships separate Windows and Linux packages: the Linux front end uses these instead
    # of source/run when they are present. The Windows build ignores them.
    source_linux: Optional[SourceSpec] = None
    run_linux: Optional[RunSpec] = None
    notes: str = ""
    shader_prep: ShaderPrepSpec = field(default_factory=ShaderPrepSpec)
    saves: str = ""
    saves_linux: str = ""   # a native Linux package may keep saves outside the port folder
    presets: list = field(default_factory=list)
    links: list = field(default_factory=list)   # [{label, url}] pages for files the port needs
    notice: RecipeNotice = field(default_factory=RecipeNotice)  # a caution with the page that fixes it
    linux_badge: bool = False   # show NATIVE LINUX even though the port installs on Windows too
    linux_fit: int = 0          # the fit this port gets on Linux when linux_badge is set
    vram: int = 0   # GB of video memory the build is tuned for; 0 when it does not say
    _extra: dict = field(default_factory=dict, repr=False)

    @property
    def _has_scheme(self) -> bool:
        return "://" in (self.repo or "")

    @property
    def _is_radicle(self) -> bool:
        return (self.repo or "").strip().lower().startswith("rad:")

    @property
    def _is_forge_path(self) -> bool:
        """A host path written without its scheme, such as git.gtahub.st/owner/name."""
        if self._has_scheme or self._is_radicle:
            return False
        parts = [p for p in (self.repo or "").strip().rstrip("/").split("/") if p]
        return len(parts) >= 3 and "." in parts[0]

    @property
    def is_url(self) -> bool:
        """A port normally lives on GitHub as "owner/name"; a full or host path is elsewhere."""
        return self._has_scheme or self._is_forge_path or self._is_radicle

    @staticmethod
    def _radicle_parts(text: str) -> tuple:
        """(repository id, seed host) from rad:<id>[@<host>]; the default host is the network seed."""
        raw = (text or "").strip()
        if raw.lower().startswith("rad:"):
            raw = raw[4:]
        rid, _, host = raw.partition("@")
        return rid.strip(), (host.strip() or "iris.radicle.network")

    @property
    def _radicle_web_url(self) -> str:
        rid, host = self._radicle_parts(self.repo or "")
        if not rid:
            return ""
        from urllib.parse import quote
        return f"https://radicle.network/nodes/{host}/{quote('rad:' + rid, safe='')}"

    @property
    def _repo_base_url(self) -> str:
        repo = (self.repo or "").strip().rstrip("/")
        if not repo:
            return ""
        if self._is_radicle:
            return self._radicle_web_url
        if not self._has_scheme:
            repo = ("https://" if self._is_forge_path else "https://github.com/") + repo
        return repo[:-4] if repo.lower().endswith(".git") else repo

    @property
    def clone_url(self) -> str:
        source = (self.clone or "").strip() or (self.repo or "").strip()
        if not source:
            return ""
        if source.lower().startswith("rad:"):
            rid, host = self._radicle_parts(source)
            return f"https://{host}/rad:{rid}.git" if rid else ""
        if "://" not in source:
            source = ("https://" if self._is_forge_path and not (self.clone or "").strip()
                      else "https://github.com/") + source
        base = source.rstrip("/")
        return base if base.lower().endswith(".git") else base + ".git"

    @property
    def web_url(self) -> str:
        if (self.homepage or "").strip():
            return self.homepage.strip()
        return self._repo_base_url

    @property
    def readme_url(self) -> str:
        repo = (self.repo or "").strip().rstrip("/")
        if not repo or self._is_radicle:
            return ""
        if self._has_scheme:
            lower = repo.lower()
            marker = lower.find("github.com/")
            if marker >= 0:
                return f"https://raw.githubusercontent.com/{repo[marker + len('github.com/'):]}/{self.branch}/{self.readme}"
            return f"{self._repo_base_url}/raw/branch/{self.branch}/{self.readme}"
        if self._is_forge_path:
            return f"{self._repo_base_url}/raw/branch/{self.branch}/{self.readme}"
        return f"https://raw.githubusercontent.com/{repo}/{self.branch}/{self.readme}"


@dataclass
class RunnerEntry(JsonModel):
    """A port the tracker does not list: shipped with the build, cached from the remote list, or added by the user."""
    id: str = ""
    name: str = ""
    repo: str = ""
    branch: str = "main"
    approach: str = "Custom runner"
    gpu: list = field(default_factory=list)
    notes: str = ""
    platform: str = ""    # "linux" for a native Linux build: listed only there, and rated high
    verified: bool = False   # checked by this launcher's maintainers
    linux_fit: int = 0       # the fit floor on Linux; 0 uses the platform default
    # Measured numbers for a runner the tracker does not score (fps absolute, the rest 0-1).
    fps: float = 0.0
    render: float = 0.0
    story: float = 0.0
    stability: float = 0.0
    percent: float = 0.0
    recipe: "Recipe" = field(default_factory=lambda: Recipe())
    _extra: dict = field(default_factory=dict, repr=False)


@dataclass
class PortPrefs(JsonModel):
    """per-port launch overrides (Windows: PortPrefs in the same prefs.json)."""
    active_preset: str = ""
    presets: list = field(default_factory=list)
    env: dict = field(default_factory=dict)
    args: str = ""
    shader_exe: str = ""
    shader_args: str = ""
    _extra: dict = field(default_factory=dict, repr=False)


_ITEM_TYPES = {
    ("PortState", "snapshot"): FileStamp,
    ("Recipe", "flags"): FlagOption,
    ("Recipe", "presets"): LaunchPreset,
    ("PrepSpec", "files"): PrepFile,
    ("PortPrefs", "presets"): LaunchPreset,
}
_ITEM_TYPES = {k: v for k, v in _ITEM_TYPES.items() if v is not None}
_SUB_TYPES = {
    ("Recipe", "source"): SourceSpec,
    ("Recipe", "source_linux"): SourceSpec,
    ("Recipe", "prep"): PrepSpec,
    ("Recipe", "run"): RunSpec,
    ("Recipe", "run_linux"): RunSpec,
    ("Recipe", "shader_prep"): ShaderPrepSpec,
    ("Recipe", "notice"): RecipeNotice,
    ("RunnerEntry", "recipe"): Recipe,
}


# ---------------------------------------------------------------------------------------- tracker

@dataclass
class GroundworkInfo:
    loader: float = 0
    shaders: float = 0
    graphics: float = 0
    proven: float = 0


@dataclass
class Effort:
    id: str = ""
    name: str = ""
    repo: str = ""
    platform: str = ""    # "linux" when the build is native to Linux
    linux_fit: int = 0    # the fit floor on Linux for a native build
    linux_badge: bool = False   # show NATIVE LINUX for a port that also installs on Windows
    repo_gone: bool = False   # the repository is gone: NUKED, no download, an install is kept
    approach: str = ""
    target: str = ""
    summary: str = ""
    gpu: list = field(default_factory=list)
    highlights: list = field(default_factory=list)
    blockers: list = field(default_factory=list)
    based_on: list = field(default_factory=list)
    fps: float = 0
    story: float = 0
    render: float = 0
    stability: float = 0
    loads: float = 0
    boots: float = 0
    menu: float = 0
    world: float = 0
    playable: float = 0
    groundwork: Optional[GroundworkInfo] = None
    manual_score: Optional[float] = None
    nuked: bool = False
    stars: int = 0
    missing: bool = False
    proof_url: str = ""
    rank: int = 0
    percent: float = 0
    fit: int = 0
    vram: int = 0                    # GB the build is tuned for, from its recipe; 0 unknown
    from_hails: bool = False
    from_buildwatch: bool = False   # carried by buildwatch.online, whose numbers win
    from_portwatch: bool = False    # carried by PortWatch's tracker/Lab data
    legacy: bool = False            # kept from the old Build Watch list by the user's migration choice
    verified: bool = False          # the source has run this build itself
    vram_gb: float = 0              # measured VRAM use, GB; 0 when PortWatch has no reading
    ram_gb: float = 0               # measured system RAM use, GB; 0 when unmeasured
    memory_score: float = 0         # PortWatch Lab memory track, 0-1
    retired: bool = False           # no longer supported; shown only when it is installed
    board_reviews: int = 0          # reviews the Vice Board carries for this port
    board_verdict: float = 0        # the board's mean verdict for it, out of five; 0 when none
    trend: int = 0                  # +1 up since yesterday, -1 down, 0 unchanged

    def mark_buildwatch_only(self) -> None:
        """Marks a port that is not carried by PortWatch as old Build Watch data."""
        self.from_buildwatch = True
        self.legacy = True
        self.percent = 0
        self.manual_score = None

    @property
    def gpu_text(self) -> str:
        return "/".join(self.gpu) if self.gpu else "any GPU"


# ---------------------------------------------------------------------------------------- machine

@dataclass
class Rig:
    gpu_name: str = "Unknown GPU"
    gpu_vendor: str = "Unknown"
    vram_gb: int = 0
    cpu: str = "Unknown CPU"
    ram_gb: int = 0
    os: str = "Linux"

    @property
    def summary(self) -> str:
        return f"{self.gpu_name} · {self.vram_gb} GB · {self.cpu} · {self.ram_gb} GB RAM"


@dataclass
class GameFolderScan:
    folder: str = ""
    exe: Optional[str] = None
    has_config: bool = False
    file_count: int = 0
    total_bytes: int = 0
    rpf_count: int = 0

    @property
    def looks_like_game(self) -> bool:
        return self.exe is not None or self.has_config or self.rpf_count > 0

    @property
    def summary(self) -> str:
        if not self.looks_like_game:
            return "No GTA VI files found in this folder."
        parts = []
        if self.exe is not None:
            parts.append(os.path.basename(self.exe))
        if self.rpf_count > 0:
            parts.append(f"{self.rpf_count} .rpf")
        parts.append(f"{self.file_count} files")
        parts.append(f"{self.total_bytes / 1024 / 1024 / 1024:.1f} GB")
        return " · ".join(parts)


# ---------------------------------------------------------------------------------------- helpers

def utc_now() -> _dt.datetime:
    return _dt.datetime.now(_dt.timezone.utc)


def christmas_season_active(today: Optional[_dt.date] = None) -> bool:
    """Nov 15 through Jan 1: when the decorations and their settings toggle are shown."""
    day = today or _dt.date.today()
    return (day.month == 11 and day.day >= 15) or day.month == 12 or (day.month == 1 and day.day == 1)


def christmas_active(settings: Settings, today: Optional[_dt.date] = None) -> bool:
    """The subtle Christmas ornaments: user toggle on and in the seasonal window."""
    if not getattr(settings, "christmas_decorations", True):
        return False
    return christmas_season_active(today)


def utc_iso(when: Optional[_dt.datetime] = None) -> str:
    when = when or utc_now()
    return when.astimezone(_dt.timezone.utc).isoformat().replace("+00:00", "Z")


def parse_utc(text: Optional[str]) -> Optional[_dt.datetime]:
    if not text:
        return None
    s = str(text).strip()
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    # .NET writes up to seven fractional digits; Python accepts six.
    s = re.sub(r"(\.\d{6})\d+", r"\1", s)
    try:
        dt = _dt.datetime.fromisoformat(s)
    except ValueError:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=_dt.timezone.utc)
    return dt.astimezone(_dt.timezone.utc)


def fmt0(x: float) -> str:
    """C#'s "0" format: round half away from zero."""
    import math
    return str(int(math.floor(abs(x) + 0.5)) * (1 if x >= 0 else -1))


def fmt1(x: float) -> str:
    """C#'s "0.#" format: at most one decimal, no trailing zero."""
    import math
    v = math.floor(abs(x) * 10 + 0.5) / 10 * (1 if x >= 0 else -1)
    text = f"{v:.1f}"
    return text[:-2] if text.endswith(".0") else text


def fmt_playtime(seconds: int) -> str:
    """The same words as PortState.FormatPlaytime on Windows."""
    if not seconds or seconds < 60:
        return "\u2013"
    if seconds < 3600:
        return f"{seconds // 60} min"
    hours = seconds / 3600
    return f"{hours:.1f} h" if hours < 10 else f"{hours:.0f} h"


def ago(utc: Optional[_dt.datetime]) -> str:
    if utc is None:
        return "never"
    span = (utc_now() - utc).total_seconds()
    if span < 45:
        return "just now"
    if span < 3600:
        return f"{int(span // 60)} min ago"
    if span < 86400:
        return f"{int(span // 3600)} h ago"
    return f"{int(span // 86400)} d ago"
