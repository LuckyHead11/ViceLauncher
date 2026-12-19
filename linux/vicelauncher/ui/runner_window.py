"""RunnerWindow: add or edit a port the tracker does not list.

One form, one list: the runners you already added are in the picker at the top, so adding a second
one is not a hunt through the port table. The entry is written to the launcher's own runners folder;
the recipe inside it is what the launcher installs and runs, exactly like a shipped one.
"""

from __future__ import annotations

import json
import os
import re
from typing import Callable, List, Optional

from gi.repository import GLib, Gio, Gtk

from ..model import Recipe, RunnerEntry, SourceSpec
from ..services import runners
from .widgets import (box, button, confirm, divider, field_label, fit_to_screen, inform, label,
                      margins, style_window)

SOURCES = ("git", "release", "manual")
SOURCE_LABELS = ("Git repository", "Release download", "Manual files")
DESTINATIONS = ("app", "game")


def _slug(name: str) -> str:
    text = re.sub(r"[^a-z0-9]+", "-", (name or "").strip().lower()).strip("-")
    return text or "runner"


def _section(title: str, sub: str = "") -> Gtk.Widget:
    host = margins(box(True, 0), top=14, bottom=6)
    host.append(label(title.upper(), "h2"))
    if sub:
        host.append(margins(label(sub, "meta", "small", wrap=True), top=2))
    return host


class RunnerWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, known_ids: List[str], entry: Optional[RunnerEntry],
                 on_saved: Callable[[], None]) -> None:
        super().__init__(title="Runners")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 560, 700)

        self.known_ids = {i.lower() for i in known_ids}
        self.entry = entry
        self.on_saved = on_saved
        self._filling = False

        content = margins(box(True, 0), 18, 24, 18, 24)
        sw = Gtk.ScrolledWindow()
        sw.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sw.set_child(content)
        sw.set_vexpand(True)
        self.set_child(sw)

        content.append(label("RUNNERS", "h-big"))
        content.append(margins(label("A build that is not on the tracker. Pick one you added, or start a new one.",
                                     "meta", "small", wrap=True), top=4, bottom=8))

        pick = box(True, 8)
        pick.append(label("RUNNER", "h2"))
        warn = box(False, 10, "warn-card")
        warn_tri = label("\u26a0", "warn-tri")
        warn_tri.set_valign(Gtk.Align.START)
        warn.append(warn_tri)
        warn.append(label("Not verified: only add a project you trust.", "small", wrap=True))
        pick.append(warn)
        self.user_entries = sorted(runners._user_entries(), key=lambda e: e.name.lower())
        names = ["New runner"] + [e.name for e in self.user_entries]
        self.picker = Gtk.DropDown.new_from_strings(names)
        self.picker.set_hexpand(True)
        self.picker.connect("notify::selected", lambda *_: self._picked())
        pick.append(self.picker)
        pick_row = box(False, 8)
        pick_row.append(margins(button("New", "ghost", lambda: self.picker.set_selected(0)), right=4))
        pick_row.append(button("Import JSON", "ghost", self._import_json))
        pick_row.append(button("Export JSON", "ghost", self._export_json))
        pick.append(pick_row)
        content.append(pick)

        content.append(_section("What it is"))
        # The id is derived from the name (like the Windows runner dialog).
        self.id_entry = Gtk.Entry()
        self.id_entry.set_visible(False)
        self.name_entry = self._field(content, "NAME", "", "shown in the port list")
        self.gpu_entry = self._field(content, "GPU", "", "nvidia, amd, or empty for any card")

        content.append(_section("Where it comes from"))
        self.repo_entry = self._field(content, "REPOSITORY", "", "owner/name, a full https:// URL, or rad: id")
        self.branch_entry = self._field(content, "BRANCH", "main", "usually main")
        content.append(margins(field_label("INSTALLS FROM"), top=10))
        self.source_drop = Gtk.DropDown.new_from_strings(list(SOURCE_LABELS))
        self.source_drop.connect("notify::selected", lambda *_: self._source_changed())
        content.append(self.source_drop)
        self.asset_entry = self._field(content, "ASSET NAME (RELEASE ONLY)", "*.zip", "*.zip or the exact asset")
        content.append(margins(field_label("INSTALL INTO"), top=10))
        self.dest_drop = Gtk.DropDown.new_from_strings(list(DESTINATIONS))
        content.append(self.dest_drop)

        content.append(_section("How it starts"))
        self.exe_entry = self._field(content, "EXECUTABLE, FROM THE PORT FOLDER", "",
                                     r"app\target\release\victory.exe")
        self.exe_entry.add_css_class("mono")
        self.args_entry = self._field(content, "ARGUMENTS", "", 'play "{gameExe}"')
        self.args_entry.add_css_class("mono")
        self.work_entry = self._field(content, "WORKING FOLDER", "", "app")
        self.work_entry.add_css_class("mono")
        self.notes_entry = self._field(content, "NOTES", "", "anything worth remembering")

        self.status = margins(label("", "meta", "small", wrap=True), top=8)
        content.append(self.status)

        row = margins(box(False, 8), top=14)
        row.set_halign(Gtk.Align.END)
        self.remove_button = button("Remove", "danger", self._remove)
        row.append(self.remove_button)
        row.append(button("Cancel", "ghost", self.close))
        row.append(button("Save runner", "secondary", self._save))
        content.append(row)

        self._fill(entry)
        if entry is not None:
            for index, item in enumerate(self.user_entries, start=1):
                if item.id == entry.id:
                    self.picker.set_selected(index)
                    break

    # ------------------------------------------------------------------ form

    def _field(self, content: Gtk.Box, title: str, value: str = "", placeholder: str = "") -> Gtk.Entry:
        content.append(margins(field_label(title.upper()), top=10))
        entry = Gtk.Entry()
        entry.set_text(value or "")
        if placeholder:
            entry.set_placeholder_text(placeholder)
        try:
            entry.update_property([Gtk.AccessibleProperty.LABEL], [title.title()])
        except Exception:  # noqa: BLE001
            pass
        content.append(entry)
        return entry

    def _picked(self) -> None:
        if self._filling:
            return
        index = self.picker.get_selected()
        self._fill(self.user_entries[index - 1] if index > 0 else None)

    def _fill(self, entry: Optional[RunnerEntry]) -> None:
        self._filling = True
        try:
            recipe = entry.recipe if entry is not None else Recipe()
            self.entry = entry
            self.id_entry.set_text(entry.id if entry is not None else "")
            self.id_entry.set_sensitive(entry is None)
            self.name_entry.set_text(entry.name if entry is not None else "")
            self.gpu_entry.set_text(", ".join(entry.gpu) if entry is not None else "")
            self.repo_entry.set_text((recipe.repo or (entry.repo if entry is not None else "")) or "")
            self.branch_entry.set_text(recipe.branch or "main")
            source = (recipe.source.type or "git").lower()
            self.source_drop.set_selected(SOURCES.index(source) if source in SOURCES else 0)
            self.asset_entry.set_text(recipe.source.asset or "*.zip")
            self.dest_drop.set_selected(1 if (recipe.source.dest or "").lower() == "game" else 0)
            self.exe_entry.set_text(recipe.run.exe or "")
            self.args_entry.set_text(recipe.run.args or "")
            self.work_entry.set_text(recipe.run.working_dir or "")
            self.notes_entry.set_text((entry.notes if entry is not None else "") or "")
            self.remove_button.set_visible(entry is not None)
        finally:
            self._filling = False
        self._source_changed()

    def _source_changed(self) -> None:
        release = SOURCES[self.source_drop.get_selected()] == "release"
        self.asset_entry.set_sensitive(release)
        self.dest_drop.set_sensitive(SOURCES[self.source_drop.get_selected()] != "git")

    # ------------------------------------------------------------------ actions

    def _form_entry(self) -> Optional[RunnerEntry]:
        editing = self.entry is not None
        name = (self.name_entry.get_text() or "").strip()
        repo = (self.repo_entry.get_text() or "").strip()
        if not name or not repo:
            return None
        pid = self.entry.id if editing else _slug(name)
        if not editing and (pid in self.known_ids or runners.has(pid)):
            self.status.set_text("A runner with that id already exists; use a different name.")
            return None
        recipe = Recipe.from_json({})
        recipe.id = pid
        recipe.repo = repo
        recipe.branch = (self.branch_entry.get_text() or "main").strip()
        recipe.source = SourceSpec(type=SOURCES[self.source_drop.get_selected()],
                                   asset=(self.asset_entry.get_text() or "*.zip").strip(),
                                   dest=DESTINATIONS[self.dest_drop.get_selected()])
        recipe.run.exe = (self.exe_entry.get_text() or "").strip()
        recipe.run.args = (self.args_entry.get_text() or "").strip()
        recipe.run.working_dir = (self.work_entry.get_text() or "").strip()
        gpu = [part.strip().upper() for part in (self.gpu_entry.get_text() or "").replace("/", ",").split(",")
               if part.strip()]
        return RunnerEntry(id=pid, name=name, repo=repo, branch=recipe.branch, approach="Custom runner",
                           gpu=gpu, notes=(self.notes_entry.get_text() or "").strip(), recipe=recipe)

    def _save(self) -> None:
        entry = self._form_entry()
        if entry is None:
            if not (self.name_entry.get_text() or "").strip() or not (self.repo_entry.get_text() or "").strip():
                self.status.set_text("A runner needs a name and a repository.")
            return
        try:
            runners.save_user_entry(entry)
        except Exception as ex:  # noqa: BLE001
            inform(self, "Could not save the runner", str(ex))
            return
        self.on_saved()
        self.close()

    def _export_json(self) -> None:
        entry = self._form_entry()
        if entry is None:
            self.status.set_text("Fill in a name and a repository before exporting.")
            return
        dlg = Gtk.FileDialog(title="Export this runner")
        dlg.set_initial_name(entry.id + ".json")
        f = Gtk.FileFilter()
        f.set_name("Runner JSON (*.json)")
        f.add_pattern("*.json")
        store = Gio.ListStore.new(Gtk.FileFilter)
        store.append(f)
        dlg.set_filters(store)

        def done(d, result) -> None:
            try:
                gfile = d.save_finish(result)
            except GLib.Error:
                return
            if gfile is None or not gfile.get_path():
                return
            try:
                with open(gfile.get_path(), "w", encoding="utf-8") as handle:
                    json.dump(entry.to_json(), handle, indent=2, ensure_ascii=False)
                self.status.set_text("Exported. Share the file; others can import it.")
            except OSError as ex:
                self.status.set_text("Could not export: " + str(ex))
        dlg.save(self, None, done)

    def _import_json(self) -> None:
        dlg = Gtk.FileDialog(title="Import a runner")
        f = Gtk.FileFilter()
        f.set_name("Runner JSON (*.json)")
        f.add_pattern("*.json")
        store = Gio.ListStore.new(Gtk.FileFilter)
        store.append(f)
        dlg.set_filters(store)

        def done(d, result) -> None:
            try:
                gfile = d.open_finish(result)
            except GLib.Error:
                return
            if gfile is None or not gfile.get_path():
                return
            try:
                data = json.load(open(gfile.get_path(), encoding="utf-8-sig"))
                entry = RunnerEntry.from_json(data)
                if not entry.name:
                    self.status.set_text("That file is not a runner.")
                    return
                self._fill(entry)
                self.status.set_text("Imported. Check the fields, then save.")
            except Exception as ex:  # noqa: BLE001
                self.status.set_text("Could not read that file: " + str(ex))
        dlg.open(self, None, done)

    def _remove(self) -> None:
        if self.entry is None:
            return
        pid = self.entry.id
        if not runners.is_user_entry(pid):
            self.status.set_text("That runner was not added here, so there is nothing to remove.")
            return

        def gone(ok: bool) -> None:
            if not ok:
                return
            try:
                runners.remove_user_entry(pid)
            except Exception as ex:  # noqa: BLE001
                inform(self, "Could not remove the runner", str(ex))
                return
            self.on_saved()
            self.close()

        confirm(self, f"Remove “{self.entry.name}” from the list?",
                "Its install folder stays on disk.", "Remove", gone)
