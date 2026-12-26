"""SelfTest: every check of the Windows build, plus the Linux and Proton behaviour.

Runs headless (`./vicelauncher --selftest`), writes ~/.local/share/ViceLauncher/selftest.log and
returns the number of failures as the exit code.
"""

from __future__ import annotations

import datetime as _dt
import json
import os
import shutil
import sys
import tempfile
import time
import urllib.parse
from typing import List

from ..model import Effort, FlagOption, PortState, Recipe, Rig, RunSpec, Settings, christmas_active, christmas_season_active, looks_private
from ..ui import theme as ui_theme
from . import (error_reporter, failure_classifier, flag_scanner, hardlinker, install_engine, launcher, paths,
               port_store, proton, recipe_store, score, shaders, system_info, system_monitor, tracker_client)


def _runner_cache_freshness() -> bool:
    """A cache downloaded after the shipped list may move a repo link; a stale cache may not."""
    from . import runners
    saved = (runners.shipped_file, runners.cache_file, runners.dir_path)
    tmp = tempfile.mkdtemp(prefix="vl-runners-")
    try:
        shipped = os.path.join(tmp, "shipped.json")
        cache = os.path.join(tmp, "cache.json")

        def entry(repo):
            return [{"id": "demo", "name": "Demo", "repo": repo,
                     "recipe": {"id": "demo", "repo": repo, "homepage": repo}}]

        with open(shipped, "w", encoding="utf-8") as f:
            json.dump(entry("owner/old"), f)
        with open(cache, "w", encoding="utf-8") as f:
            json.dump(entry("https://git.gtahub.st/github/owner--new"), f)
        os.utime(shipped, (1000, 1000))
        os.utime(cache, (2000, 2000))
        runners.shipped_file = lambda: shipped
        runners.cache_file = lambda: cache
        runners.dir_path = lambda: tmp
        fresh = {e.id: e for e in runners.all_entries()}["demo"]
        if fresh.repo != "https://git.gtahub.st/github/owner--new":
            return False
        os.utime(cache, (500, 500))
        stale = {e.id: e for e in runners.all_entries()}["demo"]
        return stale.repo == "owner/old"
    finally:
        runners.shipped_file, runners.cache_file, runners.dir_path = saved
        shutil.rmtree(tmp, ignore_errors=True)


