"""ToolsWindow: the per-port expert surface (presets, saves, shaders, files, output).

It is the GTK twin of the Windows Tools window: everything that is not the ordinary install/launch
lives here, so the card stays short.
"""

from __future__ import annotations

import os
from typing import Callable, List, Optional

from gi.repository import GLib, Gio, Gtk

from ..model import Effort, GameFolderScan, PortState, Recipe, Settings
from ..services import activity, gamecheck, paths, port_store, prefs, saves, shaders
from ..services.cancel import CancelToken
from .widgets import (background, box, button, confirm, copy_text, count_text, divider, field_label, fit_to_screen, inform, label, margins, open_uri, pick_folder, scrolled, style_window, text_view, ui)


def _section(title: str, sub: str = "") -> Gtk.Widget:
    host = margins(box(True, 0), top=16, bottom=8)
    host.append(label(title, "h2"))
    if sub:
        host.append(margins(label(sub, "meta", "small", wrap=True), top=2))
    return host


class ToolsWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, effort: Effort, recipe: Recipe,
                 state: PortState, scan: Optional[GameFolderScan], log: Callable[[str], None],
                 locked: bool) -> None:
        super().__init__(title=f"{effort.name} · tools")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 620, 760)

        self.settings = settings
        self.effort = effort
        self.recipe = recipe
        self.state = state
        self.scan = scan
        self.log = log
        self.locked = locked
        self.prefs = prefs.load(settings, effort.id)
        self.prep: Optional[shaders.ShaderPrep] = None

        outer = box(True)
        self.set_child(outer)
        content = margins(box(True, 0), 18, 24, 18, 24)
        sw = scrolled(content)
        sw.set_vexpand(True)
        outer.append(sw)

        content.append(label("TOOLS", "h-big"))
        content.append(margins(label(f"{effort.name} · {effort.repo}", "meta", "small"), top=2))
        if locked:
            content.append(margins(label("An install or a launch is running; the actions here wait for it.",
                                         "meta", wrap=True), top=8))

        self._build_shortcut(content)
        self._build_launch(content)
        self._build_saves(content)
        self._build_shaders(content)
        self._build_repository(content)
        self._build_files(content)
        self._build_output(content)

        content.append(margins(divider(), top=20, bottom=12))
        row = box(False, 8)
        row.set_halign(Gtk.Align.END)
        row.append(button("Close", "secondary", self.close))
        content.append(row)

    # ------------------------------------------------------------------------------- shortcut

    def _build_shortcut(self, content: Gtk.Box) -> None:
        content.append(_section("DESKTOP SHORTCUT", "Starts this port without opening the launcher; "
                                                   "the same flags and saves apply."))
        row = box(False, 8)
        self.shortcut_name = Gtk.Entry()
        self.shortcut_name.set_text("Play " + self.effort.name)
        self.shortcut_name.set_hexpand(True)
        row.append(self.shortcut_name)
        row.append(button("Create shortcut", "secondary", self._make_shortcut))
        content.append(row)
        self.shortcut_text = label("", "meta", "small", wrap=True)
        content.append(margins(self.shortcut_text, top=6))

    def _make_shortcut(self) -> None:
        from ..services import desktop_shortcut
        ok, message = desktop_shortcut.create(self.settings, self.effort.id,
                                              self.shortcut_name.get_text().strip())
        self.shortcut_text.set_text(("Saved to " if ok else "") + message)

    # ------------------------------------------------------------------------------- launch

    def _build_launch(self, content: Gtk.Box) -> None:
        content.append(_section("LAUNCH", "A preset sets environment variables and extra arguments. "
                                          "Values you type below win over the preset."))
        names = ["(no preset)"] + prefs.preset_names(self.recipe, self.prefs)
        row = box(False, 8)
        self.preset_model = Gtk.StringList.new(names)
        self.preset_drop = Gtk.DropDown(model=self.preset_model)
        self.preset_drop.set_hexpand(True)
        active = (self.prefs.active_preset or "").strip()
        self.preset_drop.set_selected(names.index(active) if active in names else 0)
        self.preset_drop.connect("notify::selected", self._preset_changed)
        row.append(self.preset_drop)
        content.append(row)

        save_row = box(False, 8)
        self.preset_name = Gtk.Entry()
        self.preset_name.set_placeholder_text("Save the current values as a preset called…")
        self.preset_name.set_hexpand(True)
        save_row.append(self.preset_name)
        save_row.append(button("Save preset", "secondary", self._save_preset))
        save_row.append(button("Delete preset", "ghost", self._delete_preset))
        content.append(margins(save_row, top=8))

        self.shared_check = Gtk.CheckButton(label="One save folder for every port")
        self.shared_check.set_active(bool(self.settings.shared_saves))
        self.shared_check.connect("toggled", self._shared_toggled)
        content.append(margins(self.shared_check, top=10))
        content.append(label("Off keeps each port's saves in its own folder. On, saves are copied in before "
                             "launch and back out after exit, under the output folder.", "meta", "small", wrap=True))

        content.append(margins(field_label("ENVIRONMENT"), top=12))
        self.env_view = text_view("notes", wrap=False, editable=True)
        self.env_view.set_monospace(True)
        self.env_view.get_buffer().set_text(prefs.format_env(self.prefs.env))
        env_scroll = scrolled(self.env_view)
        env_scroll.set_size_request(-1, 90)
        env_scroll.add_css_class("logframe")
        content.append(env_scroll)
        content.append(label("One KEY=value per line. These are handed to the port at launch.", "meta", "small"))

        content.append(margins(field_label("EXTRA ARGUMENTS"), top=10))
        self.args_entry = Gtk.Entry()
        self.args_entry.add_css_class("mono")
        self.args_entry.set_text(self.prefs.args or "")
        content.append(self.args_entry)

        content.append(margins(box(False, 8), top=10))
        row = box(False, 8)
        row.append(button("Save launch settings", "secondary", self._save_launch))
        content.append(row)

    def _preset_changed(self, drop, _p) -> None:
        index = drop.get_selected()
        if index <= 0:
            self.prefs.active_preset = ""
            return
        name = self.preset_model.get_string(index)
        self.prefs.active_preset = name
        preset = prefs.active_preset(self.recipe, self.prefs)
        if preset is not None:
            merged = dict(preset.env or {})
            merged.update(self.prefs.env or {})
            self.env_view.get_buffer().set_text(prefs.format_env(merged))
            self.args_entry.set_text(prefs.extra_args(self.prefs, preset))

    def _save_preset(self) -> None:
        name = (self.preset_name.get_text() or "").strip()
        if not name:
            inform(self, "Name the preset first.", "A preset needs a name you can pick again.")
            return
        from ..model import LaunchPreset
        preset = LaunchPreset(name=name, env=prefs.parse_env(self._env_text()),
                              args=(self.args_entry.get_text() or "").strip())
        self.prefs.presets = [p for p in self.prefs.presets if p.name.lower() != name.lower()] + [preset]
        self.prefs.active_preset = name
        self._persist()
        self.preset_model.append(name)
        self.status.set_text(f"Preset \u201c{name}\u201d saved.")

    def _delete_preset(self) -> None:
        index = self.preset_drop.get_selected()
        names = ["(no preset)"] + prefs.preset_names(self.recipe, self.prefs)
        if index <= 0 or index >= len(names):
            self.status.set_text("Pick a preset to delete first.")
            return
        name = names[index]
        self.prefs.presets = [p for p in self.prefs.presets if p.name.lower() != name.lower()]
        if (self.prefs.active_preset or "").lower() == name.lower():
            self.prefs.active_preset = ""
        self._persist()
        remaining = ["(no preset)"] + prefs.preset_names(self.recipe, self.prefs)
        self.preset_model = Gtk.StringList.new(remaining)
        self.preset_drop.set_model(self.preset_model)
        self.preset_drop.set_selected(0)
        self.status.set_text(f"Preset \u201c{name}\u201d removed.")

    def _env_text(self) -> str:
        buf = self.env_view.get_buffer()
        return buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)

    def _save_launch(self) -> None:
        self.prefs.env = prefs.parse_env(self._env_text())
        self.prefs.args = (self.args_entry.get_text() or "").strip()
        self._persist()
        self.status.set_text("Launch settings saved.")

    def _shared_toggled(self, widget: Gtk.CheckButton) -> None:
        self.settings.shared_saves = bool(widget.get_active())
        port_store.save_settings(self.settings)
        self.status.set_text("Shared save folder on." if self.settings.shared_saves
                             else "Each port keeps its own saves.")
        self.saves_text.set_text("Saves: " + saves.saves_root(self.settings, self.effort.id, self.recipe))

    # ------------------------------------------------------------------------------- saves

    def _build_saves(self, content: Gtk.Box) -> None:
        content.append(margins(divider(), top=16))
        content.append(_section("SAVES", "An export is a zip. An import backs the current saves up first."))
        self.saves_text = label("Saves: " + saves.saves_root(self.settings, self.effort.id, self.recipe),
                                "meta", "small", wrap=True)
        content.append(self.saves_text)
        row = margins(box(False, 8), top=8)
        row.append(button("Export saves", "secondary", self._export_saves))
        row.append(button("Import zip…", "ghost", self._import_zip))
        row.append(button("Import folder…", "ghost", self._import_folder))
        row.append(button("Open exports", "ghost", lambda: open_uri(self, paths.exports_dir(self.settings))))
        content.append(row)

    def _export_saves(self) -> None:
        task = activity.start("Exporting saves for " + self.effort.name, "Writing the save archive…")

        def log(line: str) -> None:
            activity.update(task, line)
            self.log(line)

        def work():
            return saves.export_zip(self.settings, self.effort.id, self.effort.name, self.recipe, log)

        def done(path):
            activity.complete(task, "Saves exported")
            self.status.set_text("Exported to " + path)

        def failed(ex):
            activity.fail(task, str(ex))
            self.status.set_text("Could not export: " + str(ex))

        background(work, done, failed)

    def _pick_file(self, on_pick: Callable[[str], None]) -> None:
        dlg = Gtk.FileDialog()
        dlg.set_title("Pick a save archive")
        f = Gtk.FileFilter()
        f.set_name("Save archives (*.zip)")
        f.add_pattern("*.zip")
        store = Gio.ListStore.new(Gtk.FileFilter)
        store.append(f)
        dlg.set_filters(store)
        dlg.open(self, None, lambda d, res: self._picked(d, res, on_pick))

    def _picked(self, dlg, result, on_pick: Callable[[str], None]) -> None:
        try:
            gfile = dlg.open_finish(result)
        except GLib.Error:
            return
        if gfile is not None and gfile.get_path():
            on_pick(gfile.get_path())

    def _import_zip(self) -> None:
        def run(path: str) -> None:
            task = activity.start("Importing saves into " + self.effort.name, "Restoring save files…")

            def log(line: str) -> None:
                activity.update(task, line)
                self.log(line)

            def work():
                return saves.import_zip(self.settings, self.effort.id, self.effort.name, path, self.recipe, log)

            def done(count):
                activity.complete(task, "Saves imported")
                self.status.set_text(f"Imported {count_text(count, 'save file')}.")

            def failed(ex):
                activity.fail(task, str(ex))
                self.status.set_text("Could not import: " + str(ex))

            background(work, done, failed)
        self._pick_file(run)

    def _import_folder(self) -> None:
        def run(folder: str) -> None:
            task = activity.start("Importing saves into " + self.effort.name, "Restoring save files…")

            def log(line: str) -> None:
                activity.update(task, line)
                self.log(line)

            def work():
                return saves.import_folder(self.settings, self.effort.id, self.effort.name, folder, self.recipe, log)

            def done(count):
                activity.complete(task, "Saves imported")
                self.status.set_text(f"Imported {count_text(count, 'save file')}.")

            def failed(ex):
                activity.fail(task, str(ex))
                self.status.set_text("Could not import: " + str(ex))

            background(work, done, failed)
        pick_folder(self, "Pick the folder holding the saves", None, run)

    # ------------------------------------------------------------------------------- shaders

    def _build_shaders(self, content: Gtk.Box) -> None:
        content.append(margins(divider(), top=16))
        content.append(_section("SHADERS", "Runs the port's warm-up once, so the first play does not spend its "
                                           "opening minutes compiling shaders."))
        exe, args, _label = prefs.shader_command(self.settings, self.effort.id, self.recipe)
        self.shader_exe = Gtk.Entry()
        self.shader_exe.add_css_class("mono")
        self.shader_exe.set_text(exe)
        self.shader_exe.set_placeholder_text("program to run, relative to the port folder")
        content.append(self.shader_exe)
        self.shader_args = margins(Gtk.Entry(), top=8)
        self.shader_args.set_text(args)
        self.shader_args.set_placeholder_text("arguments")
        content.append(self.shader_args)

        row = margins(box(False, 8), top=10)
        self.shader_button = button("Prepare shaders", "secondary", self._prepare)
        row.append(self.shader_button)
        self.pause_button = button("Pause", "ghost", self._pause)
        self.pause_button.set_visible(False)
        row.append(self.pause_button)
        self.stop_button = button("Stop", "ghost", self._stop)
        self.stop_button.set_visible(False)
        row.append(self.stop_button)
        row.append(button("Save command", "ghost", self._save_shader))
        content.append(row)
        self.shader_status = margins(label(self._shader_note(), "meta", "small", wrap=True), top=8)
        content.append(self.shader_status)

    def _shader_note(self) -> str:
        if not self.state.is_ready:
            return "Install the port first; the warm-up program sits inside its own folder."
        if not shaders.available(self.settings, self.effort.id, self.recipe):
            return ("No warm-up command is known for this port. If it documents one, often a --precache style "
                    "flag, put the program and its arguments here.")
        return "Runs the warm-up once, with Stop and Pause (it pauses itself under 1 GB of free memory)."

    def _save_shader(self) -> None:
        self.prefs.shader_exe = (self.shader_exe.get_text() or "").strip()
        self.prefs.shader_args = (self.shader_args.get_text() or "").strip()
        self._persist()
        self.shader_status.set_text(self._shader_note())
        self.status.set_text("Warm-up command saved.")

    def _prepare(self) -> None:
        if not self.state.is_ready or self.locked:
            return
        if not (self.shader_exe.get_text() or "").strip():
            inform(self, "No warm-up command", "Put the program and its arguments here first.")
            return
        self.prefs.shader_exe = (self.shader_exe.get_text() or "").strip()
        self.prefs.shader_args = (self.shader_args.get_text() or "").strip()
        self._persist()

        prep = shaders.ShaderPrep(self.settings, self.effort.id, self.recipe,
                                  lambda line: ui(self._line, line), lambda text: ui(self._shader_state, text))
        self.prep = prep
        task = activity.start("Preparing shaders for " + self.effort.name, "Warming shaders…")
        self._prep_task = task
        self._prep_status = ""
        self.shader_button.set_sensitive(False)
        self.pause_button.set_visible(True)
        self.stop_button.set_visible(True)
        try:
            prep.start()
        except Exception as ex:  # noqa: BLE001
            self.prep = None
            self._prep_task = None
            activity.fail(task, str(ex))
            self.shader_button.set_sensitive(True)
            self.pause_button.set_visible(False)
            self.stop_button.set_visible(False)
            inform(self, "Could not prepare shaders", str(ex))
            return
        GLib.timeout_add(500, self._watch, prep)

    def _watch(self, prep) -> bool:
        if self.prep is not prep:
            return False
        if not prep.finished:
            return True
        self.prep = None
        task = getattr(self, "_prep_task", None)
        if task is not None:
            self._prep_task = None
            status_text = getattr(self, "_prep_status", "") or ""
            lower = status_text.lower()
            if prep.exit_code == 0:
                activity.complete(task, "Shader warm-up finished")
            elif "stopped" in lower or "cancel" in lower:
                activity.cancel(task, status_text or "Shader warm-up stopped")
            else:
                activity.fail(task, status_text or "Shader warm-up failed")
        self.shader_button.set_sensitive(True)
        self.pause_button.set_visible(False)
        self.stop_button.set_visible(False)
        return False

    def _line(self, line: str) -> None:
        self.log(line)

    def _shader_state(self, text: str) -> None:
        self._prep_status = text
        task = getattr(self, "_prep_task", None)
        if task is not None:
            activity.update(task, text)
        self.shader_status.set_text(text)
        self.status.set_text(text)

    def _pause(self) -> None:
        if self.prep is not None:
            self.prep.toggle_pause()
            self.pause_button.set_label("Resume" if self.prep.paused else "Pause")

    def _stop(self) -> None:
        if self.prep is not None:
            self.prep.stop()

    # ------------------------------------------------------------------------------- files

    def _build_repository(self, content: Gtk.Box) -> None:
        content.append(margins(divider(), top=20, bottom=12))
        content.append(label("REPOSITORY", "h2"))
        content.append(margins(button("Change repository link", "secondary", self._change_link), top=8))
        content.append(margins(label(
            "Use another copy of this project when the listed repository is gone. An owner/name pair "
            "or a full URL both work; the shipped link can be restored.", "meta", wrap=True), top=8))

    def _change_link(self) -> None:
        current = (self.settings.repo_overrides.get(self.effort.id) or self.recipe.repo or "")
        win = Gtk.Window(title="Repository link", transient_for=self, modal=True)
        win.set_default_size(520, -1)
        win.set_resizable(False)
        root = box(True, 0)
        root.append(label("Use another copy of this project when the listed repository is gone. An "
                          "owner/name pair or a full URL both work; an empty box restores the shipped link.",
                          "meta", wrap=True))
        entry = Gtk.Entry()
        entry.set_text(current)
        root.append(margins(entry, top=10))
        buttons = box(False, 8)
        buttons.set_halign(Gtk.Align.END)
        buttons.set_margin_top(14)

        def apply(link: str) -> None:
            link = (link or "").strip()
            if link:
                self.settings.repo_overrides[self.effort.id] = link
            else:
                self.settings.repo_overrides.pop(self.effort.id, None)
            port_store.save_settings(self.settings)
            if link:
                self.recipe.repo = link
                if not self.recipe.homepage:
                    self.recipe.homepage = link
            self.status.set_text("Repository link changed; the next install clones it."
                                 if link else "Using the shipped repository link.")
            win.close()

        buttons.append(button("Use the shipped link", "ghost", lambda: apply("")))
        buttons.append(button("Cancel", "ghost", win.close))
        buttons.append(button("Save", "secondary", lambda: apply(entry.get_text())))
        root.append(buttons)
        win.set_child(margins(root, 18, 18, 14, 18))
        win.present()

    def _build_files(self, content: Gtk.Box) -> None:
        content.append(margins(divider(), top=16))
        content.append(_section("FILES", "Checks the linked game tree against your own copy and lists any file "
                                         "that changed."))
        row = box(False, 8)
        row.append(button("Check game files", "secondary", self._check_files))
        self.repair_button = button("Repair install", "ghost", self._repair)
        row.append(self.repair_button)
        content.append(row)
        self.files_text = margins(label("", "meta", "small", wrap=True), top=8)
        content.append(self.files_text)

    def _check_files(self) -> None:
        self.files_text.set_text("Checking…")
        task = activity.start("Checking game files for " + self.effort.name, "Reading the game folder…")

        def work():
            return gamecheck.check(self.settings, self.effort.id, self.state, self.recipe, self.scan)

        def done(findings):
            activity.complete(task, count_text(len(findings), "finding"))
            lines = [("OK   " if ok else "WARN ") + text for ok, text in findings]
            self.files_text.set_text("\n".join(lines))

        def failed(ex):
            activity.fail(task, str(ex))
            self.files_text.set_text("Could not check: " + str(ex))

        background(work, done, failed)

    def _repair(self) -> None:
        if self.locked:
            return
        self.repair_button.set_sensitive(False)
        self.files_text.set_text("Repairing…")
        cancel = CancelToken()
        task = activity.start("Repairing " + self.effort.name, "Checking game files…")

        def log(line: str) -> None:
            activity.update(task, line if len(line) <= 100 else line[:100])
            self.log(line)

        def work():
            return gamecheck.repair(self.settings, self.effort.id, self.state, self.recipe, log, cancel)

        def done(count) -> None:
            self.repair_button.set_sensitive(True)
            activity.complete(task, "Repair finished")
            self.files_text.set_text(f"Repaired {count_text(count, 'file')}.")

        def failed(ex) -> None:
            self.repair_button.set_sensitive(True)
            activity.fail(task, str(ex))
            self.files_text.set_text("Repair failed: " + str(ex))

        background(work, done, failed)

    # ------------------------------------------------------------------------------- output

    def _build_output(self, content: Gtk.Box) -> None:
        # Downloads the port asks for but does not ship, when the recipe names any.
        downloads = []
        try:
            for link in (self.recipe.links or []):
                if (link.url or "").strip():
                    downloads.append((link.label or link.url, link.url))
            for item in (getattr(self.recipe.prep, "files", None) or []):
                if (item.url or "").strip():
                    downloads.append((item.path or "Download", item.url))
        except Exception:  # noqa: BLE001
            pass
        if downloads:
            content.append(margins(divider(), top=16))
            content.append(_section("DOWNLOADS", "Files this port's documentation or recipe points to."))
            drow = box(False, 8)
            for label_text, url in downloads[:8]:
                drow.append(button(label_text, "ghost", lambda _b=None, u=url: open_uri(self, u)))
            content.append(drow)

        content.append(margins(divider(), top=16))
        content.append(_section("LOGS", "One file per launch: the launcher, the port and any crash output. "
                                       "The last five are kept."))
        lrow = box(False, 8)
        lrow.append(button("Open log folder", "secondary", self._open_logs))
        lrow.append(button("Open latest log", "ghost", lambda: self._open_logs(latest=True)))
        content.append(lrow)

        content.append(margins(divider(), top=16))
        content.append(_section("OUTPUT", "Run reports and save exports land in the output folder."))
        self.status = margins(label("", "meta", "small", wrap=True), top=10)
        row = box(False, 8)
        row.append(button("Open reports", "ghost", lambda: open_uri(self, paths.reports_dir(self.settings))))
        row.append(button("Open save exports", "ghost", lambda: open_uri(self, paths.exports_dir(self.settings))))
        content.append(row)
        content.append(self.status)

    def _open_logs(self, latest: bool = False) -> None:
        folder = paths.logs_dir(self.settings, self.effort.id)
        try:
            os.makedirs(folder, exist_ok=True)
            if latest:
                files = sorted((os.path.join(folder, n) for n in os.listdir(folder) if os.path.isfile(os.path.join(folder, n))),
                               key=os.path.getmtime, reverse=True)
                if not files:
                    self.status.set_text("No log file yet. Start the port once.")
                    return
                open_uri(self, files[0])
            else:
                open_uri(self, folder)
        except OSError as ex:
            self.status.set_text("Could not open the logs: " + str(ex))

    # ------------------------------------------------------------------------------- helpers

    def _persist(self) -> None:
        prefs.save(self.settings, self.effort.id, self.prefs)
