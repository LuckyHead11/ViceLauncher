"""RunnerWindow: add or edit a port the tracker does not list.

One form, one list: the runners you already added are in the picker at the top, so adding a second
one is not a hunt through the port table. The entry is written to the launcher's own runners folder;
the recipe inside it is what the launcher installs and runs, exactly like a shipped one.
"""

from __future__ import annotations

from typing import Callable, List, Optional

from gi.repository import Gtk

from ..model import Recipe, RunnerEntry, SourceSpec
from ..services import runners
from .widgets import (box, button, confirm, divider, field_label, fit_to_screen, inform, label,
                      margins, style_window)

SOURCES = ("git", "release", "manual")
DESTINATIONS = ("app", "game")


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

        pick = box(False, 8)
        pick.append(label("RUNNER", "h2"))
        pick.append(margins(label("▲ Not verified: only add a project you trust.", "danger-text", "small",
                                  wrap=True), bottom=4))
        self.user_entries = sorted(runners._user_entries(), key=lambda e: e.name.lower())
        names = ["New runner"] + [e.name for e in self.user_entries]
        self.picker = Gtk.DropDown.new_from_strings(names)
        self.picker.set_hexpand(True)
        self.picker.connect("notify::selected", lambda *_: self._picked())
        pick.append(self.picker)
        pick.append(margins(button("New", "ghost", lambda: self.picker.set_selected(0)), top=4))
        content.append(pick)

        content.append(_section("What it is"))
        self.id_entry = self._field(content, "ID", "", "lower-case letters, digits and dashes")
        self.name_entry = self._field(content, "NAME", "", "shown in the port list")
        self.gpu_entry = self._field(content, "GPU", "", "nvidia, amd, or empty for any card")

        content.append(_section("Where it comes from"))
        self.repo_entry = self._field(content, "REPOSITORY", "", "owner/name, or a full https:// URL")
        self.branch_entry = self._field(content, "BRANCH", "main", "usually main")
        content.append(margins(field_label("INSTALLS FROM"), top=10))
        self.source_drop = Gtk.DropDown.new_from_strings(list(SOURCES))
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
        self.remove_button = button("Remove", "ghost", self._remove)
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

    def _save(self) -> None:
        editing = self.entry is not None
        pid = (self.id_entry.get_text() or "").strip().lower()
        name = (self.name_entry.get_text() or "").strip()
        repo = (self.repo_entry.get_text() or "").strip()
        if not pid or not name or not repo or "/" not in repo:
            self.status.set_text("A runner needs an id, a name and an owner/name repository.")
            return
        if not editing and pid in self.known_ids:
            self.status.set_text("That id is already a listed port; pick another one.")
            return
        if not editing and runners.has(pid):
            self.status.set_text("A runner with that id already exists.")
            return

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
        entry = RunnerEntry(id=pid, name=name, repo=repo, branch=recipe.branch, approach="Custom runner",
                            gpu=gpu, notes=(self.notes_entry.get_text() or "").strip(), recipe=recipe)
        try:
            runners.save_user_entry(entry)
        except Exception as ex:  # noqa: BLE001
            inform(self, "Could not save the runner", str(ex))
            return
        self.on_saved()
        self.close()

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
