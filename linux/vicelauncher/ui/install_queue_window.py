"""InstallQueueWindow: the GTK twin of the Windows install/update queue."""

from __future__ import annotations

from typing import Callable, List, Optional

from gi.repository import Gtk

from .widgets import box, button, count_text, fit_to_screen, label, margins, scrolled, style_window


class InstallQueueWindow(Gtk.Window):
    def __init__(self, parent: Gtk.Window, queue: List[str], verb: str,
                 name_for: Callable[[str], str], on_pause: Callable[[], bool],
                 on_skip: Callable[[], None], on_stop: Callable[[], None]) -> None:
        super().__init__(title=f"{verb} queue")
        style_window(self)
        self.set_transient_for(parent)
        self.set_application(parent.get_application())
        self.set_modal(False)
        fit_to_screen(self, 460, 500)
        self.queue = queue
        self.verb = verb
        self._name_for = name_for
        self._on_pause = on_pause
        self._on_skip = on_skip
        self._on_stop = on_stop
        self._closed_intentionally = False
        self._selected = 0

        root = margins(box(True, 8), 18, 20, 14, 20)
        root.append(label(f"{verb} queue", "h-big"))
        self.current = label(f"{verb}ing the queue…", "meta", wrap=True)
        root.append(self.current)
        self.progress = Gtk.ProgressBar()
        self.progress.set_visible(False)
        root.append(self.progress)

        self.listbox = Gtk.ListBox()
        self.listbox.add_css_class("ports")
        self.listbox.set_selection_mode(Gtk.SelectionMode.SINGLE)
        self.listbox.connect("row-selected", self._row_selected)
        self.list_scroll = scrolled(self.listbox)
        self.list_scroll.set_vexpand(True)
        root.append(self.list_scroll)
        root.append(label("The first one runs next. Move things up or down before they start; "
                          "skipping stops the one running now.", "meta", "small", wrap=True))

        controls = box(False, 8)
        self.pause_button = button("Pause", "secondary", self._pause)
        controls.append(self.pause_button)
        controls.append(button("Skip current", "secondary", lambda: self._on_skip()))
        root.append(controls)
        nav = box(False, 8)
        nav.set_halign(Gtk.Align.END)
        nav.append(button("Up", "ghost", lambda: self._move(-1)))
        nav.append(button("Down", "ghost", lambda: self._move(1)))
        nav.append(button("Stop queue", "danger", self._stop))
        root.append(nav)
        self.set_child(root)
        self.connect("close-request", self._close_request)
        self._refresh_list()

    def _refresh_list(self) -> None:
        while self.listbox.get_first_child() is not None:
            self.listbox.remove(self.listbox.get_first_child())
        for index, pid in enumerate(self.queue):
            row = Gtk.ListBoxRow()
            row.queue_index = index
            row.pid = pid
            row.set_child(margins(label(self._name_for(pid), "semibold", ellipsize=True), 8, 10, 6, 10))
            self.listbox.append(row)
        if self.queue:
            self._selected = max(0, min(self._selected, len(self.queue) - 1))
            self.listbox.select_row(self.listbox.get_row_at_index(self._selected))

    def _row_selected(self, _box, row) -> None:
        if row is not None:
            self._selected = row.queue_index

    def _move(self, offset: int) -> None:
        index = self._selected
        target = index + offset
        if index < 0 or target < 0 or target >= len(self.queue):
            return
        self.queue[index], self.queue[target] = self.queue[target], self.queue[index]
        self._selected = target
        self._refresh_list()

    def _pause(self) -> None:
        paused = self._on_pause()
        self.pause_button.set_label("Resume" if paused else "Pause")

    def _stop(self) -> None:
        self._closed_intentionally = True
        self._on_stop()
        self.close()

    def _close_request(self, *_args):
        if not self._closed_intentionally:
            self._closed_intentionally = True
            self._on_stop()
        return False

    def set_current(self, name: Optional[str], remaining: int) -> None:
        if name is None:
            self.current.set_text("Nothing left in the queue.")
            return
        self.current.set_text(f"{self.verb}ing {name}. {count_text(remaining, 'more')} after it.")

    def set_progress(self, percent: Optional[float], detail: str) -> None:
        self.progress.set_visible(True)
        if percent is None:
            self.progress.set_indeterminate(True)
        else:
            self.progress.set_indeterminate(False)
            self.progress.set_fraction(max(0.0, min(1.0, (percent or 0) / 100.0)))
        if detail:
            self.current.set_text(detail)

    def finish(self) -> None:
        self._closed_intentionally = True
        self.close()
