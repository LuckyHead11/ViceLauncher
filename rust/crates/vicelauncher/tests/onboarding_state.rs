use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vicelauncher_app::ui::onboarding::{
    OnboardingField, OnboardingState, OnboardingStep, PackKind,
};
use vl_core::settings::Settings;
use vl_services::controllers::drivers::DriverStatus;
use vl_services::deps::DepItem;
use vl_services::onboarding::{GameFolderCheck, GameScan, suggest_ports_folder};

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "vl-onboarding-state-{tag}-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dep(id: &str, ok: bool, installable: bool) -> DepItem {
    DepItem {
        id: id.to_owned(),
        name: match id {
            "git" => "Git",
            "rust" => "Rust",
            "vcredist" => "Visual C++ runtime",
            _ => "DirectX Shader Compiler",
        }
        .to_owned(),
        ok,
        detail: if ok { "Installed" } else { "Missing" }.to_owned(),
        installable,
    }
}

fn driver(id: &'static str, ok: bool, installable: bool) -> DriverStatus {
    DriverStatus {
        id,
        title: if id == "vigem" {
            "ViGEmBus virtual gamepad"
        } else {
            "HidHide (hide physical pad)"
        }
        .to_owned(),
        ok,
        installable,
        detail: if ok { "Installed" } else { "Missing" }.to_owned(),
        action: (!ok).then(|| format!("Install {}", id)),
        note: String::new(),
    }
}

fn packs(ok_git: bool, ok_vigem: bool) -> (Vec<DepItem>, Vec<DriverStatus>) {
    (
        vec![
            dep("git", ok_git, true),
            dep("rust", true, true),
            dep("vcredist", false, false),
            dep("dxc", false, true),
        ],
        vec![
            driver("vigem", ok_vigem, true),
            driver("hidhide", true, true),
        ],
    )
}

fn new_state() -> (OnboardingState, PathBuf) {
    let root = temp_dir("state");
    let (deps, drivers) = packs(false, false);
    let state = OnboardingState::new(&root, &Settings::empty(), &deps, &drivers);
    (state, root)
}

#[cfg(target_os = "macos")]
const AFTER_CHECK: OnboardingStep = OnboardingStep::Privacy;
#[cfg(not(target_os = "macos"))]
const AFTER_CHECK: OnboardingStep = OnboardingStep::Controller;

#[test]
fn step_metadata_is_ordered_complete_and_round_trips() {
    let count = if cfg!(target_os = "macos") { 11 } else { 12 };
    assert_eq!(OnboardingStep::ALL.len(), count);
    for (index, step) in OnboardingStep::ALL.into_iter().enumerate() {
        assert_eq!(step.index(), index);
        assert_eq!(step.total(), count);
        assert!(!step.label().trim().is_empty());
        assert!(!step.title().trim().is_empty());
        assert!(!step.subtitle().trim().is_empty());
        assert_eq!(step.next(), OnboardingStep::ALL.get(index + 1).copied());
        assert_eq!(
            step.previous(),
            index
                .checked_sub(1)
                .map(|previous| OnboardingStep::ALL[previous])
        );
    }
    assert_eq!(
        OnboardingStep::ALL,
        [
            OnboardingStep::Language,
            OnboardingStep::Welcome,
            OnboardingStep::Tour,
            OnboardingStep::Folders,
            OnboardingStep::Saves,
            OnboardingStep::Runtime,
            OnboardingStep::Check,
            #[cfg(not(target_os = "macos"))]
            OnboardingStep::Controller,
            OnboardingStep::Privacy,
            OnboardingStep::Theme,
            OnboardingStep::Accessibility,
            OnboardingStep::Features,
        ]
    );
    assert_eq!(OnboardingStep::Features.next(), None);
    assert_eq!(OnboardingStep::Welcome.skip_label(), "Skip setup");
    assert_eq!(OnboardingStep::Features.skip_label(), "Skip setup");
    assert_eq!(OnboardingStep::Runtime.skip_label(), "Skip for now");
    assert_eq!(OnboardingStep::Accessibility.skip_label(), "Skip for now");
    assert_eq!(OnboardingStep::Theme.skip_label(), "Skip setup");
    assert_eq!(OnboardingStep::Welcome.next(), Some(OnboardingStep::Tour));
    assert_eq!(OnboardingStep::Folders.next(), Some(OnboardingStep::Saves));
    assert_eq!(OnboardingStep::Saves.next(), Some(OnboardingStep::Runtime));
    assert_eq!(OnboardingStep::Runtime.next(), Some(OnboardingStep::Check));
    assert_eq!(OnboardingStep::Check.next(), Some(AFTER_CHECK));
    assert_eq!(OnboardingStep::Privacy.next(), Some(OnboardingStep::Theme));
    assert_eq!(
        OnboardingStep::Theme.next(),
        Some(OnboardingStep::Accessibility)
    );
    assert_eq!(
        OnboardingStep::Accessibility.next(),
        Some(OnboardingStep::Features)
    );
}

