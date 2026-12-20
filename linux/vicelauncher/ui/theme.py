"""Built-in Dark, Light, System and extra palettes, applied as one GTK CSS provider."""

from __future__ import annotations

from gi.repository import Gdk, Gtk

DARK = {
    "window": "#111316", "panel": "#171A1E", "panel2": "#1D2126", "line": "#2A2F36",
    "text": "#E6E8EA", "muted": "#9AA2AD", "tab": "#C4CBD5", "accent": "#9C86FF", "accent_text": "#111316",
    "success": "#4F9E6A", "success_text": "#111316", "danger": "#D2554A", "warn": "#C9A227",
    "nvidia": "#76B900", "amd": "#F05252", "intel": "#4FC3F7",
    "pink": "#F2508C", "amber": "#F6C67C", "orange": "#F29A6B",
    "xmas_red": "#E15A64", "xmas_green": "#62B580", "xmas_gold": "#F2C46A", "xmas_snow": "#E8F1FF",
    "outline_xmas": ("#E15A64 0%", "#62B580 46%", "#F2C46A 100%"),
    "chart1": "#9C86FF", "chart2": "#5B8DEF", "chart3": "#9C6BFF", "chart4": "#4FC3F7",
    "progress": ("#7B5CFF 0%", "#B44BE4 38%", "#F2508C 70%", "#F6C67C 100%"),
    "outline": ("#8468FF 0%", "#C64BEC 38%", "#FF4F8B 70%", "#FFBE66 100%"),
    "rail": ("#9C86FF 0%", "#F6C67C 100%"),
}

LIGHT = {
    "window": "#F7F7F5", "panel": "#FFFFFF", "panel2": "#F0F0ED", "line": "#E2E2DD",
    "text": "#14161A", "muted": "#5F6672", "tab": "#3D444E", "accent": "#5B3FE0", "accent_text": "#FFFFFF",
    "success": "#276B43", "success_text": "#FFFFFF", "danger": "#B23B30", "warn": "#8A6A12",
    "nvidia": "#4C7A00", "amd": "#B42318", "intel": "#0E7C86",
    "pink": "#C92A63", "amber": "#D08A35", "orange": "#C27345",
    "xmas_red": "#C73649", "xmas_green": "#2E8550", "xmas_gold": "#C48925", "xmas_snow": "#5E7896",
    "outline_xmas": ("#C73649 0%", "#2E8550 46%", "#C48925 100%"),
    "chart1": "#5B3FE0", "chart2": "#1F6FB8", "chart3": "#7A3FD1", "chart4": "#0E7C86",
    "progress": ("#6A4BF0 0%", "#A13BD0 38%", "#DD3C78 70%", "#D89A45 100%"),
    "outline": ("#5B3FE0 0%", "#B03BD6 38%", "#E82E70 70%", "#D08A35 100%"),
    "rail": ("#6A4BF0 0%", "#D89A45 100%"),
}

NORD = {
    "window": "#2E3440", "panel": "#3B4252", "panel2": "#434C5E", "line": "#4C566A",
    "text": "#ECEFF4", "muted": "#A9B6C8", "tab": "#D8DEE9", "accent": "#88C0D0", "_glow": 0.85,
    "accent_text": "#1B2028", "success": "#A3BE8C", "success_text": "#1B2028", "danger": "#E79AA1",
    "warn": "#EBCB8B", "nvidia": "#A3BE8C", "amd": "#E8A48E", "intel": "#8FBCBB",
    "pink": "#C9A5C3", "amber": "#EBCB8B", "orange": "#E8A48E",
    "xmas_red": "#D7727C", "xmas_green": "#A3BE8C", "xmas_gold": "#EBCB8B", "xmas_snow": "#E8F1FF",
    "outline_xmas": ("#D7727C 0%", "#A3BE8C 46%", "#EBCB8B 100%"),
    "chart1": "#88C0D0", "chart2": "#81A1C1", "chart3": "#C9A5C3", "chart4": "#8FBCBB",
    "progress": ("#81A1C1 0%", "#88C0D0 38%", "#C9A5C3 70%", "#EBCB8B 100%"),
    "outline": ("#81A1C1 0%", "#88C0D0 38%", "#C9A5C3 70%", "#EBCB8B 100%"),
    "rail": ("#88C0D0 0%", "#EBCB8B 100%"),
}

TOKYO_NIGHT = {
    "window": "#1A1B26", "panel": "#1F2335", "panel2": "#24283B", "line": "#3B4261",
    "text": "#C0CAF5", "muted": "#8F99C4", "tab": "#A9B1D6", "accent": "#7AA2F7", "_glow": 1.0,
    "accent_text": "#16161E", "success": "#9ECE6A", "success_text": "#15161E", "danger": "#F7768E",
    "warn": "#E0AF68", "nvidia": "#9ECE6A", "amd": "#F7768E", "intel": "#7DCFFF",
    "pink": "#BB9AF7", "amber": "#E0AF68", "orange": "#FF9E64",
    "xmas_red": "#F7768E", "xmas_green": "#9ECE6A", "xmas_gold": "#E0AF68", "xmas_snow": "#EDF2FF",
    "outline_xmas": ("#F7768E 0%", "#9ECE6A 46%", "#E0AF68 100%"),
    "chart1": "#7AA2F7", "chart2": "#7DCFFF", "chart3": "#BB9AF7", "chart4": "#9ECE6A",
    "progress": ("#7AA2F7 0%", "#BB9AF7 38%", "#F7768E 70%", "#E0AF68 100%"),
    "outline": ("#7AA2F7 0%", "#BB9AF7 38%", "#F7768E 70%", "#E0AF68 100%"),
    "rail": ("#7AA2F7 0%", "#E0AF68 100%"),
}

