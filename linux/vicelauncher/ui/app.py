"""The Gtk.Application: one instance per user, Notice → FirstRun → MainWindow on first start."""

from __future__ import annotations

import datetime as _dt
import os
import sys
import traceback

from gi.repository import Gio, GLib, Gtk

from .. import APP_ID, VERSION
from ..model import christmas_active
from ..services import app_icon, board, debug_log, gamepad, paths, port_store, proxy
from . import padnav, theme


def _log_crash(text: str) -> None:
    debug_log.write("error", text)
    try:
        paths.ensure_local()
        path = os.path.join(paths.local_root(), "crash.log")
        if os.path.exists(path) and os.path.getsize(path) > 1_000_000:
            os.replace(path, path + ".old")
        with open(path, "a", encoding="utf-8") as f:
            f.write(f"{_dt.datetime.now()} {text}\n")
    except OSError:
        pass


class ViceLauncherApp(Gtk.Application):
    def __init__(self) -> None:
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.DEFAULT_FLAGS)
        GLib.set_application_name("ViceLauncher")
        GLib.set_prgname(APP_ID)
        self.main_window = None
        self._starting = False
        self._boot_pad = None

    def _boot_pad_event(self, action: str) -> bool:
        GLib.idle_add(self._boot_pad_action, action)
        return False

    def _boot_pad_action(self, action: str) -> bool:
        window = self.get_active_window()
        if window is None:
            return False
        if action == "back":
            action = "b"
        window.add_css_class("pad-mode")
        padnav.navigate(window, action)
        return False

    def _boot_pad_activity(self) -> None:
        GLib.idle_add(self._boot_pad_show)

    def _boot_pad_show(self) -> bool:
        window = self.get_active_window()
        if window is not None:
            window.add_css_class("pad-mode")
        return False

    def do_startup(self) -> None:
        Gtk.Application.do_startup(self)
        settings = port_store.load_settings()
        proxy.apply(settings)
        theme.install_name(settings.theme)
        app_icon.sync_app_icon(christmas_active(settings))

    def do_activate(self) -> None:
        # A second launch lands here in the first instance: raise the window instead of opening another.
        if self.main_window is not None:
            self.main_window.present()
            return
        if self._starting:
            return
        self._starting = True
        self.hold()   # nothing is on screen between the notice and the main window
        settings = port_store.load_settings()
        proxy.apply(settings)
        debug_log.start(settings, sys.argv)
        smoke = os.environ.get("VICELAUNCHER_SMOKE_SECONDS")

        # The notice, first-run and consent windows are shown before the main window exists, so
        # they need their own reader; it is stopped when the main window takes over.
        self._boot_pad = gamepad.Reader(self._boot_pad_event, on_activity=self._boot_pad_activity)
        self._boot_pad.start()

        def show_main():
            if self._boot_pad is not None:
                self._boot_pad.stop()
                self._boot_pad = None
            from .main_window import MainWindow
            self.main_window = MainWindow(self)
            # Startup notices can be modal (the AppImage note). Present them only after the main
            # window is mapped: a modal child opened before its parent on Wayland can sit behind
            # it and leave the titlebar's close and minimize buttons unresponsive.
            notices_done = {"shown": False}

            def notices_after_map(*_args):
                if notices_done["shown"]:
                    return False
                notices_done["shown"] = True

                def show_notices():
                    if self.main_window is not None:
                        self.main_window.show_startup_notices()
                    return False

                # Let the compositor commit the main window first, so a modal notice has a parent to
                # attach to and stays above it.
                GLib.timeout_add(250, show_notices)
                return False

            self.main_window.connect("map", notices_after_map)
            self.main_window.present()
            self.release()
            if smoke:
                from .smoke import run_smoke
                run_smoke(self, self.main_window, int(smoke))

        def ask_then_main():
            # Last in the start sequence: the one question about sharing anonymous counts. It is
            # asked once per version while nobody has answered, and a no is final.
            s = port_store.load_settings()
            if smoke:
                if s.share_data is True:
                    board.start(s)
                show_main()
                return
            if s.share_data is None and (s.share_asked_version or "") != VERSION:
                from .consent_dialog import ConsentDialog
                ConsentDialog(self, s, on_done=show_main).present()
                return
            if s.share_data is True:
                board.start(s)
            show_main()

        def after_notice():
            s = port_store.load_settings()
            if not s.seen_hardlink_notice:
                s.seen_hardlink_notice = True
                port_store.save_settings(s)
            if not (s.game_folder or "").strip():
                from .first_run_window import FirstRunWindow
                win = FirstRunWindow(self, s, lambda _finished: ask_then_main())
                win.present()
                if smoke:
                    shots = os.environ.get("VICELAUNCHER_SMOKE_SNAPSHOTS")

                    def shoot_and_close():
                        if shots:
                            from .smoke import snapshot
                            win._show(1)
                            GLib.timeout_add(500, lambda: (snapshot(win, os.path.join(shots, "first-run.png")),
                                                           win.close(), False)[2])
                        else:
                            win.close()
                        return False
                    GLib.timeout_add(1500, shoot_and_close)
                return
            ask_then_main()

        if not settings.seen_hardlink_notice:
            from .notice_window import NoticeWindow
            notice = NoticeWindow(self, after_notice)
            notice.present()
            if smoke:
                def accept():
                    shots = os.environ.get("VICELAUNCHER_SMOKE_SNAPSHOTS")
                    if shots:
                        from .smoke import snapshot
                        snapshot(notice, os.path.join(shots, "notice.png"))
                    notice.force_accept()
                    return False
                GLib.timeout_add(800, accept)
        else:
            after_notice()

    def do_shutdown(self) -> None:
        debug_log.stop()
        Gtk.Application.do_shutdown(self)


def run_app(argv) -> int:
    def hook(kind, value, tb):
        text = "".join(traceback.format_exception(kind, value, tb))
        _log_crash(text)
        sys.__excepthook__(kind, value, tb)
    sys.excepthook = hook
    app = ViceLauncherApp()
    return app.run(argv)
