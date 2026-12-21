"""Runner: starts processes, streams their output, and stops whole process trees.

Arguments are built as an argv list (tokenised *before* substitution, so a path with spaces or a
Wine `Z:\\...` path is always one argument) plus a display string for logs that matches the C#
launcher's quoting.
"""

from __future__ import annotations

import os
import shlex
import signal
import subprocess
import threading
import time
from typing import Callable, Dict, Iterable, List, Optional, Sequence

from ..model import FlagOption, Recipe
from .cancel import CancelToken, OperationCancelled


# ------------------------------------------------------------------------------- arguments

def quote(value: str) -> str:
    """The C# launcher's Quote(): quote when needed; a trailing backslash is doubled."""
    if " " not in value and '"' not in value and not value.endswith("\\"):
        return value
    escaped = value.replace('"', '\\"')
    if escaped.endswith("\\"):
        escaped += "\\"
    return '"' + escaped + '"'


def display(argv: Sequence[str]) -> str:
    return " ".join(shlex.quote(a) for a in argv)


def _require_game_exe(recipe: Recipe, game_exe: Optional[str]) -> None:
    if "{gameExe}" in (recipe.run.args or "") and game_exe is None:
        raise RuntimeError("Could not find the game executable in the folder you selected. "
                           "Check that the folder holds the Xbox install.")


def build_args(recipe: Recipe, flags: Iterable[FlagOption], game_dir: str, game_exe: Optional[str]) -> str:
    """The command line as one string, exactly as the Windows launcher builds it (for logs and parity)."""
    _require_game_exe(recipe, game_exe)
    text = (recipe.run.args or "").replace("{game}", game_dir).replace("{gameExe}", game_exe or "").replace("{port}", "")
    parts: List[str] = []
    if text.strip():
        parts.append(text.strip())
    for f in flags:
        if f.kind == "Env" or not f.is_checked or not f.key.startswith("-"):
            continue
        if f.kind == "Value" and (f.value or "").strip():
            parts.append(f.key.replace("{value}", quote(f.value)) if "{value}" in f.key
                         else f.key + " " + quote(f.value))
        elif f.kind == "Switch":
            parts.append(f.key)
    return " ".join(parts)


def _split(template: str) -> List[str]:
    try:
        return shlex.split(template, posix=True)
    except ValueError:
        return template.split()


def build_argv(recipe: Recipe, flags: Iterable[FlagOption], game_dir: str, game_exe: Optional[str],
               map_path: Optional[Callable[[str], str]] = None, port_dir: str = "") -> List[str]:
    """The command line as argv. map_path converts {game}/{gameExe} (Z:\\ paths under Proton)."""
    _require_game_exe(recipe, game_exe)
    mp = map_path or (lambda p: p)
    subs = {"{game}": mp(game_dir), "{gameExe}": mp(game_exe) if game_exe else "", "{port}": ""}

    def fill(token: str) -> str:
        for k, v in subs.items():
            token = token.replace(k, v)
        return token

    argv = [fill(t) for t in _split(recipe.run.args or "")]
    argv = [a for a in argv if a != "" or False]
    for f in flags:
        if f.kind == "Env" or not f.is_checked or not f.key.startswith("-"):
            continue
        if f.kind == "Value" and (f.value or "").strip():
            if "{value}" in f.key:
                argv.extend(t.replace("{value}", f.value) for t in _split(f.key))
            else:
                argv.extend(_split(f.key))
                argv.append(f.value)
        elif f.kind == "Switch":
            argv.extend(_split(f.key))
    return argv


def cache_env(settings) -> Dict[str, str]:
    """The folder the Larp launcher keeps its cache in (LARP_LINUX_CACHE), when the user chose one."""
    folder = (getattr(settings, "cache_folder", None) or "").strip()
    if not folder:
        return {}
    path = os.path.abspath(os.path.expanduser(folder))
    try:
        os.makedirs(path, exist_ok=True)
    except OSError:
        pass
    return {"LARP_LINUX_CACHE": path}


