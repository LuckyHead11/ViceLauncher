//! Pure shell navigation/selection state. No IO, settings writes, or GPUI types.

use vl_core::runner::Runner;
use vl_core::settings::Settings;
use vl_services::catalog::Catalog;

pub fn find_runner<'a>(catalog: &'a Catalog, id: &str) -> Option<&'a Runner> {
    let id = id.trim();
    catalog
        .runners
        .iter()
        .find(|runner| runner.id.eq_ignore_ascii_case(id))
}

/// Four quick-play runners: the selected one first, then catalogue order, unique.
pub fn quick_runners<'a>(catalog: &'a Catalog, selected: Option<&str>) -> Vec<&'a Runner> {
    let mut picked: Vec<&Runner> = Vec::with_capacity(4);
    if let Some(runner) = selected.and_then(|id| find_runner(catalog, id)) {
        picked.push(runner);
    }
    for runner in &catalog.runners {
        if picked.len() == 4 {
            break;
        }
        if !picked
            .iter()
            .any(|existing| existing.id.eq_ignore_ascii_case(&runner.id))
        {
            picked.push(runner);
        }
    }
    picked
}

/// Label for the primary Play action; never append an empty-state placeholder as a port name.
pub fn play_button_label(selected_title: Option<&str>) -> String {
    match selected_title
        .map(str::trim)
        .filter(|title| !title.is_empty())
    {
        Some(title) => format!("Play {title}"),
        None => "Play".to_owned(),
    }
}

pub fn port_title(catalog: &Catalog, id: &str) -> String {
    if let Some(runner) = find_runner(catalog, id)
        && !runner.name.trim().is_empty()
    {
        return runner.name.trim().to_owned();
    }
    if let Some(recipe) = catalog
        .recipes
        .iter()
        .find(|recipe| recipe.id.eq_ignore_ascii_case(id.trim()))
        && !recipe.display.trim().is_empty()
    {
        return recipe.display.trim().to_owned();
    }
    id.trim().to_owned()
}

pub fn port_subtitle(catalog: &Catalog, id: &str) -> String {
    let Some(runner) = find_runner(catalog, id) else {
        return if catalog
            .recipes
            .iter()
            .any(|recipe| recipe.id.eq_ignore_ascii_case(id.trim()))
        {
            "Recipe in the catalogue".to_owned()
        } else {
            "Not in the loaded catalogue".to_owned()
        };
    };
    if !runner.repo.trim().is_empty() {
        format!("Catalogue entry · {}", runner.repo.trim())
    } else if !runner.approach.trim().is_empty() {
        format!("Catalogue entry · {}", runner.approach.trim())
    } else {
        "Catalogue entry".to_owned()
    }
}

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

/// The seven Settings sections, in the Windows client's nav order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    Updates,
    Runtime,
    Saves,
    Statistics,
    Advanced,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 7] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Updates,
        SettingsPage::Runtime,
        SettingsPage::Saves,
        SettingsPage::Statistics,
        SettingsPage::Advanced,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Updates => "updates",
            Self::Runtime => "runtime",
            Self::Saves => "saves",
            Self::Statistics => "statistics",
            Self::Advanced => "advanced",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Updates => "Updates",
            Self::Runtime => "Runtime",
            Self::Saves => "Saves",
            Self::Statistics => "Statistics",
            Self::Advanced => "Advanced",
        }
    }
}

/// In-memory UI state for the shell preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellState {
    pub active_tab: Tab,
    pub selected_port: Option<String>,
    pub theme_pref: String,
    pub settings_page: SettingsPage,
}

