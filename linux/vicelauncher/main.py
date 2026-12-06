"""Command line entry: --selftest and --purge run headless; anything else starts the GTK app."""

from __future__ import annotations

import os
import sys


def main(argv=None) -> int:
    argv = list(sys.argv if argv is None else argv)
    flags = {a.lower() for a in argv[1:]}

    from .services import paths
    paths.migrate_local()

    # Headless commands: list, install, update, run. No GTK, no prompts.
    from .services import cli
    if cli.wants(argv[1:]):
        return cli.run(argv[1:])

    if "--selftest" in flags:
        from .services import selftest
        return min(255, selftest.run())

    # The uninstaller asks the app to remove its own settings, logs and port workspaces.
    if "--purge" in flags:
        from .services import purge
        return purge.purge()

    if "--list-protons" in flags:
        from .services import proton
        found = proton.discover_protons()
        for line in proton.describe(found) or ["no Proton found"]:
            print(line)
        return 0

    if "--version" in flags:
        from . import VERSION
        print(f"ViceLauncher {VERSION} (Linux)")
        return 0

    if "--help" in flags or "-h" in flags:
        print("usage: vicelauncher [--selftest | --purge | --list-protons | --version]")
        return 0

    # GTK 4.22's Vulkan renderer cannot recreate its swapchain on the NVIDIA 595 driver
    # (VK_ERROR_OUT_OF_DATE_KHR), which leaves the port pane blank. OpenGL works; only set it when
    # the user has not chosen a renderer, and only on NVIDIA.
    if (sys.platform.startswith("linux") and not os.environ.get("GDK_RENDERER")
            and (os.path.exists("/proc/driver/nvidia/version") or os.path.exists("/sys/module/nvidia"))):
        os.environ["GDK_RENDERER"] = "gl"
        os.environ.setdefault("GSK_RENDERER", "gl")

    try:
        import gi
        gi.require_version("Gtk", "4.0")
        gi.require_version("Gdk", "4.0")
        from gi.repository import Gtk
    except (ImportError, ValueError) as ex:
        sys.stderr.write(f"ViceLauncher needs GTK 4.10+ and PyGObject: {ex}\n"
                         "Fedora: sudo dnf install python3-gobject gtk4 · Debian/Ubuntu: sudo apt install "
                         "python3-gi gir1.2-gtk-4.0 · Arch: sudo pacman -S python-gobject gtk4\n")
        return 1

    if (Gtk.get_major_version(), Gtk.get_minor_version()) < (4, 10):
        sys.stderr.write(
            f"ViceLauncher needs GTK 4.10 or newer (found {Gtk.get_major_version()}.{Gtk.get_minor_version()}.{Gtk.get_micro_version()}).\n"
        )
        return 1

    from .ui.app import run_app
    # GApplication parses its own argv: pass none of ours, so a second instance just raises the first.
    return run_app([argv[0]])


if __name__ == "__main__":
    sys.exit(main())
