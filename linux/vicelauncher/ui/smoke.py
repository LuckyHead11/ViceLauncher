"""Startup smoke test (VICELAUNCHER_SMOKE_SECONDS=N): builds every window once, checks the CSS, quits.

Exit status is non-zero when the theme CSS had parse errors or a window failed to build.
"""

from __future__ import annotations

import sys
import traceback

from gi.repository import GLib

from . import theme


def snapshot(win, path: str) -> None:
    """Renders a window to PNG (works on Wayland, where external screenshot tools need a portal)."""
    from gi.repository import Gtk
    w, h = win.get_width(), win.get_height()
    if w <= 0 or h <= 0:
        return
    paintable = Gtk.WidgetPaintable.new(win)
    snap = Gtk.Snapshot()
    paintable.snapshot(snap, w, h)
    node = snap.to_node()
    if node is None:
        return
    tex = win.get_native().get_renderer().render_texture(node, None)
    tex.save_to_png(path)


def run_smoke(app, main, seconds: int) -> None:
    import os
    problems = []
    shots = os.environ.get("VICELAUNCHER_SMOKE_SNAPSHOTS")

    def step(name, fn):
        try:
            fn()
            print(f"smoke: {name} ok", flush=True)
        except Exception:  # noqa: BLE001
            problems.append(name)
            print(f"smoke: {name} FAILED\n{traceback.format_exc()}", flush=True)

    def windows():
        from ..model import Rig
        from ..services import app_updater
        from .app_update_window import AppUpdateWindow
        from .console_window import ConsoleWindow
        from .error_report_window import ErrorReportWindow
        from .settings_window import SettingsWindow

        def rail_rows():
            # Build a row even when the tracker has nothing cached, so the rail's own widgets
            # (chips, trend, install bar) are exercised on a fresh machine.
            from ..model import Effort, PortState
            from .port_row import PortRow
            row = PortRow(Effort(id="smoke", name="Smoke", gpu=["NVIDIA"]), PortState(), True)
            row.set_install_progress(True, 0.5, "smoke")
            row.set_install_progress(False, 0.0)
            row.refresh()
        step("port row", rail_rows)

        def save_manager():
            from ..model import Effort, Recipe
            from .save_manager_window import SaveManagerWindow

            w = SaveManagerWindow(main, main.settings,
                                  Effort(id="smoke", name="Smoke", repo="owner/smoke"),
                                  Recipe(id="smoke"))
            w.present()
            if shots:
                GLib.timeout_add(900, lambda: (snapshot(w, os.path.join(shots, "save-manager.png")), False)[1])
            GLib.timeout_add(1200, lambda: (w.close(), False)[1])
        step("save manager window", save_manager)

        def runner_window():
            from .runner_window import RunnerWindow

            w = RunnerWindow(main, [], None, lambda: None)
            w.present()
            GLib.timeout_add(900, lambda: (w.close(), False)[1])
        step("runner window", runner_window)

        def console():
            c = ConsoleWindow(app, "Smoke", 8, 32, lambda: None)
            c.present()
            for i in range(50):
                c.append(f"\x1b[32mline {i}\x1b[0m")
            c._tick()
            if shots:
                GLib.timeout_add(1000, lambda: (snapshot(c, os.path.join(shots, "console.png")), False)[1])
            GLib.timeout_add(1200, lambda: (c.close_without_prompt(), False)[1])
        step("console window", console)

        def runtime_window():
            from .runtime_window import RuntimeWindow

            w = RuntimeWindow(main, main.settings, main.protons)
            w.present()
            if shots:
                GLib.timeout_add(900, lambda: (snapshot(w, os.path.join(shots, "runtime-packs.png")), False)[1])
            GLib.timeout_add(1200, lambda: (w.close(), False)[1])
        step("runtime packs window", runtime_window)

        def settings():
            s = SettingsWindow(main, main.settings, Rig(), None, lambda f: None, lambda f: None, main.protons)
            s.present()
            if shots:
                GLib.timeout_add(1000, lambda: (snapshot(s, os.path.join(shots, "settings.png")), False)[1])
            GLib.timeout_add(1200, lambda: (s.close(), False)[1])
        step("settings window", settings)

        def error():
            e = ErrorReportWindow(main, "t", "body", "subtitle")
            e.present()
            GLib.timeout_add(1000, lambda: (e.close(), False)[1])
        step("error report window", error)

        def update():
            rel = app_updater.AppRelease("v9.9.9", "Smoke", "notes", "", "", 0, None, "https://example.invalid")
            u = AppUpdateWindow(main, rel)
            u.present()
            GLib.timeout_add(1000, lambda: (u.close(), False)[1])
        step("app update window", update)

        def themes():
            theme.install(False)
            theme.install(True)
        step("theme switch", themes)

        def detail():
            if main.rows:
                main.port_list.select_row(main.rows[-1].row)
                main._sort_clicked("speed")
                main._sort_clicked("speed")
                main._toggle_log()
        step("detail pane", detail)

        def play_tile():
            if not main.rows:
                return
            main.stack.set_visible_child_name("play")
            main._open_in_ports(main.rows[0])
            if main.stack.get_visible_child_name() != "ports":
                raise AssertionError("the ports page was not shown")
            if main.port_list.get_selected_row() is not main.rows[0].row:
                raise AssertionError("the port was not selected")
        step("play tile opens the port", play_tile)

        def tabs():
            if not hasattr(main, "stack"):
                return
            main.stack.set_visible_child_name("ports")

            def shot_ports():
                if shots:
                    snapshot(main, os.path.join(shots, "main-ports.png"))
                return False
            GLib.timeout_add(700, shot_ports)
            GLib.timeout_add(900, lambda: (main.stack.set_visible_child_name("settings"), False)[1])
            if shots:
                GLib.timeout_add(1800, lambda: (snapshot(main, os.path.join(shots, "main-settings.png")), False)[1])
            GLib.timeout_add(2100, lambda: (main.stack.set_visible_child_name("play"), False)[1])
            if shots:
                GLib.timeout_add(2800, lambda: (snapshot(main, os.path.join(shots, "main-play.png")), False)[1])
        step("tabs", tabs)
        return False

    if shots:
        GLib.timeout_add(max(700, seconds * 1000 // 3 - 300),
                         lambda: (snapshot(main, os.path.join(shots, "main.png")), False)[1])
    GLib.timeout_add(max(800, seconds * 1000 // 3), windows)
    if shots:
        GLib.timeout_add(max(1500, seconds * 1000 - 1500),
                         lambda: (snapshot(main, os.path.join(shots, "main-light-detail.png")), False)[1])

    launch_id = os.environ.get("VICELAUNCHER_SMOKE_LAUNCH")
    if launch_id:
        def do_launch():
            row = next((r for r in main.rows if r.effort.id == launch_id), None)
            if row is None:
                problems.append("launch: port not listed")
                return False
            main.port_list.select_row(row.row)
            main._primary_clicked()
            print(f"smoke: launching {launch_id} running={main.running}", flush=True)
            return False
        GLib.timeout_add(max(2500, seconds * 1000 // 3 + 1500), do_launch)
        if shots:
            def shot_console():
                if main.console is not None:
                    snapshot(main.console, os.path.join(shots, "launch-console.png"))
                return False
            GLib.timeout_add(max(3000, seconds * 1000 - 2500), shot_console)

    def finish():
        if launch_id:
            print(f"smoke: after launch running={main.running} phase={main.state.phase} "
                  f"status={main.status_text.get_text()!r}", flush=True)
            print("smoke: log tail:\n  " + "\n  ".join(main.log[-12:]), flush=True)
        if theme.errors:
            problems.append("css: " + "; ".join(theme.errors))
        print("smoke: rows=%d protons=%s rig=%s" % (len(main.rows), len(main.protons or []), main.rig.summary),
              flush=True)
        print("smoke: " + ("OK" if not problems else "PROBLEMS " + ", ".join(problems)), flush=True)
        if problems:
            sys.stderr.write("smoke failed\n")
        main.close()
        app.quit()
        if problems:
            sys.exit(3)
        return False

    GLib.timeout_add_seconds(seconds, finish)