def run() -> int:
    lines: List[str] = []
    failures = 0

    def check(name: str, ok: bool, detail: str = "") -> None:
        nonlocal failures
        lines.append(("PASS  " if ok else "FAIL  ") + name + (f"  :: {detail}" if detail else ""))
        if not ok:
            failures += 1

    def guard(name: str, fn) -> None:
        try:
            fn()
        except Exception as ex:  # noqa: BLE001 - a crashing section is one failure, not the whole run
            import traceback
            check(name + " (section crashed)", False, f"{type(ex).__name__}: {ex}")
            lines.append(traceback.format_exc())

    # ============================================================================ original checks

    theme_keys = ("window", "panel", "panel2", "line", "text", "muted", "tab", "accent", "accent_text",
                  "success", "success_text", "danger", "warn", "nvidia", "amd", "intel", "pink", "amber",
                  "orange", "xmas_red", "xmas_green", "xmas_gold", "xmas_snow", "outline_xmas",
                  "chart1", "chart2", "chart3", "chart4", "progress", "outline", "rail")
    extra_themes = ("nord", "tokyo", "catppuccin", "gruvbox", "rosepine")
    check("five extra built-in themes have complete palettes and light/dark bases",
          [pref for pref, _name in ui_theme.THEME_OPTIONS][:3] == ["dark", "light", "system"]
          and all(pref in ui_theme.THEMES and all(k in ui_theme.THEMES[pref] for k in theme_keys)
                  for pref in extra_themes)
          and all(ui_theme.resolve(pref) == (pref != "rosepine") for pref in extra_themes))

    check("Christmas decorations follow the toggle and end on January 2",
          christmas_active(Settings(), _dt.date(2026, 11, 15))
          and christmas_active(Settings(), _dt.date(2026, 12, 25))
          and christmas_active(Settings(), _dt.date(2027, 1, 1))
          and not christmas_active(Settings(), _dt.date(2027, 1, 2))
          and not christmas_active(Settings(), _dt.date(2027, 7, 1))
          and not christmas_active(Settings(christmas_decorations=False), _dt.date(2026, 12, 25))
          and christmas_season_active(_dt.date(2026, 12, 25))
          and not christmas_season_active(_dt.date(2027, 1, 2))
          and not christmas_season_active(_dt.date(2027, 7, 1)))

    def tracker():
        fixture = ('{"efforts":['
                   '{"id":"a","name":"A","repo":"x/a","tier":"tracked","stats":{"stars":1,"missing":false},"gta":{"fps":9}},'
                   '{"id":"b","name":"B","repo":"","tier":"tracked","stats":{"stars":1,"missing":false}},'
                   '{"id":"c","name":"C","repo":"x/c","tier":"tracked","stats":{"stars":1,"missing":true}},'
                   '{"id":"d","name":"D","repo":"x/d","tier":"watchlist","stats":{"stars":1,"missing":false}}]}')
        top = tracker_client.parse(fixture)
        check("tracker keeps tracked and watchlist repos, drops empty ones", len(top) == 2, f"count={len(top)}")
        check("tracker ranks from one", len(top) == 2 and top[0].rank == 1)
        check("tracker reads fps", any(abs(t.fps - 9) < 0.01 for t in top))

        no_stats = ('{"efforts":['
                    '{"id":"a","name":"A","repo":"x/a","tier":"tracked","gta":{"fps":4}},'
                    '{"id":"b","name":"B","repo":"x/b","tier":"tracked","stats":null},'
                    '{"id":"../evil","name":"E","repo":"x/e","tier":"tracked","stats":{}},'
                    '{"id":"c","name":"C","repo":"x/c","tier":"tracked","stats":{"missing":false}}]}')
        tolerant = tracker_client.parse(no_stats)
        check("tracker survives a missing or null stats block", len(tolerant) == 3, f"count={len(tolerant)}")
        check("tracker drops an id that is not a folder name", all(t.id != "../evil" for t in tolerant))

        nuked = ('{"efforts":['
                 '{"id":"a","name":"A","repo":"x/a","tier":"tracked","stats":{},"gta":{}},'
                 '{"id":"n","name":"N","repo":"x/n","tier":"tracked","stats":{},"nuked":{"keepScore":false}}]}')
        check("tracker drops nuked entries", len(tracker_client.parse(nuked)) == 1)

        # The list shipped for a network that cannot reach the tracker: without it a first start
        # shows one port and nothing else.
        built_in = (tracker_client.parse(open(tracker_client.FALLBACK, encoding="utf-8").read())
                    if os.path.isfile(tracker_client.FALLBACK) else [])
        check("the app ships a fallback port list", len(built_in) > 5,
              f"count={len(built_in)} at {tracker_client.FALLBACK}")

    guard("tracker", tracker)

    def globs():
        check("glob: Saves/** matches a nested file", hardlinker.glob_match("Saves/slot1.zip", "Saves/**"))
        check("glob: *.log matches at the root", hardlinker.glob_match("victory.log", "*.log"))
        check("glob: *.log does not match .rpf", not hardlinker.glob_match("levels.rpf", "*.log"))
        check("glob: case-insensitive and nested **", hardlinker.glob_match("Cache/Shaders/A.BIN", "cache/**/*.bin"))
        check("glob: ? matches one character", hardlinker.glob_match("save1.dat", "save?.dat")
              and not hardlinker.glob_match("save10.dat", "save?.dat"))

    guard("globs", globs)

    root = os.path.join(paths.local_root(), "selftest")

    def links():
        if os.path.lexists(root):
            shutil.rmtree(root)
        src = os.path.join(root, "game")
        dst = os.path.join(root, "work")
        os.makedirs(os.path.join(src, "lost+found"))
        os.makedirs(dst)
        with open(os.path.join(src, "big.rpf"), "w") as f:
            f.write("x" * 4096)
        with open(os.path.join(src, "note.txt"), "w") as f:
            f.write("hello")
        with open(os.path.join(src, "victory.log"), "w") as f:
            f.write("log")
        with open(os.path.join(src, "lost+found", "junk"), "w") as f:
            f.write("not the game")

        check("same_filesystem: a folder and its sibling share st_dev", paths.same_filesystem(src, dst))
        check("same_filesystem: walks up to an existing ancestor",
              paths.same_filesystem(os.path.join(dst, "not", "yet", "made"), src))
        check("same_filesystem: /proc is a different filesystem", not paths.same_filesystem(src, "/proc"))

        result = hardlinker.link(src, dst, ["*.log"])
        check("link copies only declared writable files", result.linked == 2 and result.copied == 1,
              f"linked={result.linked} copied={result.copied} symlinked={result.symlinked}")
        check("link skips protected folders (lost+found)", not os.path.exists(os.path.join(dst, "lost+found")))
        same_inode = os.stat(os.path.join(src, "big.rpf")).st_ino == os.stat(os.path.join(dst, "big.rpf")).st_ino
        check("link is a real hardlink (same inode)", same_inode)

        with open(os.path.join(dst, "victory.log"), "a") as f:
            f.write(" more")
        with open(os.path.join(src, "victory.log")) as f:
            check("writable copy does not touch the source", f.read() == "log")

        snap = hardlinker.snapshot(src)
        check("snapshot covers every source file", len(snap) == 3, f"count={len(snap)}")
        check("snapshot uses POSIX relative paths", all("\\" not in s.rel and not s.rel.startswith("/") for s in snap))
        check("verify is clean before any write", len(hardlinker.verify(src, snap)) == 0)

        with open(os.path.join(dst, "big.rpf"), "a") as f:
            f.write("!")
        changed = hardlinker.verify(src, snap)
        check("verify reports a write through the link", changed == ["big.rpf"], ",".join(changed))

        try:
            hardlinker.link(src, "/dev/shm/vicelauncher-selftest-other-fs" if os.path.isdir("/dev/shm") else "/proc/x",
                            [])
            check("link refuses a different filesystem", False, "no error raised")
        except RuntimeError as ex:
            check("link refuses a different filesystem", "same filesystem" in str(ex))
        finally:
            shutil.rmtree("/dev/shm/vicelauncher-selftest-other-fs", ignore_errors=True)

        # FsUtil: deleting a port folder must never follow a link into the game.
        port = os.path.join(root, "port")
        os.makedirs(os.path.join(port, "compatdata", "pfx", "dosdevices"))
        os.symlink(src, os.path.join(port, "compatdata", "pfx", "dosdevices", "z:"))
        os.link(os.path.join(src, "note.txt"), os.path.join(port, "note.txt"))
        from .fs_util import delete_tree
        delete_tree(port)
        check("uninstall delete leaves the game intact through symlinks and hardlinks",
              not os.path.exists(port) and os.path.isfile(os.path.join(src, "note.txt"))
              and os.path.isfile(os.path.join(src, "big.rpf")))

        # The game exe lookup is case-insensitive.
        os.makedirs(os.path.join(src, "Content"))
        with open(os.path.join(src, "Content", "GAME_SCARLETT_MASTER.EXE"), "wb") as f:
            f.write(b"MZ" + b"\0" * 64)
        found = install_engine.find_game_exe(src)
        check("find_game_exe is case-insensitive", found is not None and found.endswith("GAME_SCARLETT_MASTER.EXE"),
              str(found))
        sc = system_info.scan(src)
        check("scan finds the exe, the .rpf and the files", sc.exe is not None and sc.rpf_count == 1
              and sc.file_count == 4 and sc.looks_like_game, f"{sc.summary} count={sc.file_count}")

    guard("hardlinks", links)

    def issue_regressions():
        from . import fs_util
        td = tempfile.mkdtemp(prefix="vl-issue-regressions-")
        try:
            def fake_pe(x64: bool) -> bytes:
                b = bytearray(0x200)
                b[0:2] = b"MZ"
                b[0x3C:0x40] = (0x80).to_bytes(4, "little")
                b[0x80:0x84] = b"PE\0\0"
                b[0x98:0x9A] = (0x20B if x64 else 0x10B).to_bytes(2, "little")
                return bytes(b)

            # A 32-bit repack installer/shortcut named game_scarlett_master.exe beside the real game.
            with open(os.path.join(td, "game_scarlett_master.exe"), "wb") as f:
                f.write(fake_pe(False))
            os.makedirs(os.path.join(td, "Real game"))
            real_exe = os.path.join(td, "Real game", "game_scarlett_master.exe")
            with open(real_exe, "wb") as f:
                f.write(fake_pe(True))
            check("PE headers tell a 32-bit repack stub from the 64-bit game",
                  install_engine.pe_is_64bit(os.path.join(td, "game_scarlett_master.exe")) is False
                  and install_engine.pe_is_64bit(real_exe) is True)
            chosen = install_engine.find_game_exe(td)
            check("find_game_exe skips a 32-bit stub and picks the 64-bit game",
                  chosen == real_exe, str(chosen))
            stub_dir = os.path.join(td, "Repack shortcut")
            os.makedirs(stub_dir)
            with open(os.path.join(stub_dir, "game_scarlett_master.exe"), "wb") as f:
                f.write(fake_pe(False))
            found_real = install_engine.find_real_game_exe(stub_dir, min_bytes=0)
            check("a chosen folder with only the 32-bit stub finds the real game nearby",
                  found_real == real_exe, str(found_real))
            launch_settings = Settings(game_folder=td, workspace_root=os.path.join(td, "ws"))
            launch_found = install_engine.launch_game_exe(launch_settings, "victory-bogdy")
            check("launch_game_exe falls back to the chosen folder when the port workspace has no game",
                  launch_found == real_exe, str(launch_found))

            # Windows-made zips use backslashes: extract them as folders, never as literal backslash names.
            import zipfile as _zip
            winzip = os.path.join(td, "windows-made.zip")
            with _zip.ZipFile(winzip, "w") as z:
                info = _zip.ZipInfo("placeholder")
                info.filename = "assets\\shadder.ico"
                z.writestr(info, b"ico")
                info2 = _zip.ZipInfo("placeholder2")
                info2.filename = "assets\\nested\\file.txt"
                z.writestr(info2, b"nested")
                z.writestr("../escaped.txt", b"no")
            out_dir = os.path.join(td, "windows-extract")
            skipped = fs_util.extract_zip(winzip, out_dir)
            check("zip extraction turns Windows backslash paths into folders",
                  os.path.isfile(os.path.join(out_dir, "assets", "shadder.ico"))
                  and os.path.isfile(os.path.join(out_dir, "assets", "nested", "file.txt")),
                  str(os.listdir(out_dir)))
            check("zip extraction drops traversal entries", skipped == 1 and not os.path.exists(
                os.path.join(td, "escaped.txt")), f"skipped={skipped}")
        finally:
            shutil.rmtree(td, ignore_errors=True)

    guard("issue regressions", issue_regressions)

    def readme():
        text = ("Usage:\n"
                "--rt                 enable ray tracing\n"
                "--no-rt              disable ray tracing on NVIDIA\n"
                "--fsr-quality        tested upscaler profile\n"
                "--console <profile>  series-x or another profile\n"
                "Build with `cargo build --release --features diagnostics`.")
        scanned = flag_scanner.from_readme(text)
        keys = {f.key.lower() for f in scanned}
        check("readme scan finds --rt", "--rt" in keys)
        check("readme scan finds --no-rt", "--no-rt" in keys)
        check("readme scan finds --fsr-quality", "--fsr-quality" in keys)
        check("readme scan marks a value flag", any(f.key == "--console" and f.kind == "Value" for f in scanned))
        check("readme scan skips build flags", "--release" not in keys and "--features" not in keys)
        check("readme scan keeps the text after the flag as description",
              any(f.key == "--rt" and "ray tracing" in f.desc.lower() for f in scanned))

    guard("readme", readme)

    def argv():
        recipe = Recipe(run=RunSpec(args='run "{gameExe}" --execute'))
        flags = [FlagOption(key="--rt", kind="Switch", is_checked=False),
                 FlagOption(key="--validate", kind="Switch", is_checked=True),
                 FlagOption(key="--console", kind="Value", is_checked=True, value="series-x"),
                 FlagOption(key="VICTORY_BVH", kind="Env", is_checked=True, value="0")]
        args = launcher.build_args(recipe, flags, r"C:\Games\GTA VI", r"C:\Games\GTA VI\game.exe")
        check("argv keeps the template order", args.startswith('run "C:\\Games\\GTA VI\\game.exe" --execute'), args)
        check("argv appends only checked switches", "--validate" in args and "--rt " not in args, args)
        check("argv quotes a value flag", "--console series-x" in args, args)
        env = launcher.build_env(flags)
        check("env flags become environment variables", env.get("VICTORY_BVH") == "0")

        set_flag = FlagOption(key="--set VICTORY_BVH_BUILDER={value}", kind="Value", is_checked=True, value="0")
        set_args = launcher.build_args(Recipe(run=RunSpec(args="play")), [set_flag], "g", None)
        check("value-in-key flags substitute {value}", "--set VICTORY_BVH_BUILDER=0" in set_args, set_args)

        quoted = launcher.quote("C:\\Games\\GTA VI\\")
        check("quote doubles a trailing backslash", quoted == '"C:\\Games\\GTA VI\\\\"', quoted)

        # Linux argv: tokenised before substitution, so spaces never split an argument.
        game_dir = "/mnt/games/GTA VI"
        game_exe = "/mnt/games/GTA VI/game_scarlett_master.exe"
        native = launcher.build_argv(recipe, flags, game_dir, game_exe)
        check("native argv keeps a path with spaces as one POSIX argument",
              native[:3] == ["run", game_exe, "--execute"], repr(native))
        wine = launcher.build_argv(recipe, flags, game_dir, game_exe, map_path=proton.to_wine_path)
        check("Proton argv translates {gameExe} to a Z:\\ path",
              wine[1] == "Z:\\mnt\\games\\GTA VI\\game_scarlett_master.exe", repr(wine))
        check("Proton argv keeps switches and values as separate arguments",
              wine[3:] == ["--validate", "--console", "series-x"], repr(wine))
        set_argv = launcher.build_argv(Recipe(run=RunSpec(args="play")), [set_flag], game_dir, None)
        check("argv splits value-in-key flags into two arguments",
              set_argv == ["play", "--set", "VICTORY_BVH_BUILDER=0"], repr(set_argv))
        try:
            launcher.build_argv(recipe, flags, game_dir, None)
            check("argv refuses {gameExe} without a game executable", False)
        except RuntimeError:
            check("argv refuses {gameExe} without a game executable", True)
        check("wine path of a POSIX path", proton.to_wine_path("/home/u/a b/c.exe") == "Z:\\home\\u\\a b\\c.exe")

    guard("argv", argv)

    def scoring():
        rig = Rig(gpu_vendor="NVIDIA", gpu_name="test card", vram_gb=12)
        nv = Effort(fps=20, stability=0.8, gpu=["NVIDIA"], playable=1)
        amd = Effort(fps=20, stability=0.8, gpu=["AMD"], playable=1)
        check("fit rewards the matching GPU vendor", score.fit(nv, rig) > score.fit(amd, rig) + 20,
              f"{score.fit(nv, rig)} vs {score.fit(amd, rig)}")
        check("fit is zero for a build that does not run", score.fit(Effort(fps=0), rig) == 0)
        vodka_fit = Effort(id="vodka", fps=28.8, gpu=["NVIDIA", "AMD"], playable=1, percent=92.5)
        kelv_fit = Effort(id="kelvaroq", fps=22.2, stability=0.8, story=0.25, gpu=["NVIDIA", "AMD"], playable=1, percent=86)
        check("best speed and progress beats lower stats with extra fields",
              score.fit(vodka_fit, rig) > score.fit(kelv_fit, rig) + 3,
              f"{score.fit(vodka_fit, rig)} vs {score.fit(kelv_fit, rig)}")
        mini_fit = Effort(id="minixs", fps=30, stability=0.85, story=0.5, gpu=["NVIDIA", "AMD"], playable=1)
        generic_fit = Effort(id="other", fps=30, stability=0.85, story=0.5, gpu=["NVIDIA", "AMD"], playable=1)
        check("MiniXS fit is rated below the same raw stats",
              score.fit(mini_fit, rig) <= score.fit(generic_fit, rig) - 10,
              f"{score.fit(mini_fit, rig)} vs {score.fit(generic_fit, rig)}")
        radeon = Rig(gpu_vendor="AMD", gpu_name="test Radeon", vram_gb=16)
        check("an AMD build wins on an AMD card", score.fit(amd, radeon) > score.fit(nv, radeon),
              f"{score.fit(amd, radeon)} vs {score.fit(nv, radeon)}")
        linux_port = Effort(fps=25, gpu=["AMD"], playable=1, platform="linux")
        windows_port = Effort(fps=25, gpu=["AMD"], playable=1)
        check("a native Linux build gets the platform bonus",
              score.fit(linux_port, radeon) > score.fit(windows_port, radeon),
              f"{score.fit(linux_port, radeon)} vs {score.fit(windows_port, radeon)}")
        big = Effort(fps=25, gpu=["NVIDIA"], playable=1, percent=80, vram=16)
        small = Effort(fps=25, gpu=["NVIDIA"], playable=1, percent=80, vram=8)
        twelve = Rig(gpu_vendor="NVIDIA", vram_gb=12)
        check("a card below a build's tuning is penalised", score.fit(big, twelve) < score.fit(small, twelve),
              f"{score.fit(big, twelve)} vs {score.fit(small, twelve)}")
        kelv = Effort(loads=1, boots=1, menu=1, world=1, playable=1, story=0.25, render=0.25, fps=10, stability=0.8)
        check("percent follows the tracker's ladder", abs(score.percent(kelv) - 68.8) < 0.3,
              f"{score.percent(kelv):.1f}")
        check("an unknown GPU vendor is not treated as the wrong vendor",
              not score.wrong_vendor(amd, Rig(gpu_vendor="Unknown")))
        check("wrong_vendor follows the build's GPU list",
              score.wrong_vendor(amd, rig) and not score.wrong_vendor(amd, radeon))
        vodka = Effort(id="vodka", fps=20, stability=0.8, gpu=["NVIDIA"], playable=1)
        check("VODKA counts as AMD-capable in the fit score",
              not score.wrong_vendor(vodka, radeon) and score.fit(vodka, radeon) >= 55,
              str(score.fit(vodka, radeon)))
        linux_amd = Effort(id="linux", fps=22, gpu=["AMD"], playable=1, platform="linux")
        check("the native Linux floor skips wrong-vendor and unmeasured builds",
              score.native_linux_fit(linux_amd, radeon) == 92
              and score.native_linux_fit(linux_amd, rig) is None
              and score.native_linux_fit(Effort(id="linux", gpu=["AMD"], platform="linux"), radeon) is None)

    guard("scoring", scoring)

    def recipes():
        for pid in ("kelvaroq", "victory-nvidia", "dexnom", "vitoriabr", "victory-gta6"):
            r = recipe_store.load(pid)
            check(f"recipe {pid}", r.id == pid and len(r.repo) > 0, r.repo)
        vn = recipe_store.load("victory-nvidia")
        vn_args = launcher.build_args(vn, vn.flags, r"C:\g", r"C:\g\game.exe")
        # Its settings live in victory-settings.txt (its F1 menu). A value here overrides that file on
        # every launch, which is what made a changed setting look unsaved.
        check("victory-nvidia passes no --set until one is chosen", "--set" not in vn_args, vn_args)
        chosen = [FlagOption(key=f.key, kind=f.kind, is_checked=True, value="0") for f in vn.flags]
        chosen_args = launcher.build_args(vn, chosen, r"C:\g", r"C:\g\game.exe")
        check("and passes it once it is", "--set VICTORY_BVH_BUILDER=0" in chosen_args, chosen_args)
        check("recipe paths normalise to POSIX",
              install_engine.resolve_path(Settings(workspace_root="/w"), "marvis", "app\\target\\release\\victory.exe")
              == "/w/marvis/app/target/release/victory.exe")
        generic = recipe_store.load("no-such-port")
        check("unknown ports fall back to the generic recipe",
              generic.id == "no-such-port" and not recipe_store.has_recipe("no-such-port"))
        cnf = recipe_store.load("cnf")
        check("CNF shows the Linux badge and gets the Linux fit floor",
              cnf.linux_badge is True and cnf.linux_fit >= 90, f"{cnf.linux_badge} {cnf.linux_fit}")
        check("Larpcity's display name matches the board", cnf.display == "Larpcity", cnf.display)
        for pid in ("cnf", "jaxe", "leila", "whiplash-amd", "whiplash-nvidia"):
            r = recipe_store.load(pid)
            copied = [g for g in r.writable
                      if hardlinker.glob_match("data/ttdb/graphics/ttdb_graphics.ttpf", g)]
            check(f"{pid} leaves the game's data folder linked, not copied", not copied, str(copied))
        gimzzy = recipe_store.load("gimzzy")
        check("GIMZZY runs larp.exe through Proton on Linux",
              gimzzy.run.exe.endswith("larp.exe") and gimzzy.run.args.startswith("run"),
              f"{gimzzy.run.exe} {gimzzy.run.args}")
        check("GIMZZY's display name matches the board", gimzzy.display == "GIMZZY", gimzzy.display)

        # Every shipped port, and every runner, must point the save manager at its README's saves folder.
        from . import runners as _runners
        bad_saves = []
        for filename in os.listdir(recipe_store.recipes_dir()):
            if not filename.endswith(".json") or filename.startswith("_"):
                continue
            recipe = recipe_store.load(filename[:-5])
            path = (recipe.saves or "").replace("\\", "/").rstrip("/")
            if not path or path in ("app/saves", "saves", "game/Saves"):
                bad_saves.append((recipe.id, path))
        for runner in _runners.all_entries():
            path = (runner.recipe.saves or "").replace("\\", "/").rstrip("/")
            if not path or path in ("app/saves", "saves", "game/Saves"):
                bad_saves.append((runner.id, path))
        check("every port names its README saves folder", not bad_saves, str(bad_saves[:4]))
        expected_saves = {
            "darlinglucia": "%LOCALAPPDATA%/DarlingLucia/data/7952987A/saves",
            "extreme": "%LOCALAPPDATA%/revictory/data/7952987A/saves",
            "omega-vi": "%LOCALAPPDATA%/Omega/data/7952987A/saves",
            "project-vi": "%LOCALAPPDATA%/pvi/data/7952987A/saves",
            "ravana": "%LOCALAPPDATA%/Ravana/data/7952987A/saves",
            "nonbigr": "app/data/7952987A/saves",
            "vivid-8gb": "app/data/7952987A/saves",
            "miranda": "%LOCALAPPDATA%/miranda/data/7952987A/saves",
            "victory-rx580": "%LOCALAPPDATA%/OldWolf/data-simo",
            "larp-dilih": "%LOCALAPPDATA%/dilih-stable/data/7952987A/saves",
        }
        mismatched = [(pid, (recipe_store.load(pid).saves or "").replace("\\", "/"))
                      for pid, want in expected_saves.items()
                      if (recipe_store.load(pid).saves or "").replace("\\", "/") != want]
        check("README save paths are applied to the known ports", not mismatched, str(mismatched[:4]))
        mini = _runners.find("minixs")
        check("MiniXS ships unrated until Build Watch ranks it",
              mini is not None and (mini.percent or 0) < 0 and (mini.fps or 0) > 0,
              f"{mini.percent if mini else 'none'} / {mini.fps if mini else 'none'}")
        amer = _runners.find("amer")
        check("AMER ships as a 6 GB-tuned runner with its release recipe",
              amer is not None and amer.repo == "MorizBrasco/amer"
              and amer.recipe.source.type == "release" and amer.recipe.source.asset == "AMER-*-Win64.zip"
              and amer.recipe.vram == 6 and amer.recipe.run.exe.replace("\\", "/") == "app/run-vicelauncher.cmd"
              and (amer.recipe.saves or "").replace("\\", "/").rstrip("/") == "app/data/7952987A/saves",
              f"{amer.repo if amer else 'none'} {amer.recipe.saves if amer else ''}")
        if amer is not None:
            arun = next((f.get("text", "") for f in (amer.recipe.files or [])
                         if f.get("path") == "run-vicelauncher.cmd"), "")
            check("AMER's wrapper picks its standard/No-RT/Legacy cores and applies VRAM tiers",
                  "bin\\larp.exe" in arun and "bin\\legacy\\larp-legacy.exe" in arun
                  and "LARP_TIER_A_TUNE" in arun and "LARP_KEPT_MIPS_MB" in arun
                  and "series-s" in arun and "series-x" in arun and "--execute" in arun,
                  str(len(arun)))
            check("AMER ships a shader compile action and runs through Proton on Linux",
                  amer.recipe.shader_prep.is_configured
                  and "{game}" in (amer.recipe.shader_prep.args or "")
                  and proton.needs_proton(amer.recipe.run.exe, "auto"),
                  amer.recipe.shader_prep.args or "none")
            afit = _runners.to_effort(amer)
            afit.vram = amer.recipe.vram
            six = Rig(gpu_vendor="NVIDIA", vram_gb=6)
            eight = Rig(gpu_vendor="NVIDIA", vram_gb=8)
            big = Rig(gpu_vendor="NVIDIA", vram_gb=12)
            check("AMER's 6 GB tuning raises fit on 6 GB and 8 GB cards",
                  score.fit(afit, six) >= score.fit(afit, big) + 10
                  and score.fit(afit, eight) >= score.fit(afit, big) + 10,
                  f"{score.fit(afit, six)} {score.fit(afit, eight)} vs {score.fit(afit, big)}")

        # PengVIn: native Linux, AMD RDNA only, hosted over Radicle. Windows must refuse it and
        # Linux builds + installs it with PengVIn's own installer, then runs the installed binary.
        pv = _runners.find("pengvin")
        from ..model import Recipe as _Recipe
        check("PengVIn ships as a native Linux, AMD-only runner",
              pv is not None and pv.platform == "linux" and pv.linux_fit == 98
              and pv.gpu == ["AMD"] and pv.fps > 30 and pv.percent == 98,
              f"{pv.platform if pv else 'none'} {pv.gpu if pv else 'none'} {pv.linux_fit if pv else 0}")
        if pv is not None:
            r = pv.recipe
            check("PengVIn clones over HTTPS from its Radicle seed and links to Radicle",
                  r.repo == "rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b@iris.radicle.network"
                  and r.is_url
                  and r.clone_url == "https://iris.radicle.network/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b.git"
                  and r.web_url == "https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b"
                  and r.readme_url == "",
                  f"{r.clone_url} | {r.web_url}")
            radicle = _Recipe(repo="rad:z2Test@seed.example.net")
            check("a Radicle recipe maps its id and seed to a clone URL",
                  radicle.is_url and radicle.clone_url == "https://seed.example.net/rad:z2Test.git"
                  and radicle.web_url.startswith("https://radicle.network/nodes/seed.example.net/")
                  and radicle.readme_url == "", radicle.clone_url)
            pv_files = {f.get("path"): f.get("text", "") for f in r.files}
            pv_setup = pv_files.get("setup.sh", "")
            pv_run = pv_files.get("run.sh", "")
            pv_shaders = pv_files.get("shaders.sh", "")
            check("PengVIn builds with cargo and installs with its own installer",
                  r.prep.type == "setup-cmd"
                  and "cargo build --release --locked -p pengvin" in pv_setup
                  and '"$exe" install --source "$app"' in pv_setup
                  and '"$exe" setup' in pv_setup
                  and "worktree add" in pv_setup and "XDG_DATA_HOME" in pv_setup
                  and "glslangValidator" in r.setup_tools and "cc" in r.setup_tools
                  and "rustup" in r.setup_tools, r.prep.type)
            check("PengVIn's installer sets up its patched RADV build tools",
                  {"glslangValidator", "rustup", "cc", "c++", "python3", "pkg-config",
                   "ninja", "make", "flex", "bison"} <= set(r.setup_tools), str(r.setup_tools))
            check("PengVIn checks the mesa pkg-config packages before setup",
                  {"xcb", "xcb-randr", "x11-xcb", "xcb-dri3", "xcb-present", "xcb-shm",
                   "xcb-sync", "xshmfence", "xcb-xfixes", "xrandr", "wayland-client",
                   "wayland-server"} <= set(r.setup_pkgconfig), str(r.setup_pkgconfig))
            if os.name != "nt":
                pv_game = tempfile.mkdtemp(prefix="vl-pengvin-names-")
                try:
                    with open(os.path.join(pv_game, "GAME_SCARLETT_MASTER.EXE"), "wb") as f:
                        f.write(b"MZ" + b"\0" * 64)
                    with open(os.path.join(pv_game, "SHADERS.RPF"), "wb") as f:
                        f.write(b"rpf")
                    os.makedirs(os.path.join(pv_game, "Content"))
                    with open(os.path.join(pv_game, "Content", "msvcp140.DLL"), "wb") as f:
                        f.write(b"MZ")
                    pv_made = install_engine.ensure_pengvin_game_names(pv_game)
                    check("PengVIn gets exact lowercase game names without renaming the originals",
                          os.path.isfile(os.path.join(pv_game, "game_scarlett_master.exe"))
                          and os.path.islink(os.path.join(pv_game, "game_scarlett_master.exe"))
                          and os.path.isfile(os.path.join(pv_game, "shaders.rpf"))
                          and os.path.isfile(os.path.join(pv_game, "msvcp140.dll"))
                          and os.path.isfile(os.path.join(pv_game, "GAME_SCARLETT_MASTER.EXE"))
                          and os.path.isfile(os.path.join(pv_game, "SHADERS.RPF"))
                          and {"game_scarlett_master.exe", "shaders.rpf",
                               "msvcp140.dll"} <= set(pv_made), str(pv_made))
                finally:
                    from . import fs_util as _fsu
                    _fsu.delete_tree(pv_game)
            if os.name != "nt":
                pv_root = tempfile.mkdtemp(prefix="vl-pengvin-near-")
                try:
                    os.makedirs(os.path.join(pv_root, "GTA6_Xbox"))
                    os.makedirs(os.path.join(pv_root, "EXE"))
                    pe = bytearray(0x200)
                    pe[0:2] = b"MZ"
                    pe[0x3C:0x40] = (0x80).to_bytes(4, "little")
                    pe[0x80:0x84] = b"PE\0\0"
                    pe[0x98:0x9A] = (0x20B).to_bytes(2, "little")
                    with open(os.path.join(pv_root, "EXE", "game_scarlett_master.exe"), "wb") as f:
                        f.write(pe)
                    near = install_engine.find_real_game_exe(os.path.join(pv_root, "GTA6_Xbox"), min_bytes=0)
                    ws = os.path.join(pv_root, "ws", "game")
                    linked = install_engine.link_game_exe_into(ws, near or "")
                    check("a game executable kept beside the chosen folder is found and linked into the workspace",
                          near is not None and linked is not None and os.path.isfile(linked),
                          f"{near} -> {linked}")
                finally:
                    from . import fs_util as _fsu
                    _fsu.delete_tree(pv_root)
            check("PengVIn runs its installed binary against the linked game folder",
                  r.run.exe == "app/run.sh" and r.run.args == 'run --game "{game}"'
                  and "current/pengvin" in pv_run and 'exec "$exe" "$@"' in pv_run,
                  f"{r.run.exe} {r.run.args}")
            check("PengVIn prepares shaders ahead of a run",
                  r.shader_prep.is_configured and r.shader_prep.exe == "app/shaders.sh"
                  and 'shaders --game "$port/game" compile' in pv_shaders
                  and "current/pengvin" in pv_shaders, r.shader_prep.exe)
            check("PengVIn keeps its saves and native mods in the XDG data folder",
                  r.saves == "$XDG_DATA_HOME/PengVIn/saves",
                  r.saves)
            check("PengVIn options pass --precompile and --set to its run command",
                  any(f.key == "--precompile {value}" and f.kind == "Value" for f in r.flags)
                  and any(f.key == "--set display.upscaler={value}" and f.value == "fsr4" for f in r.flags)
                  and any(f.key == "--set display.ray_tracing={value}" and f.value == "off" for f in r.flags),
                  str(len(r.flags)))
            pv_argv = launcher.build_argv(
                r, [FlagOption(key="--precompile {value}", kind="Value", is_checked=True, value="smart"),
                    FlagOption(key="--set display.upscaler={value}", kind="Value", is_checked=True, value="fsr4")],
                "/games/GTA VI", "/games/GTA VI/game_scarlett_master.exe")
            check("PengVIn's run arguments keep a game path with spaces together and append --set",
                  pv_argv == ["run", "--game", "/games/GTA VI", "--precompile", "smart",
                              "--set", "display.upscaler=fsr4"], str(pv_argv))
            old_xdg = os.environ.get("XDG_DATA_HOME")
            tmp_xdg = tempfile.mkdtemp(prefix="vl-pengvin-xdg-")
            try:
                os.environ["XDG_DATA_HOME"] = tmp_xdg
                from . import mods as _mods
                from . import saves as _saves
                pv_settings = Settings(workspace_root=os.path.join(tmp_xdg, "ws"))
                pv_layout = _mods.layout_for(pv_settings, "pengvin")
                check("PengVIn's mods folder is its native XDG mods folder",
                      pv_layout.family == "pengvin" and _mods.family_label(pv_layout.family) == "PengVIn"
                      and pv_layout.mods_dir == os.path.join(tmp_xdg, "PengVIn", "mods"),
                      pv_layout.mods_dir)
                refusal = ""
                try:
                    _mods.install_custom(pv_settings, "pengvin", os.path.join(tmp_xdg, "some.zip"), "some.zip")
                except RuntimeError as ex:
                    refusal = str(ex)
                check("PengVIn refuses Windows-style mod files and names its native .so mods",
                      "native Linux .so mods" in refusal, refusal)
                mods_root = os.path.join(tmp_xdg, "PengVIn", "mods")
                os.makedirs(os.path.join(mods_root, "cheat-menu"), exist_ok=True)
                with open(os.path.join(mods_root, "cheat-menu", "mod.toml"), "w", encoding="utf-8") as f:
                    f.write("name = 'Cheat Menu'\n")
                open(os.path.join(mods_root, "helper.so"), "wb").close()
                check("PengVIn counts its native mods for the Launch button",
                      _mods.count_for_port("pengvin") == 2, str(_mods.count_for_port("pengvin")))
                pv_saves = os.path.join(tmp_xdg, "PengVIn", "saves")
                check("PengVIn's XDG saves folder resolves outside the port folder",
                      _saves.local_saves_root(pv_settings, "pengvin", r) == pv_saves
                      and _saves.expand_save_pattern(pv_settings, "pengvin", "${XDG_DATA_HOME}/PengVIn/saves") == pv_saves,
                      _saves.local_saves_root(pv_settings, "pengvin", r))
            finally:
                if old_xdg is None:
                    os.environ.pop("XDG_DATA_HOME", None)
                else:
                    os.environ["XDG_DATA_HOME"] = old_xdg
                shutil.rmtree(tmp_xdg, ignore_errors=True)

            # setup.sh recipes name a C compiler; the launcher installs it when the host has none.
            from . import toolchain as _tc
            saved_tc = (_tc._find_tool, _tc._drop_broken_glslang, _tc._link_widl, _tc._link_glslang,
                        _tc.ensure_host_compiler, _tc.immutable_image, _tc.install_command)
            try:
                installed_cc = []
                _tc._drop_broken_glslang = lambda log: None
                _tc._link_widl = lambda log: None
                _tc._link_glslang = lambda log=None: None
                _tc._find_tool = lambda tool: None if tool == "cc" else "/usr/bin/" + tool
                _tc.ensure_host_compiler = lambda log, cancel=None: (installed_cc.append("cc"), "/usr/bin/gcc")[1]
                _tc.ensure_setup_tools(["glslangValidator", "rustup", "cc"], lambda _m: None)
                check("a setup script's C compiler is installed via the host compiler helper",
                      installed_cc == ["cc"], str(installed_cc))
                _tc._find_tool = lambda tool: None if tool == "cc" else "/usr/bin/" + tool
                _tc.ensure_host_compiler = lambda log, cancel=None: None
                _tc.immutable_image = lambda: False
                _tc.install_command = lambda tool: "sudo dnf install gcc"
                cc_error = ""
                try:
                    _tc.ensure_setup_tools(["cc"], lambda _m: None)
                except RuntimeError as ex:
                    cc_error = str(ex)
                check("a missing setup C compiler error names the install command",
                      "sudo dnf install gcc" in cc_error and "Retry install" in cc_error, cc_error)
            finally:
                (_tc._find_tool, _tc._drop_broken_glslang, _tc._link_widl, _tc._link_glslang,
                 _tc.ensure_host_compiler, _tc.immutable_image, _tc.install_command) = saved_tc

        # The LARP ports were renamed for display only: the id and save folder are what existing
        # installs and save backups are keyed by, so neither may move with the name.
        for pid, display, expected in (
                ("cnf", "Larpcity", "~/.local/share/larp/data/7952987A/saves"),
                ("larp-dilih", "larp-dilih", "%LOCALAPPDATA%/dilih-stable/data/7952987A/saves")):
            larp = recipe_store.load(pid)
            path = (larp.saves or "").replace("\\", "/").rstrip("/")
            check(f"{display} keeps its id and save folder",
                  larp.id == pid and path == expected, f"{larp.id} {path}")
        amd = _runners.find("cnf-amd")
        check("Larpcity AMD keeps its runner id and save folder",
              amd is not None and amd.name == "Larpcity AMD"
              and (amd.recipe.saves or "").replace("\\", "/").rstrip("/") == "app/data/7952987A/saves",
              (amd.name if amd else "none") + " " + (amd.recipe.saves if amd else ""))
        check("Larpcity AMD's asset matches the renamed release",
              amd is not None
              and hardlinker.glob_match("larp-amd-4.6.1.zip", amd.recipe.source.asset)
              and hardlinker.glob_match("larp-amd-fix-1.0.zip", amd.recipe.source.asset),
              amd.recipe.source.asset if amd else "none")
        amd_run = next((f.get("text", "") for f in (amd.recipe.files if amd else [])
                        if f.get("path") == "run-vicelauncher.cmd"), "")
        check("Larpcity AMD starts the package's bin/launch.ps1",
              "bin\\launch.ps1" in amd_run and "series-x.cmd" not in amd_run, amd_run[:60])
        revive = recipe_store.load("victoryx")
        check("ReVive installs its portable release and runs revive-runtime.exe",
              revive.source.type == "release"
              and hardlinker.glob_match("ReVIve-AMD-dev-2026.12.16-124-6372f99.zip", revive.source.asset)
              and not hardlinker.glob_match("ReVIve-AMD-diagnostic-dev-2026.12.16-124-6372f99.zip",
                                            revive.source.asset)
              and revive.prep.type == "none"
              and revive.run.exe == "app\\revive-runtime.exe"
              and revive.run.args == "run \"{gameExe}\" --execute",
              f"{revive.source.asset} {revive.run.exe}")
        lmb = _runners.find("larp-more-better")
        check("larp-more-better accepts the renamed release asset",
              lmb is not None
              and hardlinker.glob_match("LarpMoreBetter-0.8.1.zip", lmb.recipe.source.asset)
              and hardlinker.glob_match("larp-more-better-v0.6.0-universal.zip", lmb.recipe.source.asset)
              and not hardlinker.glob_match("LarpMoreBetter-0.8.1.SHA256SUMS.txt",
                                            lmb.recipe.source.asset),
              lmb.recipe.source.asset if lmb else "none")
        check("a glob pattern with | alternates",
              hardlinker.glob_match("b.zip", "a.zip|b.zip")
              and not hardlinker.glob_match("c.zip", "a.zip|b.zip"))
        vodka = _runners.find("vodka")
        check("VODKA installs the release's own package",
              vodka is not None and vodka.recipe.source.type == "release"
              and vodka.recipe.source.asset == "vodka-win64.zip",
              vodka.recipe.source.asset if vodka else "none")
        prep_paths = [f.path for f in (vodka.recipe.prep.files if vodka else [])]
        check("VODKA fetches the Direct3D 12 runtime beside the executable",
              "D3D12/D3D12Core.dll" in prep_paths, str(prep_paths))
        vodka_run = next((f.get("text", "") for f in (vodka.recipe.files if vodka else [])
                          if f.get("path") == "run-vicelauncher.cmd"), "")
        check("VODKA's switch picks the console profile",
              "series-s" in vodka_run and "series-x" in vodka_run and "--execute" in vodka_run,
              vodka_run[:60])
        check("VODKA installs the Linux shader compiler and overrides it",
              vodka is not None and vodka.recipe.linux_compiler
              and (vodka.recipe.linux_env or {}).get("WINEDLLOVERRIDES") == "d3dcompiler_47=n",
              str(vodka.recipe.linux_env if vodka else None))
        check("a recipe's Linux env keeps the user's WINEDLLOVERRIDES",
              "d3dcompiler_47=n" in launcher.recipe_env(vodka.recipe).get("WINEDLLOVERRIDES", "")
              if vodka is not None else False)
        xmem = _runners.find("victory-xmem")
        check("VIctory xmem uses its Gitea mirror for its repo, link, clone and README",
              xmem is not None
              and xmem.repo == "https://git.gtahub.st/github/lobomfz--VIctory-xmem"
              and xmem.recipe.repo == "https://git.gtahub.st/github/lobomfz--VIctory-xmem"
              and xmem.recipe.homepage == "https://git.gtahub.st/github/lobomfz--VIctory-xmem"
              and xmem.recipe.clone_url == "https://git.gtahub.st/github/lobomfz--VIctory-xmem.git"
              and xmem.recipe.readme_url == "https://git.gtahub.st/github/lobomfz--VIctory-xmem/raw/branch/main/README.md",
              xmem.recipe.clone_url if xmem else "none")
        bogdy = recipe_store.load("victory-bogdy")
        check("victory-bogdy points to its Gitea archive and releases",
              bogdy.repo == "https://git.gtahub.st/ByBogdy/victory-bogdy"
              and bogdy.homepage == "https://git.gtahub.st/ByBogdy/victory-bogdy/releases"
              and bogdy.clone_url == "https://git.gtahub.st/ByBogdy/victory-bogdy.git"
              and bogdy.readme_url == "https://git.gtahub.st/ByBogdy/victory-bogdy/raw/branch/main/README.md"
              and bogdy.source.type == "url"
              and bogdy.source.url.endswith("victory-bogdy-v3.1.0-windows-x64-x86-64-v3.zip"),
              f"{bogdy.repo} | {bogdy.homepage}")
        rdna = recipe_store.load("vodka-rdna")
        check("vodka-rdna points to its Gitea mirror and clones there",
              rdna.repo == "https://git.gtahub.st/github/VGLALALA--vodka-rdna"
              and rdna.homepage == "https://git.gtahub.st/github/VGLALALA--vodka-rdna/releases"
              and rdna.clone_url == "https://git.gtahub.st/github/VGLALALA--vodka-rdna.git"
              and rdna.readme_url == "https://git.gtahub.st/github/VGLALALA--vodka-rdna/raw/branch/main/README.md"
              and rdna.source.type == "git",
              f"{rdna.repo} | {rdna.homepage}")
        from ..model import Recipe as _Recipe
        from . import stars, repo_check
        forge = _Recipe(repo="git.gtahub.st/gimzzy/GimzzyLarp", homepage="https://git.gtahub.st/gimzzy/GimzzyLarp/releases")
        check("a Gitea repo written without a scheme clones and reads its README there",
              forge.is_url and forge.clone_url == "https://git.gtahub.st/gimzzy/GimzzyLarp.git"
              and forge.readme_url == "https://git.gtahub.st/gimzzy/GimzzyLarp/raw/branch/main/README.md",
              forge.readme_url)
        plain = _Recipe(repo="owner/name")
        check("a plain GitHub pair still clones and reads its README from GitHub",
              not plain.is_url and plain.clone_url == "https://github.com/owner/name.git"
              and plain.readme_url == "https://raw.githubusercontent.com/owner/name/main/README.md",
              plain.readme_url)
        check("star counts read owner/name from Gitea mirrors and host paths",
              stars.api_repo("https://git.gtahub.st/github/lobomfz--VIctory-xmem") == "lobomfz/VIctory-xmem"
              and stars.api_repo("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy/GimzzyLarp"
              and stars.api_repo("https://github.com/owner/name.git") == "owner/name"
              and stars.api_repo("owner/name") == "owner/name",
              stars.api_repo("https://git.gtahub.st/github/lobomfz--VIctory-xmem"))
        check("gone-repo checks ask a Gitea host path directly",
              repo_check._url("git.gtahub.st/gimzzy/GimzzyLarp") == "https://git.gtahub.st/gimzzy/GimzzyLarp"
              and repo_check._url("https://git.gtahub.st/github/skuza-oss--vodka")
              == "https://git.gtahub.st/github/skuza-oss--vodka"
              and repo_check._url("owner/name") == "https://github.com/owner/name"
              and repo_check._url("") is None,
              repo_check._url("git.gtahub.st/gimzzy/GimzzyLarp"))
        from . import buildwatch as _buildwatch
        check("a Gitea host path resolves to its recipe and old GitHub link",
              _buildwatch.id_for_repo("https://git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy"
              and _buildwatch.id_for_repo("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy"
              and _buildwatch.id_for_repo("https://github.com/lobomfz/VIctory-xmem") == "victory-xmem",
              _buildwatch.id_for_repo("https://git.gtahub.st/gimzzy/GimzzyLarp"))
        check("a cached runner list fresher than the shipped one can move a repo link",
              _runner_cache_freshness())
        from . import app_updater
        was = os.environ.pop("APPIMAGE", None)
        try:
            if app_updater.is_git_checkout():
                check("a plain checkout is not mistaken for an AppImage",
                      app_updater.install_kind() == "source" and not app_updater.can_self_update(),
                      app_updater.install_kind())
                check("a checkout is told the git command",
                      "git pull" in app_updater.update_hint(), app_updater.update_hint())
            else:
                # The packaged tarball runs this same selftest: it is an archive, not a checkout.
                check("a packaged copy is not mistaken for a checkout",
                      app_updater.install_kind() in ("archive", "appimage"), app_updater.install_kind())
            appimage = os.path.join(tempfile.mkdtemp(), "ViceLauncher.AppImage")
            open(appimage, "wb").close()
            os.environ["APPIMAGE"] = appimage
            check("a writable AppImage can update itself",
                  app_updater.install_kind() == "appimage" and app_updater.can_self_update())
            check("and it is told to press Install, not to download by hand",
                  "Press Install update" in app_updater.update_hint(), app_updater.update_hint())

            # The download itself: a matching SHA-256 replaces the file, a mismatch keeps it.
            import hashlib
            from pathlib import Path
            payload = b"new appimage bytes"
            source = os.path.join(tempfile.mkdtemp(), "ViceLauncher-9.9.9-linux-x86_64.AppImage")
            with open(source, "wb") as f:
                f.write(payload)
            digest = "sha256:" + hashlib.sha256(payload).hexdigest()
            release = app_updater.AppRelease(
                "v9.9.9", "Nine", "", os.path.basename(source), Path(source).as_uri(),
                len(payload), digest, "https://example.invalid")
            ok, message = app_updater.install_appimage(release)
            check("an AppImage update replaces the running file after its SHA-256 check",
                  ok and open(appimage, "rb").read() == payload, message)
            bad = app_updater.AppRelease(
                "v9.9.9", "Nine", "", os.path.basename(source), Path(source).as_uri(),
                len(payload), "sha256:" + "0" * 64, "https://example.invalid")
            ok, message = app_updater.install_appimage(bad)
            check("an AppImage update with the wrong SHA-256 leaves the old file alone",
                  not ok and open(appimage, "rb").read() == payload, message)

            # Which asset the check takes: an AppImage must take the AppImage, not the tarball.
            from . import http as http_mod
            real = http_mod.request
            body = json.dumps({
                "tag_name": "v9.9.9", "name": "Nine", "body": "", "html_url": "https://example.invalid",
                "assets": [
                    {"name": "ViceLauncher-9.9.9-linux-x86_64.tar.gz",
                     "browser_download_url": "https://example.invalid/t", "size": 1},
                    {"name": "ViceLauncher-9.9.9-linux-x86_64.AppImage",
                     "browser_download_url": "https://example.invalid/a", "size": 2,
                     "digest": "sha256:" + "a" * 64},
                ]}).encode()
            http_mod.request = lambda url, headers=None, timeout=20: (200, {}, body)
            try:
                picked = app_updater.latest()
                check("an AppImage update takes the AppImage asset",
                      picked is not None and picked.asset_name.endswith(".AppImage"),
                      picked.asset_name if picked else "none")
            finally:
                http_mod.request = real
        finally:
            os.environ.pop("APPIMAGE", None)
            if was is not None:
                os.environ["APPIMAGE"] = was

    guard("recipes", recipes)

    # ============================================================================ JSON compatibility

    def json_compat():
        cs_state = {"phase": "Ready", "lastError": None, "installedAt": "2026-11-29T04:18:51.5657031Z",
                    "gameRoot": "/g", "exe": "/p/app/x.exe", "workDir": "/p/app", "installedRef": "abc",
                    "refKind": "git", "snapshot": [{"rel": "a.rpf", "size": 3, "mtime": 639000000000000000}],
                    "isReady": True, "canLaunch": False, "futureField": 7}
        st = PortState.from_json(cs_state)
        back = st.to_json()
        check("state.json round-trips camelCase keys and keeps unknown ones",
              back["installedRef"] == "abc" and back["snapshot"][0]["mtime"] == 639000000000000000
              and back.get("futureField") == 7 and "installed_ref" not in back)
        check("state.json parses .NET seven-digit timestamps", st.installed_at_dt() is not None)
        s = Settings.from_json({"gameFolder": "/g", "Theme": "light", "checkIntervalMinutes": 15,
                                "knownPorts": ["a"], "someWindowsOnly": True})
        sj = s.to_json()
        check("settings.json reads case-insensitively and adds Proton defaults",
              s.theme == "light" and s.check_interval_minutes == 15 and sj["protonVersion"] == "auto"
              and sj["protonUseSlr"] is True and sj["someWindowsOnly"] is True)
        fresh = Settings()
        check("a fresh install uses PortWatch only with no legacy snapshot",
              not fresh.portwatch_migration_done and not fresh.legacy_ports_enabled)
        port_store.dismiss_notice(s, "p1", "recipe", "Known issue", "Details")
        check("a dismissed port warning hides only the same warning",
              port_store.notice_dismissed(s, "p1", "recipe", "Known issue", "Details")
              and not port_store.notice_dismissed(s, "p1", "recipe", "Known issue", "New details")
              and not port_store.notice_dismissed(s, "p2", "recipe", "Known issue", "Details")
              and s.to_json()["dismissedNotices"]["p1"] == [port_store.notice_key("recipe", "Known issue", "Details")])
        from . import transfer_eta
        eta = transfer_eta.seconds(50, 100, 10.0)
        check("download ETA uses the average speed so far",
              eta is not None and abs(eta - 10.0) < 0.01
              and transfer_eta.seconds(0, 100, 10.0) is None
              and transfer_eta.seconds(100, 100, 10.0) is None
              and transfer_eta.seconds(50, 100, 0.5) is None, str(eta))
        check("download ETA reads in seconds, minutes and hours",
              transfer_eta.text(45) == "about 45s left"
              and transfer_eta.text(125) == "about 2m 05s left"
              and transfer_eta.text(3725) == "about 1h 02m left"
              and transfer_eta.suffix(50, 100, 10.0) == " · about 10s left")
        flag = FlagOption.from_json({"key": "--x", "kind": 1, "default": "1"})
        check("flags.json accepts numeric and string enum kinds",
              flag.kind == "Value" and FlagOption.from_json({"kind": "env"}).kind == "Env")
        check("options.json runtime override defaults to auto",
              port_store.runtime_mode({}) == "auto" and port_store.runtime_mode({"@runtime": "Native"}) == "native")

    guard("json", json_compat)

    # ============================================================================ Linux / Proton

    tmp = tempfile.mkdtemp(prefix="vicelauncher-selftest-")

    def stars_cache():
        from . import stars as st
        cache_file = os.path.join(tmp, "stars.json")
        saved = (st.cache_path, st._stars)
        calls = []

        def fake(repo):
            calls.append(repo)
            if repo == "owner/missing":
                raise RuntimeError("not found")
            return 7

        st.cache_path = lambda: cache_file
        st._stars = fake
        try:
            check("star lookups skip repositories hosted outside GitHub",
                  st.lookup_repo("https://git.larpcity.xyz/larpcity/larp") == ""
                  and st.lookup_repo("https://github.com/owner/good") == "owner/good"
                  and st.lookup_repo("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy/GimzzyLarp")
            efforts = [Effort(id="other", repo="https://git.larpcity.xyz/larpcity/larp"),
                       Effort(id="good", repo="https://github.com/owner/good"),
                       Effort(id="missing", repo="https://github.com/owner/missing")]
            st.apply_cached(efforts)
            counts = st.fetch(efforts)
            check("star fetch caches successes and failures",
                  counts.get("owner/good") == 7 and counts.get("owner/missing") == 0
                  and "larpcity/larp" not in calls and len(calls) == 2, str(calls))
            calls.clear()
            st.fetch(efforts)
            check("failed star lookups are not retried while fresh", calls == [], str(calls))
            cached = [Effort(id="good", repo="https://github.com/owner/good")]
            st.apply_cached(cached)
            check("cached stars load without a request", cached[0].stars == 7 and calls == [])
        finally:
            st.cache_path, st._stars = saved

    guard("stars cache", stars_cache)

    def portwatch_merge():
        from ..model import RunnerEntry
        from . import portwatch, runners
        tracker = json.dumps({"updated": "2026-12-18T00:00:00Z", "efforts": [
            {"id": "cnf", "name": "Larpcity", "repo": "git.larpcity.xyz/larpcity/larp",
             "tier": "tracked", "gpu": ["NVIDIA"],
             "gta": {"loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1,
                     "story": 0.2, "render": 0.5, "fps": 10, "stability": 0.8}},
            {"id": "kelvaroq", "name": "Kelvaroq", "repo": "fablinoo/kelvaroq",
             "tier": "tracked", "gpu": ["NVIDIA"], "gta": {"fps": 10, "render": 0.25, "story": 0.25, "stability": 0.8}},
            {"id": "nuked", "name": "Nuked", "repo": "x/nuked", "tier": "tracked", "nuked": {}, "gta": {}},
            {"id": "gone", "name": "Gone", "repo": "x/gone", "tier": "tracked", "stats": {"missing": True}, "gta": {}},
        ]})
        community = json.dumps({"updated": "2026-12-18T00:00:00Z", "builds": {
            "cnf": {"name": "LarpCity", "repo": "larpcity/larp", "status": "testing",
                    "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                    "gta": {"fps": 23.8, "render": 0.87, "vramGb": 12, "ramGb": 11},
                    "lab": {"score": 87.2, "tracks": {"memory": 0.76}},
                    "byVendor": {"NVIDIA": {"reports": 10}, "AMD": {"reports": 5}, "Intel": {"reports": 4}}},
            "vodka": {"name": "vodka", "repo": "skuza-oss/vodka", "status": "testing",
                      "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                      "gta": {"fps": 28.9, "render": 0.86, "vramGb": 11.3, "ramGb": 12},
                      "lab": {"score": 92.3, "tracks": {"memory": 0.802}},
                      "byVendor": {"NVIDIA": {"reports": 8}, "AMD": {"reports": 4}}},
            "victory-xmem": {"name": "VIctory-xmem", "repo": "lobomfz/VIctory-xmem", "status": "testing",
                             "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                             "gta": {"render": 0.76}, "lab": {"score": 30}, "byVendor": {}},
            "clancy-larp": {"name": "clancy-larp", "repo": "ka1qux/clancy-larp", "status": "testing",
                            "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                            "gta": {"fps": 22.5, "render": 0.9, "vramGb": 10.5, "ramGb": 12},
                            "lab": {"score": 88.1}, "byVendor": {"NVIDIA": {"reports": 5}}},
            "kelvaroq": {"name": "Kelvaroq", "repo": "fablinoo/kelvaroq", "status": "testing",
                         "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                         "gta": {"fps": 10, "render": 0.25, "story": 0.25, "stability": 0.8},
                         "lab": {"score": 86.1}, "byVendor": {"NVIDIA": {"reports": 5}}},
            "larp-more-better": {"name": "larp-more-better", "repo": "larp-more-better/larp-more-better",
                                 "status": "testing", "rt": "on", "testers": 40, "modes": {"on": {"testers": 40}},
                                 "gta": {"fps": 18, "render": 0.8}, "lab": {"score": 85},
                                 "byVendor": {"NVIDIA": {"reports": 5}}},
            "retired": {"name": "Retired", "repo": "x/retired", "status": "retired"},
            "private": {"name": "Private", "repo": None, "status": "testing"},
        }})
        claims = {"clancy-larp": ["Intel"]}
        ports = portwatch.parse(tracker, community, claims)
        by_id = {e.id: e for e in ports}
        check("PortWatch repo aliases match Gitea mirrors and host paths",
              portwatch.repo_key("git.gtahub.st/github/skuza-oss--vodka")
              == portwatch.repo_key("https://github.com/skuza-oss/vodka") == "skuza-oss/vodka"
              and portwatch.repo_key("https://git.larpcity.xyz/larpcity/larp") == "larpcity/larp")
        check("PortWatch merges tracker and Lab data without duplicates or private/nuked rows",
              set(by_id) == {"cnf", "kelvaroq", "vodka", "victory-xmem", "clancy-larp", "larp-more-better"}
              and len(ports) == 6, str(sorted(by_id)))
        check("PortWatch uses Lab metrics, progress and Memory use",
              by_id["cnf"].fps == 23.8 and abs(by_id["cnf"].render - 0.87) < 0.001
              and by_id["cnf"].vram_gb == 12 and by_id["cnf"].ram_gb == 11
              and abs(by_id["cnf"].percent - 87.2) < 0.001)
        check("PortWatch labels Intel from vendor data and PortWatch claims",
              "Intel" in by_id["cnf"].gpu and "Intel" in by_id["clancy-larp"].gpu)
        check("victory-xmem stays in the PortWatch list as a native Linux port",
              by_id["victory-xmem"].platform == "linux"
              and "AMD" in by_id["victory-xmem"].gpu)
        check("PortWatch keeps existing runner ids when repos match",
              by_id["vodka"].repo and by_id["vodka"].name)
        check("PortWatch merges runner GPU targets the tracker omitted (AMD larp-more-better)",
              "AMD" in by_id["larp-more-better"].gpu and "NVIDIA" in by_id["larp-more-better"].gpu,
              str(by_id["larp-more-better"].gpu))
        many = {"builds": {f"b{i}": {"status": "testing", "rt": "on", "testers": 30,
                                     "lab": {"score": 90 - i, "playable": False},
                                     "modes": {"on": {"testers": 30}}} for i in range(12)}}
        top = portwatch._race_top_build_ids(many, {})
        check("PortWatch front-page race filter keeps only the top ten",
              len(top) == 10 and "b0" in top and "b11" not in top, str(top))
        empty_xm = {e.id: e for e in portwatch.parse("{}", "{}", {})}
        check("victory-xmem fallback keeps its runner measurements",
              "victory-xmem" in empty_xm and empty_xm["victory-xmem"].fps > 0
              and (empty_xm["victory-xmem"].percent or 0) > 0,
              str((empty_xm.get("victory-xmem").fps, empty_xm.get("victory-xmem").percent))
              if "victory-xmem" in empty_xm else "missing")
        pv_gta = {"loads": 1, "boots": 1, "menu": 1, "world": 1, "playable": 1,
                  "render": 0.99, "fps": 33.7, "vramGb": 10, "ramGb": 10}
        pv_lab = {"score": 98, "playable": True, "tracks": {"memory": 0.88}}
        pv_community = {"builds": {"pengvin": {
            "name": "PengVIn", "repo": "rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b@iris.radicle.network",
            "devVerified": True, "status": "testing", "gta": pv_gta, "lab": pv_lab, "testers": 85,
            "rt": "on", "byVendor": {"NVIDIA": {"reports": 7, "fps": 16.2}, "AMD": {"reports": 78, "fps": 32.8}},
            "byOs": {"Windows": {"reports": 20}, "Linux": {"reports": 65}},
            "modes": {"on": {"testers": 85, "gta": pv_gta, "lab": pv_lab}},
        }}}
        pv_parsed = {e.id: e for e in portwatch.parse("{}", json.dumps(pv_community), {})}
        pv = pv_parsed.get("pengvin")
        check("PortWatch lists PengVIn as a native Linux AMD-only port",
              pv is not None and pv.platform == "linux" and pv.gpu == ["AMD"]
              and pv.linux_fit == 98 and abs((pv.percent or 0) - 98) < 0.01,
              f"{pv.platform if pv else 'none'} {pv.gpu if pv else 'none'}")
        if pv is not None:
            pv_radeon = Rig(gpu_vendor="AMD", gpu_name="RX 9070 XT", vram_gb=16)
            pv_geforce = Rig(gpu_vendor="NVIDIA", gpu_name="RTX 4070", vram_gb=12)
            check("PengVIn fits AMD Linux and is penalised on NVIDIA",
                  score.fit(pv, pv_radeon) >= 95
                  and score.native_linux_fit(pv, pv_radeon) == 98
                  and score.wrong_vendor(pv, pv_geforce)
                  and score.native_linux_fit(pv, pv_geforce) is None
                  and score.fit(pv, pv_radeon) > score.fit(pv, pv_geforce) + 20,
                  f"{score.fit(pv, pv_radeon)} vs {score.fit(pv, pv_geforce)}")
        custom = RunnerEntry(id="my-custom", name="My Custom", repo="me/mine", gpu=["Radeon RX 7900"],
                             fps=24, recipe=Recipe(id="my-custom", repo="me/mine"))
        custom_list = [e for e in ports if e.id == "cnf"]
        runners.merge_into(custom_list, [custom])
        check("custom and shipped runners merge into the port list",
              any(e.id == "my-custom" and e.fps == 24 for e in custom_list)
              and sum(1 for e in custom_list if e.id == "cnf") == 1,
              str([e.id for e in custom_list]))
        check("WrongVendor normalizes custom GPU labels to vendor families",
              not score.wrong_vendor(Effort(id="x", gpu=["Radeon RX 7900"]), Rig(gpu_vendor="AMD"))
              and not score.wrong_vendor(Effort(id="x", gpu=["Intel Arc A770"]), Rig(gpu_vendor="Intel"))
              and not score.wrong_vendor(Effort(id="x", gpu=["NVIDIA GeForce RTX"]), Rig(gpu_vendor="NVIDIA")))

    guard("portwatch merge", portwatch_merge)

    def legacy_migration():
        from . import legacy_ports
        saved = (legacy_ports.snapshot_path, port_store.port_exists)
        snap = os.path.join(tmp, "legacy-ports.json")
        legacy_ports.snapshot_path = lambda: snap
        port_store.port_exists = lambda _settings, pid: pid == "cnf"
        saved_load_state = port_store.load_state
        try:
            workspace = os.path.join(tmp, "legacy-ws")
            os.makedirs(workspace, exist_ok=True)
            port_store.load_state = lambda _settings, pid: PortState()
            settings = Settings(known_ports=["cnf"], workspace_root=workspace)
            all_ports = legacy_ports.build_snapshot(settings)
            check("legacy snapshot keeps shipped old ports",
                  any(e.id == "cnf" for e in all_ports) and len(all_ports) > 5, str(len(all_ports)))
            check("existing installs get the one-time migration prompt", legacy_ports.needs_prompt(settings))
            kept = legacy_ports.apply_choice(settings, keep_all=False)
            check("installed-only migration keeps just installed old ports",
                  [e.id for e in kept] == ["cnf"] and not settings.legacy_ports_enabled
                  and settings.portwatch_migration_done, str([e.id for e in kept]))
            loaded = legacy_ports.load(settings)
            check("installed-only snapshot keeps installed old ports with the switch off",
                  [e.id for e in loaded] == ["cnf"], str([e.id for e in loaded]))
            fresh = Settings(workspace_root=workspace)
            keep_all = legacy_ports.apply_choice(fresh, keep_all=True)
            check("keep-all migration stores every old port",
                  len(keep_all) > 1 and fresh.legacy_ports_enabled and fresh.portwatch_migration_done)
            fresh.legacy_ports_enabled = False
            disabled = legacy_ports.load(fresh)
            check("turning old ports off keeps only installed old ports",
                  [e.id for e in disabled] == ["cnf"], str([e.id for e in disabled]))
            fresh.legacy_ports_enabled = True
            with open(snap, "w", encoding="utf-8") as handle:
                handle.write("{not json")
            rebuilt = legacy_ports.load(fresh)
            check("a corrupt legacy snapshot is rebuilt instead of dropping old ports",
                  len(rebuilt) > 1, str(len(rebuilt)))
            reset = Settings(legacy_ports_enabled=True, show_buildwatch_ports=True)
            check("existing old port lists are hidden once",
                  legacy_ports.hide_old_once(reset) and reset.old_ports_reset_done
                  and not reset.legacy_ports_enabled and not reset.show_buildwatch_ports)
            reset.legacy_ports_enabled = True
            legacy_ports.hide_old_once(reset)
            check("the old port list reset leaves a later choice alone", reset.legacy_ports_enabled)
            hide_bw = Settings(workspace_root=workspace, hide_buildwatch_ports=True)
            rows = [Effort(id="pw", from_portwatch=True), Effort(id="cnf", from_buildwatch=True),
                    Effort(id="vesper", from_buildwatch=True)]
            visible_rows = legacy_ports.filter_outdated_buildwatch(hide_bw, rows)
            check("hiding outdated Build Watch ports keeps PortWatch and installed ones",
                  [e.id for e in visible_rows] == ["pw", "cnf"], str([e.id for e in visible_rows]))
            hide_bw.hide_buildwatch_ports = False
            check("Build Watch ports return when the hide option is off",
                  len(legacy_ports.filter_outdated_buildwatch(hide_bw, rows)) == 3)
            done = Settings(portwatch_migration_done=True)
            check("migration prompt is only shown once", not legacy_ports.needs_prompt(done))
        finally:
            legacy_ports.snapshot_path, port_store.port_exists = saved
            port_store.load_state = saved_load_state

    guard("legacy migration", legacy_migration)

    def buildwatch_snapshot_check():
        from . import legacy_ports, portwatch
        data = json.load(open(portwatch.FALLBACK, encoding="utf-8"))
        pw = portwatch.parse(json.dumps({"efforts": data["efforts"]}),
                             json.dumps({"builds": data["builds"]}), data["claims"])
        bw = legacy_ports.buildwatch_snapshot()
        ids = [e.id.lower() for e in bw]
        check("saved Build Watch 2026-12-17 snapshot has every saved project",
              len(bw) >= 12 and len(ids) == len(set(ids))
              and {"vesper", "shadder", "jaxe", "oceandrive", "revictory", "mandy", "darner"}.issubset(set(ids))
              and ids.count("cnf") == 1, str(sorted(ids)))
        check("Build Watch-only ports carry no progress score and are marked Build Watch",
              all(e.from_buildwatch and not e.from_portwatch and not e.percent and e.manual_score is None
                  for e in bw),
              str([(e.id, e.percent, e.from_buildwatch) for e in bw if e.percent or e.manual_score is not None]))
        check("fallback PortWatch rows are not marked as Build Watch",
              all(e.from_portwatch and not e.from_buildwatch for e in pw))
        old_runner = Effort(id="whiskey", percent=94, manual_score=94)
        old_runner.mark_buildwatch_only()
        check("a runner not on PortWatch is marked Build Watch-only with no progress",
              old_runner.from_buildwatch and not old_runner.from_portwatch and not old_runner.percent
              and old_runner.manual_score is None)
        merged = list(pw)
        legacy_ports.merge_into(merged, bw)
        merged_ids = [e.id.lower() for e in merged]
        merged_repos = [portwatch.repo_key(e.repo) for e in merged if e.repo]
        check("Build Watch ports merge with PortWatch without overlap",
              len(merged_ids) == len(set(merged_ids)) and len(merged_repos) == len(set(merged_repos))
              and len(merged) > len(pw)
              and all(merged_ids.count(pid) == 1 for pid in
                      ("vodka", "cnf", "victory-xmem", "victory-bogdy", "larp-more-better", "gimzzy")),
              f"{len(pw)} -> {len(merged)}")

    guard("buildwatch snapshot", buildwatch_snapshot_check)

    def source_encoding():
        from .. import PACKAGE_DIR
        bad = []
        markers = ("\u00e2\u20ac", "\u00e2\u02dc", "\u00c2\u00b7")
        for base, _dirs, files in os.walk(PACKAGE_DIR):
            if "__pycache__" in base:
                continue
            for name in files:
                if not name.endswith(".py"):
                    continue
                path = os.path.join(base, name)
                text = open(path, encoding="utf-8").read()
                if any(marker in text for marker in markers):
                    bad.append(os.path.relpath(path, PACKAGE_DIR))
        check("source files contain no cp1252-decoded UTF-8 mojibake", not bad, ", ".join(bad[:5]))

    guard("source encoding", source_encoding)

    def binaries():
        def make(name, data, mode=0o644):
            p = os.path.join(tmp, name)
            with open(p, "wb") as f:
                f.write(data)
            os.chmod(p, mode)
            return p
        pe = make("game.exe", b"MZ\x90\x00" + b"\0" * 60)
        elf = make("tool", b"\x7fELF\x02\x01\x01" + b"\0" * 60, 0o755)
        sh = make("run.sh", b"#!/bin/sh\necho hi\n", 0o755)
        renamed_pe = make("looks-native", b"MZ\x90\x00")
        missing = os.path.join(tmp, "missing.EXE")
        check("binary header: MZ -> Proton", proton.needs_proton(pe) and proton.binary_kind(pe) == "pe")
        check("binary header: \\x7fELF -> native", not proton.needs_proton(elf))
        check("binary header: #! -> native", not proton.needs_proton(sh))
        check("binary header wins over the extension", proton.needs_proton(renamed_pe))
        check("unreadable file falls back to the extension", proton.needs_proton(missing)
              and not proton.needs_proton(os.path.join(tmp, "missing-tool")))
        check("per-port mode overrides detection",
              proton.needs_proton(elf, "proton") and not proton.needs_proton(pe, "native"))

    guard("binaries", binaries)

    def vdf():
        text = ('"libraryfolders"\n{\n  // a comment with "quotes"\n  "0"\n  {\n    "path"  "/a/b"  // trailing\n'
                '    "apps" { "1" "2" }\n  }\n  "1" { "path" "/c d/e" }\n}\n')
        parsed = proton.parse_vdf(text)
        check("vdf parser reads nested blocks and skips // comments",
              proton.vdf_get(parsed, "libraryfolders", "0", "path") == "/a/b"
              and proton.vdf_get(parsed, "LIBRARYFOLDERS", "1", "path") == "/c d/e")
        check("version parsing", proton._version_numbers("GE-Proton10-34") == (10, 34)
              and proton._version_numbers("experimental-11.0-20261112-x86_64") == (11, 0)
              and proton._version_numbers("proton-10.0-4b")[:2] == (10, 0))

    guard("vdf", vdf)

    def fixture_steam():
        steam = os.path.join(tmp, "Steam")
        lib2 = os.path.join(tmp, "Second Library")

        def write(path, text, mode=0o644):
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(text)
            os.chmod(path, mode)

        write(os.path.join(steam, "steamapps", "libraryfolders.vdf"),
              '"libraryfolders"\n{\n // libraries\n "0" { "path" "%s" }\n "1" { "path" "%s" }\n}\n' % (steam, lib2))
        os.makedirs(os.path.join(lib2, "steamapps", "common"), exist_ok=True)

        def make_proton(base, name, appid, version):
            d = os.path.join(base, name)
            write(os.path.join(d, "proton"), "#!/usr/bin/env python3\n# fake proton\n", 0o755)
            write(os.path.join(d, "toolmanifest.vdf"),
                  '"manifest"\n{\n  "version" "2"\n  "commandline" "/proton %%verb%%"\n'
                  '  "require_tool_appid" "%s"\n}\n' % appid)
            write(os.path.join(d, "version"), f"1700000000 {version}\n")
            write(os.path.join(d, "files", "bin", "wineserver"), "#!/bin/sh\nexit 0\n", 0o755)
            return d

        make_proton(os.path.join(steam, "steamapps", "common"), "Proton - Experimental", "4183110",
                          "experimental-11.0-20261112")
        make_proton(os.path.join(lib2, "steamapps", "common"), "Proton 9.0", "1628350", "proton-9.0-4")
        ge = make_proton(os.path.join(steam, "compatibilitytools.d"), "GE-Proton10-Fusion", "1628350", "GE-Proton10-34")
        write(os.path.join(ge, "files", "lib", "wine", "x86_64-windows", "cmd.exe"), "MZ")
        write(os.path.join(ge, "compatibilitytool.vdf"),
              '"compatibilitytools"\n{\n "compat_tools"\n {\n  "GE-Proton10-Fusion" // internal\n  {\n'
              '   "install_path" "."\n   "display_name" "GE-Proton10-Fusion"\n  }\n }\n}\n')
        # A runtime resolved through its appmanifest's installdir, in the *second* library.
        write(os.path.join(lib2, "steamapps", "appmanifest_1628350.acf"),
              '"AppState"\n{\n "appid" "1628350"\n "name" "Steam Linux Runtime 3.0 (sniper)"\n'
              ' "installdir" "SteamLinuxRuntime_sniper"\n}\n')
        write(os.path.join(lib2, "steamapps", "common", "SteamLinuxRuntime_sniper", "_v2-entry-point"),
              "#!/bin/sh\n", 0o755)
        # SteamLinuxRuntime_4 is NOT installed in this fixture.
        # A Triton-style "proton" on PATH and a look-alike folder without a manifest must both be ignored.
        fake_bin = os.path.join(tmp, "bin")
        write(os.path.join(fake_bin, "proton"), "#!/usr/bin/python3\nfrom triton.profiler.proton import main\n", 0o755)
        write(os.path.join(steam, "steamapps", "common", "NotProton", "proton"), "#!/bin/sh\n", 0o755)

        old_path = os.environ.get("PATH", "")
        os.environ["PATH"] = fake_bin + os.pathsep + old_path
        try:
            found = proton.discover_protons(roots=[os.path.realpath(steam)], system_dirs=())
        finally:
            os.environ["PATH"] = old_path
        names = [p.name for p in found]
        check("fixture: discovers Protons in every library and compatibilitytools.d",
              set(names) == {"Proton - Experimental", "Proton 9.0", "GE-Proton10-Fusion"}, repr(names))
        check("fixture: ignores a folder without a manifest or Wine and the Triton proton on PATH",
              "NotProton" not in names and all(not p.script.startswith(fake_bin) for p in found))
        by = {p.name: p for p in found}
        check("fixture: require_tool_appid parsed", by["Proton - Experimental"].require_appid == "4183110"
              and by["GE-Proton10-Fusion"].require_appid == "1628350")
        sniper = by["Proton 9.0"].runtime
        check("fixture: runtime resolved via appmanifest installdir in another library",
              sniper is not None and sniper.present and sniper.entry_point.endswith(
                  "Second Library/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point"),
              str(sniper))
        check("fixture: missing runtime reported", not by["Proton - Experimental"].runtime_ok)
        check("fixture: ranking prefers a Proton whose runtime is installed (GE first, then 9.0)",
              names[:2] == ["GE-Proton10-Fusion", "Proton 9.0"] and names[-1] == "Proton - Experimental",
              repr(names))

        # Command and environment
        port = os.path.join(tmp, "ports", "demo")
        os.makedirs(port)
        game = os.path.join(tmp, "Game Folder")
        os.makedirs(game)
        # A system-installed Proton with no Steam library on the machine (#323): its Steam root is
        # the folder that holds compatibilitytools.d, not None.
        sysroot = os.path.join(tmp, "SystemSteam")
        sysdir = os.path.join(sysroot, "compatibilitytools.d")
        sys_proton = make_proton(sysdir, "proton-cachyos-slr", "", "cachyos-11.0-20261204")
        sys_found = proton.discover_protons(roots=[], system_dirs=[sysdir])
        sys_steam_root = os.path.realpath(sysroot)
        check("fixture: a system Proton records the Steam root that holds compatibilitytools.d",
              len(sys_found) == 1 and sys_found[0].name == "proton-cachyos-slr"
              and os.path.realpath(sys_found[0].steam_root or "") == sys_steam_root,
              repr([(p.name, p.steam_root) for p in sys_found]))
        sys_plan = proton.build_proton_command(
            os.path.join(sys_proton, "proton"), [], settings=Settings(proton_capture_output=False),
            port_dir=port, workdir=port, game_folder=game, workspace_root=None, protons=sys_found,
            nvidia=False, base_env={})
        sys_client_path = sys_plan.env.get("STEAM_COMPAT_CLIENT_INSTALL_PATH", "")
        check("env: a system Proton gets STEAM_COMPAT_CLIENT_INSTALL_PATH without user Steam roots",
              os.path.realpath(sys_client_path) == sys_steam_root
              and sys_plan.env.get("STEAM_COMPAT_DATA_PATH") == os.path.join(port, "compatdata"),
              sys_client_path or "missing")
        s = Settings(proton_extra_env='DXVK_HUD=fps "FOO=a b"', proton_use_slr=True)
        plan = proton.build_proton_command(
            "/x/victory.exe", ["play", "Z:\\g\\game.exe"], settings=s, port_dir=port, workdir=port,
            game_folder=game, workspace_root=os.path.dirname(port), flag_env={"VICTORY_BVH": "0"},
            protons=found, nvidia=True, base_env={"PATH": "/usr/bin"})
        ge_p = by["GE-Proton10-Fusion"]
        check("command: SLR entry point wraps proton runinprefix (output captured)",
              plan.argv[:5] == [sniper.entry_point, "--verb=waitforexitandrun", "--", ge_p.script,
                                "runinprefix"] and plan.argv[5:] == ["/x/victory.exe", "play", "Z:\\g\\game.exe"],
              repr(plan.argv))
        check("command: a new prefix is prepared first through Proton's normal path",
              plan.setup_argv is not None and plan.setup_argv[3:6] == [ge_p.script, "waitforexitandrun",
                                                                       ge_p.noop_exe], repr(plan.setup_argv))
        check("command: display argv is the port itself", plan.target_argv == plan.argv[5:], repr(plan.target_argv))
        check("command: the setup step dumps Proton's environment to a file",
              plan.setup_argv[-4:-1] == ["/c", "set", ">"] and plan.setup_argv[-1].startswith("Z:\\"),
              repr(plan.setup_argv[-4:]))
        check("command: no dump means no overrides -> classic launch", not proton.mark_prefix_ready(plan))
        os.makedirs(os.path.join(port, "compatdata", "pfx"), exist_ok=True)
        with open(os.path.join(port, "compatdata", "vicelauncher-env.txt"), "w") as f:
            f.write("PATH=C:\\windows\r\nWINEDLLOVERRIDES=steam.exe=b;d3d11=n;dxgi=n;nvapi64=n\r\n=C:=C:\\\r\n")
        check("command: setup records Proton's DLL overrides (DXVK/NVAPI) and applies them",
              proton.mark_prefix_ready(plan) and plan.env["WINEDLLOVERRIDES"] == "steam.exe=b;d3d11=n;dxgi=n;nvapi64=n"
              and not os.path.exists(os.path.join(port, "compatdata", "vicelauncher-env.txt")))

        def rebuild(st, nv):
            return proton.build_proton_command(
                "/x/victory.exe", ["play", "Z:\\g\\game.exe"], settings=st, port_dir=port, workdir=port,
                game_folder=game, workspace_root=os.path.dirname(port), flag_env={"VICTORY_BVH": "0"},
                protons=found, nvidia=nv, base_env={"PATH": "/usr/bin"})
        again = rebuild(s, True)
        check("command: a prepared prefix skips the setup step and reuses the overrides",
              again.setup_argv is None and "d3d11=n" in again.env.get("WINEDLLOVERRIDES", ""))
        s_off = Settings(proton_extra_env=s.proton_extra_env, proton_use_slr=True, proton_enable_nvapi=False)
        check("command: turning NVAPI off (or any Proton/DXVK switch) prepares the prefix again",
              rebuild(s_off, True).setup_argv is not None)
        classic = proton.build_proton_command(
            "/x/a.exe", [], settings=Settings(proton_capture_output=False), port_dir=port, workdir=port,
            game_folder=game, workspace_root=None, protons=found, nvidia=False, base_env={})
        check("command: capture off launches like Steam (waitforexitandrun)",
              classic.argv[4] == "waitforexitandrun" and classic.setup_argv is None, repr(classic.argv))
        e = plan.env
        mounts = e.get("STEAM_COMPAT_MOUNTS", "").split(":")
        check("env: isolated per-port compatdata", e.get("STEAM_COMPAT_DATA_PATH") == os.path.join(port, "compatdata")
              and os.path.isdir(os.path.join(port, "compatdata")))
        check("env: app ids and install path", e.get("STEAM_COMPAT_APP_ID") == "0" and e.get("SteamAppId") == "0"
              and e.get("SteamGameId") == "0" and e.get("STEAM_COMPAT_INSTALL_PATH") == port)
        check("env: Steam client install path names the Proton's Steam root",
              e.get("STEAM_COMPAT_CLIENT_INSTALL_PATH") == os.path.realpath(steam),
              e.get("STEAM_COMPAT_CLIENT_INSTALL_PATH", "missing"))
        check("env: STEAM_COMPAT_MOUNTS lists game, workspace, port and compatdata",
              all(x in mounts for x in (game, os.path.dirname(port), port, os.path.join(port, "compatdata"))),
              e.get("STEAM_COMPAT_MOUNTS", ""))
        check("env: NVAPI on for NVIDIA", e.get("PROTON_ENABLE_NVAPI") == "1" and e.get("PROTON_HIDE_NVIDIA_GPU") == "0")
        check("env: extra env shell-split and flag env merged",
              e.get("DXVK_HUD") == "fps" and e.get("FOO") == "a b" and e.get("VICTORY_BVH") == "0")
        check("env: tool paths name Proton and the runtime",
              e.get("STEAM_COMPAT_TOOL_PATHS") == f"{ge_p.path}:{sniper.path}")
        check("plan label", plan.label.startswith("Proton · GE-Proton10-Fusion"), plan.label)

        no_slr = proton.build_proton_command(
            "/x/a.exe", [], settings=Settings(proton_use_slr=False, proton_enable_nvapi=False), port_dir=port,
            workdir=port, game_folder=game, workspace_root=None, protons=found, nvidia=True, base_env={})
        check("command: SLR disabled runs the proton script directly",
              no_slr.argv == [ge_p.script, "runinprefix", "/x/a.exe"] and "PROTON_ENABLE_NVAPI" not in no_slr.env,
              repr(no_slr.argv))
        chosen = proton.pick_proton(Settings(proton_version=by["Proton 9.0"].path), found)
        check("settings can pin a specific Proton", chosen is not None and chosen.name == "Proton 9.0")
        check("auto Proton candidates are all found builds in rank order",
              [p.name for p in proton.candidate_protons(Settings(), found)] == [p.name for p in found])
        check("a pinned Proton is the only candidate",
              [p.name for p in proton.candidate_protons(Settings(proton_version=by["Proton 9.0"].path), found)]
              == ["Proton 9.0"])
        picked = proton.build_proton_command(
            "/x/a.exe", [], settings=Settings(), port_dir=port, workdir=port, game_folder=game,
            workspace_root=None, protons=found, base_env={}, proton_override=by["Proton 9.0"])
        check("a Proton override builds the plan with that build", picked.proton is not None
              and picked.proton.name == "Proton 9.0", str(picked.proton))
        err = proton.PrefixSetupError("Proton - Experimental", 1)
        check("a prefix setup error names the Proton and suggests a fix",
              "Proton - Experimental" in str(err) and "verify" in str(err).lower(), str(err))
        os.environ["PATH"] = fake_bin
        try:
            proton.build_proton_command("/x/a.exe", [], settings=Settings(), port_dir=port, workdir=port,
                                        game_folder=None, workspace_root=None, protons=[], base_env={})
            check("no Proton, no umu-run, no wine -> clear error", False)
        except RuntimeError as ex:
            check("no Proton, no umu-run, no wine -> clear error", "install it" in str(ex).lower(), str(ex)[:80])
        finally:
            os.environ["PATH"] = old_path
        check("find_tool never returns a 'proton' from PATH", proton.find_tool("proton") is None)

    guard("proton fixture", fixture_steam)

    def live_proton():
        found = proton.discover_protons()
        triton = os.path.realpath(os.path.expanduser("~/.local/bin/proton"))
        check("live: discovered Protons are real Proton folders",
              all(proton.is_valid_proton_dir(p.path) for p in found) and all(p.script != triton for p in found),
              f"{len(found)} found")
        for line in proton.describe(found):
            lines.append("      " + line)
        steam = proton.steam_roots()
        if steam:
            check("live: a Steam install with Proton has at least one Proton", len(found) > 0 or not any(
                os.path.isdir(os.path.join(lib, "steamapps", "common")) and any(
                    n.lower().startswith("proton") for n in os.listdir(os.path.join(lib, "steamapps", "common")))
                for r in steam for lib in proton.library_folders(r)))
        for p in found:
            if p.require_appid in proton.KNOWN_RUNTIMES and p.runtime is not None and p.runtime.present:
                check(f"live: {p.name} needs {p.require_appid} -> {p.runtime.name}",
                      p.runtime.name == proton.KNOWN_RUNTIMES[p.require_appid]
                      or os.path.isfile(p.runtime.entry_point))

    guard("live proton", live_proton)

    def classifier():
        def c(code, out="", wine=False):
            return failure_classifier.classify(code, out, wine=wine)
        av = c(-1073741819)  # 0xC0000005 as a signed int, as .NET reports it
        check("classify NTSTATUS access violation is the port", av.kind == "Port" and "access violation" in av.reason)
        check("classify NTSTATUS unsigned form", c(0xC0000005).kind == "Port")
        wine5 = c(5, "", wine=True)
        check("classify Proton's truncated access violation (5) as the port",
              wine5.kind == "Port" and "access violation" in wine5.reason, wine5.reason)
        check("a native exit code 5 is not called an access violation",
              "access violation" not in c(5).reason, c(5).reason)
        check("classify missing DLL is environment", c(0xC0000135).kind == "Environment")
        panic = c(-1073740791, "thread 'main' panicked at src/x.rs:1:1\nnote: run with `RUST_BACKTRACE=1`")
        check("classify Rust panic", panic.kind == "Port" and "panicked" in panic.reason)
        check("classify Rust panic under Linux (SIGABRT)", c(-6, "panicked at x").reason.startswith("the port panicked"))
        seg = c(139)
        check("classify POSIX SIGSEGV (139)", seg.kind == "Port" and "SIGSEGV" in seg.reason, seg.reason)
        check("classify Python's -11 as SIGSEGV", "SIGSEGV" in c(-11).reason)
        check("classify SIGKILL as environment (OOM)", c(-9).kind == "Environment" and "SIGKILL" in c(137).reason)
        vk = c(1, "\x1b[31merr:vulkan:wine_vkCreateInstance Failed to create instance, res=-9\x1b[0m")
        check("classify Proton Vulkan failure as environment", vk.kind == "Environment" and "Vulkan" in vk.reason,
              vk.reason)
        pf = c(5, "wine: Unhandled page fault on read access to 0000000000000000 at address 0x140001000")
        check("classify Wine page fault as the port", pf.kind == "Port" and "Proton" in pf.reason)
        dll = c(1, "err:module:import_dll Library VCRUNTIME140.dll (which is needed by L\"Z:\\\\x.exe\") not found")
        check("classify Wine missing DLL as environment", dll.kind == "Environment")
        check("classify small exit code as the port stopping itself", c(3).kind == "Port")
        oom = c(-1073740791, "memory allocation of 7154020 bytes failed\nnote: RUST_BACKTRACE=1")
        check("classify a failed allocation as memory pressure",
              oom.kind == "Port" and "memory" in oom.reason and "6 MB" in oom.explanation, oom.reason)
        arch = c(1, "Error: 2 of the game's archives are not beside C:\\p\\game: levels.rpf; shaders.rpf. "
                    "The title stops without them.")
        check("classify a missing archive as the port's file problem",
              arch.kind == "Port" and "archives" in arch.reason and "Repair install" in arch.advice, arch.reason)
        check("classify unknown huge code offers an issue", c(0x12345678).offer_issue)

        bp = c(-2147483645)  # 0x80000003 as .NET reports it, and with no output at all
        check("classify 0x80000003 as the port", bp.kind == "Port" and not bp.offer_issue, bp.reason)
        bp2 = c(-2147483645, "INFO title: BacktraceBreakpad:c:\\code\\xbox\\breakpad\\src\\http_upload.cc:488")
        check("classify the port's own crash reporter", bp2.kind == "Port" and "crash" in bp2.reason.lower(), bp2.reason)
        crash = ('INFO victory_hle::modules::net: HTTP connection blocked destination=submit.backtrace.io:443\n'
                 '  #0  victory-image-b99f876b74d4a77f.dll+0x247af2d\n'
                 '  #8  KERNEL32.DLL+0x2dda7\n'
                 'path="C:\\Users\\x\\AppData\\Local\\victory\\data\\7952987A\\temp\\\\324579f6.dmp"\n'
                 'title: BacktraceBreakpad:c:\\code\\xbox\\breakpad\\src\\http_upload.cc:48')
        named = c(-2147483645, crash)
        check("a crash in the port's own image is named by its module",
              named.kind == "Port" and "victory-image-b99f876b74d4a77f.dll" in named.reason, named.reason)
        check("and the dump it wrote is quoted back", "324579f6.dmp" in named.explanation)
        check("the blocked Backtrace upload is a consequence, not the cause",
              "not its cause" in named.explanation and not named.offer_issue)

        ns = c(0xC0000001)
        check("classify an unlisted NTSTATUS code as the port", ns.kind == "Port" and not ns.offer_issue, ns.reason)
        check("classify out-of-memory as environment", c(0xC0000017).kind == "Environment")
        check("classify a wrong-version DLL as environment", c(0xC0000139).kind == "Environment")
        check("classifier strips ANSI", failure_classifier.strip("\x1b[1;31mred\x1b[0m") == "red")
        check("tail keeps the last non-empty lines", failure_classifier.tail("a\n\nb\nc\n", 2) == "b\nc")

    guard("classifier", classifier)

    def shader_warmup_plan():
        from ..model import ShaderPrepSpec
        root = tempfile.mkdtemp(prefix="vl-shader-")
        game = os.path.join(root, "probe", "game")
        os.makedirs(game)
        with open(os.path.join(game, "victory.exe"), "wb") as f:
            f.write(b"MZ" + b"\x00" * 128)
        with open(os.path.join(game, "warm.sh"), "wb") as f:
            f.write(b"#!/bin/sh\ntrue\n")

        settings = Settings(game_folder=root, workspace_root=os.path.join(root, "ports"))
        win = Recipe(id="probe", shader_prep=ShaderPrepSpec(exe="game/victory.exe", args="warm --used"))
        lin = Recipe(id="probe", shader_prep=ShaderPrepSpec(exe="game/warm.sh", args="--all"))

        # Linux exec()s an ELF and nothing else: a Windows warm-up has to go through Proton, which is
        # what "[Errno 8] Exec format error: .../victory.exe" was reporting.
        try:
            plan = shaders.build_plan(settings, "probe", win)
            check("a Windows warm-up is run through Proton", plan.uses_proton, plan.runner)
        except RuntimeError as ex:
            check("a Windows warm-up without Proton names Proton, not Exec format error",
                  "Proton" in str(ex), str(ex)[:90])

        native = shaders.build_plan(settings, "probe", lin)
        check("a Linux warm-up runs as it is",
              not native.uses_proton and native.argv[0].endswith("warm.sh"), native.argv[0])

        # The card says whether this build's shaders are warm; that answer is per build, not per port.
        st = PortState(phase="Ready", installed_ref="v2")
        check("a port with no warm-up says so", shaders.status(st) == "none")
        st.shaders_prepared_for = "v2"
        st.shaders_prepared_at = "2026-01-01T00:00:00Z"
        check("a warm-up for this build counts", shaders.status(st) == "current")
        st.installed_ref = "v3"
        check("an update makes the warm-up stale", shaders.status(st) == "stale")

    guard("shader warm-up plan", shader_warmup_plan)

    def suggestions_check():
        from . import star, suggestions
        u = suggestions.url("Add a thing", "It should do X & Y", "1.1.0", "Linux")
        check("suggestion link is the prefilled issue form",
              u.startswith("https://github.com/LuckyHead11/ViceLauncher/issues/new?labels=enhancement&title="), u)
        check("suggestion title is encoded", "Add%20a%20thing" in u)
        check("suggestion title starts with its marker", "title=%5BSuggestion%5D%20Add%20a%20thing" in u, u)
        check("suggestion body is encoded", "X%20%26%20Y" in u)
        check("suggestion names the app and version", "ViceLauncher%201.1.0" in u)
        check("a very long suggestion is capped", len(suggestions.url("t", "x" * 5000, "1.1.1", "Linux")) < 9000)

        # The star ask: a short look must never trigger it, and it must never come back once asked.
        check("a star is asked for after a real session", star.due(1800, False) and not star.due(120, False))
        check("a star is never asked twice", not star.due(1800, True))
        check("the star link is the project", star.URL == "https://github.com/" + suggestions.REPO, star.URL)

    guard("suggestions", suggestions_check)

    def hails_check():
        from . import hails
        text = ("| 1 | [Vice-Tay](https://github.com/TaynanGT/Vice-Tay) | 72% | 15 of 25 | x |\n"
                "| 2 | [ZSlayerHQ/victory-world-runtime]() | 22% | 3 of 25 | x |\n"
                "| 3 | [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | 63% | 9 of 25 | x |")
        ports = hails.parse(text)
        check("hails keeps only rows that name a repository", len(ports) == 2, str(len(ports)))
        check("hails reads the repository and the percent",
              ports[0].repo == "TaynanGT/Vice-Tay" and abs(ports[0].percent - 72) < 0.01, ports[0].repo)
        check("every hails row is marked untested", all(p.from_hails for p in ports))
        check("the same port on two sites shares one key",
              hails.repo_key("https://github.com/TaynanGT/Vice-Tay.git") == hails.repo_key("TaynanGT/Vice-Tay"))
        many = "".join(f"| {i} | [p{i}](https://github.com/o/p{i}) | {90 - i}% | {i} of 25 | x |\n"
                       for i in range(1, 21))
        check("hails adds at most fifteen ports", len(hails.parse(many)) == 15)

    guard("hails ladder", hails_check)

    def install_failures():
        from . import failure_classifier as f
        cases = [("Response status code does not indicate success: 403 (rate limit)", "limit"),
                 ("The SSL connection could not be established", "secure connection"),
                 ("There is not enough space on the disk", "space"),
                 ("unexpected end of archive", "archive")]
        for text, expect in cases:
            result = f.install(text)
            check(f"an install failure is named: {expect}", expect in result.reason.lower(), result.reason)
            check("and it offers no launcher issue", not result.offer_issue, result.reason)
        dmca = f.install("fatal: unable to access 'https://github.com/lobomfz/VIctory-xmem.git/': "
                         "The requested URL returned error: 403\nremote: Repository unavailable due to DMCA takedown.")
        check("a DMCA install failure is named instead of a rate limit",
              dmca.kind == "Environment" and "DMCA" in dmca.reason, dmca.reason)
        for text in ("HTTP Error 451: Unavailable For Legal Reasons", "HTTP 451 from https://example.org/build.zip",
                     "The release mirror failed (timeout); GitHub answered HTTP 451."):
            result = f.install(text)
            check("HTTP 451 names a legal restriction without offering a launcher issue",
                  result.kind == f.ENVIRONMENT and "451" in result.reason and not result.offer_issue, result.reason)
        check("451 in a file name is not an HTTP status",
              f.install("unexpected reply for build-451.zip").offer_issue, "build-451.zip")
        unknown = f.install("qwerty")
        check("an unknown install failure still offers a report", unknown.offer_issue, unknown.reason)

    guard("install failures", install_failures)

    def session_reports_check():
        from . import session_reports as sr
        reading = sr.parse_line("victory_gpu::host: 75 fps, 13.3 ms/frame", 10)
        check("a renderer line becomes a session reading",
              reading is not None and abs(reading.fps - 75) < 0.01, str(reading))
        victory = sr.parse_line("frame times: 687 frames, median 33.3 ms, p95 40.0, p99 50.0", 10)
        check("a frame-time line becomes a reading",
              victory is not None and abs(victory.fps - 30.03) < 0.05
              and abs(victory.low1 - 20.0) < 0.05, str(victory))
        high = sr.parse_line(" 600 fps, 1.7 ms/frame", 10)
        high_victory = sr.parse_line("frame times: 687 frames, median 1.0 ms, p95 1.2 ms, p99 1.5 ms", 10)
        cap = sr.parse_line(" 500 fps, 2.0 ms/frame", 10)
        cap_victory = sr.parse_line("frame times: 687 frames, median 2.0 ms, p95 2.5 ms, p99 3.0 ms", 10)
        high_stats = sr.compute([sr.Reading(0, 800), sr.Reading(1, 60)], 10, skip=0)
        check("FPS readings above 500 are ignored",
              high is None and high_victory is None
              and cap is not None and abs(cap.fps - 500) < 0.01
              and cap_victory is not None and abs(cap_victory.fps - 500) < 0.01
              and abs(high_stats.avg - 60) < 0.1,
              f"high={high}, cap={cap}, avg={high_stats.avg:.1f}")
        shots = sr.screenshot_commands("/tmp/shot.png")
        check("Linux session screenshots never launch gnome-screenshot",
              [cmd[0] for cmd in shots] == ["grim", "spectacle", "scrot", "import"]
              and all("gnome-screenshot" not in cmd[0] for cmd in shots),
              str([cmd[0] for cmd in shots]))
        stats = sr.compute([sr.Reading(0, 5), sr.Reading(60, 5), sr.Reading(121, 20),
                            sr.Reading(131, 40), sr.Reading(141, 60)], 151)
        check("the first two minutes are left out on Linux too",
              abs(stats.measured - 31) < 0.1 and stats.avg > 39, f"{stats.measured} s, {stats.avg:.1f} fps")
        short = sr.compute([sr.Reading(2, 10), sr.Reading(12, 20), sr.Reading(22, 30)], 32)
        check("a short Linux session keeps every reading",
              short.whole and abs(short.avg - 20) < 0.1, f"{short.whole}, {short.avg:.1f} fps")
        frozen = sr.compute([sr.Reading(121, 0), sr.Reading(122, 60), sr.Reading(123, 60)], 124)
        check("a frozen second counts against a Linux average", frozen.avg < 59, f"{frozen.avg:.1f} fps")

        report = sr.SessionReport(id="selftest-session", port_id="selftest", port_name="Test port",
                                  build="x", gpu="AMD", machine="machine", started=time.time(),
                                  seconds=30, avg_fps=20)
        sr.save(report)
        check("a Linux session is stored with the launcher",
              any(item.id == "selftest-session" for item in sr.list_reports("selftest")))
        sr.delete(report)

    guard("session reports", session_reports_check)

    def release_channels():
        from . import install_engine
        saved = install_engine.http.request
        try:
            def fake(url, headers=None, timeout=0):
                if "/api/v1/" in url:
                    data = [
                        {"tag_name": "v4.5.2", "prerelease": False, "draft": False,
                         "body": "## Gimzzy 4.5.2\n- **Faster** loading",
                         "html_url": "https://git.gtahub.st/gimzzy/GimzzyLarp/releases/tag/v4.5.2",
                         "assets": [{"name": "GimzzyLarpV4.5.2.zip",
                                     "browser_download_url": "https://git.gtahub.st/g4.zip", "size": 171574133}]},
                        {"tag_name": "v4.5.1", "prerelease": True, "draft": False,
                         "assets": [{"name": "GIMZZY-larp-V4.5.1.zip",
                                     "browser_download_url": "https://git.gtahub.st/g451.zip", "size": 165860682}]},
                    ]
                    return 200, {}, json.dumps(data).encode()
                if "/releases?" in url:
                    data = [
                        {"tag_name": "v1.2.6-rc.1", "draft": False,
                         "assets": [{"name": "larp-v1.2.6-rc.1-windows-UPDATE.zip",
                                     "browser_download_url": "u0", "size": 1}]},
                        {"tag_name": "v1.2.5", "draft": False,
                         "assets": [{"name": "larp-v1.2.5-windows-FULL.zip",
                                     "browser_download_url": "u1", "size": 1}]},
                        {"tag_name": "v1.2.4-linux", "draft": False,
                         "body": "### Linux build\n- **New** shader cache",
                         "html_url": "https://github.com/x/y/releases/tag/v1.2.4-linux",
                         "assets": [{"name": "larp-v1.2.4-linux-linux-FULL.zip",
                                     "browser_download_url": "u2", "size": 2}]},
                    ]
                    return 200, {}, json.dumps(data).encode()
                return 200, {}, json.dumps({
                    "tag_name": "v1.2.5",
                    "body": "## v1.2.5\n- Fixed a crash",
                    "html_url": "https://github.com/x/y/releases/tag/v1.2.5",
                    "assets": [{"name": "larp-v1.2.5-windows-FULL.zip",
                                "browser_download_url": "u1", "size": 1}]}).encode()

            install_engine.http.request = fake
            got = install_engine.resolve_release("x/y", "larp-*-FULL.zip", "*-linux")
            check("a release on its own channel is taken from that channel's tag",
                  got.name == "larp-v1.2.4-linux-linux-FULL.zip", got.name)
            # The real release list has UPDATE-only builds above the FULL package on the channel.
            got = install_engine.resolve_release("x/y", "larp-*-linux-FULL.zip", "*")
            check("a channel skips a newer release with no package for it",
                  got.name == "larp-v1.2.4-linux-linux-FULL.zip", got.name)
            got = install_engine.resolve_release("git.gtahub.st/gimzzy/GimzzyLarp", "*.zip")
            check("a Gitea release is resolved from its own API",
                  got.tag == "v4.5.2" and got.name == "GimzzyLarpV4.5.2.zip", got.name)
            check("release notes ride along with the resolved asset",
                  "Gimzzy 4.5.2" in got.notes and "**Faster**" in got.notes
                  and got.html_url.endswith("/v4.5.2"), repr(getattr(got, "notes", "")))
            got = install_engine.resolve_release("x/y", "larp-*-linux-FULL.zip", "*")
            check("a channel release keeps its markdown notes and page url",
                  "### Linux build" in got.notes and got.html_url.endswith("/v1.2.4-linux"),
                  repr(got.notes[:40]))
            from . import update_checker
            parsed = update_checker.parse_releases(json.dumps([
                {"tag_name": "v4.5.2", "prerelease": False, "assets": ["GimzzyLarpV4.5.2.zip"]},
                {"tag_name": "v4.5.1", "prerelease": True, "assets": ["GIMZZY-larp-V4.5.1.zip"]}]))
            check("a Gitea host is recognised",
                  update_checker.is_gitea("git.gtahub.st/gimzzy/GimzzyLarp")
                  and not update_checker.is_gitea("owner/name"))
            check("the newest stable Gitea release is chosen",
                  (update_checker.stable_release(parsed, "*.zip") or {}).get("tag") == "v4.5.2",
                  str(parsed))
            message = ""
            try:
                got = install_engine.resolve_release("x/y", "gone-*.zip")
                check("a renamed single zip is taken instead of refusing (#211)",
                      got.name == "larp-v1.2.5-windows-FULL.zip", got.name)
            except RuntimeError as ex:
                message = str(ex)
                check("a renamed single zip is taken instead of refusing (#211)", False, message)
            check("the chosen AMD build outranks the NVIDIA build of the same release",
                  install_engine.asset_affinity("larpcity-amd-windows-1.4.zip",
                                                "larpcity-amd-windows-1.3.zip")
                  > install_engine.asset_affinity("larpcity-nvidia-windows-1.4.zip",
                                                  "larpcity-amd-windows-1.3.zip"))
            check("a generic Windows build stays generic when the release moves on",
                  install_engine.asset_kind("larp-v1.3.2-windows-FULL.zip")
                  == install_engine.asset_kind("larp-v1.3.1-windows-FULL.zip")
                  and install_engine.asset_kind("larp-v1.3.2-amd-windows-amd-FULL.zip")
                  != install_engine.asset_kind("larp-v1.3.1-windows-FULL.zip"))

            # A TLS/proxy-middlebox failure on the Gitea mirror falls back to the GitHub release API,
            # and a mirror download falls back to the original GitHub asset (#290/#291).
            import urllib.error
            def tls_fake(url, headers=None, timeout=0):
                if "git.gtahub.st" in url:
                    raise urllib.error.URLError("[SSL: WRONG_VERSION_NUMBER] wrong version number")
                if "api.github.com/repos/skuza-oss/vodka" in url:
                    body = json.dumps([{
                        "tag_name": "v0.7.7", "prerelease": False, "draft": False,
                        "html_url": "https://github.com/skuza-oss/vodka/releases/tag/v0.7.7",
                        "assets": [{"name": "vodka-win64.zip", "size": 24205186,
                                    "browser_download_url": "https://github.com/skuza-oss/vodka/releases/download/v0.7.7/vodka-win64.zip"}],
                    }]).encode()
                    return 200, {}, body
                return 404, {}, b"{}"
            install_engine.http.request = tls_fake
            got = install_engine.resolve_release("https://git.gtahub.st/github/skuza-oss--vodka", "vodka-win64.zip")
            check("a TLS-broken Gitea mirror falls back to the GitHub release API",
                  got.tag == "v0.7.7" and got.url.startswith("https://github.com/skuza-oss/vodka/"),
                  f"{got.tag} {got.url}")
            check("mirror asset URLs map back to the original GitHub download",
                  install_engine.http.mirror_fallbacks(
                      "https://git.gtahub.st/github/skuza-oss--vodka/releases/download/v0.7.7/vodka-win64.zip")
                  == ["https://github.com/skuza-oss/vodka/releases/download/v0.7.7/vodka-win64.zip"]
                  and install_engine.http.mirror_fallbacks(
                      "https://lucia.st/releases/skuza-oss--vodka/v0.7.7/vodka-win64.zip")
                  == ["https://github.com/skuza-oss/vodka/releases/download/v0.7.7/vodka-win64.zip"])
            import socket as _socket
            infos = [(_socket.AF_INET6, 1, 6, "", ("::1", 443, 0, 0)),
                     (_socket.AF_INET, 1, 6, "", ("127.0.0.1", 443)),
                     (_socket.AF_INET6, 1, 6, "", ("::2", 443, 0, 0)),
                     (_socket.AF_INET, 1, 6, "", ("127.0.0.2", 443))]
            ordered = install_engine.http._prefer_ipv4(infos)
            check("connections try IPv4 before a broken IPv6 route",
                  [i[0] for i in ordered] == [_socket.AF_INET, _socket.AF_INET, _socket.AF_INET6, _socket.AF_INET6])
            calls = []
            def fake_once(opener, url, path, tmp, expected, progress, cancel, timeout):
                calls.append(url)
                if "lucia.st" in url:
                    raise urllib.error.URLError("timed out")
                with open(path, "wb") as out:
                    out.write(b"from github")
            saved_once = install_engine.http._download_once
            install_engine.http._download_once = fake_once
            target = os.path.join(tmp, "mirror-fallback.zip")
            try:
                install_engine.http.download(
                    "https://lucia.st/releases/a--b/v1/a.zip", target)
            finally:
                install_engine.http._download_once = saved_once
            check("a timed-out mirror download retries the original GitHub asset",
                  calls == ["https://lucia.st/releases/a--b/v1/a.zip",
                            "https://github.com/a/b/releases/download/v1/a.zip"]
                  and open(target, "rb").read() == b"from github", str(calls))
        finally:
            install_engine.http.request = saved

    guard("release channels", release_channels)

    def setup_check_text():
        from . import setup_check
        def runtime_packs_rows():
            from . import setup_check, toolchain, proton
            saved = (toolchain.find_git, toolchain.run_capture, toolchain.has_cargo,
                     toolchain.find_rust_mingw_gcc, toolchain.which, proton.pick_proton)
            try:
                toolchain.find_git = lambda: None
                toolchain.run_capture = lambda *a, **k: None
                toolchain.has_cargo = lambda: False
                toolchain.find_rust_mingw_gcc = lambda: None
                toolchain.which = lambda name: None
                proton.pick_proton = lambda s, protons=None: None
                rows = setup_check.runtime_packs(Settings())
                acts = {r[0]: (r[1], r[3], r[4]) for r in rows}
                check("runtime packs list missing tools with their installers",
                      acts["Git"] == (False, "git", False)
                      and acts["Rust toolchain"] == (False, "rust", False)
                      and acts["MinGW cross-linker"] == (False, "mingw", False)
                      and acts["C compiler"] == (False, "cc", False)
                      and acts["Proton"] == (False, "proton", False)
                      and acts["DXVK / VKD3D"] == (False, "proton", False)
                      and acts["Streamline (NVIDIA DLSS)"] == (False, "streamline", True)
                      and acts["D3D12 Agility SDK"] == (False, "agility", True), str(acts))

                class FakeProton:
                    name = "Proton 9.0"
                    runtime_label = "Steam Linux Runtime 3.0 (sniper)"
                    runtime_ok = True
                toolchain.find_git = lambda: "/usr/bin/git"
                toolchain.run_capture = lambda argv, *a, **k: "git version 2"
                toolchain.has_cargo = lambda: True
                toolchain.find_rust_mingw_gcc = lambda: "/usr/bin/x86_64-w64-mingw32-gcc"
                toolchain.which = lambda name: "/usr/bin/cc" if name == "cc" else None
                proton.pick_proton = lambda s, protons=None: FakeProton()
                rows = setup_check.runtime_packs(Settings())
                acts = {r[0]: (r[1], r[3], r[4]) for r in rows}
                checked = ("Git", "Rust toolchain", "MinGW cross-linker", "C compiler", "Proton",
                           "Steam Linux Runtime", "DXVK / VKD3D")
                check("runtime packs check installed tools and leave no install button",
                      all(acts[n][0] and acts[n][1] is None for n in checked)
                      and all(not acts[n][2] for n in checked)
                      and acts["Streamline (NVIDIA DLSS)"] == (False, "streamline", True)
                      and acts["D3D12 Agility SDK"] == (False, "agility", True), str(acts))
            finally:
                (toolchain.find_git, toolchain.run_capture, toolchain.has_cargo,
                 toolchain.find_rust_mingw_gcc, toolchain.which, proton.pick_proton) = saved

        runtime_packs_rows()
        title, body = setup_check.describe([(True, "A", "ok"), (False, "B", "bad")])
        check("the setup check counts what needs attention", title.startswith("One thing"), title)
        check("and lists a tick and a cross", "✓ A" in body and "✗ B" in body)

    guard("setup check", setup_check_text)

    def toolchain_target():
        from . import toolchain
        saved = (toolchain.find_cargo, toolchain.find_rustup, toolchain.find_mingw_gcc,
                 toolchain.find_rust_mingw_gcc,
                 toolchain.windows_std_present, toolchain.active_toolchain, toolchain.run_capture,
                 toolchain.run, toolchain.install_rustup)

        def fake_capture(argv, workdir=None, timeout=15, env=None):
            return "release: 1.98.1" if str(argv[0]).endswith("rustc") else ""

        # A real cargo install puts rustc beside it; a distribution package that does not is refused.
        toolchain_dir = tempfile.mkdtemp(prefix="vl-rust-")
        for name in ("cargo", "rustc"):
            open(os.path.join(toolchain_dir, name), "w").close()
        cargo = os.path.join(toolchain_dir, "cargo")

        try:
            # a cargo with a real rustc beside it, no rustup, and no Windows standard library
            toolchain.find_cargo = lambda: cargo
            toolchain.find_rustup = lambda: None
            toolchain.find_mingw_gcc = lambda: "/usr/bin/x86_64-w64-mingw32-gcc"
            toolchain.find_rust_mingw_gcc = lambda: "/usr/bin/x86_64-w64-mingw32-gcc"
            toolchain.windows_std_present = lambda cargo, workdir="": False
            message = ""
            try:
                toolchain.prepare_windows_target(lambda _line: None, None, "")
            except RuntimeError as ex:
                message = str(ex)
            check("a Rust without the Windows target is refused before building",
                  "x86_64-pc-windows-gnu" in message and "rustup" in message and "Retry install" in message,
                  message[:90])

            # a port that pins its own toolchain needs the target added to THAT one, not to stable
            toolchain.find_rustup = lambda: "/usr/bin/rustup"
            toolchain.active_toolchain = lambda workdir: "1.88.0-x86_64-unknown-linux-gnu"
            toolchain.run_capture = fake_capture
            # rustup here is a path that does not exist on the test machine; never execute it
            toolchain.run = lambda *a, **k: 0
            pinned = ""
            try:
                toolchain.prepare_windows_target(lambda _line: None, None, "/tmp/app")
            except RuntimeError as ex:
                pinned = str(ex)
            check("a pinned toolchain without the target is named in the error",
                  "--toolchain 1.88.0-x86_64-unknown-linux-gnu" in pinned, pinned[:90])

            toolchain.windows_std_present = lambda cargo, workdir="": True
            env = toolchain.prepare_windows_target(lambda _line: None, None, "")
            check("the Windows target sets the MinGW linker",
                  env.get("CC_x86_64_pc_windows_gnu", "").endswith("x86_64-w64-mingw32-gcc"), env)
            check("cargo and rustc come from the same toolchain",
                  os.path.basename(env.get("RUSTC", "")).startswith("rustc"), env.get("RUSTC"))

            # a wrapper or a shared target dir exported in the shell cannot reach the build
            os.environ["RUSTC_WRAPPER"] = "/usr/bin/sccache"
            os.environ["CARGO_TARGET_DIR"] = "/tmp/shared-cargo"
            try:
                cleaned = toolchain.clean_build_env({"RUSTC": "/x/rustc"}, lambda _line: None)
                check("a shell wrapper and target dir are dropped from the build",
                      cleaned.get("RUSTC_WRAPPER") is None and cleaned.get("CARGO_TARGET_DIR") is None
                      and cleaned.get("RUSTC") == "/x/rustc", cleaned)
            finally:
                os.environ.pop("RUSTC_WRAPPER", None)
                os.environ.pop("CARGO_TARGET_DIR", None)
            # no cargo and no rustup anywhere: the launcher installs Rust instead of giving up
            toolchain.find_cargo = lambda: None
            toolchain.find_rustup = lambda: None
            toolchain.run_capture = lambda *a, **k: None
            asked = []
            toolchain.install_rustup = lambda log, cancel: asked.append(True) or None
            message = ""
            try:
                toolchain.ensure_rust(lambda _line: None, None)
            except RuntimeError as ex:
                message = str(ex)
            check("a machine with no Rust gets an install attempt, not a dead end",
                  bool(asked) and "could not be installed" in message, message[:80])

            check("rustup is fetched for this CPU",
                  toolchain.rustup_arch("aarch64") == "aarch64-unknown-linux-gnu"
                  and toolchain.rustup_arch("x86_64") == "x86_64-unknown-linux-gnu",
                  toolchain.rustup_arch())
            check("rustup comes from its official host, over TLS",
                  toolchain.RUSTUP_DIST == "https://static.rust-lang.org/rustup/dist", toolchain.RUSTUP_DIST)
        finally:
            shutil.rmtree(toolchain_dir, ignore_errors=True)
            (toolchain.find_cargo, toolchain.find_rustup, toolchain.find_mingw_gcc,
             toolchain.find_rust_mingw_gcc,
             toolchain.windows_std_present, toolchain.active_toolchain, toolchain.run_capture,
             toolchain.run, toolchain.install_rustup) = saved

    guard("toolchain target", toolchain_target)

    def install_hints():
        from . import toolchain as tc
        saved = (tc.os_release, tc.which, tc.immutable_image, tc._find_tool, tc._drop_broken_glslang)
        try:
            tc.os_release = lambda: {"ID": "bazzite", "ID_LIKE": "fedora", "PRETTY_NAME": "Bazzite 43"}
            tc.immutable_image = lambda: True
            tc.which = lambda name: "/usr/bin/brew" if name == "brew" else None
            check("an image with Homebrew is told to use brew, which needs no root",
                  tc.install_command("mingw") == "brew install mingw-w64", tc.install_command("mingw"))
            check("and is not sent for a reboot", tc.install_note("mingw") == "", tc.install_note("mingw"))

            tc.which = lambda name: None
            check("without Homebrew the package is layered with rpm-ostree",
                  "rpm-ostree install mingw64-gcc" in tc.install_command("mingw"), tc.install_command("mingw"))
            check("and the reboot is named", "reboot" in tc.install_note("mingw"), tc.install_note("mingw"))
            check("the help names both routes",
                  "brew install mingw-w64" in tc.mingw_help() or "rpm-ostree" in tc.mingw_help(),
                  tc.mingw_help())

            tc.immutable_image = lambda: False
            tc.os_release = lambda: {"ID": "fedora", "ID_LIKE": "fedora"}
            check("a normal Fedora keeps dnf", tc.install_command("mingw") == "sudo dnf install -y mingw64-gcc",
                  tc.install_command("mingw"))
            check("and needs no reboot note", tc.install_note("mingw") == "", tc.install_note("mingw"))

            # One layering command names the setup tools and the pkg-config dev packages together.
            tc.os_release = lambda: {"ID": "bazzite", "ID_LIKE": "fedora"}
            tc.immutable_image = lambda: True
            tc.which = lambda name: None
            tc._find_tool = lambda tool: None
            tc._drop_broken_glslang = lambda _log: None
            combined = tc.immutable_setup_error(
                ["glslangValidator", "ninja", "rustup"], ["xcb", "wayland-client"])
            check("an immutable image layers setup tools and pkg-config packages in one hint",
                  "rpm-ostree install" in combined and "glslang" in combined
                  and "ninja-build" in combined and "libxcb-devel" in combined
                  and "wayland-devel" in combined and "pkgconf-pkg-config" in combined,
                  combined)
        finally:
            (tc.os_release, tc.which, tc.immutable_image, tc._find_tool,
             tc._drop_broken_glslang) = saved

    guard("install hints", install_hints)

    def glslang_handling():
        # #108: the Arch glslang cannot run on most distributions; every command it ships must go,
        # not just glslangValidator, or the build still finds the broken `glslang` first.
        from . import toolchain as tc

        saved = (tc.arch_home, tc.which, tc._find_tool, os.environ.get("HOME"))
        home = tempfile.mkdtemp(prefix="vl-glslang-home-")
        os.environ["HOME"] = home
        try:
            def make_root(broken):
                root = tempfile.mkdtemp(prefix="vl-glslang-arch-")
                folder = os.path.join(root, "usr", "bin")
                os.makedirs(folder)
                body = "#!/bin/sh\nexit 127\n" if broken else "#!/bin/sh\necho 'Glslang Version: 16.6.0'\n"
                for name in tc.GLSLANG_COMMANDS:
                    path = os.path.join(folder, name)
                    with open(path, "w", encoding="utf-8") as f:
                        f.write(body)
                    os.chmod(path, 0o755)
                return root, folder

            root, folder = make_root(True)
            tc.arch_home = lambda: root
            tc._drop_broken_glslang(lambda _line: None)
            check("a portable glslang that cannot run is moved aside whole",
                  not os.path.exists(os.path.join(folder, "glslang"))
                  and os.path.exists(os.path.join(folder, "glslang.unusable"))
                  and os.path.exists(os.path.join(folder, "glslangValidator.unusable")),
                  str(sorted(os.listdir(folder))))

            root, folder = make_root(False)
            tc.arch_home = lambda: root
            tc._drop_broken_glslang(lambda _line: None)
            check("a portable glslang that runs is kept",
                  os.path.exists(os.path.join(folder, "glslang"))
                  and not os.path.exists(os.path.join(folder, "glslang.unusable")))

            # vkd3d-proton calls `glslang`; a distribution with only glslangValidator gets an alias.
            sys_bin = os.path.join(home, "sys-bin")
            os.makedirs(sys_bin)
            real = os.path.join(sys_bin, "glslangValidator")
            with open(real, "w", encoding="utf-8") as f:
                f.write("#!/bin/sh\necho 'Glslang Version: 16.6.0'\n")
            os.chmod(real, 0o755)
            empty = tempfile.mkdtemp(prefix="vl-glslang-empty-")
            tc.arch_home = lambda: empty
            tc._find_tool = lambda tool: None if tool == "glslang" else (real if tool == "glslangValidator" else None)
            tc._link_glslang(lambda _line: None)
            alias = os.path.join(home, ".local", "bin", "glslang")
            check("glslang is linked to the distribution's glslangValidator",
                  os.path.lexists(alias) and os.path.realpath(alias) == os.path.realpath(real), alias)
        finally:
            tc.arch_home, tc.which, tc._find_tool, home_saved = saved
            if home_saved is None:
                os.environ.pop("HOME", None)
            else:
                os.environ["HOME"] = home_saved

    guard("glslang fallback", glslang_handling)

    def mingw_install():
        from . import toolchain as tc
        saved = (tc.find_mingw_gcc, tc.find_rust_mingw_gcc, tc.pkexec_argv, tc.immutable_image,
                 tc.install_command, tc.run, tc.shutil.which, tc.install_portable_mingw,
                 dict(tc._mingw_state))
        try:
            # the command the distro needs becomes a polkit prompt, without the sudo that would ask
            # for a password on a terminal the launcher does not have
            tc.shutil.which = (lambda name, *a, **k: "/usr/bin/pkexec" if name == "pkexec"
                               else saved[6](name, *a, **k))
            check("a distro install runs through pkexec",
                  tc.pkexec_argv("sudo apt install gcc-mingw-w64-x86-64")
                  == ["pkexec", "apt", "install", "gcc-mingw-w64-x86-64"],
                  tc.pkexec_argv("sudo apt install gcc-mingw-w64-x86-64"))
            check("a shell chain is left to the user",
                  tc.pkexec_argv("sudo steamos-readonly disable && sudo pacman -S mingw-w64-gcc") is None)

            # already there: no prompt, no install
            asked = []
            tc.run = lambda *a, **k: asked.append(a[0]) or 0
            tc.find_rust_mingw_gcc = lambda: "/usr/bin/x86_64-w64-mingw32-gcc"
            check("MinGW that is present is used as it is",
                  tc.ensure_mingw(lambda _line: None) == "/usr/bin/x86_64-w64-mingw32-gcc" and not asked)

            # missing: installed once, and the port does not ask again on every retry
            tc._mingw_state.update(tried=False, error=None)
            tc.immutable_image = lambda: False
            tc.install_command = lambda tool: "sudo dnf install mingw64-gcc"
            tc.pkexec_argv = lambda command: ["pkexec", "dnf", "install", "mingw64-gcc"]
            tc.find_rust_mingw_gcc = lambda: None
            tc.run = lambda *a, **k: asked.append(a[0]) or 0
            first = ""
            try:
                tc.ensure_mingw(lambda _line: None)
            except RuntimeError as ex:
                first = str(ex)
            second = ""
            try:
                tc.ensure_mingw(lambda _line: None)
            except RuntimeError as ex:
                second = str(ex)
            check("a missing MinGW is installed once, then named for a manual install",
                  asked == [["pkexec", "dnf", "install", "mingw64-gcc"]] and first and first == second,
                  f"{asked} {second[:70]}")

            # The home-folder LLVM toolchain is not a Rust linker: it has no libgcc.
            asked.clear()
            portable_called = []
            tc._mingw_state.update(tried=False, error=None)
            tc.find_rust_mingw_gcc = lambda: None
            portable = "/home/u/.local/share/ViceLauncher/toolchain/llvm-mingw/bin/x86_64-w64-mingw32-gcc"
            tc.find_mingw_gcc = lambda: portable
            tc.install_portable_mingw = lambda log, cancel=None: portable_called.append(1) or portable
            message = ""
            try:
                tc.ensure_mingw(lambda _line: None)
            except RuntimeError as ex:
                message = str(ex)
            check("the portable LLVM toolchain is not used to link Rust",
                  "GCC MinGW" in message and bool(asked) and not portable_called, message[:90])
        finally:
            (tc.find_mingw_gcc, tc.find_rust_mingw_gcc, tc.pkexec_argv, tc.immutable_image,
             tc.install_command, tc.run, tc.shutil.which, tc.install_portable_mingw, state) = saved
            tc._mingw_state.update(state)

    guard("mingw install", mingw_install)

    def pkgconfig_install():
        from . import toolchain as tc
        saved = (tc.which, tc.run_capture, tc.pkexec_argv, tc.immutable_image, tc.run, tc._family)
        try:
            tc._family = lambda: "debian"
            tc.immutable_image = lambda: False
            tc.pkexec_argv = lambda command: ["pkexec", *command.split()]
            asked = []
            present = {"path": None}

            def which(name, *a, **k):
                return present["path"] if name in ("pkg-config", "pkgconf") else None

            def capture(argv, *a, **k):
                return "" if present["path"] and argv[0] == present["path"] else None

            tc.which, tc.run_capture = which, capture
            tc.run = lambda *a, **k: asked.append(a[0]) or 0

            # present and working: no prompt, no install
            present["path"] = "/usr/bin/pkg-config"
            tc.ensure_pkgconfig(["libdrm", "wayland-client"], lambda _line: None)
            check("pkg-config that works needs no install", not asked, asked)

            # missing: installed in the same prompt as the development packages
            present["path"] = None
            asked.clear()

            def install(argv, *a, **k):
                asked.append(argv)
                present["path"] = "/usr/bin/pkg-config"
                return 0

            tc.run = install
            tc.ensure_pkgconfig(["libdrm", "xshmfence"], lambda _line: None)
            command = " ".join(asked[0]) if asked else ""
            check("a missing pkg-config is installed with the development packages",
                  len(asked) == 1 and "pkg-config" in command and "libdrm-dev" in command
                  and "libxshmfence-dev" in command, command)

            # still missing afterwards: the message names pkg-config, not a successful install
            present["path"] = None
            asked.clear()
            tc.run = lambda *a, **k: asked.append(a[0]) or 0
            message = ""
            try:
                tc.ensure_pkgconfig(["libdrm"], lambda _line: None)
            except RuntimeError as ex:
                message = str(ex)
            check("a pkg-config that cannot be installed is named as the problem",
                  "pkg-config" in message and "Could not install the packages" not in message, message)

            check("xcb-xfixes installs the package that carries it",
                  tc.PKG_PACKAGES["xcb-xfixes"]["debian"] == "libxcb-xfixes0-dev",
                  tc.PKG_PACKAGES["xcb-xfixes"]["debian"])
        finally:
            (tc.which, tc.run_capture, tc.pkexec_argv, tc.immutable_image, tc.run, tc._family) = saved

    guard("pkg-config install", pkgconfig_install)

    def git_install():
        from . import toolchain as tc
        saved = (tc.find_git, tc.run_capture, tc.pkexec_argv, tc.immutable_image,
                 tc.install_command, tc.run, dict(tc._git_state))
        try:
            # present: no prompt, no install
            tc.find_git = lambda: "/usr/bin/git"
            tc.run_capture = lambda *a, **k: "git version 2.5"
            check("git that is present is used as it is",
                  tc.ensure_git(lambda _line: None) == "/usr/bin/git")

            # missing and no polkit prompt available: one clear error, remembered
            tc._git_state.update(tried=False, error=None)
            tc.find_git = lambda: None
            tc.immutable_image = lambda: False
            tc.install_command = lambda tool: "sudo dnf install git"
            tc.pkexec_argv = lambda command: None
            first = ""
            try:
                tc.ensure_git(lambda _line: None)
            except RuntimeError as ex:
                first = str(ex)
            second = ""
            try:
                tc.ensure_git(lambda _line: None)
            except RuntimeError as ex:
                second = str(ex)
            check("a missing git names the install command once",
                  "dnf install git" in first and first == second, first[:70])

            # missing with pkexec: installed once, then used
            asked = []
            tc._git_state.update(tried=False, error=None)
            tc.find_git = lambda: ("/usr/bin/git" if asked else None)
            tc.run_capture = lambda *a, **k: "git version 2.5"
            tc.pkexec_argv = lambda command: ["pkexec", "dnf", "install", "git"]
            tc.run = lambda *a, **k: asked.append(a[0]) or 0
            check("a missing git is installed once through pkexec",
                  tc.ensure_git(lambda _line: None) == "/usr/bin/git"
                  and asked == [["pkexec", "dnf", "install", "git"]], asked)
        finally:
            (tc.find_git, tc.run_capture, tc.pkexec_argv, tc.immutable_image,
             tc.install_command, tc.run, state) = saved
            tc._git_state.update(state)

    guard("git install", git_install)

    def stale_build_cache():
        from .install_engine import is_stale_toolchain
        line = ("error[E0514]: found crate `lazy_static` compiled by an incompatible version of rustc")
        check("a build cache from another rustc is recognised", is_stale_toolchain([line]))
        # The version another compiler leaves is *named*; an unreadable artifact leaves it unknown,
        # and that spelling went unmatched, so the clean retry never ran for it.
        unknown = "error[E0514]: found crate `zlib_rs` compiled by <unknown rustc version>"
        check("an unreadable artifact is recognised too", is_stale_toolchain([unknown]))
        check("an ordinary failure is not mistaken for it",
              not is_stale_toolchain(["error[E0463]: can't find crate for `std`"]))

    guard("stale build cache", stale_build_cache)

    def build_evidence():
        import tempfile
        from . import fs_util, toolchain

        # A file that broke off mid-write is what "unknown rustc version" usually means, so the log
        # has to show the size rather than the guess.
        root = tempfile.mkdtemp(prefix="vl-evidence-")
        deps = os.path.join(root, "x86_64-pc-windows-gnu", "release", "deps")
        os.makedirs(deps)
        open(os.path.join(deps, "libzlib_rs-1a2b.rmeta"), "wb").close()
        with open(os.path.join(deps, "libzlib_rs-1a2b.rlib"), "wb") as f:
            f.write(b"x" * 512)

        lines = []
        toolchain.log_artifact_evidence(lines.append, root, "zlib_rs")
        text = "\n".join(lines)
        check("a truncated artifact is reported by size", "rmeta: 0 bytes" in text, text)
        check("a healthy one is reported as a size", "rlib: 512 bytes" in text, text)

        lines.clear()
        toolchain.log_artifact_evidence(lines.append, tempfile.mkdtemp(prefix="vl-empty-"), "zlib_rs")
        check("a missing artifact is called out as the cache not being the reason",
              any("the cache is not the reason" in line for line in lines), lines)

        check("ntfs is called out as a bad place for a build",
              bool(fs_util.fs_warning("ntfs3")) and "Move the ports folder" in fs_util.fs_warning("ntfs3"))
        check("ext4 is not", fs_util.fs_warning("ext4") == "")
        check("and neither is an unknown filesystem", fs_util.fs_warning("") == "")

    guard("build cache evidence", build_evidence)

    def game_asset_rule():
        from .install_engine import is_game_asset
        check("a game archive counts as damage", is_game_asset("pack/story000.rpf"))
        check("a game executable counts as damage", is_game_asset("game_scarlett_master.exe"))
        check("a mod's state file does not", not is_game_asset("RTXMFG-Universal.status.json"))

    guard("game asset rule", game_asset_rule)

    def prep_files():
        recipe = recipe_store.load("dexnom")
        files = recipe.prep.files
        check("dexnom carries its BCPack format table", bool(files) and
              files[0].path.endswith("bcpack-tables.bin"), [f.path for f in files])
        check("the format table has a checksum", bool(files) and len(files[0].sha256) == 64)

    guard("prep files", prep_files)

    def reporter():
        home = os.path.expanduser("~")
        user = os.path.basename(home)
        s = Settings(game_folder=os.path.join(home, "Games", "GTA VI"), workspace_root=os.path.join(home, "Games", "ports"))
        e = Effort(id="demo", name="Demo", repo="x/demo")
        raw = (f"open {s.game_folder}/x.rpf failed\n"
               f"Z:{s.game_folder.replace('/', chr(92))}\\game.exe crashed\n"
               f"z:{home.replace('/', chr(92))}\\.cache\\thing\n"
               f"{s.workspace_root}/demo/app/victory.exe\n"
               f"{home}/.local/share/ViceLauncher/logs\n")
        out = error_reporter.sanitize(raw, e, s)
        wine_home = proton.to_wine_path(home).lower()
        check("sanitize replaces POSIX and Wine Z:\\ paths",
              "<game folder>" in out and "<port folder>" in out and home not in out and wine_home not in out.lower()
              and out.count("<game folder>") == 2, out.replace("\n", " | "))
        check("sanitize removes the user name", (user not in out) if len(user) >= 3 else True, out.replace("\n", " | "))
        url = error_reporter.issue_url("t", "b" * 3000)
        check("issue url is truncated and encoded", "truncated" in url and " " not in url)
        long_log = "\n".join(f"line {i:03d} " + "x" * 60 for i in range(80)) + "\nLAST CRASH LINE"
        crash = error_reporter.port_crash_url(e, 5, long_log, s, Rig())
        check("the port-crash form keeps the end of a long log",
              urllib.parse.quote_plus("LAST CRASH LINE") in crash
              and urllib.parse.quote_plus("line 000") not in crash)

    guard("reporter", reporter)

    def workspace():
        game = os.path.join(root, "drive", "Games", "GTA VI")
        os.makedirs(game, exist_ok=True)
        ws = paths.workspace(Settings(game_folder=game))
        check("workspace defaults beside the game folder", ws == os.path.join(root, "drive", "Games", "ViceLauncher-ports"),
              ws)
        check("workspace never suggests /ViceLauncher/ports", not ws.startswith("/ViceLauncher"))
        check("workspace falls back to the data folder without a game",
              paths.workspace(Settings()) == os.path.join(paths.local_root(), "ports"))
        check("workspace honours an explicit folder", paths.workspace(Settings(workspace_root="/x/y")) == "/x/y")

    guard("workspace", workspace)

    def system():
        rig = system_info.detect()
        lines.append(f"      rig: {rig.summary} · vendor={rig.gpu_vendor} · {rig.os}")
        check("SystemInfo.detect finds a CPU, RAM and OS", rig.cpu != "Unknown CPU" and rig.ram_gb > 0 and rig.os != "")
        cards = [c for c in system_info.drm_cards() if c.get("vendor") in ("NVIDIA", "AMD", "Intel")]
        if shutil.which("nvidia-smi") or cards:
            check("SystemInfo.detect finds the GPU", rig.gpu_name != "Unknown GPU" and rig.gpu_vendor != "Unknown",
                  f"{rig.gpu_name} / {rig.gpu_vendor} / {rig.vram_gb} GB")
        else:
            lines.append("      (no recognised GPU on this machine: the GPU check is skipped)")
        mon = system_monitor.SystemMonitor(rig.vram_gb)
        mon.sample()
        time.sleep(0.3)
        mon.wait_for_gpu()
        m = mon.sample()
        lines.append(f"      sample: cpu={m.cpu_percent:.0f}% ram={m.ram_used_gb:.1f}/{m.ram_total_gb:.1f} GB "
                     f"gpu={m.gpu_percent:.0f}% vram={m.vram_used_gb:.1f}/{m.vram_total_gb:.1f} GB")
        check("SystemMonitor.sample reads CPU and RAM", 0 <= m.cpu_percent <= 100 and 0 < m.ram_used_gb < m.ram_total_gb)
        if rig.gpu_vendor in ("NVIDIA", "AMD"):
            check("SystemMonitor.sample reads VRAM", m.vram_total_gb > 0 and m.vram_used_gb >= 0,
                  f"{m.vram_used_gb:.2f}/{m.vram_total_gb:.2f}")
        t0 = time.monotonic()
        for _ in range(5):
            mon.sample()
        check("SystemMonitor.sample never blocks", time.monotonic() - t0 < 0.25, f"{time.monotonic() - t0:.3f}s")
        mon.dispose()

    guard("system", system)

    def process():
        # Streaming, stdin closing and process-group kill on a real child.
        got = []
        code = launcher.run(["sh", "-c", "read a; echo got:$a; echo err 1>&2; exit 3"], tmp, None, got.append,
                            stdin="yes")
        check("runner streams stdout+stderr and feeds stdin", code == 3 and "got:yes" in got and "err" in got, repr(got))
        from .cancel import CancelToken, OperationCancelled
        token = CancelToken()
        started = []

        def on_started(r):
            started.append(r)

        import threading
        threading.Timer(0.5, token.cancel).start()
        t0 = time.monotonic()
        try:
            launcher.run(["sh", "-c", "sleep 30 & sleep 30; wait"], tmp, None, lambda _l: None, token, on_started)
            check("cancel stops the whole process group", False, "no cancel raised")
        except OperationCancelled:
            pid = started[0].proc.pid if started else None
            time.sleep(0.3)
            alive = False
            if pid is not None:
                try:
                    os.killpg(pid, 0)
                    alive = True
                except OSError:
                    alive = False
            check("cancel stops the whole process group", not alive and time.monotonic() - t0 < 5,
                  f"{time.monotonic() - t0:.1f}s alive={alive}")

    guard("process", process)

    def purge_scope():
        from .purge import purge_workspace
        ws = os.path.join(root, "purge-ws")
        os.makedirs(os.path.join(ws, "port-a"))
        with open(os.path.join(ws, "port-a", "state.json"), "w") as f:
            json.dump({"phase": "Ready"}, f)
        os.makedirs(os.path.join(ws, "my-stuff"))
        purge_workspace(ws)
        check("purge removes ports only, never unrelated folders",
              not os.path.exists(os.path.join(ws, "port-a")) and os.path.isdir(os.path.join(ws, "my-stuff")))

    guard("purge", purge_scope)

    def cache_folder():
        check("1.2 settings keep cache folder", Settings.from_json({"cacheFolder": "/c"}).cache_folder == "/c")
        old_xdg = os.environ.pop("XDG_CACHE_HOME", None)
        try:
            expected = os.path.join(os.path.expanduser("~/.cache"), "larp")
            check("default cache is ~/.cache/larp", paths.default_cache_dir() == expected, paths.default_cache_dir())
        finally:
            if old_xdg is not None:
                os.environ["XDG_CACHE_HOME"] = old_xdg
        check("empty cache folder passes no env var", launcher.cache_env(Settings()) == {})
        folder = os.path.join(root, "port-cache")
        try:
            env = launcher.cache_env(Settings(cache_folder=folder))
            check("chosen cache folder becomes LARP_LINUX_CACHE",
                  env.get("LARP_LINUX_CACHE") == os.path.abspath(folder), str(env))
            check("chosen cache folder is created", os.path.isdir(folder))
        finally:
            shutil.rmtree(folder, ignore_errors=True)

    guard("cache folder", cache_folder)

    # ============================================================================ 1.1 features

    def v11_settings():
        old = Settings.from_json({"gameFolder": "/g"})
        check("1.1 settings keep output folder", Settings.from_json({"outputFolder": "/o"}).output_folder == "/o")
        check("1.1 settings keep a newer key", Settings.from_json({"futureKey": 7}).to_json().get("futureKey") == 7)

    guard("1.1 settings", v11_settings)

    def v11_recipes():
        for pid in ("victory-nvidia", "dexnom", "marvis", "victory-gta6"):
            recipe = recipe_store.load(pid)
            check(f"recipe {pid} has a shader warm-up", recipe.shader_prep.is_configured, recipe.shader_prep.exe)
        check("recipe shader warm-up keeps its arguments",
              "warm" in recipe_store.load("victory-nvidia").shader_prep.args)
        recipe = Recipe.from_json({"id": "p", "presets": [{"name": "A", "env": {"K": "V"}, "args": "--x"}]})
        check("recipe presets parse", recipe.presets and recipe.presets[0].env.get("K") == "V")
        check("recipe preset round trip", Recipe.from_json(recipe.to_json()).presets[0].args == "--x")

    guard("1.1 recipes", v11_recipes)

    def v11_runners():
        from . import runners
        entries = runners.all_entries()
        check("runner catalogue reads the shipped list", any(e.id == "vice-tay" for e in entries),
              [e.id for e in entries])
        recipe = runners.recipe("vice-tay")
        check("a runner carries its recipe", recipe is not None and recipe.repo == "TaynanGT/Vice-Tay")
        check("runner ids that escape the folder are refused", not runners.SAFE_ID.match("../evil"))
        darner = runners.recipe("darner")
        check("Darner follows its GitHub releases, so it can update",
              darner is not None and darner.source.type == "release"
              and darner.source.asset == "darner.exe",
              f"{getattr(darner, 'source', None).type if darner else 'none'}")

        from . import toolchain
        check("a compiler without libgcc is not used for Rust",
              not toolchain.has_gcc_runtime(sys.executable))

        from . import proxy
        check("an HTTP proxy is accepted",
              proxy.is_valid("http://127.0.0.1:8080") and proxy.is_valid("127.0.0.1:3128"))
        check("a proxy that is not an HTTP proxy is refused",
              not proxy.is_valid("https://proxy.example:8443")
              and not proxy.is_valid("socks5://127.0.0.1:1080")
              and not proxy.is_valid("ftp://127.0.0.1:21"))

        # The environment is what urllib and every install tool read, so check it is set and undone.
        proxy.apply(Settings(proxy_enabled=True, proxy_url="http://127.0.0.1:8080"))
        check("the proxy reaches urllib and the install tools",
              os.environ.get("HTTPS_PROXY") == "http://127.0.0.1:8080",
              os.environ.get("HTTPS_PROXY") or "unset")
        proxy.apply(Settings(proxy_enabled=False))
        check("turning the proxy off puts the launch environment back",
              os.environ.get("HTTPS_PROXY") == proxy._original.get("HTTPS_PROXY"),
              os.environ.get("HTTPS_PROXY") or "unset")

        # An index file with one entry on its own, as older and hand-made files can be.
        solo = tempfile.TemporaryDirectory()
        try:
            path = os.path.join(solo.name, "index.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump({"id": "solo", "name": "Solo", "repo": "a/b",
                           "recipe": {"source": {"type": "release", "asset": "*.zip"}}}, f)
            read = runners._read(path)
            check("a lone runner object is read",
                  len(read) == 1 and read[0].recipe.source.type == "release", str(len(read)))
        finally:
            solo.cleanup()

    guard("1.1 runners", v11_runners)

    def v11_prefs():
        from ..model import PortPrefs
        from . import prefs
        s = Settings(workspace_root=os.path.join(root, "prefs-ws"))
        p = PortPrefs.from_json({"args": "--x", "env": {"B": "2"},
                                 "presets": [{"name": "Fast", "env": {"A": "1", "B": "9"}, "args": "--fast"}]})
        p.active_preset = "Fast"
        prefs.save(s, "p1", p)
        loaded = prefs.load(s, "p1")
        preset = prefs.active_preset(Recipe(id="p1"), loaded)
        env = prefs.env_vars(loaded, preset)
        check("prefs survive a round trip", loaded.args == "--x" and loaded.env.get("B") == "2")
        check("a preset merges under the port's own values", env.get("A") == "1" and env.get("B") == "2", env)
        check("preset arguments are added", prefs.extra_args(loaded, preset) == "--fast --x")
        check("environment text parses", prefs.parse_env("# c\nA=1\n\nB = 2\nbad") == {"A": "1", "B": "2"})

    guard("1.1 prefs", v11_prefs)

    def v11_saves():
        from . import saves
        import zipfile
        s = Settings(workspace_root=os.path.join(root, "saves-ws"), output_folder=os.path.join(tmp, "out"))
        port = "s1"
        root_dir = saves.saves_root(s, port, Recipe(id=port))
        os.makedirs(root_dir, exist_ok=True)
        with open(os.path.join(root_dir, "slot.sav"), "w") as f:
            f.write("one")
        archive = saves.export_zip(s, port, "Port", Recipe(id=port))
        check("saves export writes a zip", archive.endswith(".zip") and os.path.isfile(archive))
        with open(os.path.join(root_dir, "slot.sav"), "w") as f:
            f.write("changed")
        count = saves.import_zip(s, port, "Port", archive, Recipe(id=port))
        with open(os.path.join(root_dir, "slot.sav")) as f:
            restored = f.read()
        check("saves import restores the files", count == 1 and restored == "one")
        backups = os.path.join(paths.exports_dir(s), "backups")
        check("saves import backs the old ones up first",
              os.path.isdir(backups) and any(n.endswith(".zip") for n in os.listdir(backups)))
        shared_settings = Settings(shared_saves=True, output_folder=s.output_folder,
                                   workspace_root=s.workspace_root)
        shared = saves.saves_root(shared_settings, port, Recipe(id=port))
        check("shared saves use one folder", shared == paths.shared_saves_dir(s))
        local = saves.local_saves_root(shared_settings, port, Recipe(id=port, saves="saves"))
        os.makedirs(shared, exist_ok=True)
        with open(os.path.join(shared, "slot.sav"), "w") as f:
            f.write("shared")
        saves.pull_shared(shared_settings, port, Recipe(id=port, saves="saves"))
        check("shared saves pull into the port's own folder, not onto itself",
              os.path.isfile(os.path.join(local, "slot.sav")))
        with open(os.path.join(local, "slot.sav"), "w") as f:
            f.write("local")
        os.utime(os.path.join(local, "slot.sav"), (time.time() + 20, time.time() + 20))
        saves.push_shared(shared_settings, port, Recipe(id=port, saves="saves"))
        with open(os.path.join(shared, "slot.sav")) as f:
            pushed = f.read()
        check("shared saves push back into the shared folder", pushed == "local", pushed)

        # Save current and Export saves use the port's own folder even when shared saving is on;
        # pointing them at output/shared-saves made both look blank (#296).
        local_recipe = Recipe(id=port, saves="saves")
        own = os.path.join(local, "own.sav")
        with open(own, "w") as f:
            f.write("own")
        exported = saves.export_zip(shared_settings, port, "Port", local_recipe)
        with zipfile.ZipFile(exported) as z:
            exported_names = z.namelist()
        check("export with shared saving on zips the port's own saves, not the blank shared folder",
              "own.sav" in exported_names, str(exported_names))
        from . import save_manager
        slot = save_manager.capture(shared_settings, port, local_recipe, "Own saves")
        library_slot = os.path.join(save_manager.root(shared_settings, port), slot.archive)
        with zipfile.ZipFile(library_slot) as z:
            kept_names = z.namelist()
        check("Save current keeps the port's own folder with shared saving on",
              "own.sav" in kept_names and slot.bytes > 0, f"{kept_names} {slot.bytes}")
        shutil.rmtree(save_manager.root(shared_settings, port), ignore_errors=True)

        # A port that keeps saves in %LOCALAPPDATA% (Darner and the VIctory line) stores them in
        # the port's own Proton prefix on Linux.
        pattern = r"%LOCALAPPDATA%\darner\data\7952987A"
        expected = os.path.join(paths.port_dir(s, port), "compatdata", "pfx", "drive_c", "users",
                                "steamuser", "AppData", "Local", "darner", "data", "7952987A")
        check("a LOCALAPPDATA save folder resolves inside the port's prefix",
              saves.saves_root(s, port, Recipe(id=port, saves=pattern)) == expected,
              saves.saves_root(s, port, Recipe(id=port, saves=pattern)))

        chosen = os.path.join(tmp, "my-saves")
        s.save_overrides = {port: chosen}
        check("a save folder the user chose wins over the recipe",
              saves.saves_root(s, port, Recipe(id=port, saves="game/Saves")) == chosen)
        s.save_overrides = {}

        # A pre-made archive wraps the files in "saves"; a profile folder must keep that level,
        # or the restore puts the saves beside the profile instead of inside it.
        profile = os.path.join(tmp, "profile-7952987A")
        os.makedirs(profile, exist_ok=True)
        premade = os.path.join(tmp, "premade.zip")
        with zipfile.ZipFile(premade, "w") as z:
            z.writestr("saves/0009/player.sav", "restored")
        s.save_overrides = {port: profile}
        saves.import_zip(s, port, "Port", premade, Recipe(id=port))
        s.save_overrides = {}
        check("a saves-only archive keeps its level in a profile folder",
              os.path.isfile(os.path.join(profile, "saves", "0009", "player.sav")))

    guard("1.1 saves", v11_saves)

    def v11_digest():
        import hashlib
        from .install_engine import ReleaseAsset, verify_asset
        path = os.path.join(tmp, "asset.zip")
        with open(path, "wb") as f:
            f.write(b"payload")
        digest = hashlib.sha256(open(path, "rb").read()).hexdigest()
        verify_asset(path, ReleaseAsset("a.zip", "u", 7, "v1", "sha256:" + digest), lambda _l: None)
        check("a matching digest is accepted", os.path.isfile(path))
        bad = os.path.join(tmp, "bad.zip")
        with open(bad, "wb") as f:
            f.write(b"tampered")
        raised = False
        try:
            verify_asset(bad, ReleaseAsset("b.zip", "u", 8, "v1", "sha256:" + "0" * 64), lambda _l: None)
        except RuntimeError:
            raised = True
        check("a wrong digest stops the install and deletes the file", raised and not os.path.exists(bad))

    guard("1.1 checksums", v11_digest)

    def v11_history():
        from . import history
        original = history._file
        history._file = lambda: os.path.join(tmp, "failures.json")
        try:
            history.record("h1", "Port", "Launch failed", "exit 1\nfirst")
            history.record("h1", "Port", "Launch failed", "exit 1\nsecond")
            check("a repeat of the same failure is recognised", history.earlier("h1", "exit 1\nthird") is not None)
            check("a different failure is not", history.earlier("h1", "exit 2") is None)
        finally:
            history._file = original

    guard("1.1 history", v11_history)

    def v22_download_updates():
        from ..model import SourceSpec
        from . import fs_util, update_checker

        port = os.path.join(tmp, "url-port")
        os.makedirs(os.path.join(port, "archive"))
        archive = os.path.join(port, "archive", "build.zip")
        with open(archive, "wb") as f:
            f.write(b"build one")
        digest = fs_util.sha256_file(archive)
        recipe = Recipe(id="url-port", repo="owner/repo",
                        source=SourceSpec(type="url", url="https://example.com/v1/build.zip", sha256=digest))
        state = PortState(phase="Ready", installed_ref="board:build.zip")
        effort = Effort(id="url-port", name="URL port")

        status = update_checker.check(effort, recipe, state, port)
        check("a downloaded port is current when its archive matches the recipe",
              status is not None and not status.available, status.version_line if status else "null")
        check("its update check names the download, not a commit",
              status is not None and status.latest_ref == "build.zip", status.latest_ref if status else "null")

        with open(archive, "wb") as f:
            f.write(b"build two")
        changed = update_checker.check(effort, recipe, state, port)
        check("a different download in the recipe is an update", changed is not None and changed.available)

        no_digest = Recipe(id="url-port", repo="owner/repo",
                           source=SourceSpec(type="url", url="https://example.com/v1/build.zip"))
        check("without a checksum no update is invented",
              update_checker.check(effort, no_digest, state, port) is None)

    guard("2.2 download updates", v22_download_updates)

    def v23_channel_updates():
        from ..model import SourceSpec
        from . import update_checker

        items = [
            {"tag_name": "v1.3.1-rc.3-test1", "prerelease": True,
             "assets": [{"name": "larp-v1.3.1-rc.3-test1-windows-nvidia-UPDATE.zip"}]},
            {"tag_name": "v1.3.1-linux-rc.2", "prerelease": True,
             "assets": [{"name": "larp-v1.3.1-linux-rc.2-linux-FULL.zip"}]},
            {"tag_name": "v1.3.1-rc.2", "prerelease": True,
             "assets": [{"name": "larp-v1.3.1-rc.2-windows-FULL.zip"}]},
            {"tag_name": "v1.3.0", "prerelease": False,
             "assets": [{"name": "larp-v1.3.0-linux-linux-FULL.zip"}]},
        ]
        hit = update_checker.channel_release(items, "*", "larp-*-linux-FULL.zip")
        check("a channel update takes the newest release that carries its package",
              hit is not None and hit["tag_name"] == "v1.3.1-linux-rc.2",
              hit["tag_name"] if hit else "none")

        original = update_checker.GitHubApi.get
        update_checker.GitHubApi.get = lambda url: json.dumps(items)
        try:
            recipe = Recipe(id="cnf", repo="larpcity/larp",
                            source=SourceSpec(type="release", tag="*",
                                              asset="larp-*-linux-FULL.zip"))
            state = PortState(phase="Ready", installed_ref="v1.3.1-linux-rc.2")
            status = update_checker.check(Effort(id="cnf", name="Larpcity"), recipe, state, tmp)
            check("an installed channel build is current, not behind the stable release",
                  status is not None and not status.available
                  and status.latest_ref == "v1.3.1-linux-rc.2",
                  status.version_line if status else "null")
        finally:
            update_checker.GitHubApi.get = original

    guard("2.3 channel updates", v23_channel_updates)

    def v22_deck():
        from . import steam_deck
        from ..model import Settings as S

        # The binary shortcut file must round-trip byte for byte before it may be rewritten.
        sample = {
            "0": ("dict", {"appid": ("int", 123), "AppName": ("str", "A real game"),
                           "Exe": ("str", '"/usr/bin/game"'), "AllowOverlay": ("int", 1)}),
            "1": ("dict", {"appid": ("int", 456), "AppName": ("str", "Another")}),
        }
        raw = steam_deck.serialize_shortcuts(sample)
        check("Steam's shortcut file round-trips byte for byte", steam_deck.parse_shortcuts(raw) == sample)
        check("and serializes back to the same bytes", steam_deck.serialize_shortcuts(
            steam_deck.parse_shortcuts(raw)) == raw)

        saved = (steam_deck._shortcuts_files, steam_deck._launcher, steam_deck.launcher_icon,
                 steam_deck.steam_running, steam_deck.applications_dir)
        file = os.path.join(tmp, "shortcuts.vdf")
        with open(file, "wb") as f:
            f.write(raw)
        claimed = []
        steam_deck._shortcuts_files = lambda: (claimed.append(True), [file])[1]
        steam_deck._launcher = lambda: "/usr/bin/vicelauncher"
        steam_deck.launcher_icon = lambda: ""
        steam_deck.applications_dir = lambda: os.path.join(tmp, "applications")
        try:
            # A running Steam rewrites its list on exit, so the file must be left alone then.
            steam_deck.steam_running = lambda: True
            before = open(file, "rb").read()
            running = steam_deck.register(S(), ["darner"], include_launcher=True)
            check("a running Steam is not written to", open(file, "rb").read() == before)
            check("and the message says to use Steam's picker", "Non-Steam" in running, running[:70])
            check("the picker entries are written anyway",
                  os.path.isfile(os.path.join(tmp, "applications", "vicelauncher-darner.desktop")))

            steam_deck.steam_running = lambda: False
            message = steam_deck.register(S(), ["darner"], include_launcher=True)
            with open(file, "rb") as f:
                after = steam_deck.parse_shortcuts(f.read())
            names = [v[1].get("AppName", ("str", ""))[1] for v in after.values() if v[0] == "dict"]
            check("register keeps the shortcuts that were already there",
                  "A real game" in names and "Another" in names, repr(names))
            check("register adds the launcher and the port", "ViceLauncher" in names and "Darner" in names,
                  repr(names))
            check("the port shortcut runs the launcher with --run",
                  any(v[1].get("LaunchOptions", ("str", ""))[1] == "--run darner"
                      for v in after.values() if v[0] == "dict"))
            check("register leaves a backup of the first file", os.path.isfile(file + ".vicelauncher.bak"))
            check("register says Steam must be restarted", "Restart Steam" in message, message[:60])

            steam_deck.unregister()
            with open(file, "rb") as f:
                final = steam_deck.parse_shortcuts(f.read())
            names = [v[1].get("AppName", ("str", ""))[1] for v in final.values() if v[0] == "dict"]
            check("unregister removes only the launcher's shortcuts", names == ["A real game", "Another"],
                  repr(names))
            check("and the picker entries", not os.path.exists(
                os.path.join(tmp, "applications", "io.github.luckyhead11.ViceLauncher.desktop")))
        finally:
            (steam_deck._shortcuts_files, steam_deck._launcher, steam_deck.launcher_icon,
             steam_deck.steam_running, steam_deck.applications_dir) = saved

        os.environ["SteamDeck"] = "1"
        try:
            check("SteamDeck=1 is detected as a Deck", steam_deck.is_deck())
        finally:
            os.environ.pop("SteamDeck", None)
        os.environ["XDG_CURRENT_DESKTOP"] = "gamescope"
        try:
            check("a gamescope session is Gaming Mode", steam_deck.in_gaming_mode())
        finally:
            os.environ.pop("XDG_CURRENT_DESKTOP", None)
        check("the Deck layout is off on desktop Linux", not S().deck_layout)

    guard("2.2 deck shortcuts", v22_deck)

    def v22_notes():
        from . import release_notes

        raw = json.dumps([
            {"tag_name": "v9.9.9", "name": "ViceLauncher 9.9.9", "published_at": "2026-12-01T00:00:00Z",
             "html_url": "https://example.invalid/v9", "body": "## ViceLauncher 9.9.9\n\nThe **big** one.\n\n"
                                                               "## Downloads\n\n| Build | File |\n"},
            {"tag_name": "v9.9.8", "name": "ViceLauncher 9.9.8", "draft": True, "body": "draft"},
            {"tag_name": "v9.9.7", "name": "ViceLauncher 9.9.7", "prerelease": True, "body": "beta"},
        ])
        notes = release_notes._parse(raw)
        check("release notes skip drafts and pre-releases", [n.tag for n in notes] == ["v9.9.9"],
              str([n.tag for n in notes]))
        note = notes[0]
        check("release notes lose markdown headings", "##" not in note.body_text, note.body_text[:60])
        check("release notes stop before the download table",
              "Downloads" not in note.body_text and "Build | File" not in note.body_text, note.body_text[:80])
        check("the first line becomes the summary", note.summary == "ViceLauncher 9.9.9", note.summary)
        check("a release remembers its page", note.url.startswith("https://example.invalid/"), note.url)

        html_note = release_notes.ReleaseNote(
            "v2.3.2", "ViceLauncher 2.3.2", None,
            '<p align="center"><img src="x"></p>\n'
            '<p align="center"><strong>ViceLauncher 2.3.2</strong> - notes</p>\n\n- **One** thing', "")
        check("What's New strips the HTML header",
              "<p" not in html_note.body_text and "ViceLauncher 2.3.2" in html_note.body_text,
              html_note.body_text[:80])
        check("What's New summary is text, not HTML",
              "<" not in html_note.summary and "ViceLauncher" in html_note.summary, html_note.summary)

        from . import update_checker
        picked = update_checker.parse_releases(json.dumps([
            {"tag_name": "v3", "name": "Three", "prerelease": True, "published_at": "2026-12-02T10:00:00Z"},
            {"tag_name": "v2", "name": "Two", "prerelease": False},
            {"tag_name": "draft", "draft": True},
        ]))
        check("a port's version list keeps pre-releases and drops drafts",
              [r["tag"] for r in picked] == ["v3", "v2"] and picked[0]["prerelease"] is True,
              str(picked))

        # The what's-new popup draws the release notes' markdown; parse it without a display.
        from . import markdown
        blocks = markdown.parse(
            "# Title\n\n- **bold** item\n  continued\n- second\n\n### Sub\n\n1. one\n2. two\n\n"
            "> quote\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n[link](https://x) and *it*")
        kinds = [b.kind for b in blocks]
        check("release notes parse into headings, lists, quotes, code and tables",
              kinds == ["h1", "bullet", "bullet", "h3", "number", "number", "quote", "code",
                        "table", "p"], str(kinds))
        check("a wrapped line joins the bullet above it",
              blocks[1].text == "**bold** item continued", blocks[1].text)
        table = next(b for b in blocks if b.kind == "table")
        check("a table keeps its rows together", len(table.text.split("\n")) == 2,
              table.text.replace("\n", "/"))
        check("markdown inline becomes Pango markup",
              markdown.inline("**b** `c` [l](u) *i*") == '<b>b</b> <tt>c</tt> <a href="u">l</a> <i>i</i>',
              markdown.inline("**b** `c` [l](u) *i*"))

    guard("2.2 release notes", v22_notes)

    def v22_shortcut():
        from ..model import PortState, Settings
        from . import desktop_shortcut, port_store

        base = os.path.join(tmp, "shortcut-port")
        os.makedirs(os.path.join(base, "game"), exist_ok=True)
        exe = os.path.join(base, "game", "darner.exe")
        open(exe, "wb").close()
        home = os.path.join(tmp, "shortcut-home")
        os.environ["XDG_DESKTOP_DIR"] = home
        try:
            s = Settings(game_folder="/tmp", workspace_root=os.path.join(tmp, "shortcut-ports"))
            port_store.save_state(s, "darner", PortState(phase="Ready", exe=exe))
            ok, path = desktop_shortcut.create(s, "darner", "VL Test")
            check("a desktop shortcut is written", ok and os.path.isfile(path), path)
            body = open(path, encoding="utf-8").read() if ok else ""
            check("it starts the port headless", '--run darner' in body, body[:80])
            check("it is executable", ok and os.access(path, os.X_OK))
            missing_ok, missing = desktop_shortcut.create(s, "vice-tay", "Nope")
            check("a port that is not installed gets no shortcut", not missing_ok and "not installed" in missing)
        finally:
            os.environ.pop("XDG_DESKTOP_DIR", None)

    guard("2.2 desktop shortcut", v22_shortcut)

    def v22_recipe_platform():
        from ..model import Recipe, RunSpec, SourceSpec
        from . import recipe_store

        win = SourceSpec(type="release", asset="*-windows-*.zip")
        lin = SourceSpec(type="release", asset="*-linux-*.zip")
        recipe = Recipe(id="x", repo="owner/name", source=win, run=RunSpec(exe="series-s.cmd"),
                        source_linux=lin, run_linux=RunSpec(exe="linux/run.sh", args="--setup \"{gameExe}\""))
        recipe_store._for_linux(recipe)
        check("a recipe's Linux package replaces the Windows one", recipe.source.asset == "*-linux-*.zip",
              recipe.source.asset)
        check("and its Linux command replaces the Windows one", recipe.run.exe == "linux/run.sh", recipe.run.exe)

        plain = Recipe(id="y", source=win, run=RunSpec(exe="series-s.cmd"))
        recipe_store._for_linux(plain)
        check("a Windows-only recipe is untouched on Linux", plain.source.asset == "*-windows-*.zip"
              and plain.run.exe == "series-s.cmd")

    guard("2.2 recipe platforms", v22_recipe_platform)

    def v22_buildwatch():
        from . import buildwatch, recipe_store

        fixture = ('{"projects":[{"name":"CNF","score":92,"vendor":"nvidia","status":"Playable",'
                   '"url":"https://fluxer.gg/4DO7J7CJ","metrics":{"fps":"16"}},'
                   '{"name":"Other","score":50,"vendor":"amd","url":"https://github.com/x/y","metrics":{}}]}')
        ports = buildwatch.parse(fixture)
        check("a Build Watch build with no repository is kept", len(ports) == 2
              and any(p.name == "CNF" and not p.repo for p in ports), str([(p.name, p.repo) for p in ports]))
        check("and the Larpcity recipe is found by the name Build Watch uses",
              recipe_store.ids_for_buildwatch("larpcity") == ["cnf"],
              str(recipe_store.ids_for_buildwatch("larpcity")))
        check("the name the tracker used before the rename is not listed twice",
              recipe_store.is_buildwatch_alias("CNF"), "CNF")

        multi = buildwatch.parse('{"projects":[{"name":"Hybrid","score":70,"vendor":["nvidia","amd"],'
                                 '"url":"","metrics":{}}]}')
        check("a build with a vendor list is read", len(multi) == 1
              and multi[0].gpu == ["AMD", "NVIDIA"], str(multi[0].gpu if multi else None))

        # The gold outline belongs to the furthest-along port that can actually be installed.
        lead = score.furthest_along([Effort(id="hosted", percent=99),
                                     Effort(id="linked", percent=80, repo="owner/linked"),
                                     Effort(id="behind", percent=70, repo="owner/behind")])
        check("the gold outline skips a port with no repository",
              lead is not None and lead.id == "linked", str(lead and lead.id))
        check("and nothing is marked when no port has a repository",
              score.furthest_along([Effort(id="hosted", percent=50)]) is None)
        gold_rig = Rig(gpu_vendor="AMD", vram_gb=16)
        linux_best = Effort(id="linux-best", percent=98, repo="rad:x", platform="linux", gpu=["AMD"])
        amd_next = Effort(id="amd-next", percent=80, repo="owner/amd", gpu=["AMD"])
        nv_best = Effort(id="nv-best", percent=95, repo="owner/nv", gpu=["NVIDIA"])
        check("the gold outline skips Linux-only ports on Windows",
              score.furthest_along([linux_best, amd_next], gold_rig, True).id == "amd-next")
        check("and takes the Linux-only lead on Linux",
              score.furthest_along([linux_best, amd_next], gold_rig, False).id == "linux-best")
        check("the gold outline skips a wrong-vendor port",
              score.furthest_along([nv_best, amd_next], gold_rig, True).id == "amd-next"
              and score.furthest_along([nv_best, amd_next],
                                       Rig(gpu_vendor="NVIDIA", vram_gb=12), True).id == "nv-best")

        # A switch that is on by default needs its off value, or unchecking it changes nothing.
        cnf = recipe_store.load("cnf")
        stuck = [f.key for f in cnf.flags
                 if f.kind == "Env" and f.default == "1" and not (f.off_value or "").strip()]
        check("every default-on CNF switch can be turned off", len(cnf.flags) > 50 and not stuck, str(stuck))

    guard("2.2 build watch", v22_buildwatch)

    def v22_save_manager():
        import tempfile
        import zipfile as _zip

        from ..model import Recipe, Settings
        from . import save_manager

        temp = tempfile.mkdtemp(prefix="vl-saves-")
        library = save_manager.root(Settings(), "test")
        try:
            settings = Settings(workspace_root=temp, output_folder=os.path.join(temp, "output"))
            recipe = Recipe(id="test", saves="game/Saves")
            folder = save_manager.save_folder(settings, "test", recipe)
            os.makedirs(os.path.join(folder, "profile"))
            with open(os.path.join(folder, "profile", "one.dat"), "w", encoding="utf-8") as f:
                f.write("one")

            kept = save_manager.capture(settings, "test", recipe, "First save", "a note")
            check("the save manager keeps the save folder as a named slot",
                  len(save_manager.slots(settings, "test")) == 1
                  and os.path.isfile(os.path.join(library, kept.archive)), kept.archive)

            premade = os.path.join(temp, "premade.zip")
            with _zip.ZipFile(premade, "w") as z:
                z.writestr("saves/profile/two.dat", "two")
            added = save_manager.import_source(settings, "test", premade, "Chapter 3 - Start")
            with _zip.ZipFile(os.path.join(library, added.archive)) as z:
                names = z.namelist()
            check("a pre-made archive's saves folder is dropped", names == ["profile/two.dat"], str(names))

            save_manager.rename(settings, "test", kept, "Renamed", "new note")
            check("a slot can be renamed",
                  any(s.name == "Renamed" and s.note == "new note"
                      for s in save_manager.slots(settings, "test")))

            save_manager.apply(settings, "test", recipe, added)
            check("restoring replaces the save folder",
                  os.path.isfile(os.path.join(folder, "profile", "two.dat"))
                  and not os.path.isfile(os.path.join(folder, "profile", "one.dat")), folder)

            save_manager.delete(settings, "test", kept)
            check("a deleted slot leaves the library", len(save_manager.slots(settings, "test")) == 1)

            bundled = save_manager.premades("no-such-port")
            check("pre-made saves ship with every port",
                  len(bundled) >= 11 and any(s.name == "100% Story" for s in bundled)
                  and any(s.name == "Modded Starter - Maxed Everything" for s in bundled),
                  str([s.name for s in bundled[:3]]))

            # Automatic save backups: the newest few kept, and one restores into the port.
            save_manager.backup(settings, "test", recipe, "before play", 2)
            save_manager.backup(settings, "test", recipe, "after play", 2)
            auto = save_manager.backup(settings, "test", recipe, "before play", 2)
            autos = save_manager.auto_backups(settings, "test")
            check("automatic save backups keep the newest few",
                  auto is not None and len(autos) == 2, str([a.reason for a in autos]))
            if autos:
                save_manager.apply_auto(settings, "test", recipe, autos[0])
                check("an automatic backup restores into the save folder",
                      os.path.isfile(os.path.join(folder, "profile", "two.dat")), folder)

            other = save_manager.import_source(settings, "test-other", premade, "Other port save",
                                               "kept as named")
            offered = save_manager.other_slots(settings, "test")
            entry = next((e for e in offered
                          if e.port_id == "test-other" and e.slot and e.slot.id == other.id), None)
            check("another port's saves are offered with their names",
                  entry is not None and entry.slot.name == "Other port save",
                  str([(e.port_name, e.slot.name if e.slot else "") for e in offered[:3]]))
            if entry is not None:
                copied = save_manager.add_from_other(settings, "test", entry)
                check("copying one keeps its name and note",
                      copied.name == "Other port save" and copied.note == "kept as named"
                      and any(s.id == copied.id for s in save_manager.slots(settings, "test")))
        finally:
            shutil.rmtree(temp, ignore_errors=True)
            shutil.rmtree(library, ignore_errors=True)
            shutil.rmtree(save_manager.root(Settings(), "test-other"), ignore_errors=True)

    def v22_playtime():
        from ..model import fmt_playtime

        check("playtime reads as hours and minutes",
              fmt_playtime(45) == "\u2013" and fmt_playtime(600) == "10 min"
              and fmt_playtime(3 * 3600 + 24 * 60) == "3.4 h"
              and fmt_playtime(12 * 3600) == "12 h",
              fmt_playtime(3 * 3600 + 24 * 60))

    guard("2.2 playtime", v22_playtime)

    guard("2.2 save manager", v22_save_manager)

    def gamepad_reader():
        from . import gamepad
        import struct as _struct

        event = _struct.pack("<IhBB", 0, 1, 0x81, 0)  # button A down, init flag set
        check("a joystick event decodes",
              gamepad.decode(event) == [(1, 0, 1)], str(gamepad.decode(event)))

        actions = []
        activity = []
        reader = gamepad.Reader(actions.append, paths=[], on_activity=lambda: activity.append(1))
        check("no joystick means no reader thread", reader.available() is False)

        reader._js_event(1, 0, 1)
        reader._js_event(1, 0, 1)   # still held: the joystick API sends no repeats
        reader._js_event(1, 0, 0)
        reader._js_event(1, 0, 1)
        check("a button press maps to an action", actions == ["a", "a"], str(actions))

        actions.clear()
        activity.clear()
        reader._js_event(1, 11, 1)  # no mapping at all, but it is pad activity
        check("an unmapped pad button still brings the hints back",
              bool(activity) and not actions, f"activity={activity} actions={actions}")

        actions.clear()
        activity.clear()
        reader._js_event(2, 4, 30000)  # right stick down
        check("the right stick scrolls on the joystick API",
              actions == ["scroll-down"] and bool(activity), str(actions))

        actions.clear()
        reader._js_event(2, 1, -30000)
        reader._js_event(2, 1, -31000)  # same direction while held, no second press
        reader._js_event(2, 1, 0)
        check("the stick maps to one direction press", actions == ["up"], str(actions))

        actions.clear()
        reader._ev_key(0x130, 1)
        reader._ev_axis(0, 30000)
        check("an evdev pad's A and stick map the same way", actions == ["a", "right"], str(actions))

        # #266: a stick release must clear the direction whatever sign the rest value has.
        actions.clear()
        reader._js_event(2, 1, 30000)
        reader._js_event(2, 1, 0)
        check("a js stick release clears the held direction", reader._last_direction == "", reader._last_direction)
        reader._ev_axis(1, 30000)
        reader._ev_axis(1, 0)
        check("an evdev stick release clears the held direction", reader._last_direction == "", reader._last_direction)
        actions.clear()
        reader._ev_axis(1, -30000)
        reader._ev_axis(1, 120)  # slight positive snapback on release
        check("a stick release with an offset still clears the held direction",
              reader._last_direction == "" and actions == ["up"], f"{reader._last_direction} {actions}")
        # #? deadband gap: below press but above release must clear, not repeat forever.
        actions.clear()
        reader._ev_axis(1, -24000)
        reader._ev_axis(1, -12000)
        check("an evdev stick in the release/press gap clears the held direction",
              reader._last_direction == "", f"{reader._last_direction} {actions}")
        reader._axis(1, -24000)
        reader._axis(1, -12000)
        check("a js stick in the release/press gap clears the held direction",
              reader._last_direction == "", f"{reader._last_direction} {actions}")
        reader._ev_axis(1, 0)
        actions.clear()
        reader._ev_axis(0x11, -1)  # hat axis: d-pad up is -1, 0, 1
        reader._ev_axis(0x11, 0)
        check("an evdev d-pad hat press and release emits one up and clears",
              actions == ["up"] and reader._last_direction == "", f"{actions} {reader._last_direction}")
        check("Sunshine/libvirtualhid devices are not taken for a controller",
              gamepad.ignored_device("Sunshine (libvirtualhid) X-Box Series Controller")
              and gamepad.ignored_device("libvirtualhid Mouse (Absolute)")
              and gamepad.ignored_device("", "libvirtualhid/uhid/0005:0000:0000.0001")
              and not gamepad.ignored_device("Microsoft X-Box 360 pad", "usb-0000:00:14.0-3/input0")
              and not gamepad.ignored_device("DualSense Wireless Controller"))

        try:
            from ..ui import padnav
        except ImportError:  # Windows has no GTK; the Linux self-test covers it
            padnav = None
        if padnav is not None:
            check("pad navigation ignores a missing window", padnav.navigate(None, "up") is False)

            class Main:
                def __init__(self):
                    self.back = False

                def pad_back(self):
                    self.back = True
                    return True

                def close(self):
                    raise AssertionError("B must not close the main window")

            main = Main()
            check("B on the main window goes back instead of closing it",
                  padnav.navigate(main, "b") and main.back)

            class Dialog:
                def __init__(self):
                    self.closed = False

                def close(self):
                    self.closed = True

            dialog = Dialog()
            check("B still closes a dialog", padnav.navigate(dialog, "b") and dialog.closed)

        from . import play_cache
        play_cache.save({"title": "Cached port", "fit": "88 / 100"})
        check("the front screen survives a cold start",
              (play_cache.load() or {}).get("title") == "Cached port")

    guard("gamepad", gamepad_reader)

    def git_update_reset():
        from . import install_engine, toolchain
        saved_git, saved_run = toolchain.ensure_git, install_engine.run
        calls = []
        ws = os.path.join(root, "git-reset-ws")
        settings = Settings(workspace_root=ws)
        engine = install_engine.InstallEngine(settings, Effort(id="demo", name="Demo"),
                                               Recipe(repo="o/r", branch="main"))
        app = paths.app_dir(settings, "demo")
        os.makedirs(os.path.join(app, ".git"), exist_ok=True)
        with open(os.path.join(app, ".git", "HEAD"), "w") as f:
            f.write("ref: refs/heads/main\n")
        try:
            toolchain.ensure_git = lambda log, cancel=None: "git"

            def fake_run(argv, cwd, env, log, cancel):
                calls.append(list(argv))
                return 0

            install_engine.run = fake_run
            engine._install_git(lambda *a: None, lambda *a: None, None)
            check("a git update resets a dirty checkout before pulling",
                  bool(calls) and calls[0][1:4] == ["reset", "--hard", "-q"]
                  and calls[-1][1:] == ["pull", "--ff-only"], str(calls))
        finally:
            toolchain.ensure_git, install_engine.run = saved_git, saved_run

    guard("git update", git_update_reset)

    def build_limits():
        from . import proton, system_info

        check("cargo jobs are capped on a 16 GB, 4-core PC", system_info.cargo_jobs(16, 4) == 2,
              str(system_info.cargo_jobs(16, 4)))
        check("and on an 8 GB PC", system_info.cargo_jobs(8, 8) == 1,
              str(system_info.cargo_jobs(8, 8)))
        check("a big PC still uses its cores", system_info.cargo_jobs(32, 8) == 4,
              str(system_info.cargo_jobs(32, 8)))

        folder = os.path.join(tmp, "fake-proton-bin")
        os.makedirs(folder, exist_ok=True)
        wine = os.path.join(folder, "wine")
        server = os.path.join(folder, "wineserver")
        for path in (wine, server):
            with open(path, "w", encoding="utf-8") as f:
                f.write("")

        class Fake:
            pass

        fake = Fake()
        fake.wine, fake.wineserver = wine, server
        path = proton.native_tool_path([fake], "/usr/bin")
        check("a native port gets Proton's wine when the host has none",
              path.split(os.pathsep)[0] == folder, path)

    guard("build limits", build_limits)

    def build_path():
        from . import launcher

        home = os.path.expanduser("~")
        saved = os.environ.get("PATH", "")
        try:
            # A desktop launch often has no ~/.local/bin; the build must still see widl, which
            # the launcher links there (#110).
            os.environ["PATH"] = "/usr/bin:/bin"
            path = launcher.tool_path()
            check("the build PATH includes ~/.local/bin even when the session does not",
                  os.path.join(home, ".local", "bin") in path.split(os.pathsep), path[:140])
        finally:
            os.environ["PATH"] = saved

    guard("build path", build_path)

    def mods_view_dialogs():
        from ..ui import mods_view, widgets
        check("Mods view uses the shared confirm dialog for its prompts",
              getattr(mods_view, "confirm", None) is widgets.confirm)

    guard("mods view dialogs", mods_view_dialogs)

    # A failed update must leave a working install playable: its downloads and checksums fail
    # before anything on disk changes, so Play cannot disappear with the old build still there.
    check("a tracker's private build is named as one",
          looks_private("kelvaroq (private)") and not looks_private("VODKA"), "kelvaroq (private)")
    stub = os.path.join(tmp, "failinstall-stub.exe")
    with open(stub, "w", encoding="utf-8") as f:
        f.write("stub")
    worked = PortState(phase="Ready", exe=stub, installed_at="2026-12-13T00:00:00Z")
    worked.fail_install("checksum mismatch", "Ready")
    check("a failed update keeps the working build playable",
          worked.is_ready and worked.can_launch and worked.last_error == "checksum mismatch", worked.phase)
    missing = PortState(phase="Ready", exe=stub + ".gone")
    missing.fail_install("checksum mismatch", "Ready")
    check("a failure with no build behind it is a failed install", missing.phase == "Failed", missing.phase)
    fresh = PortState(phase="NotInstalled")
    fresh.fail_install("no game folder", "NotInstalled")
    check("a failed first install stays failed", fresh.phase == "Failed", fresh.phase)

    def activity_and_progress():
        from . import activity, fs_util
        a = activity.start("selftest install", "Preparing")
        b = activity.start("selftest mod install", "Finding release")
        activity.update(a, "A quarter", 25.0)
        activity.update(b, "B working", None)
        snap = activity.snapshot(keep_finished_seconds=60)
        check("activity lists two concurrent tasks with their detail",
              any(t.id == a and t.state == activity.RUNNING and t.percent == 25.0
                  and t.detail == "A quarter" for t in snap)
              and any(t.id == b and t.state == activity.RUNNING and t.percent is None
                      and t.detail == "B working" for t in snap))
        activity.complete(a, "A done")
        activity.fail(b, "B failed")
        snap = activity.snapshot(keep_finished_seconds=60)
        check("activity keeps done and failed tasks",
              any(t.id == a and t.state == activity.DONE and t.percent == 100.0 for t in snap)
              and any(t.id == b and t.state == activity.FAILED and t.detail == "B failed" for t in snap))
        check("one task shows its title and current step; multiple tasks count running",
              activity.show_overall(1) and activity.show_overall(2)
              and activity.summary(1, "Installing larp-more-better") == "INSTALLING LARP-MORE-BETTER"
              and activity.summary(1) == "1 TASK RUNNING"
              and activity.summary(3) == "3 TASKS RUNNING"
              and activity.progress(activity.Task(1, "t", "Unpacking files…", 42.0, activity.RUNNING, 0.0, None))
                  == "Unpacking files… · 42%"
              and activity.progress(activity.Task(2, "t", "Reading mod list…", None, activity.RUNNING, 0.0, None))
                  == "Reading mod list… · Working…")
        tree = os.path.join(tmp, "delete-progress")
        os.makedirs(os.path.join(tree, "sub"))
        for i in range(5):
            with open(os.path.join(tree, "sub", "f%d.txt" % i), "w", encoding="utf-8") as f:
                f.write("x")
        seen = []
        fs_util.delete_tree(tree, progress=lambda done, total: seen.append((done, total)))
        check("delete_tree with progress counts every entry and removes the tree",
              not os.path.exists(tree) and seen and seen[0][0] == 0 and seen[-1][0] == seen[-1][1] == 6,
              str(seen[:2] + seen[-2:]))

    guard("activity and progress", activity_and_progress)

    shutil.rmtree(root, ignore_errors=True)
    shutil.rmtree(tmp, ignore_errors=True)

    lines.append("")
    lines.append("ALL PASS" if failures == 0 else f"{failures} FAILED")
    os.makedirs(paths.local_root(), exist_ok=True)
    with open(paths.selftest_log(), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    sys.stdout.write("\n".join(lines) + "\n")
    return failures