CATPPUCCIN = {
    "window": "#181825", "panel": "#1E1E2E", "panel2": "#313244", "line": "#45475A",
    "text": "#CDD6F4", "muted": "#A6ADC8", "tab": "#BAC2DE", "accent": "#CBA6F7", "_glow": 1.0,
    "accent_text": "#11111B", "success": "#A6E3A1", "success_text": "#11111B", "danger": "#F38BA8",
    "warn": "#F9E2AF", "nvidia": "#A6E3A1", "amd": "#F38BA8", "intel": "#89DCEB",
    "pink": "#F5C2E7", "amber": "#F9E2AF", "orange": "#FAB387",
    "xmas_red": "#F38BA8", "xmas_green": "#A6E3A1", "xmas_gold": "#F9E2AF", "xmas_snow": "#EFF3FF",
    "outline_xmas": ("#F38BA8 0%", "#A6E3A1 46%", "#F9E2AF 100%"),
    "chart1": "#89B4FA", "chart2": "#94E2D5", "chart3": "#CBA6F7", "chart4": "#F5C2E7",
    "progress": ("#89B4FA 0%", "#CBA6F7 38%", "#F38BA8 70%", "#F9E2AF 100%"),
    "outline": ("#89B4FA 0%", "#CBA6F7 38%", "#F38BA8 70%", "#FAB387 100%"),
    "rail": ("#CBA6F7 0%", "#FAB387 100%"),
}

GRUVBOX = {
    "window": "#282828", "panel": "#3C3836", "panel2": "#504945", "line": "#665C54",
    "text": "#EBDBB2", "muted": "#BDAE93", "tab": "#D5C4A1", "accent": "#FABD2F", "_glow": 0.9,
    "accent_text": "#282828", "success": "#B8BB26", "success_text": "#282828", "danger": "#FF7965",
    "warn": "#FABD2F", "nvidia": "#B8BB26", "amd": "#FF7965", "intel": "#93BBA8",
    "pink": "#E3A2B4", "amber": "#FABD2F", "orange": "#FE8019",
    "xmas_red": "#FB4934", "xmas_green": "#B8BB26", "xmas_gold": "#FABD2F", "xmas_snow": "#FBF1C7",
    "outline_xmas": ("#FB4934 0%", "#B8BB26 46%", "#FABD2F 100%"),
    "chart1": "#FABD2F", "chart2": "#93BBA8", "chart3": "#E3A2B4", "chart4": "#FE8019",
    "progress": ("#93BBA8 0%", "#FABD2F 38%", "#FE8019 70%", "#E3A2B4 100%"),
    "outline": ("#93BBA8 0%", "#FABD2F 38%", "#FE8019 70%", "#E3A2B4 100%"),
    "rail": ("#FABD2F 0%", "#FE8019 100%"),
}

ROSE_PINE = {
    "window": "#FAF4ED", "panel": "#FFFAF3", "panel2": "#F2E9E1", "line": "#D9CFC7",
    "text": "#3F3A57", "muted": "#6F6988", "tab": "#575279", "accent": "#7A6297", "_glow": 0.85,
    "accent_text": "#FFFFFF", "success": "#34765E", "success_text": "#FFFFFF", "danger": "#A94F68",
    "warn": "#966617", "nvidia": "#4F7A16", "amd": "#B5433F", "intel": "#1F7F8F",
    "pink": "#A55369", "amber": "#99691A", "orange": "#B35A3D",
    "xmas_red": "#C14E63", "xmas_green": "#2E8065", "xmas_gold": "#99691A", "xmas_snow": "#6E86A0",
    "outline_xmas": ("#C14E63 0%", "#2E8065 46%", "#99691A 100%"),
    "chart1": "#7A6297", "chart2": "#286983", "chart3": "#A55369", "chart4": "#357480",
    "progress": ("#7A6297 0%", "#B4637A 38%", "#D7827E 70%", "#BD8228 100%"),
    "outline": ("#6F5A8E 0%", "#B4637A 38%", "#D7827E 70%", "#BD8228 100%"),
    "rail": ("#7A6297 0%", "#BD8228 100%"),
}

THEMES = {
    "dark": DARK, "light": LIGHT, "nord": NORD, "tokyo": TOKYO_NIGHT,
    "catppuccin": CATPPUCCIN, "gruvbox": GRUVBOX, "rosepine": ROSE_PINE,
}
LIGHT_THEMES = {"light", "rosepine"}
THEME_OPTIONS = (("dark", "Dark"), ("light", "Light"), ("system", "System"), ("nord", "Nord"),
                 ("tokyo", "Tokyo Night"), ("catppuccin", "Catppuccin Mocha"),
                 ("gruvbox", "Gruvbox Dark"), ("rosepine", "Rosé Pine Dawn"))

