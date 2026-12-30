//! Which panels the Play page and a port's page show, and where: a grid of twelve columns that
//! the player arranges. Every port can have a layout of its own.

use serde_json::{Map, Value, json};
use vl_core::settings::Settings;

pub const COLUMNS: i32 = 12;
/// The setting that keeps every layout and preset.
pub const KEY: &str = "layouts";
const PRESET_LIMIT: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Play,
    Port,
}

/// Whose layout it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Play,
    /// Every port without a layout of its own.
    Ports,
    Port(String),
}

impl Target {
    pub fn page(&self) -> Page {
        match self {
            Self::Play => Page::Play,
            _ => Page::Port,
        }
    }
}

/// How a panel is drawn in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sketch {
    Line,
    Bars,
    Figures,
    List,
    Text,
    Play,
}

pub struct Panel {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub play: bool,
    pub port: bool,
    pub sketch: Sketch,
    /// Smallest, first and largest number of columns and rows.
    pub w: (i32, i32, i32),
    pub h: (i32, i32, i32),
}

impl Panel {
    pub fn on(&self, page: Page) -> bool {
        match page {
            Page::Play => self.play,
            Page::Port => self.port,
        }
    }

    pub fn resizes(&self) -> bool {
        self.w.0 < self.w.2 || self.h.0 < self.h.2
    }
}

const BOTH: (bool, bool) = (true, true);
const PLAY: (bool, bool) = (true, false);
const PORT: (bool, bool) = (false, true);

const fn panel(
    id: &'static str,
    name: &'static str,
    about: &'static str,
    (play, port): (bool, bool),
    sketch: Sketch,
    w: (i32, i32, i32),
    h: (i32, i32, i32),
) -> Panel {
    Panel {
        id,
        name,
        about,
        play,
        port,
        sketch,
        w,
        h,
    }
}

