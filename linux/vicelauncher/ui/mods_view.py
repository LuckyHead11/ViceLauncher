"""The Mods tab: PortWatch's catalogue, compatibility per installed port, and install/remove."""

from __future__ import annotations

import hashlib
import os
from typing import Dict, List, Optional
from urllib.parse import quote

from gi.repository import Gdk, GdkPixbuf, Gio, Gtk

from ..services import http, mods, paths, port_store, runners
from .widgets import background, box, button, confirm, divider, label, margins, open_uri, scrolled, style_window

SORTS = ("Most used", "Most stars", "Newest", "A to Z")


def build_ids(port_id: str) -> List[str]:
    # LarpCity's AMD release is its own tag; testers also answer on the main cnf build.
    return {"cnf-amd": ["larp-amd", "cnf"], "gimzzy": ["gimmzy"]}.get(port_id, [port_id])


def answer_for(mod: mods.Mod, port_id: str, name: str = "") -> Optional[mods.ModAnswer]:
    for build in build_ids(port_id):
        direct = mod.for_build(build)
        if direct is not None:
            return direct
    lowered = (name or "").strip().lower()
    return next((answer for answer in mod.ports
                 if lowered and answer.name.strip().lower() == lowered), None)


class ModsPage(Gtk.Stack):
    def __init__(self, settings, on_changed=None):
        super().__init__()
        self.settings = settings
        self.on_changed = on_changed
        self.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.set_transition_duration(140)
        self.add_css_class("modspage")
        self.all_mods: List[mods.Mod] = []
        self.ports = []
        self.loading = False
        self.sort_key = "used"
        self.port_key = ""
        self.search = ""
        self.open_detail: Optional[mods.Mod] = None

        self.list_page = Gtk.ScrolledWindow()
        self.list_page.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        inner = margins(box(True, 0), 26, 30, 30, 26)
        self.list_page.set_child(inner)
        self.add_named(self.list_page, "list")

        inner.append(label("PORTWATCH · COMMUNITY MODS", "colhead"))
        inner.append(margins(label("Mods", "sessiontitle"), top=4))
        self.hint = label("Reading the catalogue…", "meta", wrap=True)
        inner.append(margins(self.hint, top=5))

        toolbar = box(False, 10)
        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Search mods")
        self.search_entry.set_size_request(240, -1)
        self.search_entry.connect("search-changed", lambda *_: self._typed())
        toolbar.append(self.search_entry)

        self.sort_dd = Gtk.DropDown.new_from_strings(SORTS)
        self.sort_dd.connect("notify::selected", lambda *_: self._sort_changed())
        toolbar.append(self.sort_dd)

        self.port_dd = Gtk.DropDown.new_from_strings(["All mods"])
        self.port_dd.connect("notify::selected", lambda *_: self._sort_changed())
        toolbar.append(self.port_dd)

        custom = button("Add a mod file…", "secondary", self._custom_clicked)
        toolbar.append(custom)
        suggest = button("Suggest a mod", "secondary", self._suggest_clicked,
                         tooltip="Open a GitHub issue with the mod you want to see here")
        toolbar.append(suggest)
        refresh = button("Refresh", "ghost", lambda: self.refresh(force=True))
        toolbar.append(refresh)
        inner.append(margins(toolbar, top=12))

        self.cards = Gtk.FlowBox()
        self.cards.set_selection_mode(Gtk.SelectionMode.NONE)
        self.cards.set_min_children_per_line(1)
        self.cards.set_max_children_per_line(3)
        self.cards.set_homogeneous(False)
        self.cards.set_column_spacing(12)
        self.cards.set_row_spacing(12)
        self.cards.set_valign(Gtk.Align.START)
        inner.append(margins(self.cards, top=14))

        self.detail_scroll = Gtk.ScrolledWindow()
        self.detail_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.detail = margins(box(True, 0), 26, 30, 30, 26)
        self.detail_scroll.set_child(self.detail)
        self.add_named(self.detail_scroll, "detail")

    # ------------------------------------------------------------------ load

    def refresh(self, force: bool = False) -> None:
        if self.loading:
            return
        self.loading = True
        self.hint.set_text("Reading the catalogue…")
        self._load_ports()

        def work():
            return mods.load(force)

        def done(result):
            self.loading = False
            self.all_mods, offline, error = result
            if not self.all_mods:
                self.hint.set_text("The mod catalogue could not be read. Check the connection and press Refresh.")
            elif offline:
                self.hint.set_text(f"{len(self.all_mods)} mods, from the copy saved with the launcher.")
            else:
                self.hint.set_text(f"{len(self.all_mods)} mods from PortWatch · add one to an installed port.")
            self._fill_ports()
            self._render()

        def failed(ex):
            self.loading = False
            self.hint.set_text("The mod catalogue could not be read: " + str(ex))

        background(work, done, failed)

    def _load_ports(self) -> None:
        self.ports = []
        for entry in runners.all_entries():
            if port_store.port_exists(self.settings, entry.id):
                self.ports.append(entry)
        self.ports.sort(key=lambda r: (r.name or r.id).lower())

    def _fill_ports(self) -> None:
        keep = self.port_key
        names = ["All mods"] + ["Works on " + (p.name or p.id) for p in self.ports]
        self.port_dd.set_model(Gtk.StringList.new(names))
        index = 0
        for i, port in enumerate(self.ports, start=1):
            if port.id == keep:
                index = i
        self.port_dd.set_selected(index)

    # --------------------------------------------------------------- render

    def _port_id(self, index: int) -> str:
        return self.ports[index - 1].id if 1 <= index <= len(self.ports) else ""

    @staticmethod
    def _build_ids(port_id: str) -> List[str]:
        return build_ids(port_id)

    def _answer(self, mod: mods.Mod, port_id: str, name: str = ""):
        return answer_for(mod, port_id, name)

    def _typed(self) -> None:
        self.search = (self.search_entry.get_text() or "").strip().lower()
        self._render()

    def _sort_changed(self) -> None:
        self.sort_key = ("used", "stars", "new", "name")[max(0, min(3, self.sort_dd.get_selected()))]
        self.port_key = self._port_id(self.port_dd.get_selected())
        self._render()

    def _render(self) -> None:
        while self.cards.get_first_child() is not None:
            self.cards.remove(self.cards.get_first_child())
        chosen = next((p for p in self.ports if p.id == self.port_key), None)
        shown = []
        for mod in self.all_mods:
            if not mod.installable:
                continue
            if self.search and self.search not in mod.name.lower() \
                    and self.search not in mod.blurb.lower() \
                    and self.search not in mod.repo.lower():
                continue
            if chosen is not None and not (self._answer(mod, chosen.id, chosen.name) or mods.ModAnswer()).works:
                continue
            shown.append(mod)
        shown.sort(key={
            "stars": lambda m: -m.stars,
            "name": lambda m: m.name.lower(),
            "new": lambda m: -m.listed,
            "used": lambda m: -sum(p.yes for p in m.ports),
        }[self.sort_key])
        for mod in shown:
            self.cards.append(self._card(mod))
        if not shown and self.all_mods:
            self.cards.append(label("No mods match this search and port.", "meta"))

    def _load_image(self, url: str, area: Gtk.DrawingArea) -> None:
        if not url:
            return

        def work():
            key = hashlib.sha1(url.encode("utf-8")).hexdigest()
            dest = os.path.join(paths.local_root(), "cache", "mod-images", key)
            if not os.path.isfile(dest):
                os.makedirs(os.path.dirname(dest), exist_ok=True)
                http.download(url, dest, timeout=30)
            return dest

        def done(path):
            try:
                area._pixbuf = GdkPixbuf.Pixbuf.new_from_file(path)
                area.queue_draw()
            except Exception:  # noqa: BLE001 - a broken image keeps the gradient
                pass

        background(work, done, lambda _ex: None)

    def _banner(self, mod: mods.Mod, height: int = 96) -> Gtk.Widget:
        overlay = Gtk.Overlay()
        overlay.set_overflow(Gtk.Overflow.HIDDEN)
        overlay.set_size_request(1, height)

        area = Gtk.DrawingArea()
        area.add_css_class("modbanner")
        area.set_size_request(1, height)
        area.set_hexpand(True)
        area.set_valign(Gtk.Align.FILL)

        def draw(widget, cr, width, height_, _data=None):
            pix = getattr(widget, "_pixbuf", None)
            if pix is None:
                return
            tw, th = pix.get_width(), pix.get_height()
            if not tw or not th:
                return
            scale = max(width / tw, height_ / th)
            dw, dh = tw * scale, th * scale
            cr.save()
            cr.rectangle(0, 0, width, height_)
            cr.clip()
            cr.translate((width - dw) / 2, (height_ - dh) / 2)
            cr.scale(scale, scale)
            Gdk.cairo_set_source_pixbuf(cr, pix, 0, 0)
            cr.paint()
            cr.restore()

        area.set_draw_func(draw)
        self._load_image(mod.image, area)
        overlay.set_child(area)

        pills = box(False, 6, "modpills")
        pills.set_hexpand(True)
        pills.set_valign(Gtk.Align.START)
        margins(pills, top=8, left=10, right=10)
        category = mod.category[:1].upper() + mod.category[1:] if mod.category else ""
        pills.append(label(category, "modpill"))
        spacer = Gtk.Box()
        spacer.set_hexpand(True)
        pills.append(spacer)
        pills.append(label(f"★ {mod.stars}", "modpill"))
        overlay.add_overlay(pills)
        return overlay

    def _card(self, mod: mods.Mod) -> Gtk.Widget:
        card = Gtk.Button()
        card.add_css_class("modcard")
        card.set_hexpand(True)
        card.set_size_request(340, -1)
        card.set_valign(Gtk.Align.START)
        card.set_overflow(Gtk.Overflow.HIDDEN)
        card.connect("clicked", lambda *_: self._open(mod))

        content = box(True, 0)
        content.append(self._banner(mod, 104))

        body = box(True, 0, "modbody")
        body.append(label(mod.name, "cardtitle", ellipsize=True, max_chars=24))
        owner = mod.repo.split("/")[0] if "/" in mod.repo else mod.repo
        body.append(margins(label("by " + owner, "meta", ellipsize=True), top=2))
        body.append(margins(label(mod.blurb, "meta", wrap=True, max_chars=40), top=7))

        works = [p.name or p.id for p in self.ports
                 if (self._answer(mod, p.id, p.name) or mods.ModAnswer()).works]
        broken = [p.name or p.id for p in self.ports
                  if (self._answer(mod, p.id, p.name) or mods.ModAnswer()).broken]
        installed = [p.name or p.id for p in self.ports if mods.is_installed(p.id, mod.id)]
        if installed:
            # Installed mods keep a green ring wherever they are shown, so the grid reads at a glance.
            card.add_css_class("modcard-installed")
        if works:
            line = label("Works on " + ", ".join(works[:4]), "meta")
            line.add_css_class("success-text")
        elif broken:
            line = label("Reported broken on " + ", ".join(broken[:3]), "meta")
            line.add_css_class("danger-text")
        else:
            line = label("No installed port has a tester answer yet", "meta")
        body.append(margins(line, top=8))
        if installed:
            body.append(margins(label("Installed on " + ", ".join(installed), "meta"), top=4))
        content.append(body)
        card.set_child(content)
        return card

    # --------------------------------------------------------------- detail

    def _open(self, mod: mods.Mod) -> None:
        self.open_detail = mod
        for child in list(self.detail):
            self.detail.remove(child)
        self.set_visible_child_name("detail")

        back = button("←  All mods", "secondary", lambda: self.set_visible_child_name("list"),
                      tooltip="Back to the mod catalogue")
        back.set_halign(Gtk.Align.START)
        self.detail.append(margins(back, bottom=10))
        self.detail.append(margins(self._banner(mod, 190), bottom=14))
        self.detail.append(label(mod.name, "sessiontitle", wrap=True))
        category = mod.category[:1].upper() + mod.category[1:] if mod.category else ""
        self.detail.append(margins(label(f"{category} · {mod.stars} stars · {mod.licence}", "meta"), top=6))
        self.detail.append(margins(label(mod.lead or mod.blurb, "meta", wrap=True), top=10))
        if mod.summary and mod.summary != mod.lead:
            self.detail.append(margins(label(mod.summary, "meta", wrap=True), top=8))

        link = button("Open on GitHub", "secondary",
                      lambda: Gio.AppInfo.launch_default_for_uri("https://github.com/" + mod.repo, None))
        link.set_halign(Gtk.Align.START)
        self.detail.append(margins(link, top=12))

        if not mod.installable:
            self.detail.append(margins(label(
                "This is a launcher or tool, not a mod that drops into a port, so it is opened from its repository.",
                "meta", wrap=True), top=14))
            return

        self.detail.append(margins(label("COMPATIBILITY", "colhead"), top=20))
        positions: Dict[str, int] = {}
        grid = Gtk.Grid(column_spacing=12, row_spacing=5)
        row = 0
        for port in self.ports:
            answer = self._answer(mod, port.id, port.name)
            grid.attach(margins(label(port.name or port.id, "sessionfact"), right=10), 0, row, 1, 1)
            if answer is None:
                text, cls = "Not listed for this port", "meta"
            elif answer.works:
                text = f"Works · {answer.yes} of {answer.n} testers" + ("" if answer.confirmed else " (early)")
                cls = "meta success-text"
            elif answer.broken:
                text, cls = f"Reported broken · {answer.yes} of {answer.n}", "meta danger-text"
            else:
                text, cls = f"Testing · {answer.yes} of {answer.n}", "meta"
            grid.attach(label(text, cls), 1, row, 1, 1)
            if answer is not None and answer.works:
                positions[port.id] = row
            row += 1
        if not self.ports:
            self.detail.append(label("No port is installed yet. Install one, then come back.", "meta"))
        self.detail.append(margins(grid, top=8))

        targets = [p for p in self.ports if p.id in positions]
        self.detail.append(margins(label("INSTALL INTO", "colhead"), top=14))
        chosen = Gtk.DropDown.new_from_strings([p.name or p.id for p in targets] or
                                               ["No installed port is listed as working"])
        chosen.set_sensitive(bool(targets))
        chosen.set_hexpand(False)
        chosen.set_size_request(260, -1)
        if targets:
            chosen.set_selected(0)
        self.detail.append(margins(chosen, top=14))

        status = label("", "meta", wrap=True)
        self.detail.append(margins(status, top=8))

        actions = box(False, 8)
        install = Gtk.Button(label="Download and add")
        install.add_css_class("success")
        install.set_sensitive(bool(targets))
        remove = button("Remove", "ghost")
        remove.set_sensitive(False)
        actions.append(install)
        actions.append(remove)
        self.detail.append(margins(actions, top=10))

        def target_id() -> str:
            index = chosen.get_selected()
            return targets[index].id if 0 <= index < len(targets) else ""

        def sync() -> None:
            port_id = target_id()
            entry = next((m for m in mods.installed()
                          if str(m.get("port", "")).lower() == port_id.lower()
                          and str(m.get("mod", "")).lower() == mod.id.lower()), None)
            current = str((entry or {}).get("version") or "")
            update = bool(entry) and bool(mod.release) and current.lower() != mod.release.lower()
            install.set_label("Update" if update else ("Reinstall" if entry else "Download and add"))
            remove.set_sensitive(bool(entry))
            status.set_text(f"Installed ({current})" + (f" · {mod.release} available" if update else "")
                            if entry else "")

        def install_clicked(_b) -> None:
            port_id = target_id()
            if not port_id:
                return
            install.set_sensitive(False)
            install.set_label("Downloading…")
            status.set_text("")

            def work():
                return mods.install(self.settings, mod, port_id)

            def done(result):
                files, skipped, folder, version = result
                install.set_sensitive(True)
                status.set_text(f"{files} file(s) added to {folder} ({version})."
                                + (f" {skipped} file(s) already belonged to another mod." if skipped else ""))
                sync()
                self._render()
                if self.on_changed is not None:
                    self.on_changed()

            def failed(ex):
                install.set_sensitive(True)
                sync()
                status.set_text("Could not install: " + str(ex))

            background(work, done, failed)

        def remove_clicked(_b) -> None:
            port_id = target_id()
            if not port_id:
                return
            removed = mods.remove(self.settings, port_id, mod.id)
            status.set_text(f"Removed {removed} file(s).")
            sync()
            self._render()
            if self.on_changed is not None:
                self.on_changed()

        chosen.connect("notify::selected", lambda *_: sync())
        install.connect("clicked", install_clicked)
        remove.connect("clicked", remove_clicked)
        sync()

    # --------------------------------------------------------------- custom

    def _suggest_clicked(self) -> None:
        body = quote("**Mod name:**\n\n**Port and build it is for:**\n\n"
                     "**Link** (release page, GitHub, Nexus, Discord upload):\n\n**What it does:**\n")
        open_uri(self.get_root(), "https://github.com/LuckyHead11/ViceLauncher/issues/new"
                                  "?title=" + quote("[Mod Suggestion] ") + "&body=" + body)

    def _custom_clicked(self) -> None:
        if not self.ports:
            self.hint.set_text("Install a port first, then add a mod to it.")
            return
        dialog = Gtk.FileDialog(title="Choose a mod file or zip")
        filters = Gtk.FileFilter()
        filters.set_name("Mods")
        for pattern in ("*.zip", "*.dll", "*.asi", "*.luau"):
            filters.add_pattern(pattern)
        store = Gtk.FileFilterStore()
        store.append(filters)
        dialog.set_filters(store)
        dialog.open(self.get_root(), None, self._file_chosen)

    def _file_chosen(self, dialog, result) -> None:
        try:
            file = dialog.open_finish(result)
        except Exception:  # noqa: BLE001 - the user closed the dialog
            return
        path = file.get_path() if file is not None else None
        if not path:
            return
        port_id = self._port_id(self.port_dd.get_selected())
        if not port_id:
            self.hint.set_text("Pick a port under SHOW first, then add the file to it.")
            return
        name = os.path.splitext(os.path.basename(path))[0]
        try:
            files, skipped, folder, _version = mods.install_custom(self.settings, port_id, path, name)
            self.hint.set_text(f"{files} file(s) added to {folder}."
                               + (f" {skipped} already belonged to another mod." if skipped else ""))
            self._render()
        except Exception as ex:  # noqa: BLE001
            self.hint.set_text("Could not add that file: " + str(ex))


