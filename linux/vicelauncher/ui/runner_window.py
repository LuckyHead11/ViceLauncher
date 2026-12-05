"""RunnerWindow: add or edit a port the tracker does not list.

The entry is written to ~/.local/share/ViceLauncher/runners/index.json; the recipe inside it is what
the launcher installs and runs, so the same fields as a shipped recipe apply.
"""

from __future__ import annotations

from typing import Callable, List, Optional

from gi.repository import Gtk

from ..model import Recipe, RunnerEntry, SourceSpec
from ..services import runners
from .widgets import box, button, divider, field_label, inform, label, margins, style_window, fit_to_screen

SOURCES = ("git", "release", "manual")


class RunnerWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, known_ids: List[str], entry: Optional[RunnerEntry],
                 on_saved: Callable[[], None]) -> None:
        title = "Edit runner" if entry is not None else "Add a runner"
        super().__init__(title=title)
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 520, 640)

        self.known_ids = {i.lower() for i in known_ids}
        self.entry = entry
        self.on_saved = on_saved
        recipe = entry.recipe if entry is not None else Recipe()

        content = margins(box(True, 0), 18, 24, 18, 24)
        sw = Gtk.ScrolledWindow()
        sw.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sw.set_child(content)
        sw.set_vexpand(True)
        self.set_child(sw)

        content.append(label(title.upper(), "h-big"))
        content.append(margins(label("A runner is a public build the PortWatch tracker does not carry. Nothing here "
                                     "installs on its own: it becomes a row like any other port.",
                                     "meta", "small", wrap=True), top=4, bottom=6))
        content.append(margins(label("▲ Not verified — this port may contain malware. It has not been checked. "
                                     "Only add a project you trust.", "danger-text", "small", wrap=True),
                              bottom=10))

        self.id_entry = self._field(content, "ID", (entry.id if entry else ""),
                                    "lower-case letters, digits, dots and dashes")
        if entry is not None:
            self.id_entry.set_sensitive(False)
        self.name_entry = self._field(content, "NAME", entry.name if entry else "")
        self.repo_entry = self._field(content, "GITHUB REPOSITORY", (recipe.repo or (entry.repo if entry else "")),
                                      "owner/name")
        self.branch_entry = self._field(content, "BRANCH", recipe.branch or "main")

        content.append(margins(divider(), top=14, bottom=10))
        content.append(field_label("INSTALL TYPE"))
        self.source_drop = Gtk.DropDown.new_from_strings(list(SOURCES))
        source = (recipe.source.type or "git").lower()
        self.source_drop.set_selected(SOURCES.index(source) if source in SOURCES else 0)
        content.append(self.source_drop)

        self.exe_entry = self._field(content, "EXECUTABLE", recipe.run.exe, "app/target/release/victory.exe")
        self.args_entry = self._field(content, "ARGUMENTS", recipe.run.args, 'play "{gameExe}"')
        self.work_entry = self._field(content, "WORKING FOLDER", recipe.run.working_dir, "app")
        self.notes_entry = self._field(content, "NOTES", entry.notes if entry else "")

        self.status = margins(label("", "meta", "small", wrap=True), top=8)
        content.append(self.status)

        row = margins(box(False, 8), top=14)
        row.set_halign(Gtk.Align.END)
        row.append(button("Cancel", "ghost", self.close))
        row.append(button("Save runner", "secondary", self._save))
        content.append(row)

    def _field(self, content: Gtk.Box, title: str, value: str, placeholder: str = "") -> Gtk.Entry:
        content.append(margins(field_label(title.upper()), top=10))
        entry = Gtk.Entry()
        entry.set_text(value or "")
        if placeholder:
            entry.set_placeholder_text(placeholder)
        content.append(entry)
        return entry

    def _save(self) -> None:
        pid = (self.id_entry.get_text() or "").strip().lower()
        name = (self.name_entry.get_text() or "").strip()
        repo = (self.repo_entry.get_text() or "").strip()
        if not pid or not name or not repo or "/" not in repo:
            self.status.set_text("A runner needs an id, a name and an owner/name repository.")
            return
        if self.entry is None and pid in self.known_ids:
            self.status.set_text("That id is already a listed port; pick another one.")
            return
        if self.entry is None and runners.has(pid):
            self.status.set_text("A runner with that id already exists.")
            return

        recipe = Recipe.from_json({})
        recipe.id = pid
        recipe.repo = repo
        recipe.branch = (self.branch_entry.get_text() or "main").strip()
        recipe.source = SourceSpec(type=SOURCES[self.source_drop.get_selected()])
        recipe.run.exe = (self.exe_entry.get_text() or "").strip()
        recipe.run.args = (self.args_entry.get_text() or "").strip()
        recipe.run.working_dir = (self.work_entry.get_text() or "").strip()

        entry = RunnerEntry(id=pid, name=name, repo=repo, branch=recipe.branch, approach="Custom runner",
                            gpu=["NVIDIA", "AMD"], notes=(self.notes_entry.get_text() or "").strip(),
                            recipe=recipe)
        try:
            runners.save_user_entry(entry)
        except Exception as ex:  # noqa: BLE001
            inform(self, "Could not save the runner", str(ex))
            return
        self.on_saved()
        self.close()