#[rustfmt::skip]
pub const PANELS: &[Panel] = &[
    panel("continue", "Play button", "The port you played last, ready to start.", PLAY, Sketch::Play, (6, 8, 12), (5, 6, 8)),
    panel("ports", "Your ports", "Every port you installed, each with its own Play button.", PLAY, Sketch::List, (4, 8, 12), (3, 6, 10)),
    panel("week", "Your week", "How much you played on each of the last seven days.", PLAY, Sketch::Bars, (3, 4, 12), (4, 6, 8)),
    panel("last_session", "Last session", "FPS and generated frames from start to end.", BOTH, Sketch::Line, (5, 8, 12), (5, 6, 9)),
    panel("speed", "Speed over time", "Your average FPS, session by session.", BOTH, Sketch::Line, (4, 6, 12), (4, 5, 8)),
    panel("own", "What you get on this PC", "Your average, slowest 1%, stutters and score.", BOTH, Sketch::Figures, (4, 6, 12), (2, 3, 4)),
    panel("sessions", "Recent sessions", "Your newest sessions. Press one for its full report.", BOTH, Sketch::List, (4, 6, 12), (3, 5, 10)),
    panel("time", "Time played", "How long, how often and when you played it.", PORT, Sketch::Bars, (3, 4, 12), (4, 5, 8)),
    panel("measured", "Measured by PortWatch", "Fit, progress, speed, graphics and memory.", PORT, Sketch::Figures, (4, 8, 12), (3, 3, 6)),
    panel("needs", "Your PC", "What the port needs next to what your PC has.", PORT, Sketch::Bars, (3, 4, 12), (3, 4, 6)),
    panel("tests", "Tested by players", "How many people tested it for PortWatch, and how often it works or crashes.", PORT, Sketch::Figures, (4, 8, 12), (2, 3, 5)),
    panel("reach", "How far it gets", "From starting to playing the story, as PortWatch saw it.", PORT, Sketch::List, (3, 4, 12), (4, 5, 8)),
    panel("looks", "What looks right", "Light, water, faces and more, as testers rated them.", PORT, Sketch::Bars, (4, 8, 12), (5, 6, 8)),
    panel("groups", "Speed by system", "What testers get with each card maker and system.", PORT, Sketch::Bars, (3, 4, 12), (4, 4, 6)),
    panel("project", "The project", "How active and how well known it is.", PORT, Sketch::List, (3, 4, 12), (3, 4, 6)),
    panel("players", "What players say", "The rating and stars of the last week.", BOTH, Sketch::Bars, (3, 4, 12), (4, 5, 7)),
    panel("typical", "Players with your hardware", "What others with a card like yours get.", PORT, Sketch::Figures, (4, 6, 12), (3, 4, 6)),
    panel("cards", "Speed by graphics card", "What each graphics card gets, from the reviews.", PORT, Sketch::Bars, (4, 6, 12), (4, 5, 9)),
    panel("reviews", "Newest reviews", "What players reported last.", BOTH, Sketch::List, (4, 6, 12), (4, 5, 10)),
    panel("live", "Playing now", "How many people are in the port right now.", BOTH, Sketch::Figures, (3, 4, 6), (2, 2, 3)),
    panel("problems", "Is it me or the port?", "Known problems, and how common each one is.", PORT, Sketch::List, (6, 8, 12), (3, 5, 10)),
    panel("about", "About this build", "What it is, and its pros and cons.", PORT, Sketch::Text, (5, 8, 12), (3, 5, 10)),
    panel("copy", "Your copy", "Version, updates, folder and malware check.", PORT, Sketch::List, (4, 4, 6), (7, 8, 12)),
    panel("news", "New in this version", "The release notes of the newest version.", PORT, Sketch::Text, (4, 6, 12), (3, 5, 12)),
    panel("options", "Launch options", "Which options and preset count at the next start.", PORT, Sketch::Text, (4, 6, 12), (2, 3, 5)),
    panel("saves", "Your saves", "Story progress and the way to your saves.", BOTH, Sketch::Text, (3, 4, 12), (3, 3, 5)),
    panel("mods", "Your mods", "Which mods are on and off.", BOTH, Sketch::List, (3, 4, 12), (3, 4, 9)),
    panel("compare", "Compare", "This port next to another one.", PORT, Sketch::List, (6, 8, 12), (2, 4, 10)),
    panel("try", "Worth trying", "Ports you do not have yet that suit your PC.", PLAY, Sketch::List, (3, 4, 12), (3, 6, 8)),
    panel("board", "Vice Board", "Players online and in a game over two days.", PLAY, Sketch::Line, (5, 8, 12), (4, 4, 7)),
    panel("trending", "Trending", "Ports that gained players in a day.", PLAY, Sketch::List, (3, 4, 12), (3, 4, 8)),
    panel("totals", "All your numbers", "Sessions, hours, ports, average FPS and streak.", PLAY, Sketch::Figures, (4, 12, 12), (2, 2, 4)),
    panel("most", "Most played", "Your ports by hours played.", PLAY, Sketch::Bars, (3, 6, 12), (3, 5, 9)),
    panel("stories", "Your stories", "How far you are in the story of every port.", PLAY, Sketch::Bars, (3, 6, 12), (3, 4, 9)),
    panel("updates", "Updates", "Ports with a newer version, and a button for it.", PLAY, Sketch::List, (3, 4, 12), (3, 4, 8)),
    panel("pc", "This PC", "Your graphics card and memory.", PLAY, Sketch::Figures, (3, 4, 12), (2, 3, 4)),
    panel("pads", "Controllers", "What is connected, and its battery.", PLAY, Sketch::List, (3, 4, 12), (2, 3, 6)),
    panel("releases", "What's new", "News of the launcher itself.", PLAY, Sketch::List, (4, 12, 12), (3, 4, 9)),
];

pub fn find(id: &str) -> Option<&'static Panel> {
    PANELS.iter().find(|panel| panel.id == id)
}

/// A panel in its place, counted in columns and rows from the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub id: &'static str,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Placed {
    fn hits(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    /// The same panel, kept to the sizes it can have and inside the grid.
    fn fitted(mut self) -> Self {
        if let Some(panel) = find(self.id) {
            self.w = self.w.clamp(panel.w.0, panel.w.2);
            self.h = self.h.clamp(panel.h.0, panel.h.2);
        }
        self.x = self.x.clamp(0, COLUMNS - self.w);
        self.y = self.y.max(0);
        self
    }
}

pub type Layout = Vec<Placed>;

