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

/// The six main tabs, in the Windows client's order with Controllers after Mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Play,
    Ports,
    Mods,
    Controllers,
    Statistics,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Play,
        Tab::Ports,
        Tab::Mods,
        Tab::Controllers,
        Tab::Statistics,
        Tab::Settings,
    ];

    /// The tabs this system has. Mac ports take no mods and read controllers by themselves.
    pub fn shown() -> Vec<Tab> {
        Self::ALL.into_iter().filter(|tab| tab.is_shown()).collect()
    }

    pub fn is_shown(self) -> bool {
        !(vl_services::mac::ON_MAC && matches!(self, Self::Mods | Self::Controllers))
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Ports => "ports",
            Self::Mods => "mods",
            Self::Controllers => "controllers",
            Self::Statistics => "sessions",
            Self::Settings => "settings",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "PLAY",
            Self::Ports => "PORTS",
            Self::Mods => "MODS",
            Self::Controllers => "INPUT",
            Self::Statistics => "STATS",
            Self::Settings => "SETTINGS",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "play" => Some(Self::Play),
            "ports" => Some(Self::Ports),
            "mods" => Some(Self::Mods),
            "controllers" | "controller" | "input" => Some(Self::Controllers),
            "sessions" | "statistics" | "stats" => Some(Self::Statistics),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

/// The Settings sections, in the navigation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    /// The overview Settings opens on.
    Home,
    General,
    Appearance,
    Accessibility,
    Updates,
    Runtime,
    Cache,
    Saves,
    Statistics,
    Advanced,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 9] = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Accessibility,
        SettingsPage::Updates,
        SettingsPage::Runtime,
        SettingsPage::Cache,
        SettingsPage::Saves,
        SettingsPage::Statistics,
        SettingsPage::Advanced,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Accessibility => "accessibility",
            Self::Updates => "updates",
            Self::Runtime => "runtime",
            Self::Cache => "cache",
            Self::Saves => "saves",
            Self::Statistics => "statistics",
            Self::Advanced => "advanced",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Settings",
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Accessibility => "Accessibility",
            Self::Updates => "Updates",
            Self::Runtime => "Runtime",
            Self::Cache => "Cache",
            Self::Saves => "Saves",
            Self::Statistics => "Statistics",
            Self::Advanced => "Advanced",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Home => "icons/home.svg",
            Self::General => "icons/folder.svg",
            Self::Appearance => "icons/palette.svg",
            Self::Accessibility => "icons/eye.svg",
            Self::Updates => "icons/refresh.svg",
            Self::Runtime => "icons/cpu.svg",
            Self::Cache => "icons/package.svg",
            Self::Saves => "icons/save.svg",
            Self::Statistics => "icons/chart.svg",
            Self::Advanced => "icons/sliders.svg",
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
            .filter(|tab| tab.is_shown())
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
            settings_page: SettingsPage::Home,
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

/// The pages of the Controllers tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ControllersPage {
    #[default]
    Live,
    Buttons,
    Sticks,
    Mouse,
    Tilt,
    Profiles,
    Setup,
}

impl ControllersPage {
    pub const ALL: [ControllersPage; 7] = [
        ControllersPage::Live,
        ControllersPage::Buttons,
        ControllersPage::Sticks,
        ControllersPage::Mouse,
        ControllersPage::Tilt,
        ControllersPage::Profiles,
        ControllersPage::Setup,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Live => "Live view",
            Self::Buttons => "Buttons",
            Self::Sticks => "Sticks and triggers",
            Self::Mouse => "Mouse control",
            Self::Tilt => "Tilt control",
            Self::Profiles => "Profiles",
            Self::Setup => "Setup",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_id_label_and_alias_round_trips() {
        assert_eq!(
            Tab::ALL.map(|tab| tab.label()),
            ["PLAY", "PORTS", "MODS", "INPUT", "STATS", "SETTINGS"]
        );
        for tab in Tab::ALL {
            assert_eq!(Tab::from_setting(tab.id()), Some(tab));
        }
        assert_eq!(Tab::Statistics.id(), "sessions");
        assert_eq!(Tab::Controllers.id(), "controllers");
        assert_eq!(
            ShellState::initial(&Settings::parse(r#"{"startTab":"controllers"}"#).unwrap())
                .active_tab,
            Tab::Controllers
        );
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
    fn runners_are_found_whatever_the_case_and_spacing() {
        let catalog = make_catalog(vec![
            runner("a", "Alpha", "x/a"),
            runner("b", "Beta", "x/b"),
        ]);
        assert_eq!(
            find_runner(&catalog, " B ").map(|runner| runner.id.as_str()),
            Some("b")
        );
        assert!(find_runner(&catalog, "missing").is_none());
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
    fn settings_pages_cover_every_section_and_open_on_the_overview() {
        assert_eq!(
            SettingsPage::ALL.map(|page| page.label()),
            [
                "General",
                "Appearance",
                "Accessibility",
                "Updates",
                "Runtime",
                "Cache",
                "Saves",
                "Statistics",
                "Advanced"
            ]
        );
        for page in SettingsPage::ALL {
            assert!(!page.id().is_empty());
        }
        let mut state = ShellState::initial(&Settings::empty());
        assert_eq!(state.settings_page, SettingsPage::Home);
        state.select_settings_page(SettingsPage::Advanced);
        assert_eq!(state.settings_page, SettingsPage::Advanced);
    }
}
