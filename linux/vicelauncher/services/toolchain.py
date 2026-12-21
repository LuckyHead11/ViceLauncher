"""Toolchain: git, cargo/rustup and the MinGW cross-linker that source builds need on Linux.

The ports are Windows programs, so a source build cross-compiles for x86_64-pc-windows-gnu and
runs the result with Proton. Nothing here installs system packages: a missing system tool comes
back as an error that names the exact command for this distribution.
"""

from __future__ import annotations

import os
import platform
import re
import shlex
import shutil
import tarfile
import tempfile
from typing import Callable, Dict, List, Optional, Tuple

from .cancel import CancelToken
from . import fs_util, http, paths
from .launcher import run, run_capture, tool_path, which

WINDOWS_TARGET = "x86_64-pc-windows-gnu"
MINGW_GCC = "x86_64-w64-mingw32-gcc"
# A Linux-hosted cross toolchain that lives in the user's home: no root, and no space taken from a
# small root partition (SteamOS keeps 5 GB there). llvm-mingw's gcc wrapper drives clang and lld.
MINGW_DIST = ("https://github.com/mstorsjo/llvm-mingw/releases/download/20261117/"
              "llvm-mingw-20261117-ucrt-ubuntu-22.04-x86_64.tar.xz")
MINGW_DIST_SHA256 = "e7a15a49a2ea95e9f3d8a9d0cfabe5052a4b10fb4777cc54de5a8c27b64bb701"
RUSTUP_DIST = "https://static.rust-lang.org/rustup/dist"


def os_release() -> Dict[str, str]:
    out: Dict[str, str] = {}
    try:
        with open("/etc/os-release", encoding="utf-8") as f:
            for line in f:
                if "=" in line:
                    k, v = line.rstrip("\n").split("=", 1)
                    out[k] = v.strip().strip('"')
    except OSError:
        pass
    return out


def _family() -> str:
    rel = os_release()
    ids = " ".join([rel.get("ID", ""), rel.get("ID_LIKE", "")]).lower()
    if any(x in ids for x in ("fedora", "rhel", "centos", "nobara", "bazzite")):
        return "fedora"
    if any(x in ids for x in ("debian", "ubuntu", "mint", "pop")):
        return "debian"
    if any(x in ids for x in ("arch", "manjaro", "endeavour", "cachyos", "steamos")):
        return "arch"
    if any(x in ids for x in ("suse", "opensuse")):
        return "suse"
    return "other"


# Images whose /usr is a read-only snapshot: Bazzite, Silverblue, Kinoite, Aurora, Bluefin, SteamOS.
IMMUTABLE_IDS = ("bazzite", "silverblue", "kinoite", "sericea", "onyx", "aurora", "bluefin",
                 "ublue-os", "fedora-atomic", "steamos")


def immutable_image() -> bool:
    """True on an image where `dnf install` is undone at the next update or refuses to run."""
    try:
        if os.path.exists("/run/ostree-booted"):
            return True
    except OSError:
        pass
    return os_release().get("ID", "").strip().lower() in IMMUTABLE_IDS


def immutable_install_hint(packages) -> str:
    """The layering command this immutable image actually takes, as one line to run."""
    info = os_release()
    joined = " ".join(packages)
    ident = " ".join((info.get("ID", ""), info.get("ID_LIKE", ""), info.get("VARIANT_ID", ""))).lower()
    if "steamos" in ident:
        return (f"sudo steamos-readonly disable && sudo pacman -S --noconfirm {joined} "
                "&& sudo steamos-readonly enable")
    if "fedora" in ident or "bazzite" in ident or "bluefin" in ident:
        return f"sudo rpm-ostree install {joined}"
    return "the image's own layering command for " + joined


def install_command(tool: str) -> str:
    fam = _family()
    if tool == "mingw":
        # Homebrew needs no root and no reboot, and is already on Bazzite and Bluefin.
        if which("brew") is not None:
            return "brew install mingw-w64"
        if immutable_image():
            if os_release().get("ID", "").lower() == "steamos":
                return "sudo steamos-readonly disable && sudo pacman -S mingw-w64-gcc"
            return "sudo rpm-ostree install mingw64-gcc"
    # pkexec runs these with no terminal to answer a package manager's [Y/n] prompt, so every
    # command has to be non-interactive (#313: `apt install git` exited 1 without installing).
    table = {
        "git": {"fedora": "sudo dnf install -y git", "debian": "sudo apt-get install -y git",
                "arch": "sudo pacman -S --noconfirm git", "suse": "sudo zypper --non-interactive install git"},
        "mingw": {"fedora": "sudo dnf install -y mingw64-gcc",
                  "debian": "sudo apt-get install -y gcc-mingw-w64-x86-64",
                  "arch": "sudo pacman -S --noconfirm mingw-w64-gcc",
                  "suse": "sudo zypper --non-interactive install cross-x86_64-w64-mingw32-gcc"},
        "cc": {"fedora": "sudo dnf install -y gcc", "debian": "sudo apt-get install -y gcc",
               "arch": "sudo pacman -S --noconfirm gcc", "suse": "sudo zypper --non-interactive install gcc"},
        "rust": {"fedora": "sudo dnf install -y rustup && rustup-init -y",
                 "debian": "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh",
                 "arch": "sudo pacman -S --noconfirm rustup && rustup default stable"},
    }
    choices = table.get(tool, {})
    if tool == "rust":
        return choices.get(fam, "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh")
    return choices.get(fam, choices.get("fedora", tool))


def install_note(tool: str) -> str:
    """The part a command alone does not say: a reboot, or a package that a system update removes."""
    if tool != "mingw" or which("brew") is not None:
        return ""
    if immutable_image():
        if os_release().get("ID", "").lower() == "steamos":
            return " (the next SteamOS update removes it again)"
        return " and then reboot (this image installs into the system image, not the running one)"
    return ""


def mingw_help() -> str:
    """The full instruction for a missing MinGW linker, matched to this distribution."""
    command = install_command("mingw")
    text = f"Install the GCC MinGW with: {command}{install_note('mingw')}."
    if command.startswith("brew"):
        alternative = ("sudo steamos-readonly disable && sudo pacman -S mingw-w64-gcc"
                       if os_release().get("ID", "").lower() == "steamos"
                       else "sudo rpm-ostree install mingw64-gcc and reboot")
        text += f" Without Homebrew: {alternative}."
    return text + " Then press Retry install."


def find_git() -> Optional[str]:
    return which("git")


def find_cargo() -> Optional[str]:
    return which("cargo")


def find_rustup() -> Optional[str]:
    return which("rustup")


def mingw_home() -> str:
    """Where a MinGW installed into this user's home lives."""
    return os.path.join(paths.local_root(), "toolchain", "llvm-mingw")


def arch_home() -> str:
    """Where packages extracted for an immutable image live (SteamOS, Bazzite)."""
    return os.path.join(paths.local_root(), "toolchain", "arch")


def portable_bins() -> List[str]:
    return [os.path.join(mingw_home(), "bin"), os.path.join(arch_home(), "usr", "bin")]