/// Moves every panel up as far as it goes. `held` was just put where it is, so others make way.
fn settle(mut layout: Layout, held: Option<&str>) -> Layout {
    if let Some(moved) = held.and_then(|id| layout.iter().find(|item| item.id == id).cloned()) {
        for other in &mut layout {
            // Dropped on the upper half of a panel that starts higher: that one goes below.
            if other.id != moved.id
                && other.hits(&moved)
                && other.y < moved.y
                && (moved.y - other.y) * 2 < other.h
            {
                other.y = moved.y;
            }
        }
    }
    layout.sort_by_key(|item| (item.y, held != Some(item.id), item.x));
    let mut done: Layout = Vec::with_capacity(layout.len());
    for mut item in layout {
        let free = |item: &Placed| !done.iter().any(|other| other.hits(item));
        while !free(&item) {
            item.y += 1;
        }
        while item.y > 0 {
            item.y -= 1;
            if !free(&item) {
                item.y += 1;
                break;
            }
        }
        done.push(item);
    }
    done.sort_by_key(|item| (item.y, item.x));
    done
}

/// The layout with this panel at a new place or in a new size; a panel it does not have is added.
pub fn put(layout: &Layout, placed: Placed) -> Layout {
    let placed = placed.fitted();
    let id = placed.id;
    let mut next: Layout = layout
        .iter()
        .filter(|item| item.id != id)
        .cloned()
        .collect();
    next.push(placed);
    settle(next, Some(id))
}

/// The layout with a new panel in its first size at the bottom.
pub fn add(layout: &Layout, panel: &Panel) -> Layout {
    let mut next = layout.clone();
    if !next.iter().any(|item| item.id == panel.id) {
        next.push(Placed {
            id: panel.id,
            x: 0,
            y: rows(layout),
            w: panel.w.1,
            h: panel.h.1,
        });
    }
    // Beside the last panel when there is room for it.
    if let Some(last) = layout.iter().max_by_key(|item| (item.y + item.h, item.x))
        && let Some(new) = next.iter_mut().find(|item| item.id == panel.id)
        && last.x + last.w + new.w <= COLUMNS
    {
        new.x = last.x + last.w;
    }
    settle(next, None)
}

/// Moves a panel one step. Up and down go on until something changes, past a whole neighbour.
pub fn nudge(layout: &Layout, id: &str, x: i32, y: i32) -> Layout {
    let Some(item) = layout.iter().find(|item| item.id == id) else {
        return layout.clone();
    };
    (1..=rows(layout))
        .map(|far| {
            put(
                layout,
                Placed {
                    x: item.x + x * far,
                    y: item.y + y * far,
                    ..item.clone()
                },
            )
        })
        .find(|next| next.iter().find(|moved| moved.id == id) != Some(item))
        .unwrap_or_else(|| layout.clone())
}

pub fn remove(layout: &Layout, id: &str) -> Layout {
    settle(
        layout
            .iter()
            .filter(|item| item.id != id)
            .cloned()
            .collect(),
        None,
    )
}

/// How many rows a layout takes.
pub fn rows(layout: &Layout) -> i32 {
    layout.iter().map(|item| item.y + item.h).max().unwrap_or(0)
}

type Spot = (&'static str, i32, i32, i32, i32);

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub page: Page,
    spots: &'static [Spot],
}

impl Preset {
    pub fn layout(&self) -> Layout {
        settle(
            self.spots
                .iter()
                .map(|&(id, x, y, w, h)| Placed { id, x, y, w, h }.fitted())
                .collect(),
            None,
        )
    }
}

