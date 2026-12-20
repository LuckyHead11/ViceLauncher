"""The Mods tab: PortWatch's catalogue, compatibility per installed port, and install/remove."""

from __future__ import annotations

import hashlib
import os
from typing import Dict, List, Optional
from urllib.parse import quote

from gi.repository import Gdk, GdkPixbuf, Gio, Gtk

from ..services import activity, http, mods, paths, port_store, runners
from .widgets import (Bar, background, box, button, chip, confirm, count_text, divider, label, margins, open_uri, style_window, ui)

SORTS = ("Most used", "Most stars", "Newest", "A to Z")


def mod_web_url(repo: str) -> str:
    text = (repo or "").strip()
    if not text:
        return ""
    if "://" in text:
        return text
    parts = text.split("/")
    if len(parts) >= 3 and "." in parts[0]:
        return "https://" + text
    if text.startswith("rad:"):
        return text
    return "https://github.com/" + text


def build_ids(port_id: str) -> List[str]:
    # LarpCity's AMD release is its own tag; testers also answer on the main cnf build.
    return {"cnf-amd": ["larp-amd", "cnf"], "gimzzy": ["gimmzy"]}.get(port_id, [port_id])


def _rank(answer) -> int:
    if answer is None:
        return 2
    if answer.works:
        return 0
    return 3 if answer.broken else 1


def _status(answer):
    """(text, text class, dot class) for one port's tester answer."""
    if answer is None:
        return "Not tested", "", "muted"
    if answer.works:
        early = "" if answer.confirmed else " early"
        return f"Works \u00b7 {answer.yes}/{answer.n}{early}", "success-text", "success"
    if answer.broken:
        return f"Reported broken \u00b7 {answer.yes}/{answer.n}", "danger-text", "danger"
    return f"Testing \u00b7 {answer.yes}/{answer.n}", "warn-text", "warn"


def _rank(answer) -> int:
    if answer is None:
        return 2
    if answer.works:
        return 0
    return 3 if answer.broken else 1