def _find_tool(tool: str) -> Optional[str]:
    if os.sep in tool:
        return tool if os.path.isfile(tool) and os.access(tool, os.X_OK) else None
    for folder in portable_bins():
        candidate = os.path.join(folder, tool)
        if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return which(tool)


def _link_widl(log: Optional[Callable[[str], None]] = None) -> Optional[str]:
    """Make a `widl` command from the prefixed compiler distributions actually ship.

    Debian and Arch put it at /usr/bin/x86_64-w64-mingw32-widl (or wine's widl-stable), so the
    project's setup, which calls plain `widl`, never found it and the install failed at exit 0.
    """
    found = _find_tool("widl")
    if found:
        return found
    source = None
    for name in ("x86_64-w64-mingw32-widl", "i686-w64-mingw32-widl", "widl-stable"):
        source = which(name)
        if source:
            break
        for folder in portable_bins():
            candidate = os.path.join(folder, name)
            if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
                source = candidate
                break
        if source:
            break
    if not source:
        return None

    target = os.path.join(os.path.expanduser("~"), ".local", "bin", "widl")
    try:
        os.makedirs(os.path.dirname(target), exist_ok=True)
        if os.path.lexists(target):
            os.remove(target)
        os.symlink(source, target)
    except OSError as ex:
        if log:
            log(f"Could not link widl: {ex}")
        return None
    if log:
        log(f"Linked widl to {source}.")
    return target


def _runs(tool: str) -> bool:
    """True when the tool starts and prints something: the build reads its version line."""
    path = _find_tool(tool)
    return bool(path) and bool(run_capture([path, "--version"]))


GLSLANG_COMMANDS = ("glslang", "glslangValidator")


def _runs_path(path: str) -> bool:
    """True when a copied binary starts and prints its version line."""
    return bool(run_capture([path, "--version"]))


def _drop_broken_glslang(log: Callable[[str], None]) -> None:
    """Move an Arch glslang that cannot run here out of the way, whole package and all.

    The Arch build needs libglslang, the spirv-tools libraries and a newer glibc than most
    distributions have; when any of those is missing the command exits before it prints anything
    and the build stops. Only moving `glslangValidator` left `glslang` - the name vkd3d-proton
    actually calls - in front of the distribution's working copy (#108).
    """
    folder = os.path.join(arch_home(), "usr", "bin")
    present = [os.path.join(folder, name) for name in GLSLANG_COMMANDS
               if os.path.isfile(os.path.join(folder, name))]
    if not present:
        return
    if all(_runs_path(path) for path in present):
        return
    for path in present:
        try:
            os.replace(path, path + ".unusable")
        except OSError:
            pass
    log("The portable glslang cannot run here; using the distribution's own.")


def _link_glslang(log: Optional[Callable[[str], None]] = None) -> Optional[str]:
    """Give the build the `glslang` name, when only the distribution's `glslangValidator` exists.

    vkd3d-proton calls `glslang`; Debian's glslang-tools and older Fedora packages install the
    command as `glslangValidator` only, so the build stopped with "glslang not found".
    """
    if _find_tool("glslang"):
        return None
    source = _find_tool("glslangValidator")
    if not source:
        return None
    target = os.path.join(os.path.expanduser("~"), ".local", "bin", "glslang")
    try:
        os.makedirs(os.path.dirname(target), exist_ok=True)
        if os.path.lexists(target):
            os.remove(target)
        os.symlink(source, target)
    except OSError as ex:
        if log:
            log(f"Could not link glslang: {ex}")
        return None
    if log:
        log(f"Linked glslang to {source}.")
    return target

def _portable_mingw() -> Optional[str]:
    gcc = os.path.join(mingw_home(), "bin", MINGW_GCC)
    return gcc if os.path.isfile(gcc) and os.access(gcc, os.X_OK) else None


def find_mingw_gcc() -> Optional[str]:
    # A toolchain in the home folder wins: it is the one the user has room for.
    return _portable_mingw() or which(MINGW_GCC)


def _system_mingw_gcc() -> Optional[str]:
    """The distribution's GCC, ignoring the portable copy this launcher may have put on PATH."""
    found = shutil.which(MINGW_GCC, path=os.environ.get("PATH") or "")
    if not found:
        return None
    home = os.path.realpath(mingw_home())
    return None if os.path.realpath(found).startswith(home + os.sep) else found


def has_gcc_runtime(gcc: str) -> bool:
    """True when this MinGW ships libgcc and libgcc_eh.

    Rust's x86_64-pc-windows-gnu target links both. The portable LLVM/MinGW does not carry them,
    and lld fails with "unable to find library -lgcc_eh" after a long build; a GCC MinGW does.
    """
    for library in ("libgcc.a", "libgcc_eh.a"):
        out = run_capture([gcc, f"-print-file-name={library}"])
        if not out or not os.path.isabs(out) or not os.path.isfile(out):
            return False
    return True


def find_rust_mingw_gcc() -> Optional[str]:
    """A MinGW that can link Rust's Windows target, not just C code."""
    for gcc in (_system_mingw_gcc(), _portable_mingw()):
        if gcc is not None and has_gcc_runtime(gcc):
            return gcc
    return None


def install_portable_mingw(log: Callable[[str], None],
                           cancel: Optional[CancelToken] = None) -> Optional[str]:
    """Download a Linux-hosted MinGW into the user's home and unpack it there.

    SteamOS's root partition is 5 GB; a distribution package of the cross-linker and its libraries
    would fill it. This needs no root at all, and the download is checksum-pinned.
    """
    dest = mingw_home()
    archive = os.path.join(os.path.dirname(dest), "llvm-mingw.tar.xz")
    staging = dest + ".new"

    already = _portable_mingw()
    if already is not None:
        clang_cl = os.path.join(dest, "bin", "clang-cl")
        if not os.path.exists(clang_cl) and os.path.isfile(os.path.join(dest, "bin", "clang")):
            try:
                os.symlink("clang", clang_cl)
            except OSError:
                pass
        return already

    try:
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        log("Downloading a portable MinGW into your home (about 84 MB, once)…")
        http.download(MINGW_DIST, archive, 0, None, cancel, timeout=120)

        got = fs_util.sha256_file(archive)
        if got != MINGW_DIST_SHA256:
            raise RuntimeError("the download does not match its published SHA-256")

        fs_util.delete_tree(staging)
        os.makedirs(staging, exist_ok=True)
        with tarfile.open(archive, "r:xz") as tar:
            tar.extractall(staging)

        entries = [os.path.join(staging, name) for name in os.listdir(staging)]
        root = entries[0] if len(entries) == 1 and os.path.isdir(entries[0]) else staging
        fs_util.delete_tree(dest)
        os.replace(root, dest)
        try:
            os.remove(archive)
        except OSError:
            pass
        bin_dir = os.path.join(dest, "bin")
        clang_cl = os.path.join(bin_dir, "clang-cl")
        if os.path.isfile(os.path.join(bin_dir, "clang")) and not os.path.exists(clang_cl):
            os.symlink("clang", clang_cl)
        log(f"MinGW is installed in {dest}.")
        return _portable_mingw()
    except Exception as ex:  # noqa: BLE001 - fall back to the distribution package
        log(f"The portable MinGW could not be installed ({ex}); trying the system package.")
        return None