/// The first one of each page is what everybody starts with.
#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset { name: "Standard", about: "Your ports first, then what others play.", page: Page::Play, spots: &[
        ("continue", 0, 0, 8, 6), ("week", 8, 0, 4, 6),
        ("ports", 0, 6, 8, 6), ("try", 8, 6, 4, 6),
        ("board", 0, 12, 8, 4), ("trending", 8, 12, 4, 4),
        ("releases", 0, 16, 12, 4),
    ] },
    Preset { name: "Just play", about: "The Play button and your ports, nothing else.", page: Page::Play, spots: &[
        ("continue", 0, 0, 12, 6), ("ports", 0, 6, 12, 6),
    ] },
    Preset { name: "Numbers", about: "Every figure about your own sessions.", page: Page::Play, spots: &[
        ("continue", 0, 0, 8, 6), ("week", 8, 0, 4, 6),
        ("totals", 0, 6, 12, 2),
        ("last_session", 0, 8, 8, 6), ("most", 8, 8, 4, 6),
        ("speed", 0, 14, 6, 5), ("sessions", 6, 14, 6, 5),
        ("stories", 0, 19, 12, 4),
    ] },
    Preset { name: "Community", about: "Who plays what, and what they say about it.", page: Page::Play, spots: &[
        ("continue", 0, 0, 8, 6), ("live", 8, 0, 4, 2), ("players", 8, 2, 4, 5),
        ("board", 0, 6, 8, 5), ("trending", 8, 7, 4, 4),
        ("reviews", 0, 11, 8, 6), ("try", 8, 11, 4, 6),
    ] },
    Preset { name: "Everything ready", about: "Updates, saves, mods, controllers and your PC.", page: Page::Play, spots: &[
        ("continue", 0, 0, 8, 6), ("updates", 8, 0, 4, 3), ("pads", 8, 3, 4, 3),
        ("ports", 0, 6, 8, 6), ("pc", 8, 6, 4, 3), ("saves", 8, 9, 4, 3),
        ("mods", 0, 12, 6, 4), ("own", 6, 12, 6, 3),
    ] },
    Preset { name: "The port and your copy", about: "The game on the left, everything of yours on the right.", page: Page::Port, spots: &[
        ("last_session", 0, 0, 8, 6), ("copy", 8, 0, 4, 9),
        ("measured", 0, 6, 8, 4),
        ("players", 0, 10, 4, 5), ("typical", 4, 10, 4, 5),
        ("saves", 8, 9, 4, 3), ("mods", 8, 12, 4, 4), ("needs", 8, 16, 4, 4),
        ("problems", 0, 15, 8, 4), ("about", 0, 19, 8, 5),
    ] },
    Preset { name: "Short", about: "What it is, how it runs and your copy.", page: Page::Port, spots: &[
        ("own", 0, 0, 8, 3), ("copy", 8, 0, 4, 8), ("about", 0, 3, 8, 5),
    ] },
    Preset { name: "Performance", about: "Every chart and figure about speed.", page: Page::Port, spots: &[
        ("last_session", 0, 0, 12, 6),
        ("own", 0, 6, 6, 3), ("typical", 6, 6, 6, 4),
        ("speed", 0, 9, 6, 5), ("cards", 6, 10, 6, 5),
        ("measured", 0, 14, 8, 4), ("needs", 8, 15, 4, 4),
        ("sessions", 0, 18, 8, 5), ("options", 8, 19, 4, 4),
    ] },
    Preset { name: "What players say", about: "Reviews, problems and typical speed.", page: Page::Port, spots: &[
        ("players", 0, 0, 4, 5), ("reviews", 4, 0, 8, 7),
        ("live", 0, 5, 4, 2),
        ("problems", 0, 7, 8, 5), ("copy", 8, 7, 4, 8),
        ("cards", 0, 12, 8, 5), ("about", 0, 17, 8, 5),
    ] },
    Preset { name: "All of PortWatch", about: "Everything PortWatch and its testers measured.", page: Page::Port, spots: &[
        ("measured", 0, 0, 8, 4), ("copy", 8, 0, 4, 8),
        ("tests", 0, 4, 8, 3), ("looks", 0, 7, 8, 6),
        ("reach", 8, 8, 4, 5), ("groups", 8, 13, 4, 4),
        ("about", 0, 13, 8, 5), ("project", 8, 17, 4, 4),
    ] },
];

pub fn presets(page: Page) -> impl Iterator<Item = &'static Preset> {
    PRESETS.iter().filter(move |preset| preset.page == page)
}

pub fn standard(page: Page) -> Layout {
    presets(page).next().map(Preset::layout).unwrap_or_default()
}

fn to_value(layout: &Layout) -> Value {
    layout
        .iter()
        .map(|item| json!({"id": item.id, "x": item.x, "y": item.y, "w": item.w, "h": item.h}))
        .collect()
}

/// What was saved, without panels this version does not know. The file may be edited by hand.
fn from_value(value: &Value, page: Page) -> Option<Layout> {
    let number = |item: &Value, key: &str| {
        let number = item[key].as_i64().unwrap_or(0);
        i32::try_from(number.clamp(0, 500)).unwrap_or(0)
    };
    let mut layout: Layout = Vec::new();
    for item in value.as_array()? {
        let Some(panel) = item["id"].as_str().and_then(find) else {
            continue;
        };
        if panel.on(page) && !layout.iter().any(|known| known.id == panel.id) {
            layout.push(
                Placed {
                    id: panel.id,
                    x: number(item, "x"),
                    y: number(item, "y"),
                    w: number(item, "w"),
                    h: number(item, "h"),
                }
                .fitted(),
            );
        }
    }
    Some(settle(layout, None))
}