def build_env(flags: Iterable[FlagOption]) -> Dict[str, str]:
    env: Dict[str, str] = {}
    for f in flags:
        if f.kind != "Env":
            continue
        if f.is_checked:
            if (f.value or "").strip():
                env[f.key] = f.value
        elif (f.off_value or "").strip():
            # An environment switch that is on by default has to send its off value.
            env[f.key] = f.off_value
    return env


def recipe_env(recipe: Recipe) -> Dict[str, str]:
    """Linux-only environment a recipe sets (e.g. VODKA's d3dcompiler_47 override)."""
    env: Dict[str, str] = {str(k): str(v) for k, v in (getattr(recipe, "linux_env", None) or {}).items()}
    if "WINEDLLOVERRIDES" in env:
        # Keep overrides the user exported before starting the launcher, and Proton's own ones.
        current = os.environ.get("WINEDLLOVERRIDES", "")
        parts = [p for p in current.split(";") if p]
        for token in env["WINEDLLOVERRIDES"].split(";"):
            if token and token not in parts:
                parts.append(token)
        env["WINEDLLOVERRIDES"] = ";".join(parts)
    return env


# ------------------------------------------------------------------------------- tools

def tool_path(base: Optional[str] = None) -> str:
    """PATH plus the places user-installed toolchains live but non-login shells often miss.

    `base` is the PATH to extend, defaulting to this process's. A desktop-started launcher usually
    has neither ~/.local/bin nor /usr/local/bin, which is where umu-run and Steam's helpers land,
    and a port's own run.sh inherits what it is given (#185).
    """
    home = os.path.expanduser("~")
    extra = [os.path.join(os.environ.get("CARGO_HOME", os.path.join(home, ".cargo")), "bin"),
             # Homebrew is preinstalled on Bazzite and Bluefin and needs no root; the app is started
             # from the desktop, where its bin folder is not on PATH.
             "/home/linuxbrew/.linuxbrew/bin",
             os.path.join(home, ".linuxbrew", "bin"),
             os.path.join(home, ".local", "bin"), "/usr/local/bin",
             "/usr/local/sbin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"]
    parts = [p for p in (os.environ.get("PATH", "") if base is None else base).split(os.pathsep) if p]
    for e in extra:
        if e not in parts:
            parts.append(e)
    return os.pathsep.join(parts)


def which(name: str) -> Optional[str]:
    import shutil
    return shutil.which(name, path=tool_path())


