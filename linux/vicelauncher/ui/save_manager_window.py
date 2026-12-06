"""SaveManagerWindow: the per-port save library, the pre-made saves, and restore."""

from __future__ import annotations

import datetime as _dt
import os
from typing import Callable, Optional

from gi.repository import GLib, Gtk

from ..model import Effort, Recipe, Settings
from ..services import port_store, save_manager
from .widgets import (box, button, confirm, fit_to_screen, inform, label, margins, open_uri,
                      pick_folder, scrolled, style_window)


def _clear(host: Gtk.Widget) -> None:
    while (child := host.get_first_child()) is not None:
        host.remove(child)


class SaveManagerWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, settings: Settings, effort: Effort,
                 recipe: Optional[Recipe]) -> None:
        super().__init__(title=f"{effort.name} · save manager")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(True)
        fit_to_screen(self, 780, 780)

        self.settings = settings
        self.effort = effort
        self.recipe = recipe

        outer = box(True, 0)
        self.set_child(outer)

        head = margins(box(True, 5), 18, 24, 10, 24)
        head.append(label("SAVE MANAGER", "h-big"))
        head.append(label(f"{effort.name} · {effort.repo}", "meta", "small"))
        self.folder_label = label("", "meta", "small", wrap=True)
        head.append(self.folder_label)

        actions = margins(box(False, 8), top=6)
        actions.append(button("Save current", "primary", self._capture,
                              tooltip="Keep the port's save folder as a named save"))
        actions.append(button("Import zip…", "secondary", self._import_zip))
        actions.append(button("Import folder…", "secondary", self._import_folder))
        actions.append(button("Open my saves folder", "ghost", self._open_folder))
        actions.append(button("Change folder…", "secondary", self._change_folder,
                              tooltip="Point this port's saves at the folder it really writes to"))
        actions.append(button("Use recipe folder", "ghost", self._reset_folder))
        actions.append(button("Open save folder", "ghost", self._open_save_folder))
        head.append(actions)

        self.status = margins(label("", "meta", "small", wrap=True), top=6)
        head.append(self.status)
        outer.append(head)

        content = margins(box(True, 0), 0, 24, 10, 24)
        body = scrolled(content)
        body.set_vexpand(True)
        outer.append(body)

        content.append(margins(label("YOUR SAVES", "h2"), bottom=6))
        self.slots_box = box(True, 0)
        content.append(self.slots_box)

        content.append(margins(label("PRE-MADE SAVES", "h2"), top=22, bottom=6))
        self.premade_box = box(True, 0)
        content.append(self.premade_box)

        self.auto_head = label("AUTOMATIC BACKUPS", "h2")
        self.auto_head.set_visible(False)
        content.append(margins(self.auto_head, top=22, bottom=6))
        self.auto_box = box(True, 0)
        content.append(self.auto_box)

        self.other_head = label("SAVES IN OTHER PORTS", "h2")
        self.other_head.set_visible(False)
        content.append(margins(self.other_head, top=22, bottom=6))
        self.other_box = box(True, 0)
        content.append(self.other_box)

        footer = margins(box(False, 8), 0, 24, 14, 24)
        footer.set_halign(Gtk.Align.END)
        footer.append(button("Close", "ghost", self.close))
        outer.append(footer)

        self._update_folder_line()
        self._reload()

    def _update_folder_line(self) -> None:
        folder = save_manager.save_folder(self.settings, self.effort.id, self.recipe)
        chosen = bool((getattr(self.settings, "save_overrides", None) or {}).get(self.effort.id))
        self.folder_label.set_text("Saves folder: " + folder + ("  (chosen by you)" if chosen else ""))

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
        if not items:
            self.slots_box.append(label("Nothing kept yet. “Save current” keeps this port's save "
                                        "folder as one.", "meta", wrap=True))
        for slot in items:
            self.slots_box.append(self._slot_row(slot))

        _clear(self.premade_box)
        premades = save_manager.premades(self.effort.id)
        if not premades:
            self.premade_box.append(label("No pre-made saves ship with this port.", "meta", wrap=True))
        for premade in premades:
            self.premade_box.append(self._premade_row(premade))

        # Automatic backups, newest first.
        _clear(self.auto_box)
        autos = save_manager.auto_backups(self.settings, self.effort.id)
        self.auto_head.set_visible(bool(autos))
        if autos:
            self.auto_head.set_text("AUTOMATIC BACKUPS \u00b7 " + str(len(autos)))
        for item in autos:
            self.auto_box.append(self._auto_row(item))

        # Saves the other ports keep, under the name they were saved with.
        _clear(self.other_box)
        others = save_manager.other_slots(self.settings, self.effort.id)
        self.other_head.set_visible(bool(others))
        if others:
            self.other_head.set_text("SAVES IN OTHER PORTS \u00b7 " + str(len(others)))
        for other in others:
            self.other_box.append(self._other_row(other))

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
        actions.append(button("Delete", "ghost", lambda: self._delete(slot)))
        card.append(actions)
        return card

    def _premade_row(self, premade: save_manager.PremadeSave) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        text.append(label(premade.name, "semibold", ellipsize=True))
        text.append(label(premade.detail, "meta", "small"))
        card.append(text)
        card.append(button("Add to my saves", "secondary", lambda: self._add_premade(premade)))
        return card

    def _auto_row(self, item: save_manager.AutoBackup) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        title = ("Automatic " + item.reason).strip() if item.reason else "Automatic backup"
        text.append(label(title, "semibold", ellipsize=True))
        text.append(label(item.detail, "meta", "small", wrap=True))
        card.append(text)
        actions = box(False, 4)
        actions.set_valign(Gtk.Align.CENTER)
        actions.append(button("Restore", "secondary", lambda: self._restore_auto(item)))
        actions.append(button("Export\u2026", "ghost", lambda: self._export_auto(item)))
        actions.append(button("Delete", "ghost", lambda: self._delete_auto(item)))
        card.append(actions)
        return card

    def _other_row(self, other: save_manager.OtherSlot) -> Gtk.Widget:
        card = margins(box(False, 8, "card", "savecard"), bottom=8)
        text = box(True, 2)
        text.set_hexpand(True)
        text.append(label(other.slot.name if other.slot else "", "semibold", ellipsize=True))
        detail = other.port_name + (" \u00b7 " + other.slot.detail if other.slot else "")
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
        store = Gtk.FileFilterStore()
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

    def _restore(self, slot: save_manager.SaveSlot) -> None:
        confirm(self, f"Replace this port's saves with “{slot.name}”?",
                "The saves in place now are kept as an export first. Close the port before restoring.",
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
                "The saves in place now are kept as an export first. Close the port before restoring.",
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
        win.set_default_size(470, -1)
        win.set_resizable(False)
        style_window(win)

        root = margins(box(True, 6), 18, 18, 14, 18)
        root.append(label(title, "semibold"))
        root.append(margins(label("NAME", "h2"), top=10))
        entry = Gtk.Entry()
        entry.set_text(name or "")
        root.append(entry)
        root.append(margins(label("NOTE (OPTIONAL)", "h2"), top=10))
        note_entry = Gtk.Entry()
        note_entry.set_text(note or "")
        root.append(note_entry)

        buttons = margins(box(False, 8), top=14)
        buttons.set_halign(Gtk.Align.END)

        def save(*_args) -> None:
            value = (entry.get_text() or "").strip()
            if not value:
                inform(win, "Name it first", "A save needs a name, so you can find it again.")
                return
            win.close()
            on_ok(value, (note_entry.get_text() or "").strip())

        entry.connect("activate", save)
        buttons.append(button("Cancel", "ghost", win.close))
        buttons.append(button("Save", "secondary", save))
        root.append(buttons)

        win.set_child(root)
        win.present()
        entry.grab_focus()