fn saved(settings: &Settings, target: &Target) -> Option<Layout> {
    let all = settings.raw(KEY)?;
    let value = match target {
        Target::Play => &all["play"],
        Target::Ports => &all["port"],
        Target::Port(id) => &all["ports"][id.to_lowercase()],
    };
    from_value(value, target.page())
}

/// Whether this port has a layout of its own.
pub fn has_own(settings: &Settings, port_id: &str) -> bool {
    saved(settings, &Target::Port(port_id.to_owned())).is_some()
}

pub fn current(settings: &Settings, target: &Target) -> Layout {
    saved(settings, target)
        .or_else(|| match target {
            Target::Port(_) => saved(settings, &Target::Ports),
            _ => None,
        })
        .unwrap_or_else(|| standard(target.page()))
}

/// The player's own presets for a page.
pub fn own_presets(settings: &Settings, page: Page) -> Vec<(String, Layout)> {
    let name = page_name(page);
    settings
        .raw(KEY)
        .and_then(|all| all["presets"].as_array())
        .into_iter()
        .flatten()
        .filter(|preset| preset["page"] == name)
        .filter_map(|preset| {
            Some((
                preset["name"].as_str()?.to_owned(),
                from_value(&preset["panels"], page)?,
            ))
        })
        .collect()
}

fn page_name(page: Page) -> &'static str {
    match page {
        Page::Play => "play",
        Page::Port => "port",
    }
}