SANS = '"Inter", "Cantarell", "Noto Sans", "Segoe UI", sans-serif'
MONO = '"JetBrains Mono", "Cascadia Mono", "Fira Mono", "DejaVu Sans Mono", "Noto Sans Mono", monospace'

_provider: Gtk.CssProvider | None = None
_dark = True
_deck = False
_custom_palette: dict | None = None
_listeners = []
errors: list = []


def set_deck(on: bool) -> None:
    """Whether new windows open in the Deck layout."""
    global _deck
    _deck = bool(on)


def deck_on() -> bool:
    return _deck


def palette() -> dict:
    if _custom_palette is not None:
        return _custom_palette
    return DARK if _dark else LIGHT


def is_dark() -> bool:
    return _dark


def color(key: str) -> Gdk.RGBA:
    rgba = Gdk.RGBA()
    rgba.parse(palette()[key])
    return rgba


def css(p: dict) -> str:
    prog = ", ".join(p["progress"])
    outline = ", ".join(p["outline"])
    rail = ", ".join(p["rail"])
    glow = float(p.get("_glow", 1.0))
    small, medium, large, pill = "6px", "8px", "12px", "99px"
    return f"""
window.vl, window.vl.background, window.vl > .background {{
  background-color: {p['window']}; color: {p['text']}; font-family: {SANS}; font-size: 13px;
}}
window.vl headerbar {{
  background: {p['panel']}; color: {p['text']}; border-bottom: 1px solid {p['line']};
  box-shadow: none; min-height: 52px; padding: 0 10px;
}}
window.vl headerbar windowcontrols button {{
  color: {p['muted']}; padding: 4px 6px; min-width: 24px; min-height: 24px; margin: 0 1px;
}}
window.vl label {{ color: inherit; }}
window.vl .muted, window.vl label.muted {{ color: {p['muted']}; }}
window.vl .text {{ color: {p['text']}; }}
window.vl .accent-text {{ color: {p['accent']}; }}
window.vl .warn-text {{ color: {p['warn']}; }}
window.vl .danger-text {{ color: {p['danger']}; }}
window.vl .success-text {{ color: {p['success']}; }}
window.vl .nvidia-text {{ color: {p['nvidia']}; }}
window.vl .amd-text {{ color: {p['amd']}; }}
window.vl .intel-text {{ color: {p['intel']}; }}
window.vl .h1 {{ font-size: 24px; font-weight: 600; }}
window.vl .h2 {{ font-size: 11.5px; font-weight: 600; color: {p['muted']}; }}
window.vl .h-small {{ font-size: 11.5px; font-weight: 600; color: {p['muted']}; }}
window.vl .warn {{ color: {p['warn']}; }}
window.vl .h-big {{ font-size: 19px; font-weight: 600; }}
window.vl .meta {{ font-size: 12px; color: {p['muted']}; }}
window.vl .small {{ font-size: 11.5px; }}
window.vl .tiny {{ font-size: 11px; }}
window.vl .colhead {{ font-size: 11px; font-weight: 600; color: {p['muted']}; }}
window.vl .field {{ font-size: 11px; font-weight: 600; color: {p['muted']}; }}
window.vl .mono {{ font-family: {MONO}; font-size: 11px; }}
window.vl .mono12 {{ font-family: {MONO}; font-size: 12px; }}
window.vl .bold {{ font-weight: 700; }}
window.vl .semibold {{ font-weight: 600; }}
window.vl .bigvalue {{ font-size: 26px; font-weight: 600; }}
window.vl .brand {{ font-size: 13px; font-weight: 700; }}
window.vl .brand-sub {{ font-size: 11px; font-weight: 600; color: {p['tab']}; }}

/* buttons */
window.vl button {{
  font-family: {SANS}; font-size: 13px; border-radius: {medium}; padding: 4px 16px; min-height: 22px;
  box-shadow: none; text-shadow: none; -gtk-icon-shadow: none;
  transition: background-color 120ms ease-out, opacity 120ms ease-out, color 120ms ease-out;
}}
window.vl button:disabled {{ opacity: 0.38; }}
window.vl button:focus-visible, window.vl checkbutton:focus-visible, window.vl radiobutton:focus-visible, window.vl dropdown > button:focus-visible,
window.vl menubutton.ghost > button:focus-visible, window.vl list.ports > row:focus-visible,
window.vl button.quicktile:focus-visible, window.vl button.sessioncard:focus-visible,
window.vl button.modcard:focus-visible {{
  outline: 2px solid {p['accent']}; outline-offset: 2px;
}}
window.vl button.secondary {{ background: {p['panel2']}; color: {p['text']}; border: 1px solid {p['line']}; }}
window.vl button.secondary:hover {{ background: {p['line']}; }}
window.vl button.primary {{
  background: {p['panel']}; color: {p['text']}; border: 2px solid {p['accent']}; font-weight: 600;
}}
window.vl button.primary:hover {{ background: {p['panel2']}; }}
window.vl button.danger {{
  background: transparent; color: {p['danger']}; border: 1px solid {p['danger']}; font-weight: 600;
}}
window.vl button.danger:hover {{ background: alpha({p['danger']}, 0.14); color: {p['danger']}; }}
window.vl button.ghost {{ background: transparent; color: {p['muted']}; border: none; padding: 5px 10px; min-height: 22px; }}
window.vl button.ghost:hover {{ color: {p['text']}; background: {p['panel']}; }}
window.vl menubutton.ghost > button, window.vl menubutton.ghost {{
  background: transparent; border: none; box-shadow: none; color: {p['muted']};
  padding: 4px 6px; min-width: 32px; min-height: 32px; border-radius: {medium};
}}
window.vl menubutton.ghost > button:hover, window.vl menubutton.ghost:hover {{
  color: {p['text']}; background: {p['panel']};
}}
/* The mods tab's one action: green, like the site's install button. */
window.vl button.success {{ background: {p['success']}; border: 1px solid {p['success']}; color: {p['success_text']}; font-weight: 600; }}
window.vl button.success:hover {{ color: {p['success_text']}; background: {p['success']}; }}
window.vl button.star {{ background: transparent; color: {p['accent']}; border: none; padding: 5px 8px; font-weight: 600; }}
window.vl button.star:hover {{ background: {p['panel']}; }}
window.vl button.ghost.sortable {{ padding: 2px 2px; font-size: 11px; font-weight: 600; background: transparent; min-height: 18px; }}
window.vl .primary-ring {{
  background-image: linear-gradient(90deg, {outline}); border-radius: {medium}; padding: 2px;
}}
window.vl .primary-ring.disabled {{ opacity: 0.45; }}
window.vl .primary-ring > button {{
  background: {p['panel']}; color: {p['text']}; font-weight: 600; border: none; border-radius: {small};
  padding: 8px 22px; min-height: 18px;
}}
window.vl .primary-ring > button:hover {{ background: {p['panel2']}; }}
window.vl .primary-ring > button:active {{ background: {p['line']}; }}
window.vl .primary-ring > button:disabled {{ color: {p['muted']}; opacity: 1; }}
/* min-width is the content box: + 48px padding and the 4px ring give the Windows 190px / 138px widths. */
window.vl .primary-ring.big > button {{ padding: 10px 24px; font-size: 15px; min-width: 138px; min-height: 20px; }}
window.vl .primary-ring.detail > button {{ padding: 8px 24px; font-size: 13.5px; min-width: 86px; min-height: 18px; }}

/* segmented toggle: a subtle boxed control, like the WPF Segment style */
window.vl .segmented {{ background: transparent; border: 1px solid {p['line']}; border-radius: 4px; padding: 2px; }}
window.vl .segmented button {{
  background: transparent; color: {p['muted']}; border: 1px solid transparent; border-radius: 3px;
  padding: 2px 7px; font-size: 11.5px; box-shadow: none; min-height: 18px;
}}
window.vl .segmented button:hover {{ background: {p['panel2']}; }}
window.vl .segmented button:checked {{
  background: {p['panel2']}; color: {p['text']}; border-color: {p['line']}; font-weight: 600;
}}

/* check boxes */
window.vl checkbutton {{ color: {p['text']}; padding: 1px 0; min-height: 22px; }}
window.vl checkbutton.small {{ font-size: 11.5px; }}
window.vl checkbutton.railcheck {{ min-height: 20px; padding: 0; font-size: 11px; }}
window.vl checkbutton check {{
  background: transparent; border: 1px solid {p['line']}; border-radius: 3px; min-width: 15px;
  min-height: 15px; margin: 0 9px 0 0; box-shadow: none; color: transparent;
}}
window.vl checkbutton check:checked {{
  background-color: {p['accent']}; border-color: {p['accent']}; color: {p['accent_text']};
}}
window.vl checkbutton:disabled {{ opacity: 0.45; }}

/* progress */
window.vl progressbar trough {{ background: {p['panel2']}; border: none; border-radius: {small}; min-height: 6px; }}
window.vl progressbar progress {{
  background-color: transparent; background-image: linear-gradient(90deg, {prog});
  border: none; border-radius: {small}; min-height: 6px; margin: 0; min-width: 0;
}}
window.vl progressbar.thin trough, window.vl progressbar.thin progress {{ min-height: 2px; }}
window.vl progressbar.bar4 trough, window.vl progressbar.bar4 progress {{ min-height: 4px; }}

/* entries and text */
window.vl entry {{
  background: {p['panel2']}; color: {p['text']}; border: 1px solid {p['line']}; border-radius: 4px;
  font-size: 12.5px; box-shadow: none; min-height: 24px; padding: 2px 8px;
  caret-color: {p['text']}; outline: none;
}}
window.vl entry.mono, window.vl entry.mono text {{ font-family: {MONO}; font-size: 11.5px; }}
window.vl entry.railsearch {{ min-height: 20px; padding: 2px 8px; border-radius: 4px; font-size: 12px; }}
window.vl entry:focus-within {{ border-color: {p['accent']}; }}
window.vl entry:disabled {{ background: {p['panel']}; color: {p['muted']}; opacity: 1; }}
window.vl textview.log, window.vl textview.log text {{
  background-color: {p['panel2']}; color: {p['muted']}; font-family: {MONO}; font-size: 11px;
}}
window.vl textview.console, window.vl textview.console text {{
  background-color: {p['window']}; color: {p['text']}; font-family: {MONO}; font-size: 12.5px;
}}
window.vl textview.notes, window.vl textview.notes text {{
  background-color: {p['panel2']}; color: {p['text']}; font-family: {MONO}; font-size: 11.5px;
}}
window.vl .logframe {{ border: 1px solid {p['line']}; border-radius: {small}; background: {p['panel2']}; }}
window.vl selection, window.vl text selection {{ background-color: alpha({p['accent']}, 0.45); color: {p['text']}; }}

window.vl scrollbar {{ background: transparent; border: none; }}
window.vl scrollbar trough {{
  background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small};
  margin: 2px; min-width: 10px; min-height: 10px;
}}
window.vl scrollbar slider {{
  background: {p['line']}; border: none; border-radius: {small};
  min-width: 6px; min-height: 6px; margin: 2px;
}}
window.vl scrollbar slider:hover {{ background: {p['muted']}; }}

/* port table */
window.vl list.ports, window.vl list.ports > row {{ background: transparent; }}
window.vl list.ports > row {{
  border-radius: 4px; margin: 1px 0; padding: 0; min-height: 36px; outline: none; box-shadow: none;
}}
window.vl list.ports > row:hover {{ background: {p['panel']}; box-shadow: inset 0 0 0 1px {p['line']}; }}
window.vl list.ports > row:selected {{ background: {p['panel2']}; box-shadow: inset 0 0 0 1px {p['line']}; color: {p['text']}; }}
window.vl list.ports > row .rail {{ min-width: 3px; border-radius: 1.5px; margin: 7px 0; background: transparent; }}
window.vl list.ports > row:selected .rail {{ background-image: linear-gradient(180deg, {rail}); }}
window.vl .tablehead {{ border-bottom: 1px solid {p['line']}; }}
window.vl .rowchip {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: 3px; padding: 0 4px; }}
window.vl .rowchip label {{ font-size: 11px; font-weight: 700; }}
window.vl .chip {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small}; padding: 2px 7px; }}
window.vl .chip label {{ font-family: {MONO}; font-size: 11px; color: {p['muted']}; }}
window.vl .runtime-chip {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small}; padding: 3px 9px; }}
window.vl .runtime-chip label {{ font-family: {MONO}; font-size: 11px; }}
window.vl .dot {{ min-width: 6px; min-height: 6px; border-radius: {pill}; background: {p['muted']}; }}
window.vl .dot.success {{ background: {p['success']}; }}
window.vl .dot.danger {{ background: {p['danger']}; }}
window.vl .dot.warn {{ background: {p['warn']}; }}
window.vl .dot.muted {{ background: {p['muted']}; }}

/* tabs: centered all-caps labels with a gray line, or the accent gradient when selected */
window.vl .tabbar {{ margin: 0; }}
window.vl headerbar button.tab {{
  background: transparent; border: none; border-radius: 0; padding: 0; box-shadow: none;
  min-height: 0; min-width: 0;
}}
window.vl headerbar button.tab:hover, window.vl headerbar button.tab:checked {{ background: transparent; }}
window.vl headerbar button.tab:focus-visible {{
  outline: 2px solid {p['accent']}; outline-offset: -4px; border-radius: {small};
}}
window.vl headerbar button.tab .tablabel {{
  font-size: 11.5px; font-weight: 600; color: {p['tab']};
  transition: color 140ms ease-out;
}}
window.vl headerbar button.tab:hover .tablabel, window.vl headerbar button.tab:checked .tablabel {{
  color: {p['text']};
}}
/* Appearance → Reduce motion: no decorative control transitions. */
window.vl.reduce-motion button, window.vl.reduce-motion checkbutton,
window.vl.reduce-motion radiobutton, window.vl.reduce-motion dropdown > button,
window.vl.reduce-motion headerbar button.tab .tablabel {{ transition: none; }}


/* play screen */
window.vl .playpage {{
  background-color: {p['window']};
  background-image: linear-gradient(135deg, alpha({p['accent']}, {0.24 * glow:.3f}), alpha({p['window']}, 0.0) 54%),
                    linear-gradient(310deg, alpha({p['danger']}, {0.12 * glow:.3f}), alpha({p['window']}, 0.0) 46%),
                    linear-gradient(0deg, alpha({p['warn']}, {0.06 * glow:.3f}), alpha({p['window']}, 0.0) 30%);
}}
window.vl .playtitle {{ font-size: 40px; font-weight: 600; letter-spacing: -1.2px; }}
window.vl .playeyebrow {{ font-size: 11px; font-weight: 700; color: {p['muted']}; }}
window.vl .playstat {{
  background: alpha({p['panel']}, 0.72); border: 1px solid {p['line']};
  border-radius: {large}; padding: 10px 12px;
}}
window.vl .favcard {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 16px; }}
window.vl .chartcard {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 12px 14px; }}
window.vl button.smallbtn {{ font-size: 11px; padding: 3px 8px; }}
window.vl button.ghost.railtool {{ padding: 2px 4px; min-height: 18px; font-size: 11px; font-weight: 400; border-radius: 5px; }}


/* detail pane */
window.vl .divider {{ background: {p['line']}; min-height: 1px; }}
window.vl .vdivider {{ background: {p['line']}; min-width: 1px; }}
window.vl .band {{ border-top: 1px solid {p['line']}; border-bottom: 1px solid {p['line']}; padding: 14px 0; }}
window.vl .band-cell {{ border-left: 1px solid {p['line']}; padding: 0 18px; }}
window.vl .band-cell.first {{ border-left: none; padding-left: 0; }}
window.vl .card {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 12px 14px; }}
window.vl button.sessioncard {{
  background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large};
  padding: 11px 13px 12px 13px;
}}
window.vl button.sessioncard:hover, window.vl button.sessioncard:focus {{ border-color: {p['accent']}; background: {p['panel2']}; }}
window.vl .sessionspage, window.vl .modspage {{
  background-image: linear-gradient(180deg, alpha({p['accent']}, {0.13 * glow:.3f}), alpha({p['accent']}, 0.0) 280px);
}}
window.vl .sessionstrip {{
  min-height: 3px; border-radius: {pill}; margin-bottom: 8px;
  background-image: linear-gradient(90deg, {p['accent']}, {p['pink']} 55%, {p['amber']});
}}
window.vl .sessionv.blue {{ color: {p['chart2']}; }}
window.vl .sessionv.amber {{ color: {p['warn']}; }}
window.vl .sessionv.dim {{ color: {p['muted']}; }}
window.vl button.modcard {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 0; }}
window.vl button.modcard:hover, window.vl button.modcard:focus {{ border-color: {p['accent']}; background: {p['panel']}; }}
window.vl button.modcard-installed {{ border-color: {p['success']}; border-width: 2px; }}
window.vl button.modcard-installed:hover, window.vl button.modcard-installed:focus {{ border-color: {p['success']}; }}
window.vl .portmodsrow {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 10px 12px; }}
window.vl .portmodsrow.installed {{ border-color: {p['success']}; border-width: 2px; }}
window.vl .modbody {{ padding: 11px 14px 13px; }}
window.vl .detailcard {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; }}
window.vl .statusdot {{ min-width: 7px; min-height: 7px; border-radius: {pill}; background: {p['muted']}; }}
window.vl .statusdot.success {{ background: {p['success']}; }}
window.vl .statusdot.danger {{ background: {p['danger']}; }}
window.vl .statusdot.warn {{ background: {p['warn']}; }}
window.vl .modbanner {{ background-image: linear-gradient(135deg, {p['accent']}, {p['pink']} 60%, {p['orange']}); }}
window.vl .modpill {{ background: alpha({p['window']}, 0.78); color: {p['text']}; border-radius: {pill}; padding: 1px 7px; font-size: 11px; font-weight: 600; }}
window.vl .sessionv {{ font-family: {MONO}; font-size: 24px; font-weight: 600; color: {p['text']}; }}
window.vl .sessionfact {{ font-family: {MONO}; font-size: 13px; color: {p['text']}; }}
window.vl .sessionstat {{ font-family: {MONO}; font-size: 12.5px; font-weight: 600; color: {p['text']}; }}
window.vl .sessiontitle {{ font-size: 30px; font-weight: 600; color: {p['text']}; }}
window.vl .sessionband {{
  background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 14px 16px;
}}
window.vl .metriccard {{
  background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 9px 11px 8px 11px;
}}
window.vl .chartlabel {{ font-family: {MONO}; font-size: 11px; color: {p['muted']}; }}
window.vl .chartvalue {{ font-family: {MONO}; font-size: 11px; color: {p['text']}; }}
window.vl .chartlabel.accent, window.vl .sessionv.accent, window.vl .sessionstat.accent {{ color: {p['accent']}; }}
window.vl .sectioncard {{
  background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 10px 14px;
}}
window.vl .emptychart {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {large}; }}
window.vl .shotschip {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small}; padding: 0 6px; }}
window.vl .shotschip label {{ font-size: 11px; font-weight: 600; color: {p['muted']}; }}
window.vl .banddot {{ font-size: 11px; }}
window.vl .banddot.low, window.vl .banddot.danger {{ color: {p['danger']}; }}
window.vl .banddot.warn {{ color: {p['warn']}; }}
window.vl .banddot.mid, window.vl .banddot.accent {{ color: {p['accent']}; }}
window.vl .banddot.ok, window.vl .banddot.success {{ color: {p['success']}; }}
/* Settings: the same four-section window as the Windows build. */
window.vl .settings-card {{
  background: {p['panel']}; border: 1px solid {p['line']}; border-radius: 10px; padding: 16px;
}}
window.vl .cardtitle {{ font-size: 12px; font-weight: 600; }}
window.vl .settings-h1 {{ font-size: 20px; font-weight: 600; }}
window.vl .navrail {{ border-right: 1px solid {p['line']}; padding: 18px 12px; }}
window.vl .navrail button {{
  background: transparent; border: 1px solid transparent; border-radius: 7px; padding: 4px 11px;
  min-height: 22px; margin-bottom: 1px; color: {p['muted']}; font-size: 12.5px; font-weight: 400;
}}
window.vl .navrail button:hover {{ background: {p['panel2']}; color: {p['text']}; }}
window.vl .navrail button:checked {{ background: {p['panel2']}; color: {p['text']}; font-weight: 600; }}
window.vl .goldrank {{ font-size: 24px; font-weight: 600; }}
window.vl.deck .goldrank {{ font-size: 30px; }}
window.vl .warn-card {{ background: {p['panel']}; border: 1px solid {p['warn']}; border-radius: {large}; padding: 11px 14px; }}
window.vl .warn-tri {{ color: {p['warn']}; font-size: 15px; }}
window.vl .statusbar {{ border-top: 1px solid {p['line']}; min-height: 32px; padding: 0 18px; }}
window.vl .activitypanel {{ background: {p['panel']}; border-top: 1px solid {p['line']}; padding: 8px 18px 10px 18px; }}
window.vl .activityrow {{ border-top: 1px solid {p['line']}; padding-top: 6px; margin-top: 6px; }}
window.vl .activitytitle {{ font-weight: 600; font-size: 12px; }}
window.vl .graphs {{ border-left: 1px solid {p['line']}; }}
window.vl .graphcard {{ border-bottom: 1px solid {p['line']}; padding: 12px 16px 14px 16px; }}
window.vl .consolehead {{ border-bottom: 1px solid {p['line']}; padding: 15px 20px; }}
window.vl .consoleoutput {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; }}
window.vl .consoleoutput textview.console, window.vl .consoleoutput textview.console text {{
  background-color: transparent; color: {p['text']}; font-family: {MONO}; font-size: 12.5px;
}}
window.vl .consolecard {{ background: {p['panel']}; border: 1px solid {p['line']}; border-radius: {large}; padding: 14px 16px; }}
window.vl .consolebig {{ font-family: {MONO}; font-size: 38px; font-weight: 600; color: {p['accent']}; }}
window.vl .consoleunit {{ font-size: 12px; color: {p['muted']}; }}
window.vl .consolevalue {{ font-family: {MONO}; font-size: 13.5px; }}
window.vl .console-dot {{ font-size: 11px; }}
window.vl .footer {{ border-top: 1px solid {p['line']}; padding: 12px 18px; }}
window.vl .stepnum {{
  background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {pill}; min-width: 22px; min-height: 22px;
  font-size: 11px; font-weight: 700;
}}

/* dropdowns and popovers */
window.vl dropdown > button, window.vl dropdown button.combo {{
  background: {p['panel2']}; color: {p['text']}; border: 1px solid {p['line']}; border-radius: 4px;
  padding: 3px 8px; min-height: 22px; font-size: 12.5px;
}}
popover.background > contents, popover > contents {{
  background-color: {p['panel']}; color: {p['text']}; border: 1px solid {p['line']}; border-radius: {small};
}}
popover listview > row:selected, popover list > row:selected {{ background: {p['panel2']}; }}
tooltip.background, tooltip {{ background-color: {p['panel2']}; color: {p['text']}; border: 1px solid {p['line']}; }}

/* Play: hero, quick tiles and release notes */
window.vl .playhero {{
  background: alpha({p['panel']}, 0.78); border: 1px solid {p['line']}; border-radius: {large}; padding: 20px 24px;
}}
window.vl .herovalue {{ font-family: {MONO}; font-size: 24px; font-weight: 600; }}
window.vl button.quicktile {{
  background: alpha({p['panel']}, 0.78); border: 1px solid {p['line']}; border-radius: {large};
  padding: 12px 14px;
}}
window.vl button.quicktile:hover {{ border-color: {p['accent']}; background: {p['panel2']}; }}
window.vl button.quicktile label {{ color: {p['text']}; }}
window.vl .quickname {{ font-size: 14px; font-weight: 600; }}
window.vl .releaserow {{ border-bottom: 1px solid {p['line']}; padding: 4px 2px 8px 2px; }}
window.vl button.releasehead {{ background: transparent; border: none; border-radius: {medium}; padding: 6px 4px; }}
window.vl button.releasehead:hover {{ background: {p['panel2']}; }}

/* Steam Deck layout: one column at 1280x800, larger text and touch targets. */
window.vl.deck {{ font-size: 15px; }}
window.vl.deck headerbar {{ min-height: 64px; }}
window.vl.deck .h1 {{ font-size: 30px; }}
window.vl.deck .h-big {{ font-size: 23px; }}
window.vl.deck .h2 {{ font-size: 12.5px; }}
window.vl.deck .meta {{ font-size: 13.5px; }}
window.vl.deck .small {{ font-size: 13px; }}
window.vl.deck .tiny {{ font-size: 12px; }}
window.vl.deck .colhead {{ font-size: 11px; }}
window.vl.deck .field {{ font-size: 11.5px; }}
window.vl.deck .settings-h1 {{ font-size: 24px; }}
window.vl.deck .cardtitle {{ font-size: 14px; }}
window.vl.deck .mono {{ font-size: 12.5px; }}
window.vl.deck .sessionv {{ font-size: 28px; }}
window.vl.deck .sessionstat {{ font-size: 14px; }}
window.vl.deck .sessionfact {{ font-size: 14.5px; }}
window.vl.deck .sessiontitle {{ font-size: 34px; }}
window.vl.deck .chartlabel, window.vl.deck .chartvalue {{ font-size: 11px; }}
window.vl.deck button {{ min-height: 44px; padding: 6px 16px; font-size: 14px; }}
window.vl.deck button.ghost, window.vl.deck button.star {{ min-height: 40px; }}
window.vl.deck entry {{ min-height: 44px; font-size: 14px; }}
window.vl.deck dropdown > button {{ min-height: 44px; font-size: 14px; }}
window.vl.deck checkbutton {{ min-height: 40px; }}
window.vl.deck list.ports > row {{ min-height: 60px; }}
window.vl.deck list.ports label {{ font-size: 13.5px; }}
window.vl.deck list.ports .tiny {{ font-size: 11.5px; }}

/* Save manager: the port header, the actions, and the source badges. */
window.vl .savehero {{ background: alpha({p['panel']}, 0.55); border-bottom: 1px solid {p['line']}; }}
window.vl .saveport {{ font-size: 24px; font-weight: 600; }}
window.vl .savepath {{ background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small}; padding: 3px 9px; }}
window.vl .savepath label {{ color: {p['muted']}; font-size: 11px; }}
window.vl .badge {{
  background: {p['panel2']}; border: 1px solid {p['line']}; border-radius: {small}; padding: 0 6px;
  font-size: 11px; font-weight: 600; color: {p['accent']};
}}

/* Controller: a ring on the control the pad is on, and the key hints under the page. */
window.vl.pad-mode button:focus, window.vl.pad-mode checkbutton:focus,
window.vl.pad-mode radiobutton:focus, window.vl.pad-mode list.ports > row:focus,
window.vl.pad-mode dropdown > button:focus {{
  outline: 2px solid {p['accent']}; outline-offset: -2px; border-radius: {medium};
}}
window.vl button.sessioncard:hover, window.vl button.sessioncard:focus-visible {{
  border-color: {p['accent']}; background: {p['panel2']};
}}
window.vl .summarycard {{
  background-image: linear-gradient(90deg, {outline}); border-radius: 14px; padding: 1px;
}}
window.vl .summarycard > box {{ background: {p['panel']}; border-radius: 13px; padding: 13px 16px; }}
window.vl .padbar {{ border-top: 1px solid {p['line']}; padding: 6px 12px; }}
window.vl .padbadge {{
  border-radius: {pill}; min-width: 19px; min-height: 19px; font-size: 11px; font-weight: 700;
  color: #FFFFFF; padding: 0 5px;
}}
window.vl .pad-badge-a {{ background-color: #5FA855; }}
window.vl .pad-badge-b {{ background-color: #D9534F; }}
window.vl .pad-badge-x {{ background-color: #3E7BE0; }}
window.vl .pad-badge-y {{ background-color: #E0A93B; }}
window.vl .padhint {{ margin-right: 16px; }}
window.vl .padhint label {{ color: {p['muted']}; font-size: 11.5px; }}
window.vl .padhint label.padbadge {{ color: #FFFFFF; font-weight: 700; }}

"""