def run_capture(argv: Sequence[str], workdir: Optional[str] = None, timeout: float = 15,
                env: Optional[Dict[str, str]] = None) -> Optional[str]:
    """Output of a short command, or None when it is missing or fails."""
    try:
        exe = argv[0] if os.path.isabs(argv[0]) else which(argv[0])
        if exe is None:
            return None
        if workdir and not os.path.isdir(workdir):
            return None
        full_env = dict(os.environ)
        full_env["PATH"] = tool_path()
        if env:
            full_env.update(env)
        p = subprocess.run([exe, *argv[1:]], cwd=workdir, env=full_env, stdin=subprocess.DEVNULL,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
        if p.returncode != 0:
            return None
        return (p.stdout + p.stderr).decode("utf-8", errors="replace").strip()
    except (OSError, subprocess.TimeoutExpired):
        return None


# ------------------------------------------------------------------------------- processes

def kill_tree(proc: subprocess.Popen, grace: float = 2.0) -> None:
    """SIGTERM to the whole process group, SIGKILL after a grace period."""
    if proc.poll() is not None:
        return
    try:
        pgid = os.getpgid(proc.pid)
    except OSError:
        pgid = None
    try:
        if pgid is not None:
            os.killpg(pgid, signal.SIGTERM)
        else:
            proc.terminate()
    except OSError:
        pass
    deadline = time.monotonic() + grace
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            break
        time.sleep(0.05)
    try:
        if pgid is not None:
            os.killpg(pgid, signal.SIGKILL)   # stragglers in the group, even if the leader exited
        elif proc.poll() is None:
            proc.kill()
    except OSError:
        pass


class Runner:
    """One running process: streams merged stdout/stderr line by line and supports cancellation."""

    def __init__(self, argv: Sequence[str], workdir: str, env: Optional[Dict[str, str]] = None,
                 stdin: Optional[str] = None) -> None:
        self.argv = list(argv)
        self.workdir = workdir
        self.env = env
        self.stdin = stdin
        self.proc: Optional[subprocess.Popen] = None
        self.started_at: Optional[float] = None
        self._killed = False

    def start(self) -> subprocess.Popen:
        os.makedirs(self.workdir, exist_ok=True)
        full_env = dict(os.environ if self.env is None else self.env)
        full_env["PATH"] = tool_path(full_env.get("PATH"))
        exe = self.argv[0]
        if not os.path.isabs(exe) and os.sep not in exe:
            found = which(exe)
            if found is None:
                raise FileNotFoundError(f"{exe} was not found on PATH or in ~/.cargo/bin.")
            exe = found
        self.proc = subprocess.Popen(
            [exe, *self.argv[1:]], cwd=self.workdir, env=full_env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            start_new_session=True, close_fds=True)
        self.started_at = time.monotonic()
        # Ports ask first-run questions on stdin; with no answer they wait forever behind a prompt
        # nobody can see. Send the recipe's answer, then close it.
        try:
            if self.stdin:
                self.proc.stdin.write((self.stdin + "\n").encode("utf-8"))
            self.proc.stdin.close()
        except OSError:
            pass
        return self.proc

    def stop(self, after: Optional[Callable[[], None]] = None) -> None:
        """Stops the tree off the calling thread (the grace period must never block the UI)."""
        self._killed = True
        proc = self.proc

        def work():
            if proc is not None:
                kill_tree(proc)
            if after is not None:
                try:
                    after()
                except Exception:  # noqa: BLE001
                    pass

        threading.Thread(target=work, daemon=True).start()

    @property
    def killed(self) -> bool:
        return self._killed

    def wait(self, on_line: Callable[[str], None], cancel: Optional[CancelToken] = None) -> int:
        """Streams output until the process exits. Raises OperationCancelled after a cancel."""
        assert self.proc is not None
        proc = self.proc
        if cancel is not None:
            cancel.on_cancel(self.stop)
        buf = b""
        out = proc.stdout
        while True:
            chunk = out.read1(65536) if hasattr(out, "read1") else out.read(4096)
            if not chunk:
                break
            buf += chunk
            while True:
                nl = buf.find(b"\n")
                if nl < 0:
                    break
                line, buf = buf[:nl], buf[nl + 1:]
                on_line(line.rstrip(b"\r").decode("utf-8", errors="replace"))
            if len(buf) > 1 << 20:   # a progress bar without newlines: do not grow forever
                on_line(buf.decode("utf-8", errors="replace"))
                buf = b""
        if buf:
            on_line(buf.rstrip(b"\r").decode("utf-8", errors="replace"))
        code = proc.wait()
        try:
            out.close()
        except OSError:
            pass
        if cancel is not None and cancel.cancelled:
            raise OperationCancelled()
        return code


def run(argv: Sequence[str], workdir: str, env: Optional[Dict[str, str]], on_line: Callable[[str], None],
        cancel: Optional[CancelToken] = None, on_started: Optional[Callable[[Runner], None]] = None,
        stdin: Optional[str] = None) -> int:
    """RunAsync from the C# launcher: run to completion, streaming lines."""
    full = dict(os.environ)
    full["PATH"] = tool_path()
    for name, value in (env or {}).items():
        # None removes it: a build must not inherit what the caller decided to drop.
        if value is None:
            full.pop(name, None)
        else:
            full[name] = value
    r = Runner(argv, workdir, full, stdin)
    if cancel is not None:
        cancel.throw_if_cancelled()
    r.start()
    if on_started is not None:
        on_started(r)
    return r.wait(on_line, cancel)


def run_in_thread(fn: Callable[[], None]) -> threading.Thread:
    t = threading.Thread(target=fn, daemon=True)
    t.start()
    return t