def _status(answer):
    """(text, text class, dot class) for one port's tester answer."""
    if answer is None:
        return "Not tested", "", "muted"
    if answer.works:
        early = "" if answer.confirmed else " early"
        return f"Works \u00b7 {answer.yes}/{answer.n}{early}", "success-text", "success"
    if answer.broken:
        return f"Reported broken \u00b7 {answer.yes}/{answer.n}", "danger-text", "danger"
    return f"Testing \u00b7 {answer.yes}/{answer.n}", "warn-text", "warn"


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

        self.summary_outer = box(True, 0, "summarycard")
        self.summary_outer.set_hexpand(True)
        self.summary_row = box(False, 20)
        self.summary_outer.append(self.summary_row)
        inner.append(margins(self.summary_outer, top=12))

        toolbar = Gtk.FlowBox()
        toolbar.set_selection_mode(Gtk.SelectionMode.NONE)
        toolbar.set_min_children_per_line(1)
        toolbar.set_max_children_per_line(6)
        toolbar.set_homogeneous(False)
        toolbar.set_column_spacing(10)
        toolbar.set_row_spacing(8)

        def field(caption: str, widget: Gtk.Widget) -> Gtk.Widget:
            col = box(True, 3)
            col.append(label(caption, "colhead"))
            col.append(widget)
            return col

        self.search_entry = Gtk.SearchEntry()
        self.search_entry.set_placeholder_text("Search mods")
        self.search_entry.set_size_request(240, -1)
        self.search_entry.set_hexpand(True)
        self.search_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Search mods"])
        self.search_entry.connect("search-changed", lambda *_: self._typed())
        toolbar.append(field("SEARCH", self.search_entry))

        self.sort_dd = Gtk.DropDown.new_from_strings(SORTS)
        self.sort_dd.update_property([Gtk.AccessibleProperty.LABEL], ["Sort mods"])
        self.sort_dd.connect("notify::selected", lambda *_: self._sort_changed())
        toolbar.append(field("SORT", self.sort_dd))

        self.port_dd = Gtk.DropDown.new_from_strings(["All mods"])
        self.port_dd.update_property([Gtk.AccessibleProperty.LABEL], ["Show mods for port"])
        self.port_dd.connect("notify::selected", lambda *_: self._sort_changed())
        toolbar.append(field("SHOW", self.port_dd))

        custom = button("Add a mod file\u2026", "secondary", self._custom_clicked)
        toolbar.append(field(" ", custom))
        suggest = button("Suggest a mod", "secondary", self._suggest_clicked,
                         tooltip="Open a GitHub issue with the mod you want to see here")
        toolbar.append(field(" ", suggest))
        refresh = button("Refresh", "ghost", lambda: self.refresh(force=True))
        toolbar.append(field(" ", refresh))
        inner.append(margins(toolbar, top=12))

        self.cards = Gtk.FlowBox()
        self.cards.set_selection_mode(Gtk.SelectionMode.NONE)
        self.cards.set_min_children_per_line(1)
        self.cards.set_max_children_per_line(3)
        self.cards.set_homogeneous(True)
        self.cards.set_column_spacing(12)
        self.cards.set_row_spacing(12)
        self.cards.set_valign(Gtk.Align.START)
        self.count_label = label("", "colhead")
        self.count_label.set_visible(False)
        inner.append(margins(self.count_label, top=14))
        inner.append(self.cards)

        self.detail_scroll = Gtk.ScrolledWindow()
        self.detail_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.detail = margins(box(True, 0), 26, 30, 30, 26)
        self.detail_scroll.set_child(self.detail)
        self.add_named(self.detail_scroll, "detail")

    # ------------------------------------------------------------------ load

    def refresh(self, force: bool = False) -> None:
        if self.loading:
            return
        # The catalogue and its cards stay on the page: a tab switch shows them again, it does
        # not re-parse 110 mods and rebuild every card.
        if self.all_mods and not force:
            return
        self.loading = True
        self.hint.set_text("Reading the catalogue…")
        task = activity.start("Refreshing mod catalogue", "Reading PortWatch's mod list…")
        self._load_ports()

        def work():
            return mods.load(force)

        def done(result):
            self.loading = False
            self.all_mods, offline, error = result
            activity.complete(task, f"{len(self.all_mods)} mods listed")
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
            activity.fail(task, str(ex))
            self.hint.set_text("The mod catalogue could not be read: " + str(ex))

        background(work, done, failed)

    def _load_ports(self) -> None:
        # A folder is not an install: an uninstalled or failed port can leave one behind. Only a
        # port whose state says it is ready counts, which is what "the ports I have" means.
        def installed(pid: str) -> bool:
            return (port_store.port_exists(self.settings, pid)
                    and port_store.load_state(self.settings, pid).is_ready)

        self.ports = []
        for entry in runners.all_entries():
            if installed(entry.id):
                self.ports.append(entry)
        # A port with a recipe but no tracker or runner entry still lives in the ports folder.
        known = {(p.id or "").lower() for p in self.ports}
        try:
            for name in os.listdir(paths.workspace(self.settings)):
                if name.lower() in known or not installed(name):
                    continue
                entry = runners.find(name)
                self.ports.append(runners.RunnerEntry(id=name, name=entry.name if entry else name))
        except OSError:
            pass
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

    def show_port(self, port_id: str) -> None:
        """Open the catalogue already limited to one port's working mods."""
        self.port_key = port_id
        self.search_entry.set_text("")
        self._load_ports()
        self._fill_ports()
        self._sort_changed()
        self.list_page.get_vadjustment().set_value(0)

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
        self._render_summary()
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
        self.count_label.set_visible(bool(shown) or bool(chosen))
        self.count_label.set_text(f"MODS FOR {chosen.name or chosen.id} \u00b7 {len(shown)} SHOWN".upper()
                                  if chosen is not None else f"ALL MODS \u00b7 {len(shown)} SHOWN")
        if not shown and self.all_mods:
            empty = box(True, 8, "card")
            empty.append(label(f"No mod works on {chosen.name or chosen.id} yet."
                               if chosen is not None else "No mods match this search and port.", "h-big",
                               wrap=True))
            empty.append(label("Change the search or SHOW filter, or refresh the catalogue.",
                               "meta", wrap=True))
            refresh = button("Refresh catalogue", "secondary", lambda: self.refresh(force=True))
            refresh.set_halign(Gtk.Align.START)
            empty.append(margins(refresh, top=8))
            self.cards.append(empty)

    def _render_summary(self) -> None:
        while self.summary_row.get_first_child() is not None:
            self.summary_row.remove(self.summary_row.get_first_child())
        all_mods = [m for m in self.all_mods if m.installable]
        works = sum(1 for m in all_mods
                    if any((self._answer(m, p.id, p.name or "") or mods.ModAnswer()).works
                           for p in self.ports))
        entries = mods.installed()
        with_mods = len({str(m.get("port", "")).lower() for m in entries})
        cells = (
            (str(len(all_mods)), "INSTALLABLE MODS", "accent-text"),
            (str(works), "WORK ON YOUR PC", "success-text"),
            (str(len(entries)), "INSTALLED", "text"),
            (str(with_mods), "PORT WITH MODS" if with_mods == 1 else "PORTS WITH MODS", "muted"),
        )
        for value, caption, colour in cells:
            cell = box(True, 1)
            cell.set_hexpand(True)
            v = label(value, "h-big", "mono")
            v.add_css_class(colour)
            cell.append(v)
            cell.append(label(caption, "colhead"))
            self.summary_row.append(cell)

    def _load_image(self, url: str, area: Gtk.DrawingArea) -> None:
        if not url:
            return
        pixbuf = getattr(self, "_pixbufs", {}).get(url)
        if pixbuf is not None:
            area._pixbuf = pixbuf
            area.queue_draw()
            return
        if not hasattr(self, "_pixbufs"):
            self._pixbufs = {}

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
                self._pixbufs[url] = area._pixbuf
                area.queue_draw()
            except Exception:  # noqa: BLE001 - a broken image keeps the gradient
                pass

        background(work, done, lambda _ex: None)

    def _banner(self, mod: mods.Mod, height: int = 96, pills: bool = True) -> Gtk.Widget:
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
        pills.append(label(category, "modpill", selectable=False))
        spacer = Gtk.Box()
        spacer.set_hexpand(True)
        pills.append(spacer)
        pills.append(label(f"★ {mod.stars}", "modpill", selectable=False))
        overlay.add_overlay(pills)
        return overlay

    def _card(self, mod: mods.Mod) -> Gtk.Widget:
        card = Gtk.Button()
        card.add_css_class("modcard")
        card.set_hexpand(True)
        card.set_vexpand(True)
        card.set_size_request(340, -1)
        card.set_valign(Gtk.Align.FILL)
        card.set_overflow(Gtk.Overflow.HIDDEN)
        card.connect("clicked", lambda *_: self._open(mod))

        content = box(True, 0)
        content.append(self._banner(mod, 104))

        body = box(True, 0, "modbody")
        body.append(label(mod.name, "cardtitle", ellipsize=True, max_chars=24, selectable=False))
        owner = mod.repo.split("/")[0] if "/" in mod.repo else mod.repo
        body.append(margins(label("by " + owner, "meta", ellipsize=True, selectable=False), top=2))
        blurb = label(mod.blurb, "meta", wrap=True, max_chars=40, ellipsize=True, selectable=False)
        blurb.set_lines(3)
        blurb.set_tooltip_text(mod.blurb)
        body.append(margins(blurb, top=7))

        works = [p.name or p.id for p in self.ports
                 if (self._answer(mod, p.id, p.name) or mods.ModAnswer()).works]
        broken = [p.name or p.id for p in self.ports
                  if (self._answer(mod, p.id, p.name) or mods.ModAnswer()).broken]
        installed = [p.name or p.id for p in self.ports if mods.is_installed(p.id, mod.id)]
        if installed:
            # Installed mods keep a green ring wherever they are shown, so the grid reads at a glance.
            card.add_css_class("modcard-installed")
        if works:
            text = "Works on " + ", ".join(works[:4])
            line = label(text, "meta", ellipsize=True, max_chars=40, selectable=False)
            line.add_css_class("success-text")
        elif broken:
            text = "Reported broken on " + ", ".join(broken[:3])
            line = label(text, "meta", ellipsize=True, max_chars=40, selectable=False)
            line.add_css_class("danger-text")
        else:
            text = "No installed port has a tester answer yet"
            line = label(text, "meta", ellipsize=True, max_chars=40, selectable=False)
        line.set_tooltip_text(text)
        body.append(margins(line, top=8))
        if installed:
            installed_text = "Installed on " + ", ".join(installed)
            installed_line = label(installed_text, "meta", ellipsize=True, max_chars=40, selectable=False)
            installed_line.set_tooltip_text(installed_text)
            body.append(margins(installed_line, top=4))
        content.append(body)
        card.set_child(content)
        return card

    # --------------------------------------------------------------- detail

    def _open(self, mod: mods.Mod) -> None:
        self.open_detail = mod
        for child in list(self.detail):
            self.detail.remove(child)
        self.set_visible_child_name("detail")

        # ---- top row: back on the left, the repository on the right ----
        top = box(False, 0)
        back = button("\u2190  All mods", "secondary", lambda: self.set_visible_child_name("list"),
                      tooltip="Back to the mod catalogue")
        top.append(back)
        spacer = Gtk.Box()
        spacer.set_hexpand(True)
        top.append(spacer)
        raw = (mod.repo or "").strip()
        host = raw.split("/", 1)[0].lower() if "://" in raw or ("." in raw.split("/", 1)[0]) else ""
        is_github = not raw.startswith("rad:") and (not host or host.endswith("github.com"))
        top.append(button("Open on GitHub" if is_github else "Open repository", "secondary",
                          lambda: open_uri(self.get_root(), mod_web_url(mod.repo))))
        self.detail.append(margins(top, bottom=14))

        # ---- hero: banner, name, facts ----
        hero = box(True, 0, "detailcard")
        hero.set_overflow(Gtk.Overflow.HIDDEN)
        hero.append(self._banner(mod, 190, pills=False))
        hero_body = margins(box(True, 0), 20, 20, 18, 20)
        hero_body.append(label(mod.name, "sessiontitle", wrap=True))
        chips = box(False, 6)
        category = mod.category[:1].upper() + mod.category[1:] if mod.category else ""
        if category:
            chips.append(chip(category))
        if mod.stars:
            chips.append(chip(f"\u2605 {mod.stars}"))
        if mod.licence:
            chips.append(chip(mod.licence))
        if mod.release:
            chips.append(chip(mod.release))
        hero_body.append(margins(chips, top=10))
        lead = mod.lead or mod.blurb
        if lead:
            hero_body.append(margins(label(lead, "meta", wrap=True), top=12))
        hero.append(hero_body)
        self.detail.append(margins(hero, bottom=14))

        if not mod.installable:
            self.detail.append(margins(label(
                "This is a launcher or tool, not a mod that drops into a port, so it is opened from its repository.",
                "meta", wrap=True), bottom=10))
            return

        rule = mods.rule_for(mod.id)
        if rule and rule.get("kind") in ("manual", "external", "no-release"):
            self.detail.append(margins(label(
                mods.blocked_reason(rule) + " Use Open on GitHub for its own instructions.",
                "meta", wrap=True), bottom=10))
            return

        columns = box(False, 16)
        left = box(True, 0)
        left.set_hexpand(True)
        right = box(True, 0)
        right.set_size_request(330, -1)
        columns.append(left)
        columns.append(right)
        self.detail.append(columns)

        # ---- about ----
        about, about_body = self._detail_card("ABOUT")
        about_body.append(label(mod.summary if mod.summary and mod.summary != mod.lead
                                else (mod.blurb or "No description in the catalogue."), "meta", wrap=True))
        left.append(margins(about, bottom=12))

        # ---- compatibility, best first, two pairs to a row ----
        compat, compat_body = self._detail_card("COMPATIBILITY")
        if not self.ports:
            compat_body.append(label("No port is installed yet. Install one, then come back.", "meta", wrap=True))
        else:
            ranked = sorted(self.ports,
                            key=lambda p: (_rank(self._answer(mod, p.id, p.name)), (p.name or p.id).lower()))
            grid = Gtk.Grid(column_spacing=18, row_spacing=7)
            for i, port in enumerate(ranked):
                answer = self._answer(mod, port.id, port.name)
                cell = box(False, 7)
                dot = Gtk.Box()
                dot.add_css_class("statusdot")
                dot.add_css_class(_status(answer)[2])
                dot.set_valign(Gtk.Align.CENTER)
                cell.append(dot)
                cell.append(label(port.name or port.id, "sessionfact", ellipsize=True))
                status_text, status_cls, _dot = _status(answer)
                cell.append(label(status_text, ("meta " + status_cls).strip(), xalign=1))
                holder = Gtk.Box()
                holder.append(cell)
                holder.set_hexpand(True)
                grid.attach(holder, i % 2, i // 2, 1, 1)
            compat_body.append(grid)
        left.append(margins(compat, bottom=12))

        # ---- install ----
        install_card, install_body = self._detail_card("INSTALL")
        install_body.append(label("Pick the port this mod should go into." if self.ports
                                  else "Install a port first; the mod goes into that port's own mods folder.",
                                  "meta", wrap=True))
        ranked_ports = sorted(self.ports,
                              key=lambda p: (_rank(self._answer(mod, p.id, p.name)), (p.name or p.id).lower()))
        chosen = Gtk.DropDown.new_from_strings([p.name or p.id for p in ranked_ports] or ["No port installed"])
        chosen.set_sensitive(bool(ranked_ports))
        if ranked_ports:
            chosen.set_selected(0)
        install_body.append(margins(chosen, top=12))
        port_note = label("", "meta", wrap=True)
        install_body.append(margins(port_note, top=8))

        install = Gtk.Button(label="Download and add")
        install.add_css_class("success")
        install.set_sensitive(bool(ranked_ports))
        install_body.append(margins(install, top=12))
        remove = button("Remove from this port", "danger")
        remove.set_sensitive(False)
        install_body.append(margins(remove, top=6))
        progress = Bar("bar4")
        progress.set_visible(False)
        install_body.append(margins(progress.widget, top=6))
        status = label("", "meta", wrap=True)
        install_body.append(margins(status, top=10))
        if rule and rule.get("note"):
            install_body.append(margins(label(str(rule["note"]), "meta", "small", wrap=True), top=8))
        right.append(margins(install_card, bottom=12))

        # ---- details ----
        details, details_body = self._detail_card("DETAILS")
        for key, value in (("Category", category), ("Stars", str(mod.stars or "")),
                           ("Licence", mod.licence), ("Repository", mod.repo), ("Release", mod.release)):
            if not value:
                continue
            row = box(False, 8)
            key_label = label(key, "meta")
            key_label.set_size_request(86, -1)
            row.append(key_label)
            row.append(label(value, "meta", wrap=True))
            details_body.append(row)
        right.append(details)

        def target_port():
            index = chosen.get_selected()
            return ranked_ports[index] if 0 <= index < len(ranked_ports) else None

        def _set_status(text: str, cls: str = "") -> None:
            for c in ("success-text", "danger-text", "warn-text"):
                status.remove_css_class(c)
            if cls:
                status.add_css_class(cls)
            status.set_text(text)

        working = False

        def sync() -> None:
            port = target_port()
            entry = None
            if port is not None:
                entry = next((m for m in mods.installed()
                              if str(m.get("port", "")).lower() == port.id.lower()
                              and str(m.get("mod", "")).lower() == mod.id.lower()), None)
            current = str((entry or {}).get("version") or "")
            update = bool(entry) and bool(mod.release) and current.lower() != mod.release.lower()
            block = None
            broken = False
            detail = ""
            if port is not None:
                layout = mods.layout_for(self.settings, port.id)
                if layout.family == "pengvin":
                    block = ("PengVIn uses its own native Linux .so mods; manage them in PengVIn's own "
                             "Mods page. Windows .dll/.asi mods do not work.")
                elif rule and not mods.family_allowed(rule, layout.family):
                    names = ", ".join(mods.family_label(f) for f in (rule.get("families") or []))
                    block = (f"Built for {names} only. {port.name or port.id} is "
                             f"{mods.family_label(layout.family)}.")
                elif (rule or {}).get("requires") == "kerosene" and not layout.has_kerosene:
                    block = "Requires Kerosene: install Kerosene on this port first, then add this."
                if entry is not None:
                    ok, detail = mods.verify(self.settings, port.id, entry)
                    broken = not ok
            install.set_label("Working…" if working else
                              "Repair" if broken else ("Update" if update else ("Reinstall" if entry else "Download and add")))
            install.set_sensitive(not working and port is not None and block is None)
            remove.set_sensitive(not working and bool(entry))
            chosen.set_sensitive(not working and bool(ranked_ports))
            if port is None:
                port_note.set_text("")
                _set_status("")
                return
            answer = self._answer(mod, port.id, port.name)
            status_text, status_cls, _dot = _status(answer)
            port_note.set_text(status_text)
            for cls in ("success-text", "danger-text", "warn-text"):
                port_note.remove_css_class(cls)
            if status_cls:
                port_note.add_css_class(status_cls)
            if block is not None:
                _set_status(block, "warn-text")
            elif entry is None:
                req = (rule or {}).get("requires")
                hint = ("VISE will be installed on this port automatically if it is missing."
                        if req == "vise" else
                        "ViceHook will be installed on this port automatically if it is missing."
                        if req == "vicehook" else "")
                _set_status(hint)
            elif broken:
                _set_status(f"Incomplete install: {detail}. Click Repair to reinstall.", "warn-text")
            else:
                _set_status(f"Installed ({current})" + (f" \u00b7 {mod.release} available" if update else ""))

        def do_install(port) -> None:
            nonlocal working
            working = True
            install.set_sensitive(False)
            remove.set_sensitive(False)
            chosen.set_sensitive(False)
            install.set_label("Downloading\u2026")
            progress.set_visible(True)
            progress.set_indeterminate(True)
            _set_status("Preparing…")
            task = activity.start(f"Installing mod {mod.name} into {port.name or port.id}", "Preparing…")

            def report(detail: str, percent: Optional[float] = None) -> None:
                activity.update(task, detail, percent)

                def show():
                    _set_status(detail)
                    progress.set_visible(True)
                    if percent is None:
                        progress.set_indeterminate(True)
                    else:
                        progress.set_indeterminate(False)
                        progress.set_value(percent)
                ui(show)

            def work():
                return mods.install(self.settings, mod, port.id, progress=report)

            def done(result):
                nonlocal working
                files, skipped, folder, version, note = result
                working = False
                progress.set_visible(False)
                activity.complete(task, f"Installed {mod.name} - {count_text(files, 'file')}")
                sync()
                self._render()
                if self.on_changed is not None:
                    self.on_changed()
                _set_status(f"{count_text(files, 'file')} added to {folder} ({version})."
                            + (f" {count_text(skipped, 'file')} already belonged to another mod." if skipped else "")
                            + (f" {note}" if note else ""))

            def failed(ex):
                nonlocal working
                working = False
                progress.set_visible(False)
                activity.fail(task, str(ex))
                sync()
                _set_status("Could not install: " + str(ex), "danger-text")

            background(work, done, failed)

        def install_clicked(_b) -> None:
            port = target_port()
            if port is None or working:
                return
            answer = self._answer(mod, port.id, port.name)
            if not (answer is not None and answer.works):
                why = ("No PortWatch tester has confirmed this mod on " + (port.name or port.id) + "."
                       if answer is None else
                       f"PortWatch testers report this mod broken on {port.name} ({answer.yes} of {answer.n})."
                       if answer.broken else
                       f"Only {answer.yes} of {answer.n} testers got this mod working on {port.name}.")
                confirm(self.get_root(), "Install on an unconfirmed port?",
                        why + " It may crash the game or do nothing.", "Add anyway",
                        lambda ok: do_install(port) if ok else None)
                return
            do_install(port)

        def remove_clicked(_b) -> None:
            nonlocal working
            port = target_port()
            if port is None or working:
                return

            def answer(ok: bool) -> None:
                nonlocal working
                if not ok:
                    return
                working = True
                sync()
                progress.set_visible(True)
                progress.set_indeterminate(True)
                _set_status("Finding the mod's files…")
                task = activity.start(f"Removing mod {mod.name} from {port.name or port.id}",
                                      "Finding the mod's files…")

                def report(detail: str, percent: Optional[float] = None) -> None:
                    activity.update(task, detail, percent)

                    def show():
                        _set_status(detail)
                        progress.set_visible(True)
                        if percent is None:
                            progress.set_indeterminate(True)
                        else:
                            progress.set_indeterminate(False)
                            progress.set_value(percent)
                    ui(show)

                def work():
                    return mods.remove(self.settings, port.id, mod.id, progress=report)

                def done(removed):
                    nonlocal working
                    working = False
                    progress.set_visible(False)
                    activity.complete(task, f"Removed {mod.name} - {count_text(removed, 'file')}")
                    sync()
                    self._render()
                    if self.on_changed is not None:
                        self.on_changed()
                    _set_status(f"Removed {count_text(removed, 'file')}.")

                def failed(ex):
                    nonlocal working
                    working = False
                    progress.set_visible(False)
                    activity.fail(task, str(ex))
                    sync()
                    _set_status("Could not remove: " + str(ex), "danger-text")

                background(work, done, failed)

            confirm(self.get_root(), f"Remove {mod.name} from {port.name}?",
                    "Its files are deleted from the mods folder.", "Remove", answer)

        def on_chosen(*_):
            if not working:
                progress.set_visible(False)
                sync()

        chosen.connect("notify::selected", on_chosen)
        install.connect("clicked", install_clicked)
        remove.connect("clicked", remove_clicked)
        sync()

    def _detail_card(self, title: str):
        """A titled panel: the detail page's one repeating shape."""
        card = box(True, 0, "detailcard")
        body = margins(box(True, 0), 18, 18, 16, 18)
        body.append(margins(label(title, "colhead"), bottom=9))
        card.append(body)
        return card, body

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
        store = Gio.ListStore.new(Gtk.FileFilter)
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
        # Always ask which port, regardless of the current SHOW filter, with the trust warning.
        picker = Gtk.Window(title="Add to which port?", transient_for=self.get_root(), modal=True)
        style_window(picker)
        picker.set_default_size(460, -1)
        picker.set_resizable(False)
        root = margins(box(True, 10), 20, 20, 16, 20)
        root.append(label(os.path.basename(path), "h-big", wrap=True))
        root.append(label("The file is copied into that port's mods folder. Only do this with a mod you "
                          "trust.", "meta", wrap=True))
        for port in sorted(self.ports, key=lambda p: (p.name or p.id).lower()):
            def choose(_b, chosen=port) -> None:
                picker.close()
                self._start_custom_install(path, chosen.id)
            b = button(port.name or port.id, "secondary", choose)
            b.set_halign(Gtk.Align.FILL)
            root.append(b)
        cancel = button("Cancel", "ghost", picker.close)
        cancel.set_halign(Gtk.Align.END)
        root.append(margins(cancel, top=4))
        picker.set_child(root)
        picker.present()

    def _start_custom_install(self, path: str, port_id: str) -> None:
        name = os.path.splitext(os.path.basename(path))[0]
        task = activity.start(f"Adding mod file {os.path.basename(path)} to {port_id}", "Preparing the mod file…")

        def report(detail: str, percent: Optional[float] = None) -> None:
            activity.update(task, detail, percent)
            ui(self.hint.set_text, detail)

        def work():
            return mods.install_custom(self.settings, port_id, path, name, progress=report)

        def done(result):
            files, skipped, folder, _version = result
            activity.complete(task, f"Added {count_text(files, 'file')}")
            self.hint.set_text(f"{count_text(files, 'file')} added to {folder}."
                               + (f" {count_text(skipped, 'file')} already belonged to another mod." if skipped else ""))
            self._render()

        def failed(ex):
            activity.fail(task, str(ex))
            self.hint.set_text("Could not add that file: " + str(ex))

        background(work, done, failed)