def has_cargo() -> bool:
    cargo = find_cargo()
    return cargo is not None and run_capture([cargo, "--version"]) is not None


def missing_reason(needs_build: bool) -> Optional[str]:
    if not needs_build:
        return None
    if not has_cargo():
        return ("Rust is not installed. The build needs cargo: " + install_command("rust")
                + " (cargo lands in ~/.cargo/bin, which ViceLauncher finds even when it is not on PATH).")
    return None


_git_state = {"tried": False, "error": None}


def ensure_git(log: Callable[[str], None],
               cancel: Optional[CancelToken] = None) -> str:
    """git, installing it once through the desktop's password prompt when it is missing."""
    git = find_git()
    if git and run_capture([git, "--version"]) is not None:
        return git

    if _git_state["error"]:
        raise RuntimeError(_git_state["error"])

    if immutable_image():
        _git_state["error"] = (
            "git is missing, and this system is an immutable image: it has to be layered in and the "
            f"machine restarted. {install_command('git')}. After the restart, press Retry install.")
        raise RuntimeError(_git_state["error"])

    argv = pkexec_argv(install_command("git"))
    if argv is None or _git_state["tried"]:
        _git_state["error"] = (
            "git is missing and it cannot be installed from here. " + install_command("git")
            + ", then press Retry install.")
        raise RuntimeError(_git_state["error"])

    _git_state["tried"] = True
    log("git is missing. Installing it once, so the port can be cloned…")
    code = run(argv, os.path.expanduser("~"), None, log, cancel)

    git = find_git()
    if git and run_capture([git, "--version"]) is not None:
        log("git is installed.")
        return git

    _git_state["error"] = (
        f"git could not be installed automatically (exit {code}). "
        + install_command("git") + ", then press Retry install.")
    raise RuntimeError(_git_state["error"])


def ensure_rust(log: Callable[[str], None], cancel: Optional[CancelToken]) -> str:
    cargo = find_cargo()
    if cargo and run_capture([cargo, "--version"]) is not None:
        return cargo

    rustup = find_rustup()
    if rustup is not None:
        # rustup on its own may have no toolchain selected; give it the stable one.
        log("rustup is here but has no usable toolchain. Installing Rust stable (about 200 MB, once)...")
        code = run([rustup, "toolchain", "install", "stable", "--profile", "minimal"],
                   os.path.expanduser("~"), None, log, cancel)
        if code == 0:
            run([rustup, "default", "stable"], os.path.expanduser("~"), None, log, cancel)
    else:
        # Neither cargo nor rustup: install both, per user, with the official installer and no
        # root. Reported from CachyOS, where every source port stopped at "Rust is not installed".
        install_rustup(log, cancel)

    cargo = find_cargo()
    if cargo and run_capture([cargo, "--version"]) is not None:
        return cargo

    # A distro cargo that does not run (no default toolchain behind the shim, or a broken
    # package) must not shadow the one just installed into ~/.cargo/bin.
    fresh = os.path.join(os.environ.get("CARGO_HOME", os.path.join(os.path.expanduser("~"), ".cargo")),
                         "bin", "cargo")
    if os.path.isfile(fresh) and run_capture([fresh, "--version"]) is not None:
        return fresh

    raise RuntimeError(
        "Rust could not be installed automatically. Install it with: " + install_command("rust")
        + ", then press Retry install. ViceLauncher looked in ~/.cargo/bin, /usr/local/bin and /usr/bin.")


def rustup_arch(machine: Optional[str] = None) -> str:
    """The rustup-init build for this CPU."""
    m = (machine or platform.machine() or "").lower()
    return "aarch64-unknown-linux-gnu" if m in ("aarch64", "arm64") else "x86_64-unknown-linux-gnu"


def install_rustup(log: Callable[[str], None], cancel: Optional[CancelToken]) -> Optional[str]:
    """Fetches rustup and installs a minimal stable toolchain into ~/.cargo, without root.

    rustup publishes a SHA-256 beside every rustup-init, so the download is checked like every
    other one. --no-modify-path keeps it out of the user's shell files; the launcher already
    looks in ~/.cargo/bin.
    """
    target = rustup_arch()
    url = f"{RUSTUP_DIST}/{target}/rustup-init"
    work = tempfile.mkdtemp(prefix="vl-rustup-")
    exe = os.path.join(work, "rustup-init")
    try:
        log(f"Rust is needed for this build and is not installed. Fetching rustup for {target}...")
        http.download(url, exe, cancel=cancel, timeout=120)

        expected = http.get_text(url + ".sha256").split()[0].strip().lower()
        if not expected or fs_util.sha256_file(exe) != expected:
            raise RuntimeError("the rustup download did not match its published SHA-256")

        os.chmod(exe, 0o755)
        log("Installing Rust stable (about 200 MB, once, into ~/.cargo)...")
        code = run([exe, "-y", "--profile", "minimal", "--default-toolchain", "stable",
                    "--no-modify-path"], os.path.expanduser("~"), None, log, cancel)
        if code != 0:
            raise RuntimeError(f"the installer exited with code {code}")
        log("Rust installed in " + os.path.join(os.path.expanduser("~"), ".cargo", "bin"))
        return find_cargo()
    except Exception as ex:  # noqa: BLE001
        log("Automatic Rust install did not work: " + str(ex))
        return None
    finally:
        shutil.rmtree(work, ignore_errors=True)




def is_windows_target(app_dir: str, run_exe: str) -> bool:
    """A recipe that runs an .exe, or a crate that depends on the Windows API, builds for Windows."""
    if (run_exe or "").lower().endswith(".exe"):
        return True
    try:
        for root, dirs, files in os.walk(app_dir):
            dirs[:] = [d for d in dirs if d not in ("target", ".git", "node_modules")]
            if "Cargo.toml" in files:
                with open(os.path.join(root, "Cargo.toml"), encoding="utf-8", errors="replace") as f:
                    text = f.read()
                if re.search(r"^\s*(windows|windows-sys|winapi)\s*=", text, re.M):
                    return True
            if root.count(os.sep) - app_dir.count(os.sep) > 2:
                dirs[:] = []
    except OSError:
        pass
    return False


def active_toolchain(workdir: str) -> Optional[str]:
    """The toolchain rustup will use in this folder, honouring a rust-toolchain.toml pin."""
    out = run_capture(["rustup", "show", "active-toolchain"], workdir=workdir or None)
    return out.split()[0] if out else None


def cargo_for_windows(workdir: str, fallback: Optional[str]) -> Optional[str]:
    """The cargo of that toolchain, not whatever cargo happens to be first on PATH."""
    if find_rustup() is not None:
        path = run_capture(["rustup", "which", "cargo"], workdir=workdir or None)
        if path and os.path.isfile(path):
            return path
    return fallback


# Variables that point cargo at another compiler or another cache. A port build is reproducible,
# so the toolchain's own compiler and its own target folder are used regardless of what is exported.
FOREIGN_BUILD_VARS = ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC",
                      "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_TARGET", "CARGO_TARGET_DIR",
                      "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS")