#[test]
fn new_onboarding_starts_on_the_language_without_folders() {
    let (state, root) = new_state();
    assert_eq!(state.step, OnboardingStep::Language);
    assert_eq!(state.step_anim_seq, 0);
    assert_eq!(state.step_anim_dir, 0);
    assert_eq!(state.game_folder, "");
    assert_eq!(state.ports_folder, "");
    assert!(!state.ports_edited);
    assert_eq!(state.active_field, OnboardingField::GameFolder);
    assert_eq!(state.cursor, 0);
    assert_eq!(state.game_check, GameFolderCheck::Empty);
    assert!(!state.scanning);
    assert!(!state.has_notice());
    let _ = fs::remove_dir_all(root);
}
#[test]
fn packs_preselect_only_missing_recommended_and_optional_start_unticked() {
    let (deps, drivers) = packs(false, false);
    let root = temp_dir("preselect");
    let state = OnboardingState::new(&root, &Settings::empty(), &deps, &drivers);

    let find = |kind: PackKind, id: &str| {
        state
            .packs
            .iter()
            .find(|pack| pack.kind == kind && pack.id == id)
            .unwrap_or_else(|| panic!("missing pack {kind:?}/{id}"))
    };

    let git = find(PackKind::Dep, "git");
    assert!(git.checked && git.can_toggle() && !git.optional && !git.installed);
    let rust = find(PackKind::Dep, "rust");
    assert!(rust.installed && !rust.checked && !rust.can_toggle());
    let vcredist = find(PackKind::Dep, "vcredist");
    assert!(!vcredist.installable && !vcredist.checked && !vcredist.can_toggle());
    let dxc = find(PackKind::Dep, "dxc");
    assert!(dxc.checked && dxc.can_toggle());

    let vigem = find(PackKind::Driver, "vigem");
    assert!(vigem.optional && vigem.can_toggle() && !vigem.checked);
    let hidhide = find(PackKind::Driver, "hidhide");
    assert!(hidhide.optional && hidhide.installed && !hidhide.can_toggle() && !hidhide.checked);

    let selected: Vec<(PackKind, String)> = state
        .selected_packs()
        .into_iter()
        .map(|(kind, id, _)| (kind, id))
        .collect();
    assert_eq!(
        selected,
        vec![
            (PackKind::Dep, "git".to_owned()),
            (PackKind::Dep, "dxc".to_owned())
        ]
    );
    assert_eq!(state.selected_count(), 2);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn pack_toggle_and_refresh_preserve_manual_choices_and_drop_installed_packs() {
    let root = temp_dir("toggle");
    let (deps, drivers) = packs(false, false);
    let mut state = OnboardingState::new(&root, &Settings::empty(), &deps, &drivers);

    assert!(state.toggle_pack(PackKind::Dep, "git"));
    assert!(!state.toggle_pack(PackKind::Dep, "rust"));
    assert!(state.toggle_pack(PackKind::Driver, "vigem"));
    assert!(state.toggle_pack(PackKind::Dep, "dxc"));
    assert_eq!(state.selected_count(), 1);
    let selected: Vec<(PackKind, String)> = state
        .selected_packs()
        .into_iter()
        .map(|(kind, id, _)| (kind, id))
        .collect();
    assert_eq!(selected, vec![(PackKind::Driver, "vigem".to_owned())]);

    // git installed since the last refresh; dxc stays missing with its manual untick.
    let (deps, drivers) = packs(true, false);
    state.refresh_packs(&deps, &drivers);
    let git = state
        .packs
        .iter()
        .find(|pack| pack.kind == PackKind::Dep && pack.id == "git")
        .unwrap();
    assert!(git.installed && !git.checked && !git.can_toggle());
    let dxc = state
        .packs
        .iter()
        .find(|pack| pack.kind == PackKind::Dep && pack.id == "dxc")
        .unwrap();
    assert!(!dxc.checked && dxc.can_toggle());
    assert_eq!(state.selected_count(), 1);

    // vigem failed and stayed missing: its tick is preserved while dxc's untick stays.
    let (deps, drivers) = packs(true, false);
    state.refresh_packs(&deps, &drivers);
    let vigem = state
        .packs
        .iter()
        .find(|pack| pack.kind == PackKind::Driver && pack.id == "vigem")
        .unwrap();
    assert!(vigem.checked && vigem.can_toggle());
    assert_eq!(state.selected_count(), 1);

    let (deps, drivers) = packs(true, true);
    state.refresh_packs(&deps, &drivers);
    let vigem = state
        .packs
        .iter()
        .find(|pack| pack.kind == PackKind::Driver && pack.id == "vigem")
        .unwrap();
    assert!(vigem.installed && !vigem.checked && !vigem.can_toggle());
    assert_eq!(state.selected_count(), 0);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn folder_text_autosuggests_ports_until_edited_and_refreshes_checks() {
    let root = temp_dir("fields");
    let local = root.join("local");
    let game_a = root.join("game-a");
    let game_b = root.join("game-b");
    fs::create_dir_all(&game_a).unwrap();
    fs::create_dir_all(&game_b).unwrap();
    let (deps, drivers) = packs(false, false);
    let mut state = OnboardingState::new(&local, &Settings::empty(), &deps, &drivers);

    assert!(state.set_folder_text(
        OnboardingField::GameFolder,
        &game_a.to_string_lossy(),
        &local
    ));
    assert_eq!(
        state.ports_folder,
        suggest_ports_folder(&local, &game_a.to_string_lossy())
    );
    assert_eq!(
        state.ports_check.as_ref().map(|result| result.is_ok()),
        Some(true)
    );
    assert!(!state.game_check.ready(), "scan runs asynchronously");

    assert!(!state.set_folder_text(OnboardingField::PortsFolder, "/tmp/custom-ports", &local));
    assert!(state.ports_edited);
    assert!(state.set_folder_text(
        OnboardingField::GameFolder,
        &game_b.to_string_lossy(),
        &local
    ));
    assert_eq!(state.ports_folder, "/tmp/custom-ports");

    state.set_folder_text(OnboardingField::PortsFolder, "", &local);
    assert!(!state.ports_ready());
    assert!(state.ports_check.is_none());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn advance_and_back_are_animated_and_guarded() {
    let (mut state, root) = new_state();
    assert_eq!(state.step, OnboardingStep::Language);
    assert!(!state.back());
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Welcome);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Tour);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Folders);
    assert_eq!(state.step_anim_seq, 3);
    assert_eq!(state.step_anim_dir, 1);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Saves);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Runtime);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Check);
    assert!(state.advance());
    assert_eq!(state.step, AFTER_CHECK);
    if cfg!(not(target_os = "macos")) {
        assert!(state.advance());
        assert_eq!(state.step, OnboardingStep::Privacy);
    } else {
        assert!(state.advance());
    }

    assert!(state.back());
    assert_eq!(state.step, AFTER_CHECK);
    assert_eq!(state.step_anim_dir, -1);

    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Privacy);
    assert_eq!(state.step_anim_dir, 1);

    state.notice = Some(("Something failed".to_owned(), false));
    assert!(state.has_notice());
    state.clear_notice();
    assert!(!state.has_notice());
    state.advance();
    assert_eq!(state.step, OnboardingStep::Theme);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Accessibility);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Features);
    assert_eq!(state.step_anim_dir, 1);
    assert!(!state.advance(), "the last page finishes setup instead");
    assert_eq!(state.step, OnboardingStep::Features);

    // The list of steps only leads back, never past something still to be chosen.
    assert!(!state.return_to(OnboardingStep::Features));
    assert!(state.return_to(OnboardingStep::Folders));
    assert_eq!(state.step, OnboardingStep::Folders);
    assert!(!state.return_to(OnboardingStep::Privacy));
    assert_eq!(state.step, OnboardingStep::Folders);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn scan_sequence_discards_stale_results_and_tracks_scanning_state() {
    let (mut state, root) = new_state();
    let first = state.begin_scan();
    assert!(state.scanning);
    let second = state.begin_scan();
    assert_ne!(first, second);

    let stale = GameFolderCheck::Ready(GameScan {
        folder: "stale".to_owned(),
        ..Default::default()
    });
    assert!(!state.finish_scan(first, stale));
    assert!(state.scanning);
    assert_eq!(state.game_check, GameFolderCheck::Empty);

    let fresh = GameFolderCheck::Ready(GameScan {
        folder: "fresh".to_owned(),
        ..Default::default()
    });
    assert!(state.finish_scan(second, fresh.clone()));
    assert!(!state.scanning);
    assert_eq!(state.game_check, fresh);
    assert!(!state.finish_scan(second, GameFolderCheck::Missing));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn privacy_notice_helpers_render_notice_and_folder_ready_predicate() {
    let (mut state, root) = new_state();
    state.notice = Some(("Installed 1 of 2 packs.".to_owned(), true));
    assert!(state.has_notice());
    assert!(state.ports_check.is_none());
    assert!(!state.ports_ready());
    assert!(Path::new(&state.game_folder).as_os_str().is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn an_updated_launcher_goes_through_setup_with_its_old_choices_filled_in() {
    let root = temp_dir("updated");
    let game = root.join("game");
    fs::create_dir_all(&game).unwrap();
    let game = game.to_string_lossy().into_owned();
    let mut settings = Settings::empty();
    settings.set("gameFolder", game.clone().into());
    // Inside the game folder is refused on every system.
    let ports = root.join("game").join("ports");
    let ports = ports.to_string_lossy().into_owned();
    settings.set("workspaceRoot", ports.clone().into());
    settings.set("shareData", true.into());
    let (deps, drivers) = packs(true, true);
    let mut state = OnboardingState::new(&root, &settings, &deps, &drivers);

    assert!(state.updated);
    assert_eq!(state.title(), "Choose your language");
    assert!(state.advance());
    assert_eq!(state.title(), "Welcome back");
    assert_eq!(state.game_folder, game);
    assert_eq!(state.ports_folder, ports);
    assert!(state.privacy_answer.is_some());
    // Folders already in use are kept, even where a new choice would be refused.
    assert!(!state.ports_ready());
    assert_eq!(state.folders_problem(), None);

    let other = format!("{ports}-other");
    state.set_folder_text(OnboardingField::PortsFolder, &other, &root);
    assert!(!state.keeps_folders());
    assert!(state.folders_problem().is_some());

    settings.set(
        "setupVersion",
        vl_services::onboarding::SETUP_VERSION.into(),
    );
    // Setup is done, so an update only shows what is new and the saves page.
    let mut state = OnboardingState::new(&root, &settings, &[], &[]);
    assert!(state.news && !state.updated);
    assert_eq!(state.folders_problem(), None);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Check);
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Saves);
    assert!(state.at_end() && !state.advance());
    assert!(state.back() && state.back());
    assert_eq!(state.step, OnboardingStep::Welcome);
    state.only(OnboardingStep::Saves);
    assert!(state.at_end() && !state.back());

    // Whoever has seen the saves page before only gets the look at this PC.
    settings.set("newsVersion", 1.into());
    let mut state = OnboardingState::new(&root, &settings, &[], &[]);
    assert!(state.news && state.advance());
    assert_eq!(state.step, OnboardingStep::Check);
    assert!(state.at_end() && !state.advance());

    settings.set("newsVersion", vl_services::onboarding::NEWS_VERSION.into());
    assert_eq!(vl_services::onboarding::setup_due(&settings), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_new_launcher_keeps_the_first_run_words_and_checks() {
    let (mut state, root) = new_state();
    assert!(!state.updated);
    assert_eq!(state.title(), "Choose your language");
    assert!(state.advance());
    assert_eq!(state.title(), "Welcome to ViceLauncher");
    assert!(state.folders_problem().is_some());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_skipped_setup_still_looks_at_the_pc() {
    let (mut state, root) = new_state();
    assert!(state.advance() && state.advance());
    state.skip_to_check();
    assert_eq!(state.step, OnboardingStep::Check);
    assert!(state.at_end() && !state.advance());
    assert!(state.back());
    assert_eq!(state.step, OnboardingStep::Tour);
    assert!(!state.at_end());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_no_to_sharing_explains_itself_once_and_then_stands() {
    let (mut state, root) = new_state();
    while state.step != OnboardingStep::Privacy {
        assert!(state.advance());
    }
    let question = state.title();
    assert!(state.ask_privacy_once());
    assert!(state.privacy_ask);
    assert_ne!(state.title(), question);
    // Back returns to the question itself, not to the page before it.
    assert!(state.back());
    assert_eq!(state.step, OnboardingStep::Privacy);
    assert!(!state.privacy_ask);
    // The second No is final.
    assert!(!state.ask_privacy_once());
    assert!(state.advance());
    assert_eq!(state.step, OnboardingStep::Theme);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn only_ports_without_saves_are_ticked_by_themselves() {
    use vicelauncher_app::ui::carry_saves::CarryView;
    use vl_services::carry_saves::{Found, Source, Target};
    use vl_services::save_progress::SaveSummary;

    let source = |name: &str| Source {
        name: name.to_owned(),
        place: PathBuf::from(name),
        ..Source::default()
    };
    let target = |id: &str, files: usize| Target {
        port_id: id.to_owned(),
        folder: PathBuf::from(id),
        story: SaveSummary {
            file_count: files,
            ..SaveSummary::default()
        },
        ..Target::default()
    };
    let found = Found {
        sources: vec![source("vodka"), source("old")],
        targets: vec![target("vodka", 3), target("coroq", 2), target("darner", 0)],
    };
    let mut view = CarryView::default();
    assert!(view.ports().is_empty());
    view.show(found, None);
    assert_eq!(view.ports(), ["darner"]);
    view.toggle("coroq");
    assert_eq!(view.ports(), ["coroq", "darner"]);
    // Other saves start again from the safe choice.
    view.choose(1);
    assert_eq!(view.ports(), ["darner"]);
    view.show(Found::default(), None);
    assert!(view.ports().is_empty());
}