def _on_error(_provider, section, error):
    try:
        loc = section.get_start_location()
        errors.append(f"line {loc.lines + 1}: {error.message}")
    except Exception:  # noqa: BLE001
        errors.append(str(error))


def system_dark() -> bool:
    """The desktop's own light/dark preference: the XDG portal, then GNOME, then GTK_THEME."""
    try:
        from gi.repository import Gio, GLib
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        answer = bus.call_sync(
            "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings", "Read",
            GLib.Variant("(ss)", ("org.freedesktop.appearance", "color-scheme")),
            GLib.VariantType.new("(v)"), Gio.DBusCallFlags.NONE, 1000, None)
        scheme = answer.unpack()[0]
        if scheme == 1:
            return True
        if scheme == 2:
            return False
    except Exception:
        pass
    try:
        from gi.repository import Gio
        desktop = Gio.Settings.new("org.gnome.desktop.interface")
        scheme = desktop.get_string("color-scheme")
        if scheme == "prefer-dark":
            return True
        if scheme == "prefer-light":
            return False
        theme_name = desktop.get_string("gtk-theme")
        if theme_name:
            return "dark" in theme_name.lower()
    except Exception:
        pass
    return True


def resolve(preference: str) -> bool:
    name = (preference or "dark").lower()
    if name == "system":
        return system_dark()
    if name not in THEMES:
        return True
    return name not in LIGHT_THEMES


