"""SaveManagerWindow: the per-port save library, the pre-made saves, and restore."""

from __future__ import annotations

import datetime as _dt
import os
from typing import Callable, Optional

from gi.repository import GLib, Gio, Gtk

from ..model import Effort, Recipe, Settings
from ..services import port_store, save_manager, saves
from .widgets import (box, button, confirm, count_text, fit_to_screen, inform, label, margins, open_uri,
                      pick_folder, scrolled, style_window)


def _clear(host: Gtk.Widget) -> None:
    while (child := host.get_first_child()) is not None:
        host.remove(child)


class SaveManagerWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, effort: Effort,
                 recipe: Optional[Recipe]) -> None:
        super().__init__(title="Save manager")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 960, 760)

        self.settings = settings
        self.effort = effort
        self.recipe = recipe

        outer = box(True, 0)
        self.set_child(outer)

        # The port, and where its saves live.
        hero = margins(box(True, 3, "savehero"), 18, 26, 12, 26)
        hero.append(label("SAVE MANAGER", "colhead"))
        hero.append(label(effort.name, "saveport"))
        path_row = margins(box(False, 8), top=8)
        chip = box(False, 0, "savepath")
        self.folder_label = label("", "mono", "small", ellipsize=True)
        chip.append(self.folder_label)
        path_row.append(chip)
        path_row.append(button("Change", "ghost", self._change_folder,
                               tooltip="Point this port's saves at the folder it really writes to"))
        self.reset_button = button("Use recipe folder", "ghost", self._reset_folder)
        self.reset_button.set_visible(False)
        path_row.append(self.reset_button)
        hero.append(path_row)
        outer.append(hero)

        # Actions that apply to the port, not to one save.
        toolbar = margins(box(False, 8), 10, 26, 10, 26)
        toolbar.append(button("Save current", "primary", self._capture,
                              tooltip="Keep the port's save folder as a named save"))
        toolbar.append(button("Import zip…", "secondary", self._import_zip))
        toolbar.append(button("Import folder…", "secondary", self._import_folder))
        spacer = box(False, 0)
        spacer.set_hexpand(True)
        toolbar.append(spacer)
        toolbar.append(button("My saves folder", "ghost", self._open_folder))
        toolbar.append(button("Open save folder", "ghost", self._open_save_folder))
        outer.append(toolbar)

        content = margins(box(True, 0), 0, 26, 10, 26)
        body = scrolled(content)
        body.set_vexpand(True)
        outer.append(body)

        def section(title: str, top: int = 22):
            row = margins(box(False, 8), top=top, bottom=6)
            row.append(label(title, "h2"))
            count = label("", "meta", "tiny", xalign=1)
            count.set_hexpand(True)
            row.append(count)
            content.append(row)
            host = box(True, 0)
            content.append(host)
            return row, count, host

        _, self.slots_count, self.slots_box = section("MY SAVES", 6)
        self.auto_head, self.auto_count, self.auto_box = section("AUTOMATIC BACKUPS")
        self.auto_head.set_visible(False)
        _, self.premade_count, self.premade_box = section("PRE-MADE SAVES")
        self.other_head, self.other_count, self.other_box = section("SAVES IN OTHER PORTS")
        self.other_head.set_visible(False)

        footer = margins(box(False, 8), 6, 26, 12, 26)
        self.status = label("", "meta", "small", ellipsize=True)
        self.status.set_hexpand(True)
        footer.append(self.status)
        footer.append(button("Close", "ghost", self.close))
        outer.append(footer)

        self._update_folder_line()
        self._reload()

    def _update_folder_line(self) -> None:
        folder = save_manager.save_folder(self.settings, self.effort.id, self.recipe)
        chosen = bool((getattr(self.settings, "save_overrides", None) or {}).get(self.effort.id))
        self.folder_label.set_text(folder + ("  (chosen by you)" if chosen else ""))
        self.reset_button.set_visible(chosen)

    def _change_folder(self) -> None:
        current = save_manager.save_folder(self.settings, self.effort.id, self.recipe)

        def picked(folder: str) -> None:
            if not (folder or "").strip():
                return
            overrides = getattr(self.settings, "save_overrides", None)
            if overrides is None:
                overrides = {}
                self.settings.save_overrides = overrides
            overrides[self.effort.id] = folder
            port_store.save_settings(self.settings)
            self._update_folder_line()
            self.status.set_text("Saves for this port now come from " + folder)

        pick_folder(self, "Choose the folder this port keeps its saves in", current, picked)

    def _reset_folder(self) -> None:
        overrides = getattr(self.settings, "save_overrides", None) or {}
        if overrides.pop(self.effort.id, None) is None:
            return
        port_store.save_settings(self.settings)
        self._update_folder_line()
        self.status.set_text("Back to the folder the port's recipe names.")

    def _open_save_folder(self) -> None:
        folder = save_manager.save_folder(self.settings, self.effort.id, self.recipe)
        try:
            os.makedirs(folder, exist_ok=True)
        except OSError:
            pass
        open_uri(self, folder)

    # ------------------------------------------------------------------------------- the list

    def _reload(self) -> None:
        _clear(self.slots_box)
        items = save_manager.slots(self.settings, self.effort.id)
        self.slots_count.set_text(f"{count_text(len(items), 'kept', 'kept')}")
        if not items:
            self.slots_box.append(label("Nothing kept yet. “Save current” keeps this port's save "
                                        "folder as one.", "meta", wrap=True))
        for slot in items:
            self.slots_box.append(self._slot_row(slot))

        _clear(self.premade_box)
        premades = save_manager.premades(self.effort.id)
        self.premade_count.set_text(f"{len(premades)} ready")  # "ready" is invariant
        if not premades:
            self.premade_box.append(label("No pre-made saves ship with this port.", "meta", wrap=True))
        for premade in premades:
            self.premade_box.append(self._premade_row(premade))

        # Automatic backups, newest first.
        _clear(self.auto_box)
        autos = save_manager.auto_backups(self.settings, self.effort.id)
        self.auto_head.set_visible(bool(autos))
        self.auto_count.set_text(count_text(len(autos), "backup"))
        for item in autos:
            self.auto_box.append(self._auto_row(item))

        # Saves the other ports keep, under the name they were saved with.
        _clear(self.other_box)
        others = save_manager.other_slots(self.settings, self.effort.id)
        self.other_head.set_visible(bool(others))
        self.other_count.set_text(count_text(len(others), "to copy", "to copy"))
        for other in others:
            self.other_box.append(self._other_row(other))

    def _badge(self, text: str) -> Gtk.Widget:
        return label(text, "badge")

    def _slot_row(self, slot: save_manager.SaveSlot) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        text.append(label(slot.name, "semibold", ellipsize=True))
        text.append(label(slot.detail, "meta", "small", wrap=True))
        card.append(text)

        actions = box(False, 4)
        actions.set_valign(Gtk.Align.CENTER)
        actions.append(button("Restore", "secondary", lambda: self._restore(slot)))
        actions.append(button("Export…", "ghost", lambda: self._export(slot)))
        actions.append(button("Rename…", "ghost", lambda: self._rename(slot)))
        actions.append(button("Delete", "danger", lambda: self._delete(slot)))
        card.append(actions)
        return card

    def _premade_row(self, premade: save_manager.PremadeSave) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        title = box(False, 6)
        title.append(self._badge("READY"))
        title.append(label(premade.name, "semibold", ellipsize=True))
        text.append(title)
        text.append(label(premade.detail, "meta", "small"))
        card.append(text)
        card.append(button("Add to my saves", "secondary", lambda: self._add_premade(premade)))
        return card

    def _auto_row(self, item: save_manager.AutoBackup) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        title = box(False, 6)
        title.append(self._badge("AUTO"))
        title.append(label(item.reason.capitalize() if item.reason else "Automatic backup",
                           "semibold", ellipsize=True))
        text.append(title)
        text.append(label(item.detail, "meta", "small", wrap=True))
        card.append(text)
        actions = box(False, 4)
        actions.set_valign(Gtk.Align.CENTER)
        actions.append(button("Restore", "secondary", lambda: self._restore_auto(item)))
        actions.append(button("Export\u2026", "ghost", lambda: self._export_auto(item)))
        actions.append(button("Delete", "danger", lambda: self._delete_auto(item)))
        card.append(actions)
        return card

    def _other_row(self, other: save_manager.OtherSlot) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        title = box(False, 6)
        title.append(self._badge(other.port_name))
        title.append(label(other.slot.name if other.slot else "", "semibold", ellipsize=True))
        text.append(title)
        detail = other.slot.detail if other.slot else ""
        text.append(label(detail, "meta", "small", wrap=True))
        card.append(text)
        card.append(button("Add to my saves", "secondary", lambda: self._add_other(other)))
        return card

    # ------------------------------------------------------------------------------- actions

    def _open_folder(self) -> None:
        folder = save_manager.root(self.settings, self.effort.id)
        os.makedirs(folder, exist_ok=True)
        open_uri(self, folder)

    def _capture(self) -> None:
        self._ask("Keep the current saves",
                  "My save " + _dt.datetime.now().strftime("%d %b %H:%M"), "", self._capture_as)

    def _capture_as(self, name: str, note: str) -> None:
        try:
            slot = save_manager.capture(self.settings, self.effort.id, self.recipe, name, note)
            self.status.set_text(f"Kept “{slot.name}” ({slot.size_text}).")
            self._reload()
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not keep the saves: " + str(ex))

    def _import_zip(self) -> None:
        dlg = Gtk.FileDialog()
        dlg.set_title("Choose a save archive")
        f = Gtk.FileFilter()
        f.set_name("Save archives (*.zip)")
        f.add_pattern("*.zip")
        store = Gio.ListStore.new(Gtk.FileFilter)
        store.append(f)
        dlg.set_filters(store)
        dlg.open(self, None, self._zip_picked)

    def _zip_picked(self, dlg, result) -> None:
        try:
            gfile = dlg.open_finish(result)
        except GLib.Error:
            return
        if gfile is None or not gfile.get_path():
            return
        path = gfile.get_path()
        self._ask("Add this save", os.path.splitext(os.path.basename(path))[0], "",
                  lambda name, note: self._import_as(path, name, note))

    def _import_folder(self) -> None:
        pick_folder(self, "Choose the folder holding the saves", None, self._folder_picked)

    def _folder_picked(self, folder: str) -> None:
        name = os.path.basename(os.path.normpath(folder))
        self._ask("Add this save", name, "",
                  lambda chosen, note: self._import_as(folder, chosen, note))

    def _import_as(self, source: str, name: str, note: str) -> None:
        try:
            slot = save_manager.import_source(self.settings, self.effort.id, source, name, note)
            self.status.set_text(f"Added “{slot.name}” to your saves.")
            self._reload()
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not import: " + str(ex))

    def _add_other(self, other: save_manager.OtherSlot) -> None:
        try:
            slot = save_manager.add_from_other(self.settings, self.effort.id, other)
            self.status.set_text(f"Added “{slot.name}” from {other.port_name}. "
                                 "Press Restore on it to use it.")
            self._reload()
        except OSError as ex:
            self.status.set_text("Could not add the save: " + str(ex))

    def _add_premade(self, premade: save_manager.PremadeSave) -> None:
        try:
            slot = save_manager.import_source(self.settings, self.effort.id, premade.path, premade.name,
                                              "Pre-made save.")
            self.status.set_text(f"Added “{slot.name}” to your saves. Press Restore on it to use it.")
            self._reload()
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not add the pre-made save: " + str(ex))

    def _shared_note(self) -> str:
        owners = saves.save_root_owners(self.settings, self.effort.id, self.recipe)
        if not owners:
            return ""
        shown = ", ".join(owners[:8]) + (f" and {len(owners) - 8} more" if len(owners) > 8 else "")
        return f"\n\nThis save folder is also used by: {shown}. Restoring here replaces their saves too."

    def _restore(self, slot: save_manager.SaveSlot) -> None:
        confirm(self, f"Replace this port's saves with \u201c{slot.name}\u201d?",
                "The saves in place now are kept as an export first. Close the port before restoring."
                + self._shared_note(),
                "Restore", lambda ok: self._restore_now(slot) if ok else None)

    def _restore_now(self, slot: save_manager.SaveSlot) -> None:
        lines = []
        try:
            count = save_manager.apply(self.settings, self.effort.id, self.recipe, slot, lines.append)
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not restore: " + str(ex))
            return
        backup = next((line for line in lines if line.startswith("Previous saves backed up")), "")
        self.status.set_text(f"Restored “{slot.name}” ({count} files). {backup}".strip())

    def _restore_auto(self, item: save_manager.AutoBackup) -> None:
        confirm(self, f"Replace this port's saves with the backup from {item.created_text}?",
                "The saves in place now are kept as an export first. Close the port before restoring."
                + self._shared_note(),
                "Restore", lambda ok: self._restore_auto_now(item) if ok else None)

    def _restore_auto_now(self, item: save_manager.AutoBackup) -> None:
        lines = []
        try:
            count = save_manager.apply_auto(self.settings, self.effort.id, self.recipe, item, lines.append)
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not restore the backup: " + str(ex))
            return
        backup = next((line for line in lines if line.startswith("Previous saves backed up")), "")
        self.status.set_text(f"Restored the backup ({count} files). {backup}".strip())

    def _export_auto(self, item: save_manager.AutoBackup) -> None:
        dlg = Gtk.FileDialog()
        dlg.set_title("Export this backup")
        dlg.set_initial_name("backup-" + (item.created_at.strftime("%Y%m%d-%H%M") or "save") + ".zip")
        dlg.save(self, None, lambda d, result: self._export_auto_done(d, result, item))

    def _export_auto_done(self, dlg, result, item: save_manager.AutoBackup) -> None:
        try:
            gfile = dlg.save_finish(result)
        except GLib.Error:
            return
        if gfile is None or not gfile.get_path():
            return
        try:
            save_manager.export_auto(self.settings, self.effort.id, item, gfile.get_path())
            self.status.set_text("Exported to " + gfile.get_path())
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not export: " + str(ex))

    def _delete_auto(self, item: save_manager.AutoBackup) -> None:
        confirm(self, f"Delete the automatic backup from {item.created_text}?",
                "The port's own save folder is not touched.", "Delete",
                lambda ok: self._delete_auto_now(item) if ok else None)

    def _delete_auto_now(self, item: save_manager.AutoBackup) -> None:
        save_manager.delete_auto(self.settings, self.effort.id, item)
        self.status.set_text("Backup deleted.")
        self._reload()

    def _export(self, slot: save_manager.SaveSlot) -> None:
        dlg = Gtk.FileDialog()
        dlg.set_title("Export this save")
        dlg.set_initial_name(slot.name + ".zip")
        dlg.save(self, None, lambda d, result: self._export_done(d, result, slot))

    def _export_done(self, dlg, result, slot: save_manager.SaveSlot) -> None:
        try:
            gfile = dlg.save_finish(result)
        except GLib.Error:
            return
        if gfile is None or not gfile.get_path():
            return
        try:
            save_manager.export(self.settings, self.effort.id, slot, gfile.get_path())
            self.status.set_text("Exported to " + gfile.get_path())
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not export: " + str(ex))

    def _rename(self, slot: save_manager.SaveSlot) -> None:
        self._ask("Rename this save", slot.name, slot.note, lambda name, note: self._rename_to(slot, name, note))

    def _rename_to(self, slot: save_manager.SaveSlot, name: str, note: str) -> None:
        try:
            save_manager.rename(self.settings, self.effort.id, slot, name, note)
            self.status.set_text("Renamed.")
            self._reload()
        except Exception as ex:  # noqa: BLE001
            self.status.set_text("Could not rename: " + str(ex))

    def _delete(self, slot: save_manager.SaveSlot) -> None:
        confirm(self, f"Delete “{slot.name}” from your saves?",
                "The port's own save folder is not touched.", "Delete",
                lambda ok: self._delete_now(slot) if ok else None)

    def _delete_now(self, slot: save_manager.SaveSlot) -> None:
        save_manager.delete(self.settings, self.effort.id, slot)
        self.status.set_text(f"Deleted “{slot.name}”.")
        self._reload()

    # ------------------------------------------------------------------------------- name dialog

    def _ask(self, title: str, name: str, note: str, on_ok: Callable[[str, str], None]) -> None:
        win = Gtk.Window(title=title, transient_for=self, modal=True)
        win.set_default_size(520, -1)
        win.set_resizable(False)
        style_window(win)

        root = margins(box(True, 6), 18, 18, 14, 18)
        root.append(label(title, "semibold"))
        root.append(margins(label("NAME", "h2"), top=10))
        entry = Gtk.Entry()
        entry.set_text(name or "")
        entry.update_property([Gtk.AccessibleProperty.LABEL], ["Name"])
        root.append(entry)
        root.append(margins(label("NOTE (OPTIONAL)", "h2"), top=10))
        note_view = Gtk.TextView()
        note_view.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        note_view.get_buffer().set_text(note or "")
        note_view.update_property([Gtk.AccessibleProperty.LABEL], ["Note"])
        note_view.set_size_request(-1, 72)
        note_scroll = scrolled(note_view)
        note_scroll.add_css_class("logframe")
        root.append(note_scroll)

        buttons = margins(box(False, 8), top=14)
        buttons.set_halign(Gtk.Align.END)

        def save(*_args) -> None:
            value = (entry.get_text() or "").strip()
            if not value:
                inform(win, "Name it first", "A save needs a name, so you can find it again.")
                return
            buf = note_view.get_buffer()
            text = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False).strip()
            win.close()
            on_ok(value, text)

        entry.connect("activate", save)
        buttons.append(button("Cancel", "ghost", win.close))
        buttons.append(button("Save", "primary", save))
        root.append(buttons)

        win.set_child(root)
        win.present()
        entry.grab_focus()