fn all(settings: &Settings) -> Map<String, Value> {
    settings
        .raw(KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// A change to the layouts: the setting to save and its new value.
pub type Change = (&'static str, Value);

/// Saves a layout; `None` goes back to the one for all ports, or to the standard one.
pub fn save(settings: &Settings, target: &Target, layout: Option<&Layout>) -> Change {
    let mut all = all(settings);
    let value = layout.map(to_value);
    let set = |map: &mut Map<String, Value>, key: String| match value.clone() {
        Some(value) => {
            map.insert(key, value);
        }
        None => {
            map.remove(&key);
        }
    };
    match target {
        Target::Play | Target::Ports => set(&mut all, page_name(target.page()).to_owned()),
        Target::Port(id) => {
            let mut ports = all
                .get("ports")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            set(&mut ports, id.to_lowercase());
            all.insert("ports".to_owned(), ports.into());
        }
    }
    (KEY, all.into())
}

/// Saves the layout as a preset; one with the same name is replaced.
pub fn save_preset(
    settings: &Settings,
    page: Page,
    name: &str,
    layout: &Layout,
) -> Result<Change, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the preset a name.");
    }
    let mut all = delete_preset(settings, page, name).1;
    let mut list = all["presets"].as_array().cloned().unwrap_or_default();
    if list.len() >= PRESET_LIMIT {
        return Err("That is enough presets. Delete one first.");
    }
    list.push(json!({"name": name, "page": page_name(page), "panels": to_value(layout)}));
    all["presets"] = list.into();
    Ok((KEY, all))
}

pub fn delete_preset(settings: &Settings, page: Page, name: &str) -> Change {
    let mut all = all(settings);
    if let Some(list) = all.get_mut("presets").and_then(Value::as_array_mut) {
        list.retain(|preset| {
            preset["page"] != page_name(page)
                || preset["name"]
                    .as_str()
                    .is_none_or(|known| known.to_lowercase() != name.trim().to_lowercase())
        });
    }
    (KEY, all.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(layout: &Layout) {
        for (at, item) in layout.iter().enumerate() {
            assert!(item.x >= 0 && item.x + item.w <= COLUMNS && item.y >= 0);
            for other in &layout[at + 1..] {
                assert!(!item.hits(other), "{} is on {}", item.id, other.id);
            }
        }
    }

    fn at(layout: &Layout, id: &str) -> (i32, i32) {
        let item = layout.iter().find(|item| item.id == id).unwrap();
        (item.x, item.y)
    }

    #[test]
    fn presets_hold_the_panels_and_sizes_they_name() {
        for preset in PRESETS {
            let layout = preset.layout();
            valid(&layout);
            assert_eq!(layout.len(), preset.spots.len());
            for &(id, x, _, w, h) in preset.spots {
                let panel = find(id).unwrap();
                assert!(panel.on(preset.page), "{} in {}", id, preset.name);
                let item = layout.iter().find(|item| item.id == id).unwrap();
                assert_eq!((item.x, item.w, item.h), (x, w, h), "{id} {}", preset.name);
            }
        }
        for panel in PANELS {
            for (low, first, high) in [panel.w, panel.h] {
                assert!(low <= first && first <= high, "{}", panel.id);
            }
        }
    }

    #[test]
    fn others_make_way_and_gaps_close() {
        let start = standard(Page::Play);
        // Everywhere on the grid, nothing overlaps and nothing gets lost.
        for item in &start {
            for x in 0..COLUMNS {
                for y in 0..22 {
                    let moved = put(
                        &start,
                        Placed {
                            x,
                            y,
                            ..item.clone()
                        },
                    );
                    valid(&moved);
                    assert_eq!(moved.len(), start.len());
                }
            }
        }
        // Dropped on the top of the first panel, it takes the first place.
        let ports = start.iter().find(|item| item.id == "ports").unwrap();
        let moved = put(
            &start,
            Placed {
                y: 1,
                ..ports.clone()
            },
        );
        assert_eq!(at(&moved, "ports"), (0, 0));
        assert_eq!(at(&moved, "continue"), (0, 6));
        assert_eq!(at(&nudge(&start, "ports", 0, -1), "ports").1, 0);
        assert!(at(&nudge(&start, "continue", 0, 1), "continue").1 > 0);
        assert_eq!(nudge(&start, "continue", -1, 0), start);
        let removed = remove(&start, "continue");
        assert_eq!(at(&removed, "ports"), (0, 0));
        // Never smaller or larger than the panel allows.
        let grown = put(
            &start,
            Placed {
                w: 99,
                h: 99,
                ..ports.clone()
            },
        );
        let ports = grown.iter().find(|item| item.id == "ports").unwrap();
        assert_eq!((ports.x, ports.w, ports.h), (0, 12, 10));
        let added = add(&start, find("totals").unwrap());
        valid(&added);
        assert_eq!(added.len(), start.len() + 1);
    }

    #[test]
    fn layouts_are_kept_per_page_and_port() {
        let mut settings = Settings::default();
        let darner = Target::Port("Darner".to_owned());
        let keep = |settings: &mut Settings, (key, value): Change| settings.set(key, value);
        let short = remove(&standard(Page::Port), "about");
        let change = save(&settings, &Target::Ports, Some(&short));
        keep(&mut settings, change);
        assert_eq!(current(&settings, &darner), short);
        assert!(!has_own(&settings, "darner"));

        let own = remove(&short, "copy");
        let change = save(&settings, &darner, Some(&own));
        keep(&mut settings, change);
        assert!(has_own(&settings, "darner"));
        assert_eq!(current(&settings, &darner), own);
        assert_eq!(current(&settings, &Target::Port("cnf".into())), short);
        assert_eq!(current(&settings, &Target::Play), standard(Page::Play));

        for _ in 0..2 {
            let change = save_preset(&settings, Page::Port, " Mine ", &own).unwrap();
            keep(&mut settings, change);
        }
        assert_eq!(
            own_presets(&settings, Page::Port),
            [("Mine".to_owned(), own)]
        );
        assert!(own_presets(&settings, Page::Play).is_empty());
        assert!(save_preset(&settings, Page::Port, " ", &short).is_err());
        let change = delete_preset(&settings, Page::Port, "mine");
        keep(&mut settings, change);
        assert!(own_presets(&settings, Page::Port).is_empty());

        let change = save(&settings, &darner, None);
        keep(&mut settings, change);
        assert_eq!(current(&settings, &darner), short);

        // An edited file cannot break the page.
        settings.set(KEY, json!({"play": [
            {"id": "week", "x": -4, "y": 9999, "w": 80}, {"id": "week"}, {"id": "copy"}, {"id": 4}, 7
        ], "port": "no"}));
        let read = current(&settings, &Target::Play);
        assert_eq!(
            read,
            [Placed {
                id: "week",
                x: 0,
                y: 0,
                w: 12,
                h: 4
            }]
        );
        assert_eq!(current(&settings, &Target::Ports), standard(Page::Port));
    }
}