def current_dark() -> bool:
    return bool(globals().get("_dark", True))


def install_name(preference: str) -> None:
    """Apply a built-in theme (dark/light/system or one of the extra palettes) by its preference string."""
    name = (preference or "dark").lower()
    if name == "system":
        name = "dark" if system_dark() else "light"
    if name not in THEMES:
        name = "dark"
    install(name not in LIGHT_THEMES, THEMES[name])


def install(dark: bool, custom: dict | None = None) -> None:
    """Loads the palette once per display; call again to switch themes live."""
    global _provider, _dark, _custom_palette
    _dark = dark
    _custom_palette = custom
    display = Gdk.Display.get_default()
    if display is None:
        return
    if _provider is None:
        _provider = Gtk.CssProvider()
        _provider.connect("parsing-error", _on_error)
        Gtk.StyleContext.add_provider_for_display(display, _provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    _provider.load_from_string(css(palette()))
    settings = Gtk.Settings.get_default()
    if settings is not None:
        try:
            if settings.find_property("gtk-interface-color-scheme") is not None:
                settings.set_property("gtk-interface-color-scheme",
                                      Gtk.InterfaceColorScheme.DARK if dark else Gtk.InterfaceColorScheme.LIGHT)
            else:
                settings.set_property("gtk-application-prefer-dark-theme", dark)
        except Exception:  # noqa: BLE001
            pass
    for cb in list(_listeners):
        try:
            cb(dark)
        except Exception:  # noqa: BLE001
            pass


def on_change(cb) -> None:
    _listeners.append(cb)


def off_change(cb) -> None:
    if cb in _listeners:
        _listeners.remove(cb)
