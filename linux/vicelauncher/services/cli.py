"""Headless commands: list, install, update, run, with no window and no prompts."""

from __future__ import annotations

import json
import os
import shutil
import signal
import subprocess
import sys
from typing import List, Optional

from ..model import Effort
from . import (flag_scanner, fs_util, install_engine, launcher, paths, port_store, proton, recipe_store, runners,
               steam_deck)
from .cancel import CancelToken

COMMANDS = {"--list", "--install", "--update", "--run", "--shortcut", "--add-to-steam", "--remove-from-steam",
            "--deck", "--help", "-h", "--version"}


def wants(argv) -> bool:
    return bool(argv) and argv[0].lower() in COMMANDS


def _need_gb(recipe) -> int:
    kind = (recipe.source.type or "").lower()
    return 15 if ("git" in kind or "local" in kind) else 12


def _ports(settings) -> List[tuple]:
    ids = set()
    try:
        for name in os.listdir(recipe_store.recipes_dir()):
            if name.endswith(".json"):
                ids.add(name[:-5])
    except OSError:
        pass
    for entry in runners.all_entries():
        ids.add(entry.id)
    rows = []
    for pid in sorted(pid for pid in ids if not pid.startswith("_")):
        entry = runners.find(pid)
        rows.append((pid, entry.name if entry else pid, port_store.port_exists(settings, pid)))
    return rows


def _install(settings, pid: str) -> int:
    if not recipe_store.has_recipe(pid):
        print(f"No recipe for '{pid}' in this build. Try --list.", file=sys.stderr)
        return 1
    if not settings.game_folder or not os.path.isdir(settings.game_folder):
        print("Set the game folder in the app's Settings first; headless installs never prompt.", file=sys.stderr)
        return 1

    recipe = recipe_store.load(pid)
    entry = runners.find(pid)
    need = _need_gb(recipe)
    free = fs_util.free_gb(paths.workspace(settings))
    if 0 <= free < need:
        print(f"Not enough space on the ports drive: about {need} GB needed, {free:.1f} GB free.", file=sys.stderr)
        return 1

    effort = Effort(id=pid, name=entry.name if entry else pid, repo=recipe.repo)
    state = port_store.load_state(settings, pid)
    engine = install_engine.InstallEngine(settings, effort, recipe)
    try:
        done = engine.install(
            state,
            lambda p: print(f"{('%.0f%% ' % p.percent) if p.percent is not None else ''}{p.detail}", flush=True),
            lambda line: print(line, flush=True),
            CancelToken())
        port_store.save_state(settings, pid, done)
        print(f"{pid}: {done.phase}")
        return 0 if done.phase in ("Ready", "Stopped") else 1
    except Exception as ex:  # noqa: BLE001
        print("install failed: " + str(ex), file=sys.stderr)
        return 1


def _run(settings, pid: str) -> int:
    if not recipe_store.has_recipe(pid):
        _notify(f"No recipe for '{pid}' in this build.")
        print(f"No recipe for '{pid}' in this build. Try --list.", file=sys.stderr)
        return 1
    recipe = recipe_store.load(pid)
    state = port_store.load_state(settings, pid)
    exe = install_engine.resolve_path(settings, pid, recipe.run.exe) or state.exe
    if not exe or not os.path.isfile(exe):
        _notify(f"{pid} is not installed. Open ViceLauncher and install it first.")
        print(f"{pid} is not installed. Run --install {pid} first.", file=sys.stderr)
        return 1
    game = paths.game_dir(settings, pid)
    flags = flag_scanner.merge(recipe.flags, port_store.load_flag_cache(settings, pid))
    try:
        argv = launcher.build_argv(recipe, flags, game, install_engine.find_game_exe(game))
    except RuntimeError as ex:
        _notify(f"{pid}: {ex}")
        print(str(ex), file=sys.stderr)
        return 1
    flag_env = launcher.build_env(flags)
    work = (install_engine.resolve_path(settings, pid, recipe.run.working_dir)
            or state.work_dir or paths.port_dir(settings, pid))

    if proton.needs_proton(exe, "auto"):
        # The same plan the app uses: a private prefix, the port's flags, then the game.
        plan = proton.build_proton_command(
            exe, argv, settings=settings, port_dir=paths.port_dir(settings, pid), workdir=work,
            game_folder=settings.game_folder, workspace_root=paths.workspace(settings),
            flag_env=flag_env, protons=proton.discover_protons())
        if plan.setup_argv:
            setup = subprocess.run(plan.setup_argv, cwd=work, env=plan.env)
            if setup.returncode != 0:
                _notify("Proton could not prepare the prefix. See ViceLauncher's log.")
                print("Proton could not prepare the prefix.", file=sys.stderr)
                return 1
        process = subprocess.Popen(plan.argv, cwd=work, env=plan.env, start_new_session=True)
        code = _wait_for(process)
        return 0 if code == 0 else 1

    env = dict(os.environ)
    env.update(flag_env)
    process = subprocess.Popen([exe, *argv], cwd=work, env=env, start_new_session=True)
    code = _wait_for(process)
    return 0 if code == 0 else 1