class PortModsWindow(Gtk.Window):
    """The mods for one port: what is installed here, and what testers say works on it."""

    def __init__(self, parent, settings, port, on_changed=None):
        super().__init__(transient_for=parent, modal=False, title="Mods - " + (port.name or port.id))
        style_window(self)
        self.add_css_class("vl")
        self.settings = settings
        self.port = port
        self.on_changed = on_changed
        self.set_default_size(720, 640)

        root = margins(box(True, 0), 20, 22, 18, 22)
        root.append(label("MODS FOR", "colhead"))
        root.append(margins(label(port.name or port.id, "sessiontitle"), top=4))
        self.hint = label("Only mods the PortWatch testers say work on this port, plus everything "
                          "already installed here. Green rows are installed.", "meta", wrap=True)
        root.append(margins(self.hint, top=5))

        self.list = box(True, 0)
        self.list.set_valign(Gtk.Align.START)
        self.list_page = scrolled(self.list)
        self.list_page.set_vexpand(True)
        root.append(margins(self.list_page, top=12))

        foot = box(False, 8)
        spacer = Gtk.Box()
        spacer.set_hexpand(True)
        foot.append(spacer)
        foot.append(button("Close", "secondary", lambda: self.close()))
        root.append(margins(foot, top=10))
        self.set_child(root)
        self._fill()

    def _fill(self) -> None:
        while self.list.get_first_child() is not None:
            self.list.remove(self.list.get_first_child())
        self.hint.set_text("Reading the catalogue...")
        catalogue, _offline, error = mods.load()
        if not catalogue:
            self.hint.set_text("The mod catalogue could not be read: " + (error or "no answer"))
            return

        port = self.port
        installed = [m for m in mods.installed()
                     if str(m.get("port", "")).lower() == port.id.lower()]
        installed_ids = {str(m.get("mod", "")).lower() for m in installed}
        works = [m for m in catalogue
                 if m.installable and getattr(answer_for(m, port.id, port.name or ""), "works", False)]

        self.list.append(self._section("INSTALLED ON THIS PORT", len(installed)))
        if not installed:
            self.list.append(label("Nothing installed on this port yet. Add one below.", "meta"))
        for entry in installed:
            self.list.append(self._installed_row(entry))

        self.list.append(margins(self._section("WORKS ON THIS PORT", len(works)), top=14))
        if not works:
            self.list.append(label("No mod in the catalogue has a working tester answer for this port yet.",
                                   "meta"))
        for mod in works:
            self.list.append(self._mod_row(mod, mod.id.lower() in installed_ids))

        self.hint.set_text(f"{len(installed)} installed - {len(works)} work here")

    def _section(self, text: str, count: int) -> Gtk.Widget:
        row = box(False, 0)
        spacer = Gtk.Box()
        spacer.set_hexpand(True)
        row.append(label(text, "colhead"))
        row.append(spacer)
        row.append(label(str(count), "meta"))
        return margins(row, top=4, bottom=6)

    def _row(self, title: str, subtitle: str, installed: bool) -> Gtk.Box:
        art = box(False, 10, "portmodsrow", *(["installed"] if installed else []))
        text = box(True, 0)
        text.set_hexpand(True)
        text.append(label(title, "semibold", ellipsize=True))
        text.append(margins(label(subtitle, "meta", ellipsize=True), top=2))
        art.append(text)
        return art

    def _installed_row(self, entry: dict) -> Gtk.Widget:
        name = str(entry.get("name") or entry.get("mod") or "Mod")
        version = str(entry.get("version") or "")
        mod_id = str(entry.get("mod") or "")
        row = self._row(name, "Installed" + (" - " + version if version else ""), True)
        remove = button("Uninstall", "secondary")
        remove.set_valign(Gtk.Align.CENTER)

        def asked(ok: bool) -> None:
            if not ok:
                return
            mods.remove(self.settings, self.port.id, mod_id)
            self._changed()

        remove.connect("clicked", lambda _b: confirm(
            self, "Uninstall " + name + "?",
            "Its files are deleted from this port's mods folder.", "Uninstall", asked))
        row.append(remove)
        return margins(row, bottom=6)

    def _mod_row(self, mod: mods.Mod, installed: bool) -> Gtk.Widget:
        category = mod.category[:1].upper() + mod.category[1:] if mod.category else "Mod"
        row = self._row(mod.name, category + (" - installed here" if installed else " - works here"), installed)
        action = button("Reinstall" if installed else "Add", "success")
        action.set_valign(Gtk.Align.CENTER)

        def clicked(_b) -> None:
            action.set_sensitive(False)
            action.set_label("Adding...")

            def work():
                return mods.install(self.settings, mod, self.port.id)

            def done(result):
                files, skipped, folder, _version = result
                self.hint.set_text(f"{files} file(s) added to {folder}."
                                   + (f" {skipped} already belonged to another mod." if skipped else ""))
                self._changed()

            def failed(ex):
                action.set_sensitive(True)
                action.set_label("Reinstall" if installed else "Add")
                self.hint.set_text("Could not add " + mod.name + ": " + str(ex))

            background(work, done, failed)

        action.connect("clicked", clicked)
        row.append(action)
        return margins(row, bottom=6)

    def _changed(self) -> None:
        self._fill()
        if self.on_changed is not None:
            self.on_changed()