def clean_build_env(env: Dict[str, str], log: Callable[[str], None]) -> Dict[str, str]:
    """Drop the shell variables that can make cargo use a foreign compiler or a foreign cache."""
    dropped = [f"{name}={os.environ[name]}" for name in FOREIGN_BUILD_VARS if os.environ.get(name)]
    if dropped:
        log("Ignoring the shell's " + "; ".join(dropped) +
            " for this build, so the toolchain and its own cache are used.")
    result: Dict[str, str] = dict(env)
    for name in FOREIGN_BUILD_VARS:
        result.setdefault(name, None)  # type: ignore[arg-type]
    return result


def cargo_config_rustc_lines(workdir: str = "") -> List[str]:
    """`rustc`/`rustc-wrapper`/`target-dir` lines from the cargo configs, which env vars cannot reach."""
    lines: List[str] = []
    candidates = [os.path.join(workdir, ".cargo", "config.toml") if workdir else "",
                  os.path.join(workdir, ".cargo", "config") if workdir else "",
                  os.path.join(os.path.expanduser("~"), ".cargo", "config.toml"),
                  os.path.join(os.path.expanduser("~"), ".cargo", "config")]
    for path in candidates:
        if not path or not os.path.isfile(path):
            continue
        try:
            with open(path, encoding="utf-8", errors="replace") as f:
                for line in f:
                    if any(word in line for word in ("rustc", "wrapper", "target-dir")):
                        lines.append(f"{path}: {line.strip()}")
        except OSError:
            continue
    return lines


def rustc_on_path_all() -> List[str]:
    found: List[str] = []
    for folder in tool_path().split(os.pathsep):
        for name in ("rustc", "rustc.exe"):
            candidate = os.path.join(folder, name)
            if os.path.isfile(candidate) and candidate not in found:
                found.append(candidate)
    return found


def rustc_beside(cargo: str) -> str:
    """The compiler that belongs to this cargo: the one installed next to it."""
    folder = os.path.dirname(cargo) if cargo else ""
    for name in ("rustc", "rustc.exe"):
        candidate = os.path.join(folder, name) if folder else ""
        if candidate and os.path.isfile(candidate):
            return candidate
    return "rustc"


def log_build_environment(log: Callable[[str], None], cargo: str, workdir: str = "",
                          toolchain_name: Optional[str] = None) -> None:
    """One short line per fact a Rust build depends on, so a report never needs a follow-up.

    The window truncates a log line at 400 characters and keeps the last 200 KB, so this is many
    short lines rather than one long one.
    """
    rustc = rustc_beside(cargo)
    log("Rust environment:")
    log("  cargo: " + (run_capture([cargo, "--version"], timeout=10) or "no version") + "  at " + cargo)
    log("  rustc: " + (run_capture([rustc, "-V"], timeout=10) or "no version") + "  at " + rustc)

    verbose = (run_capture([rustc, "-vV"], timeout=10) or "").splitlines()
    facts = {}
    for line in verbose:
        if ":" in line:
            key, value = line.split(":", 1)
            facts[key.strip()] = value.strip()
    release = facts.get("release", "")
    log("  rustc host: {host}  channel: {channel}  commit: {commit}".format(
        host=facts.get("host", "?"),
        channel=release.split("-", 1)[1] if "-" in release else "stable",
        commit=(facts.get("commit-hash", "?") or "?")[:12]))

    rustup = find_rustup()
    log("  rustup: " + (("yes  toolchain: " + toolchain_name) if rustup and toolchain_name
                        else ("yes, no toolchain resolved" if rustup else "no (distribution Rust)")))
    for name in ("RUSTUP_HOME", "CARGO_HOME"):
        if os.environ.get(name):
            log(f"  {name}={os.environ[name]}")

    found = rustc_on_path_all()
    log("  rustc on PATH: " + (", ".join(found) if found else "none"))
    for line in cargo_config_rustc_lines(workdir):
        log("  cargo config: " + line)

    # rustc is killed by the kernel when memory runs out, and what it leaves behind is a truncated
    # artifact — the same broken state a full disk produces.
    try:
        with open("/proc/meminfo", encoding="utf-8") as f:
            mem = {}
            for line in f:
                key, _, rest = line.partition(":")
                mem[key] = rest.strip()
        available = mem.get("MemAvailable", "").split()[0] if mem.get("MemAvailable") else ""
        total = mem.get("MemTotal", "").split()[0] if mem.get("MemTotal") else ""
        swap = mem.get("SwapFree", "").split()[0] if mem.get("SwapFree") else ""
        if available and total:
            log(f"  memory: {int(available) / 1048576:.1f} GB available of {int(total) / 1048576:.1f} GB"
                + (f", {int(swap) / 1048576:.1f} GB swap free" if swap else ""))
    except (OSError, ValueError, IndexError):
        pass

    pin = os.path.join(workdir, "rust-toolchain.toml") if workdir else ""
    if pin and os.path.isfile(pin):
        try:
            with open(pin, encoding="utf-8", errors="replace") as f:
                body = " ".join(part for part in f.read().splitlines() if part.strip())
            log("  the port pins: " + body[:300])
        except OSError:
            pass
    elif pin:
        legacy = os.path.join(workdir, "rust-toolchain")
        if os.path.isfile(legacy):
            try:
                with open(legacy, encoding="utf-8", errors="replace") as f:
                    log("  the port pins: " + f.read().strip()[:300])
            except OSError:
                pass


def log_artifact_evidence(log: Callable[[str], None], target_root: str, crate: str) -> None:
    """What the artifact cargo refused actually looks like: its size, its age, whether it is a link.

    This is what separates "the build was interrupted" from "two compilers are in play": a truncated
    or missing file is the first, a healthy file written by this very run is the second.
    """
    import glob
    import time

    log("Build cache evidence:")
    if not crate:
        log("  the failing crate was not named in the output")
        return
    pattern = os.path.join(target_root, "**", "deps", "lib" + crate.replace("-", "_") + "-*")
    try:
        hits = glob.glob(pattern, recursive=True)[:4]
    except OSError:
        hits = []
    if not hits:
        log(f"  no lib{crate.replace('-', '_')}-* artifact is left under {target_root}")
        log("  so nothing from the failed attempt survives to be read: the cache is not the reason")
    for path in hits:
        try:
            st = os.lstat(path)
        except OSError:
            continue
        when = time.strftime("%H:%M:%S", time.localtime(st.st_mtime))
        kind = " (a symlink)" if os.path.islink(path) else ""
        log(f"  {os.path.basename(path)}: {st.st_size} bytes, written {when}{kind}")
    if any(os.path.getsize(path) == 0 for path in hits if os.path.exists(path)):
        log("  a zero-byte artifact is a write that never finished: a full disk, or the kernel "
            "killing rustc for running out of memory, leaves exactly this behind.")
    kind = fs_util.fs_type(target_root)
    free = fs_util.free_gb(target_root)
    log(f"  target folder: {target_root} ({kind or 'filesystem unknown'}, {free:.1f} GB free)"
        if free >= 0 else f"  target folder: {target_root} ({kind or 'filesystem unknown'})")
    warning = fs_util.fs_warning(kind)
    if warning:
        log("  " + warning)