impl ShellState {
    pub fn initial(settings: &Settings) -> Self {
        // Windows opens on the explicit Start on choice; LastTab is only a fallback.
        let active_tab = settings
            .string("startTab")
            .and_then(Tab::from_setting)
            .or_else(|| settings.last_tab().and_then(Tab::from_setting))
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
            settings_page: SettingsPage::General,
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

    pub fn select_settings_page(&mut self, page: SettingsPage) {
        self.settings_page = page;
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
    fn initial_tab_prefers_start_then_last_then_play() {
        let both = Settings::parse(r#"{"lastTab":"ports","startTab":"mods"}"#).unwrap();
        assert_eq!(ShellState::initial(&both).active_tab, Tab::Mods);

        let last_only = Settings::parse(r#"{"lastTab":"ports"}"#).unwrap();
        assert_eq!(ShellState::initial(&last_only).active_tab, Tab::Ports);

        let start = Settings::parse(r#"{"startTab":"ports"}"#).unwrap();
        assert_eq!(ShellState::initial(&start).active_tab, Tab::Ports);

        let bad = Settings::parse(r#"{"lastTab":"ports","startTab":"bogus"}"#).unwrap();
        assert_eq!(ShellState::initial(&bad).active_tab, Tab::Ports);

        let bad = Settings::parse(r#"{"lastTab":"bogus","startTab":12}"#).unwrap();
        assert_eq!(ShellState::initial(&bad).active_tab, Tab::Play);
        assert_eq!(
            ShellState::initial(&Settings::empty()).active_tab,
            Tab::Play
        );
    }

    #[test]
    fn play_button_label_has_no_empty_state_title() {
        assert_eq!(play_button_label(None), "Play");
        assert_eq!(play_button_label(Some("  ")), "Play");
        assert_eq!(
            play_button_label(Some(" larp-more-better ")),
            "Play larp-more-better"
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

    fn runner(id: &str, name: &str, repo: &str) -> Runner {
        Runner {
            id: id.to_owned(),
            name: name.to_owned(),
            repo: repo.to_owned(),
            ..Runner::default()
        }
    }

    fn make_catalog(runners: Vec<Runner>) -> Catalog {
        Catalog {
            recipes: Vec::new(),
            runners,
        }
    }

    #[test]
    fn quick_runners_are_unique_selected_first_and_capped_at_four() {
        let catalog = make_catalog(vec![
            runner("a", "Alpha", "x/a"),
            runner("b", "Beta", "x/b"),
            runner("c", "Gamma", "x/c"),
            runner("d", "Delta", "x/d"),
            runner("e", "Epsilon", "x/e"),
        ]);
        let first = quick_runners(&catalog, Some("c"));
        let ids: Vec<&str> = first.iter().map(|runner| runner.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b", "d"]);

        let unknown = quick_runners(&catalog, Some("missing"));
        assert_eq!(
            unknown
                .iter()
                .map(|runner| runner.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
        assert!(quick_runners(&make_catalog(Vec::new()), Some("a")).is_empty());
        assert_eq!(
            find_runner(&catalog, " B ").map(|runner| runner.id.as_str()),
            Some("b")
        );
    }

    #[test]
    fn port_title_and_subtitle_use_catalogue_then_fall_back_to_id() {
        let mut catalog = make_catalog(vec![runner(
            "larp-more-better",
            "Larp More Better",
            "x/larp",
        )]);
        catalog.runners.push(runner("bare", "", ""));
        catalog.recipes.push(vl_core::recipe::Recipe {
            id: "recipe-only".to_owned(),
            display: "Recipe Label".to_owned(),
            ..Default::default()
        });

        assert_eq!(port_title(&catalog, "LARP-MORE-BETTER"), "Larp More Better");
        assert_eq!(port_title(&catalog, "bare"), "bare");
        assert_eq!(port_title(&catalog, "recipe-only"), "Recipe Label");
        assert_eq!(port_title(&catalog, "missing"), "missing");
        assert_eq!(
            port_subtitle(&catalog, "larp-more-better"),
            "Catalogue entry · x/larp"
        );
        assert_eq!(
            port_subtitle(&catalog, "bare"),
            "Catalogue entry · Custom runner"
        );
        assert_eq!(
            port_subtitle(&catalog, "recipe-only"),
            "Recipe in the catalogue"
        );
        assert_eq!(
            port_subtitle(&catalog, "missing"),
            "Not in the loaded catalogue"
        );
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

    #[test]
    fn settings_pages_cover_every_section_and_default_to_general() {
        assert_eq!(
            SettingsPage::ALL.map(|page| page.label()),
            [
                "General",
                "Appearance",
                "Updates",
                "Runtime",
                "Saves",
                "Statistics",
                "Advanced"
            ]
        );
        for page in SettingsPage::ALL {
            assert!(!page.id().is_empty());
        }
        let mut state = ShellState::initial(&Settings::empty());
        assert_eq!(state.settings_page, SettingsPage::General);
        state.select_settings_page(SettingsPage::Advanced);
        assert_eq!(state.settings_page, SettingsPage::Advanced);
    }
}