def _desktop_dir() -> str:
    explicit = os.environ.get("XDG_DESKTOP_DIR")
    if explicit:
        return explicit
    config = os.path.join(os.path.expanduser("~"), ".config", "user-dirs.dirs")
    try:
        with open(config, encoding="utf-8") as handle:
            for line in handle:
                if line.strip().startswith("XDG_DESKTOP_DIR="):
                    value = line.split("=", 1)[1].strip().strip('"')
                    return value.replace("$HOME", os.path.expanduser("~"))
    except OSError:
        pass
    return os.path.join(os.path.expanduser("~"), "Desktop")


def _launcher_path() -> str:
    return paths.launcher_path()


def _notify(text: str) -> None:
    """A Steam shortcut runs with no terminal; a failed launch still has to say something."""
    try:
        if not sys.stderr.isatty() and shutil.which("notify-send"):
            subprocess.Popen(["notify-send", "ViceLauncher", text],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        pass


def _wait_for(process: subprocess.Popen) -> int:
    """Waits, and passes Steam's Stop (or Ctrl+C) on to the whole process group."""
    def stop(_signum, _frame):
        try:
            os.killpg(os.getpgid(process.pid), signal.SIGTERM)
        except OSError:
            try:
                process.terminate()
            except OSError:
                pass

    previous = {}
    for sig in (signal.SIGTERM, signal.SIGINT):
        try:
            previous[sig] = signal.signal(sig, stop)
        except (ValueError, OSError):
            pass
    try:
        return process.wait()
    finally:
        for sig, handler in previous.items():
            try:
                signal.signal(sig, handler)
            except (ValueError, OSError):
                pass


def _shortcut(settings, pid: str, custom: Optional[str]) -> int:
    if not recipe_store.has_recipe(pid):
        print(f"No recipe for '{pid}' in this build. Try --list.", file=sys.stderr)
        return 1
    state = port_store.load_state(settings, pid)
    exe = state.exe or install_engine.resolve_path(settings, pid, recipe_store.load(pid).run.exe)
    if not state.is_ready or not exe or not os.path.isfile(exe):
        print(f"{pid} is not installed. Run --install {pid} first.", file=sys.stderr)
        return 1

    entry = runners.find(pid)
    name = (custom or ("Play " + (entry.name if entry else pid))).strip()
    name = "".join(" " if ch in '/\\:*?"<>|' else ch for ch in name).strip() or ("ViceLauncher " + pid)

    folder = _desktop_dir()
    try:
        os.makedirs(folder, exist_ok=True)
    except OSError as ex:
        print(f"Could not create {folder}: {ex}", file=sys.stderr)
        return 1

    from .. import REPO_ROOT
    launcher = _launcher_path()
    logo = os.path.join(REPO_ROOT, "logo.png")
    path = os.path.join(folder, name + ".desktop")
    body = f"""[Desktop Entry]
Type=Application
Name={name}
Comment=Play {entry.name if entry else pid} through ViceLauncher
Exec="{launcher}" --run {pid}
Icon={logo if os.path.isfile(logo) else "applications-games"}
Terminal=false
Categories=Game;
"""
    try:
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(body)
        os.chmod(path, 0o755)
    except OSError as ex:
        print(f"Could not write {path}: {ex}", file=sys.stderr)
        return 1
    print(path)
    return 0

def _update(settings, pid: Optional[str], as_json: bool) -> int:
    targets = [pid] if pid else [r[0] for r in _ports(settings) if r[2]]
    if not targets:
        print("Nothing is installed.")
        return 0
    failed = sum(1 for target in targets if _install(settings, target) != 0)
    return 0 if failed == 0 else 1


def run(argv) -> int:
    command = argv[0].lower()
    as_json = "--json" in [a.lower() for a in argv[1:]]
    rest = [a for a in argv[1:] if a.lower() != "--json"]
    settings = port_store.load_settings()

    if command in ("--help", "-h"):
        print("""ViceLauncher, headless

  --list [--json]            Ports this launcher can install, and their state
  --install <id>             Install or reinstall one port, waiting for it to finish
  --update [id|--all]        Reinstall every installed port, or one of them
  --run <id>                 Start an installed native Linux port and wait for it to exit
  --shortcut <id> [--name N] Put a desktop shortcut on the Desktop that runs the port
  --add-to-steam [id]        Add the launcher, or one port, to Steam as a non-Steam game
  --remove-from-steam [id]   Remove the launcher's shortcuts from Steam (all, or one port)
  --deck [--json]            Say whether this is a Steam Deck, in Gaming Mode, and which Steam it found
  --version                  Print the version
  --help                     This text

Exit codes: 0 ok, 1 failed, 2 usage.""")
        return 0

    if command == "--version":
        from .. import VERSION
        print(f"ViceLauncher {VERSION} (Linux)")
        return 0

    if command == "--list":
        rows = _ports(settings)
        if as_json:
            print(json.dumps([{"id": i, "name": n, "installed": inst} for i, n, inst in rows]))
        else:
            for i, n, inst in rows:
                print(f"{i:<32} {n:<34} {'installed' if inst else ''}")
        return 0

    if command == "--install":
        return _install(settings, rest[0]) if len(rest) == 1 else 2

    if command == "--run":
        return _run(settings, rest[0]) if len(rest) == 1 else 2

    if command == "--shortcut":
        if not rest:
            return 2
        name = " ".join(rest[2:]) if len(rest) > 2 and rest[1] == "--name" else None
        return _shortcut(settings, rest[0], name)

    if command == "--update":
        target = rest[0] if rest and rest[0] != "--all" else None
        return _update(settings, target, as_json)

    if command == "--add-to-steam":
        try:
            if rest:
                entry = runners.find(rest[0])
                names = [entry.name if entry else rest[0]]
                print(steam_deck.register(settings, [rest[0]], include_launcher=False))
            else:
                print(steam_deck.register(settings, steam_deck.installed_ids(settings), include_launcher=True))
            return 0
        except Exception as ex:  # noqa: BLE001
            print(str(ex), file=sys.stderr)
            return 1

    if command == "--remove-from-steam":
        try:
            ids = [rest[0]] if rest else None
            print(steam_deck.unregister(ids))
            return 0
        except Exception as ex:  # noqa: BLE001
            print(str(ex), file=sys.stderr)
            return 1

    if command == "--deck":
        info = {
            "deck": steam_deck.is_deck(),
            "gaming_mode": steam_deck.in_gaming_mode(),
            "system": steam_deck.describe(),
            "steam_roots": steam_deck.steam_roots(),
            "shortcuts": steam_deck.shortcut_files(),
        }
        if as_json:
            print(json.dumps(info))
        else:
            print(info["system"])
            print("Steam: " + (", ".join(info["steam_roots"]) or "not found"))
            print("Shortcuts: " + (", ".join(info["shortcuts"]) or "none yet"))
        return 0

    return 2