def build_env_note(cargo: str, workdir: str = "") -> str:
    """What will build, so a failure can name the toolchain and a redirected target directory."""
    rustc = os.path.join(os.path.dirname(cargo), "rustc") if os.path.dirname(cargo) else "rustc"
    parts = [run_capture([cargo, "--version"], workdir=workdir or None) or "cargo version unknown",
             run_capture([rustc, "-V"], workdir=workdir or None) or "rustc version unknown"]
    target_dir = os.environ.get("CARGO_TARGET_DIR")
    if target_dir:
        parts.append("CARGO_TARGET_DIR=" + target_dir)

    # Cargo records no compiler version when the rustc it is told to use is not the real one — a
    # wrapper, a distro binary, or an override in config.toml. Those names answer it in one line.
    for name in ("RUSTC", "RUSTC_WRAPPER", "CARGO_BUILD_RUSTC", "RUSTUP_TOOLCHAIN"):
        value = os.environ.get(name)
        if value:
            parts.append(f"{name}={value}")

    # Every rustc on PATH, not just the first: a distro compiler beside rustup's is the classic
    # reason a build mixes two and then refuses its own artifacts as "unknown rustc version".
    found = rustc_on_path_all()
    parts.append("rustc on PATH: " + (", ".join(found) if found else "none"))
    parts.extend(cargo_config_rustc_lines(workdir))
    return "; ".join(parts)


def rustc_version(cargo: str, workdir: str = "") -> Optional[str]:
    """The compiler version that cargo will use here, so a change between attempts can be seen."""
    rustc = os.path.join(os.path.dirname(cargo), "rustc") if os.path.dirname(cargo) else "rustc"
    out = run_capture([rustc, "--version"], workdir=workdir or None)
    return out.strip() if out else None


def target_libdir(cargo: str, workdir: str = "") -> Optional[str]:
    """Where rustc keeps the standard library for the Windows target."""
    rustc = os.path.join(os.path.dirname(cargo), "rustc") if os.path.dirname(cargo) else "rustc"
    out = run_capture([rustc, "--print", "target-libdir", "--target", WINDOWS_TARGET],
                      workdir=workdir or None)
    return out.strip() if out else None


def windows_std_present(cargo: str, workdir: str = "") -> bool:
    """True when the Windows target's libstd is really installed, not just assumed."""
    libdir = target_libdir(cargo, workdir)
    if not libdir or not os.path.isdir(libdir):
        return False
    try:
        return any(n.startswith("libstd-") and n.endswith(".rlib") for n in os.listdir(libdir))
    except OSError:
        return False


_mingw_state = {"tried": False, "error": None}


def pkexec_argv(command: str) -> Optional[List[str]]:
    """A distro install command as a polkit prompt, or None when it cannot be run that way."""
    if shutil.which("pkexec") is None:
        return None
    text = (command or "").strip()
    if text.startswith("sudo "):
        text = text[5:]
    # Shell chains (the immutable-image recipes) need a shell and a reboot; leave those to the user.
    if "&&" in text or "||" in text or ";" in text:
        return None
    return ["pkexec"] + shlex.split(text)


# The package that provides a setup script's tools, per distribution family.
TOOL_PACKAGES = {
    "glslangValidator": {"fedora": "glslang", "debian": "glslang-tools", "arch": "glslang",
                         "suse": "glslang"},
    "clang-cl": {"fedora": "clang", "debian": "clang", "arch": "clang", "suse": "clang"},
    "lld-link": {"fedora": "lld", "debian": "lld", "arch": "lld", "suse": "lld"},
    "llvm-lib": {"fedora": "llvm", "debian": "llvm", "arch": "llvm", "suse": "llvm"},
    "x86_64-w64-mingw32-gcc": {"fedora": "mingw64-gcc", "debian": "gcc-mingw-w64-x86-64",
                               "arch": "mingw-w64-gcc", "suse": "cross-x86_64-w64-mingw32-gcc"},
    "x86_64-w64-mingw32-g++": {"fedora": "mingw64-gcc-c++", "debian": "g++-mingw-w64-x86-64",
                               "arch": "mingw-w64-gcc", "suse": "cross-x86_64-w64-mingw32-gcc-c++"},
    "widl": {"fedora": "wine-devel", "debian": "mingw-w64-tools", "arch": "mingw-w64-tools",
             "suse": "mingw64-tools"},
    "ninja": {"fedora": "ninja-build", "debian": "ninja-build", "arch": "ninja", "suse": "ninja"},
    "make": {"fedora": "make", "debian": "make", "arch": "make", "suse": "make"},
    "flex": {"fedora": "flex", "debian": "flex", "arch": "flex", "suse": "flex"},
    "bison": {"fedora": "bison", "debian": "bison", "arch": "bison", "suse": "bison"},
    "c++": {"fedora": "gcc-c++", "debian": "g++", "arch": "gcc", "suse": "gcc-c++"},
    "python3": {"fedora": "python3", "debian": "python3", "arch": "python", "suse": "python3"},
    "pkg-config": {"fedora": "pkgconf-pkg-config", "debian": "pkg-config", "arch": "pkgconf",
                   "suse": "pkgconf-pkg-config"},
    "wine": {"fedora": "wine", "debian": "wine", "arch": "wine", "suse": "wine"},
    "cabextract": {"fedora": "cabextract", "debian": "cabextract", "arch": "cabextract",
                   "suse": "cabextract"},
}

