//! Pure shell navigation/selection state. No IO, settings writes, or GPUI types.

use vl_core::settings::Settings;

/// The five main tabs, in the Windows client's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Play,
    Ports,
    Mods,
    Statistics,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Play,
        Tab::Ports,
        Tab::Mods,
        Tab::Statistics,
        Tab::Settings,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Ports => "ports",
            Self::Mods => "mods",
            Self::Statistics => "sessions",
            Self::Settings => "settings",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "PLAY",
            Self::Ports => "PORTS",
            Self::Mods => "MODS",
            Self::Statistics => "STATISTICS",
            Self::Settings => "SETTINGS",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "play" => Some(Self::Play),
            "ports" => Some(Self::Ports),
            "mods" => Some(Self::Mods),
            "sessions" | "statistics" => Some(Self::Statistics),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

/// In-memory UI state for the shell preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellState {
    pub active_tab: Tab,
    pub selected_port: Option<String>,
    pub theme_pref: String,
}

impl ShellState {
    pub fn initial(settings: &Settings) -> Self {
        let active_tab = settings
            .last_tab()
            .and_then(Tab::from_setting)
            .or_else(|| settings.string("startTab").and_then(Tab::from_setting))
            .unwrap_or(Tab::Play);

        let selected_port = settings
            .selected_port()
            .or_else(|| settings.favorite_port())
            .map(str::to_owned)
            .or_else(|| settings.recent_ports().first().map(|id| (*id).to_owned()));

        let theme = settings.theme().trim();
        let theme_pref = if theme.is_empty() { "dark" } else { theme }.to_owned();

        Self {
            active_tab,
            selected_port,
            theme_pref,
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        self.active_tab = tab;
    }

    pub fn select_port(&mut self, id: &str) {
        let id = id.trim();
        if !id.is_empty() {
            self.selected_port = Some(id.to_owned());
        }
    }

    pub fn open_port(&mut self, id: &str) {
        self.select_port(id);
        self.active_tab = Tab::Ports;
    }

    pub fn set_theme_pref(&mut self, pref: &str) {
        let pref = pref.trim();
        self.theme_pref = if pref.is_empty() { "dark" } else { pref }.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_id_label_and_alias_round_trips() {
        assert_eq!(
            Tab::ALL.map(|tab| tab.label()),
            ["PLAY", "PORTS", "MODS", "STATISTICS", "SETTINGS"]
        );
        for tab in Tab::ALL {
            assert_eq!(Tab::from_setting(tab.id()), Some(tab));
        }
        assert_eq!(Tab::Statistics.id(), "sessions");
        assert_eq!(Tab::from_setting(" statistics "), Some(Tab::Statistics));
        assert_eq!(Tab::from_setting("MODS"), Some(Tab::Mods));
        assert_eq!(Tab::from_setting("unknown"), None);
        assert_eq!(Tab::from_setting(""), None);
    }

    #[test]
    fn initial_tab_prefers_last_then_start_then_play() {
        let last = Settings::parse(r#"{"lastTab":"ports","startTab":"mods"}"#).unwrap();
        assert_eq!(ShellState::initial(&last).active_tab, Tab::Ports);

        let start = Settings::parse(r#"{"startTab":"mods"}"#).unwrap();
        assert_eq!(ShellState::initial(&start).active_tab, Tab::Mods);

        let bad = Settings::parse(r#"{"lastTab":"bogus","startTab":12}"#).unwrap();
        assert_eq!(ShellState::initial(&bad).active_tab, Tab::Play);
        assert_eq!(
            ShellState::initial(&Settings::empty()).active_tab,
            Tab::Play
        );
    }

    #[test]
    fn initial_port_falls_back_selected_favorite_recent() {
        let selected = Settings::parse(
            r#"{"selectedPort":"larp-more-better","favoritePort":"gimzzy","recentPorts":["vodka"]}"#,
        )
        .unwrap();
        assert_eq!(
            ShellState::initial(&selected).selected_port.as_deref(),
            Some("larp-more-better")
        );

        let favorite =
            Settings::parse(r#"{"favoritePort":"gimzzy","recentPorts":["vodka"]}"#).unwrap();
        assert_eq!(
            ShellState::initial(&favorite).selected_port.as_deref(),
            Some("gimzzy")
        );

        let recent = Settings::parse(r#"{"recentPorts":[7,"vodka","cnf"]}"#).unwrap();
        assert_eq!(
            ShellState::initial(&recent).selected_port.as_deref(),
            Some("vodka")
        );

        assert_eq!(ShellState::initial(&Settings::empty()).selected_port, None);
    }

    #[test]
    fn theme_preference_starts_raw_trimmed_and_defaults_dark() {
        let nord = Settings::parse(r#"{"theme":" nord "}"#).unwrap();
        assert_eq!(ShellState::initial(&nord).theme_pref, "nord");
        assert_eq!(ShellState::initial(&Settings::empty()).theme_pref, "dark");
        let blank = Settings::parse(r#"{"theme":"   "}"#).unwrap();
        assert_eq!(ShellState::initial(&blank).theme_pref, "dark");
    }

    #[test]
    fn selection_actions_only_change_their_fields() {
        let mut state = ShellState::initial(&Settings::empty());
        state.select_tab(Tab::Mods);
        assert_eq!(state.active_tab, Tab::Mods);

        state.select_port(" vodka ");
        assert_eq!(state.selected_port.as_deref(), Some("vodka"));
        assert_eq!(state.active_tab, Tab::Mods);

        state.open_port("pengvin");
        assert_eq!(state.selected_port.as_deref(), Some("pengvin"));
        assert_eq!(state.active_tab, Tab::Ports);

        state.open_port("  ");
        assert_eq!(state.selected_port.as_deref(), Some("pengvin"));

        state.set_theme_pref("  Rose Pine ");
        assert_eq!(state.theme_pref, "Rose Pine");
        state.set_theme_pref("   ");
        assert_eq!(state.theme_pref, "dark");
    }
}