# pkg-config module -> the development package that provides it.
PKG_PACKAGES = {
    "libdrm": {"fedora": "libdrm-devel", "debian": "libdrm-dev", "arch": "libdrm", "suse": "libdrm-devel"},
    "libdrm_amdgpu": {"fedora": "libdrm-devel", "debian": "libdrm-dev", "arch": "libdrm", "suse": "libdrm-devel"},
    "xcb": {"fedora": "libxcb-devel", "debian": "libxcb1-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-randr": {"fedora": "libxcb-devel", "debian": "libxcb-randr0-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-dri3": {"fedora": "libxcb-devel", "debian": "libxcb-dri3-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-present": {"fedora": "libxcb-devel", "debian": "libxcb-present-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-shm": {"fedora": "libxcb-devel", "debian": "libxcb-shm0-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-sync": {"fedora": "libxcb-devel", "debian": "libxcb-sync-dev", "arch": "libxcb", "suse": "libxcb-devel"},
    "xcb-xfixes": {"fedora": "libxcb-devel", "debian": "libxcb-xfixes0-dev", "arch": "libxcb",
                   "suse": "libxcb-devel"},
    "x11-xcb": {"fedora": "libX11-devel", "debian": "libx11-xcb-dev", "arch": "libx11", "suse": "libX11-devel"},
    "xshmfence": {"fedora": "libxshmfence-devel", "debian": "libxshmfence-dev", "arch": "libxshmfence",
                  "suse": "libxshmfence-devel"},
    "xrandr": {"fedora": "libXrandr-devel", "debian": "libxrandr-dev", "arch": "libxrandr", "suse": "libXrandr-devel"},
    "wayland-client": {"fedora": "wayland-devel", "debian": "libwayland-dev", "arch": "wayland",
                       "suse": "wayland-devel"},
    "wayland-server": {"fedora": "wayland-devel", "debian": "libwayland-dev", "arch": "wayland",
                       "suse": "wayland-devel"},
    "wayland-protocols": {"fedora": "wayland-protocols-devel", "debian": "wayland-protocols",
                          "arch": "wayland-protocols", "suse": "wayland-protocols-devel"},
}

INSTALL_PREFIX = {
    "fedora": "dnf install -y",
    "debian": "apt-get install -y",
    "arch": "pacman -S --noconfirm",
    "suse": "zypper install -y",
}

# The package that provides pkg-config itself, which every setup script calls (#113: the module
# checks failed on a machine where the development packages were installed but the command was not).
PKG_CONFIG_PACKAGE = {
    "fedora": "pkgconf-pkg-config",
    "debian": "pkg-config",
    "arch": "pkgconf",
    "suse": "pkgconf",
}


def ensure_host_compiler(log: Callable[[str], None],
                         cancel: Optional[CancelToken] = None) -> Optional[str]:
    """The C compiler a cargo install needs on the build machine itself, not the Windows target."""
    for name in ("cc", "gcc", "clang"):
        found = which(name)
        if found is not None:
            return found

    if immutable_image():
        # SteamOS can install a package once its read-only image is unlocked; the launcher already
        # asks for the password it needs. Other immutable images need their own layering tool.
        if os_release().get("ID", "").lower() == "steamos" and which("pkexec") is not None:
            log("SteamOS needs a C compiler. Unlocking the image briefly to install gcc (one password prompt)…")
            run(["pkexec", "steamos-readonly", "disable"], os.path.expanduser("~"), None, log, cancel)
            run(["pkexec", "pacman", "-S", "--noconfirm", "gcc"], os.path.expanduser("~"), None, log, cancel)
            run(["pkexec", "steamos-readonly", "enable"], os.path.expanduser("~"), None, log, cancel)
        else:
            log("A C compiler is missing. On this immutable image install gcc with the image's own "
                "layering command, reboot, then press Retry install: " + install_command("cc"))
            return None
    else:
        command = install_command("cc")
        argv = pkexec_argv(command)
        if argv is None:
            log("A C compiler is missing. Install it with: " + command)
            return None

        log("Installing a C compiler for the build (one password prompt)...")
        run(argv, os.path.expanduser("~"), None, log, cancel)
    for name in ("cc", "gcc", "clang"):
        found = which(name)
        if found is not None:
            if name != "cc":
                link = os.path.join(arch_home(), "usr", "bin", "cc")
                try:
                    os.makedirs(os.path.dirname(link), exist_ok=True)
                    if not os.path.exists(link):
                        os.symlink(found, link)
                except OSError:
                    pass
            return found
    return None


def ensure_setup_tools(tools, log: Callable[[str], None],
                       cancel: Optional[CancelToken] = None) -> None:
    """Install the commands a project's setup script names, with the distribution's package."""
    # Debian and Arch ship the IDL compiler as x86_64-w64-mingw32-widl; the setup calls plain widl.
    _link_widl(log)
    # Retrying an install made before #108 was fixed must heal the copy already on disk, so this
    # runs before the missing check: a broken glslangValidator counts as present otherwise.
    _drop_broken_glslang(log)
    missing = [tool for tool in tools or [] if _find_tool(tool) is None]
    if not missing:
        _link_glslang(log)
        return

    # A C compiler is a distribution tool, not a package a setup script can fetch for itself.
    compilers = {"cc", "gcc", "clang"}
    if any(tool in compilers for tool in missing):
        found = ensure_host_compiler(log, cancel)
        if found is None:
            hint = (immutable_install_hint(["gcc"]) + " and reboot"
                    if immutable_image() else install_command("cc"))
            raise RuntimeError("A C compiler is needed for this build. Install one with: "
                               + hint + ", then press Retry install.")
        missing = [tool for tool in missing if tool not in compilers]
        if not missing:
            _link_glslang(log)
            return

    # A project that pins a toolchain through rust-toolchain.toml needs rustup, even when the
    # distribution ships a newer Rust: only rustup installs the pinned compiler.
    if "rustup" in missing:
        if find_rustup() is None:
            log("Installing rustup, which the port's setup expects (per user, no root)...")
            install_rustup(log, cancel)
        if find_rustup() is None:
            raise RuntimeError("rustup is needed by this port. Install it with: " + install_command("rust"))
        missing.remove("rustup")
        if not missing:
            return

    # cargo-xwin is a cargo subcommand, not a distribution package.
    if "cargo-xwin" in missing:
        cargo = find_cargo()
        if cargo is None:
            raise RuntimeError("cargo-xwin is needed and cargo is not installed.")
        compiler = ensure_host_compiler(log, cancel)
        if compiler is None:
            raise RuntimeError(
                "cargo-xwin needs a C compiler to build, and none was found. Install gcc (or clang) "
                "with: " + install_command("cc") + ", then press Retry install.")
        log("Installing cargo-xwin (a cargo subcommand, a few minutes once)…")
        code = run([cargo, "install", "cargo-xwin", "--locked"], os.path.expanduser("~"),
                   {"CC": compiler}, log, cancel)
        if which("cargo-xwin") is None:
            raise RuntimeError(f"cargo-xwin could not be installed (exit {code}). "
                               "Install it with: cargo install cargo-xwin --locked")
        missing.remove("cargo-xwin")
        if not missing:
            return

    # The tools that a portable copy can provide: LLVM and MinGW come from llvm-mingw (which carries
    # clang, lld-link, llvm-lib and the MinGW wrappers), glslang and widl from Arch packages.
    llvm_tools = {"clang-cl", "lld-link", "llvm-lib", "x86_64-w64-mingw32-gcc",
                  "x86_64-w64-mingw32-g++", "x86_64-w64-mingw32-strip"}
    arch_packages = []
    if any(tool in llvm_tools for tool in missing):
        if install_portable_mingw(log, cancel) is None:
            log("The portable LLVM/MinGW could not be installed.")
    if "glslangValidator" in missing:
        arch_packages.append("glslang")
    # widl has no official Arch package; the distribution package is installed below and its
    # prefixed binary is linked to plain `widl`.
    if arch_packages:
        install_arch_packages(arch_packages, log, cancel)
        _link_widl(log)

    # An Arch glslang needs Arch's own libraries (libglslang, spirv-tools) and a newer glibc than
    # most distributions carry, so it prints nothing at all and mesa's build stops on the empty
    # version line (#86). The build asks for `glslang`, so dropping only `glslangValidator` (#108)
    # left the broken copy in front of the distribution's. Move the package's commands aside
    # whenever the copy cannot run, then let the distribution package install below.
    _drop_broken_glslang(log)

    still = [tool for tool in missing if _find_tool(tool) is None]
    if not still:
        _link_glslang(log)
        log("The tools this build needs are installed in your home folder.")
        return
    missing = still

    family = _family()
    packages = sorted({TOOL_PACKAGES.get(tool, {}).get(family, "") for tool in missing} - {""})
    if not packages:
        raise RuntimeError("Missing tools: " + ", ".join(missing) + ". Install them, then press Retry install.")

    prefix = INSTALL_PREFIX.get(family)
    if prefix is None:
        raise RuntimeError("Missing tools: " + ", ".join(missing) + ". Install them, then press Retry install.")
    if immutable_image():
        raise RuntimeError(
            "This system is an immutable image, so the packages have to be layered into it and the "
            "machine restarted. Run: " + immutable_install_hint(packages)
            + " then reboot, and press Retry install.")

    argv = pkexec_argv(prefix + " " + " ".join(packages))
    if argv is None:
        raise RuntimeError("Missing tools: " + ", ".join(missing)
                           + ". Install them with: " + prefix + " " + " ".join(packages))

    log("Installing the tools this build needs: " + " ".join(packages) + " (one password prompt)…")
    code = run(argv, os.path.expanduser("~"), None, log, cancel)
    _link_widl(log)
    _link_glslang(log)
    still = [tool for tool in missing if _find_tool(tool) is None]
    if still:
        raise RuntimeError(f"Could not install {', '.join(still)} (exit {code}). Install them with: "
                           + prefix + " " + " ".join(packages))


ARCH_PACKAGE_URL = "https://archlinux.org/packages/extra/x86_64/{name}/download/"


def install_arch_packages(names, log: Callable[[str], None],
                          cancel: Optional[CancelToken] = None) -> bool:
    """Extract Arch packages into the user's home: SteamOS and Bazzite are Arch underneath."""
    if not names:
        return True
    root = arch_home()
    archive_dir = os.path.join(root, "packages")
    os.makedirs(archive_dir, exist_ok=True)
    for name in names:
        archive = os.path.join(archive_dir, name + ".pkg.tar.zst")
        try:
            log(f"Fetching {name} into your home folder…")
            http.download(ARCH_PACKAGE_URL.format(name=name), archive, 0, None, cancel, timeout=120)
            run(["tar", "-xf", archive, "-C", root], archive_dir, None, log, cancel)
        except Exception as ex:  # noqa: BLE001
            log(f"{name} could not be fetched ({ex}).")
            return False
    return True


def _pkgconfig() -> Optional[str]:
    """The pkg-config command, whichever name this distribution gives it."""
    for name in ("pkg-config", "pkgconf"):
        found = which(name)
        if found is not None:
            return found
    return None


def immutable_setup_error(tools, modules) -> str:
    """On an immutable image, one layering command for every missing setup tool and pkg module.

    Checked together so a Bazzite/Silverblue user layers everything in one reboot instead of
    hitting the setup tools first and the pkg-config packages on the next retry.
    """
    if not immutable_image():
        return ""
    _drop_broken_glslang(lambda _line: None)
    family = _family()
    packages = set()
    for raw in tools or []:
        tool = str(raw)
        if tool in ("rustup", "cargo-xwin") or _find_tool(tool) is not None:
            continue
        if tool in ("cc", "gcc", "clang"):
            packages.add("gcc")
            continue
        package = TOOL_PACKAGES.get(tool, {}).get(family, "")
        if package:
            packages.add(package)
    cmd = _pkgconfig()
    for raw in modules or []:
        module = str(raw)
        if cmd is not None and run_capture([cmd, "--exists", module]) is not None:
            continue
        if cmd is None and modules:
            provider = PKG_CONFIG_PACKAGE.get(family)
            if provider:
                packages.add(provider)
        package = PKG_PACKAGES.get(module, {}).get(family, "")
        if package:
            packages.add(package)
    if not packages:
        return ""
    return ("This system is an immutable image, so the packages have to be layered into it and the "
            "machine restarted. Run: " + immutable_install_hint(sorted(packages))
            + " then reboot, and press Retry install.")


def ensure_pkgconfig(modules, log: Callable[[str], None],
                     cancel: Optional[CancelToken] = None) -> None:
    """Install the development packages a setup script's pkg-config checks need."""
    cmd = _pkgconfig()
    missing = [m for m in (modules or [])
               if cmd is None or run_capture([cmd, "--exists", m]) is None]
    if not missing:
        return

    family = _family()
    packages = sorted({PKG_PACKAGES.get(m, {}).get(family, "") for m in missing} - {""})
    provider = PKG_CONFIG_PACKAGE.get(family) if cmd is None else ""
    if provider:
        packages = sorted(set(packages) | {provider})
    prefix = INSTALL_PREFIX.get(family)
    if not packages or prefix is None:
        raise RuntimeError("Missing pkg-config modules: " + ", ".join(missing)
                           + ". Install their development packages, then press Retry install.")
    if immutable_image():
        raise RuntimeError(
            "This system is an immutable image, so the packages have to be layered into it and the "
            "machine restarted. Run: " + immutable_install_hint(packages)
            + " then reboot, and press Retry install.")

    argv = pkexec_argv(prefix + " " + " ".join(packages))
    if argv is None:
        raise RuntimeError("Missing pkg-config modules: " + ", ".join(missing)
                           + ". Install them with: " + prefix + " " + " ".join(packages))
    if provider:
        log("pkg-config itself is not installed, so it is added to the same install.")
    log("Installing the development packages this build needs: " + " ".join(packages) + " (one password prompt)…")
    code = run(argv, os.path.expanduser("~"), None, log, cancel)
    cmd = _pkgconfig()
    if cmd is None:
        raise RuntimeError(f"pkg-config could not be installed (exit {code}). Install "
                           + (provider or "pkg-config") + " by hand, then press Retry install.")
    still = [m for m in missing if run_capture([cmd, "--exists", m]) is None]
    if still:
        raise RuntimeError(f"Could not install the packages for {', '.join(still)} (exit {code}; {cmd}). Install "
                           + prefix + " " + " ".join(packages))


def ensure_mingw(log: Callable[[str], None], cancel: Optional[CancelToken] = None) -> str:
    """A GCC MinGW that can link Rust's Windows target, installing it once when missing.

    The portable LLVM/MinGW is fine for a C setup script but has no libgcc, which every Rust
    windows-gnu build links. It is therefore not accepted here: this installs the distribution's
    GCC cross-linker instead (or names the layering command on an immutable image).
    """
    gcc = find_rust_mingw_gcc()
    if gcc is not None:
        return gcc

    if _mingw_state["error"]:
        raise RuntimeError(_mingw_state["error"])

    if immutable_image():
        _mingw_state["error"] = (
            "This system is an immutable image, so a GCC MinGW has to be layered in and the machine "
            "restarted: " + install_command("mingw") + ". After the restart, press Retry install. "
            "The portable LLVM/MinGW this launcher can download has no libgcc, which a Rust Windows "
            "build needs.")
        raise RuntimeError(_mingw_state["error"])

    argv = pkexec_argv(install_command("mingw"))
    if argv is None or _mingw_state["tried"]:
        _mingw_state["error"] = (
            f"A GCC MinGW ({MINGW_GCC}) with libgcc is missing and it cannot be installed from here. "
            + mingw_help())
        raise RuntimeError(_mingw_state["error"])

    _mingw_state["tried"] = True
    log("A GCC MinGW is needed to link a Rust Windows build. Installing it once (one password prompt)…")
    code = run(argv, os.path.expanduser("~"), None, log, cancel)

    gcc = find_rust_mingw_gcc()
    if gcc is not None:
        log("MinGW is installed.")
        return gcc

    portable = _portable_mingw()
    extra = (" The portable LLVM/MinGW in your home is present, but it has no libgcc; a GCC build "
             "is what Rust links against. " if portable else " ")
    _mingw_state["error"] = (
        f"A GCC MinGW could not be installed automatically (exit {code}).{extra}" + mingw_help())
    raise RuntimeError(_mingw_state["error"])


def require_mingw() -> str:
    """The Rust-capable cross-linker, or the exact package to install for this distribution."""
    gcc = find_rust_mingw_gcc()
    if gcc is not None:
        return gcc
    portable = _portable_mingw()
    extra = (" The portable LLVM/MinGW in your home has no libgcc, which Rust's Windows target "
             "needs. " if portable else " ")
    raise RuntimeError(
        "This port is a Windows program, so it is cross-compiled with a GCC MinGW and run with "
        f"Proton. {extra}The GCC linker ({MINGW_GCC}) with libgcc is missing. {mingw_help()}")


def prepare_windows_target(log: Callable[[str], None], cancel: Optional[CancelToken],
                           workdir: str = "") -> Dict[str, str]:
    """The environment for `cargo build --target x86_64-pc-windows-gnu` with the MinGW linker."""
    gcc = ensure_mingw(log, cancel)

    cargo = find_cargo()
    rustup = find_rustup()
    toolchain_name: Optional[str] = None
    if rustup is not None:
        toolchain_name = active_toolchain(workdir)
        if toolchain_name is None:
            # A port that pins its own toolchain (rust-toolchain.toml) has none installed yet.
            log("Resolving the Rust toolchain this port pins.")
            run([rustup, "show"], workdir or os.path.expanduser("~"), None, log, cancel)
            toolchain_name = active_toolchain(workdir)

        scope = ["--toolchain", toolchain_name] if toolchain_name else []
        installed = run_capture([rustup, "target", "list", "--installed", *scope],
                                workdir=workdir or None) or ""
        if WINDOWS_TARGET not in installed:
            log(f"Adding Rust's {WINDOWS_TARGET} target" +
                (f" to {toolchain_name}" if toolchain_name else "") + " (once).")
            code = run([rustup, "target", "add", *scope, WINDOWS_TARGET],
                       workdir or os.path.expanduser("~"), None, log, cancel)
            if code != 0:
                said = ("rustup target add " + WINDOWS_TARGET +
                        (f" --toolchain {toolchain_name}" if toolchain_name else ""))
                raise RuntimeError(f"{said} exited with {code}. A proxy, an offline machine or a full "
                                   "disk is the usual cause; run that command by hand in the port's "
                                   "folder to see why, then press Retry install.")

    # A distro Rust (Arch's `rust`, Debian's rustc) carries no Windows standard library and has no
    # rustup to add one, so the build would fail minutes later with "can't find crate for std".
    if cargo is None or not windows_std_present(cargo, workdir):
        hint = ("Rust here has no rustup, so nothing can add it: install rustup first (the `rustup` "
                "package, then `rustup default stable`). " if rustup is None else "")
        where = f" (the port uses {toolchain_name})" if toolchain_name else ""
        raise RuntimeError(
            "This port is a Windows program, so it is cross-compiled and needs Rust's "
            f"{WINDOWS_TARGET} standard library, which this Rust does not have{where}. {hint}In the "
            f"port's folder run `rustup target add{' --toolchain ' + toolchain_name if toolchain_name else ''} "
            f"{WINDOWS_TARGET}` and press Retry install. Ports that ship a release .exe need no Rust at all.")

    # Cargo and rustc must come from the same toolchain. A RUSTC exported in the user's shell (or a
    # config.toml "build.rustc") can point at another compiler, and then cargo records no version for
    # the artifacts and refuses them as "compiled by <unknown rustc version>" — forever, because every
    # rebuild repeats it. The compiler is named explicitly here instead.
    cargo_dir = os.path.dirname(cargo) if cargo else ""
    toolchain_rustc = ""
    for name in ("rustc", "rustc.exe"):
        candidate = os.path.join(cargo_dir, name) if cargo_dir else ""
        if candidate and os.path.isfile(candidate):
            toolchain_rustc = candidate
            break
    rustc = toolchain_rustc or "rustc"

    if not toolchain_rustc or not os.path.isfile(toolchain_rustc):
        raise RuntimeError(
            "Could not find rustc next to the cargo that will build this port, so the two could come "
            "from different toolchains. Install Rust with rustup (`rustup default stable`) and retry; "
            "a distribution Rust package does not provide what a Windows build needs.")

    version = run_capture([rustc, "-vV"], workdir=workdir or None) or ""
    if "release:" not in version:
        raise RuntimeError(
            f"{rustc} did not report a compiler version, so it is not a working rustc (or something "
            "wraps it). If RUSTC or RUSTC_WRAPPER is set in your shell, remove it, or run "
            "`rustup default stable` and press Retry install.")

    if os.environ.get("RUSTC"):
        log(f"Ignoring RUSTC={os.environ['RUSTC']} and building with {rustc}, the compiler of the "
            "toolchain cargo comes from.")

    # Arch and friends ship a rustc in /usr/bin beside rustup's, and a build that mixes the two
    # writes metadata the other refuses ("compiled by <unknown rustc version>"). The toolchain's own
    # folder goes first for the whole build, so every child that resolves "rustc" finds the same one.
    toolchain_bin = os.path.dirname(rustc)
    mingw_bin = os.path.dirname(gcc)
    parts = [p for p in (toolchain_bin, tool_path(), mingw_bin) if p]
    build_path = os.pathsep.join(parts)

    on_path = which("rustc")
    if on_path and toolchain_bin and os.path.realpath(on_path) != os.path.realpath(rustc):
        log(f"Two Rust installations are in play: this build uses {rustc}, and PATH has {on_path}. "
            "The toolchain's copy is put first for the build; removing the distribution rust package "
            "(or putting ~/.cargo/bin before /usr/bin) settles it for good.")

    env = {
        "PATH": build_path,
        "RUSTC": rustc,
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER": gcc,
        "CC_x86_64_pc_windows_gnu": gcc,
        "CXX_x86_64_pc_windows_gnu": gcc.replace("-gcc", "-g++"),
        "AR_x86_64_pc_windows_gnu": gcc.replace("-gcc", "-ar"),
    }
    if toolchain_name:
        # Every rustup proxy in the build (cargo, rustc, rustdoc) then answers with this toolchain,
        # whatever ~/.cargo/bin would otherwise pick for the folder.
        env["RUSTUP_TOOLCHAIN"] = toolchain_name
    log(f"Cross-compiling for {WINDOWS_TARGET} with {os.path.basename(gcc)}.")
    return env


def describe() -> Tuple[str, str, str]:
    return (find_git() or "missing", find_cargo() or "missing", find_mingw_gcc() or "missing")
