//! Carries saves from other launchers and ports over to the ports of ViceLauncher.
//!
//! Saves are only copied. Each port gets its own copy in its save library first, and what a port
//! already had is backed up before it is replaced.

use crate::catalog::Catalog;
use crate::progress::Reporter;
use crate::save_progress::{self, SaveSummary};
use crate::{americas, custom_import, install, saves_ops, store};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use vl_core::settings::Settings;

/// The saves that go into a port when it is played for the first time: port id to archive.
const WAITING: &str = "savesWaiting";

/// Saves that can be carried over.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    pub name: String,
    /// A saves folder, or a zip with saves.
    pub place: PathBuf,
    pub story: SaveSummary,
}

impl Source {
    /// When these were saved last.
    pub fn newest(&self) -> Option<i64> {
        self.story.saved_at_unix.or(self.story.last_write_unix)
    }
}

/// A port that can get them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    pub port_id: String,
    pub name: String,
    pub installed: bool,
    /// Where it keeps its saves.
    pub folder: PathBuf,
    /// What is in there now.
    pub story: SaveSummary,
    /// Saves were carried over already and go in when it is first played.
    pub waiting: bool,
}

impl Target {
    pub fn has_saves(&self) -> bool {
        self.story.file_count > 0
    }

    pub fn uses(&self, source: &Source) -> bool {
        saves_ops::same_path(&self.folder, &source.place)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    /// The newest first.
    pub sources: Vec<Source>,
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Carried {
    /// Ports that have the saves now.
    pub now: usize,
    /// Ports that get them when they are first played.
    pub later: usize,
    pub failed: Vec<String>,
}

fn add(sources: &mut Vec<Source>, name: String, place: PathBuf) {
    if sources
        .iter()
        .any(|source| saves_ops::same_path(&source.place, &place))
    {
        return;
    }
    let story = save_progress::scan_folder(&place);
    if story.file_count > 0 {
        sources.push(Source { name, place, story });
    }
}

/// Looks where Americas Launcher and every known port keep their saves. `ports` are the ports that
/// can get them, by id and name.
pub fn find(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    ports: &[(String, String)],
) -> Found {
    let mut sources = Vec::new();
    if let Ok(found) = americas::read(local_root, settings, catalog, &ids_of(ports), None) {
        add_americas(&mut sources, &found, ports);
    }
    // From disk: a port that was just played has none waiting any more.
    let waiting = waiting(&store::load_settings(local_root));
    let targets: Vec<Target> = ports
        .iter()
        .map(|(id, name)| {
            let folder = saves_ops::save_dir(local_root, settings, catalog, id);
            Target {
                port_id: id.clone(),
                name: name.clone(),
                installed: install::is_installed(local_root, settings, id),
                story: save_progress::scan_folder(&folder),
                folder,
                waiting: waiting.keys().any(|key| key.eq_ignore_ascii_case(id)),
            }
        })
        .collect();
    for target in &targets {
        add(&mut sources, target.name.clone(), target.folder.clone());
    }
    // Ports that are not offered here can still have left saves behind.
    for recipe in &catalog.recipes {
        let place = saves_ops::save_dir(local_root, settings, catalog, &recipe.id);
        // Many ports share a folder of this account; the others keep saves in their own.
        let shared = recipe.saves.contains(['%', '$']);
        let name = match family(&place).filter(|_| shared) {
            Some(family) => format!("Ports with the folder {family}"),
            None => saves_ops::port_name(catalog, &recipe.id),
        };
        add(&mut sources, name, place);
    }
    sources.sort_by_key(|source| std::cmp::Reverse(source.newest()));
    Found { sources, targets }
}

fn ids_of(ports: &[(String, String)]) -> Vec<String> {
    ports.iter().map(|(id, _)| id.clone()).collect()
}

fn add_americas(sources: &mut Vec<Source>, found: &americas::Found, ports: &[(String, String)]) {
    for port in found.ports.iter().filter(|port| port.save_files > 0) {
        let name = ports
            .iter()
            .find(|(id, _)| *id == port.port_id)
            .map_or(&port.name, |(_, name)| name);
        add(
            sources,
            format!("{name} in Americas Launcher"),
            port.saves.clone(),
        );
    }
}

/// The name of the data folder several ports share, such as `victory`.
fn family(saves: &Path) -> Option<String> {
    let data = saves_ops::data_folder(saves)?;
    let name = data.file_name()?.to_string_lossy().into_owned();
    if name.eq_ignore_ascii_case("data") {
        return Some(data.parent()?.file_name()?.to_string_lossy().into_owned());
    }
    Some(name)
}

/// The saves in something the player picked: a zip, the folder of a launcher or port, or saves.
pub fn pick(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    ports: &[(String, String)],
    picked: &Path,
) -> Result<Vec<Source>, String> {
    let name = picked
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| picked.display().to_string());
    if picked.is_file() {
        let story = save_progress::scan_zip(picked);
        if !story.has_saves() {
            return Err(format!("{name} has no GTA VI saves in it."));
        }
        return Ok(vec![Source {
            name,
            place: picked.to_path_buf(),
            story,
        }]);
    }
    if picked.parent().is_none() {
        return Err("That is a whole drive. Pick the folder the saves are in.".to_owned());
    }
    let mut sources = Vec::new();
    if let Ok(found) = americas::read(local_root, settings, catalog, &ids_of(ports), Some(picked)) {
        add_americas(&mut sources, &found, ports);
    }
    if sources.is_empty() {
        match custom_import::saves_in(picked) {
            Some(place) => add(&mut sources, name, place),
            // Any folder has files; only one with real saves may replace those of a port.
            None if save_progress::story(picked).has_saves() => {
                add(&mut sources, name, picked.to_path_buf());
            }
            None => {}
        }
    }
    if sources.is_empty() {
        return Err(
            "There are no GTA VI saves in that folder. Pick the one named saves, the folder of the port, or the folder of the launcher."
                .to_owned(),
        );
    }
    Ok(sources)
}

/// Copies `source` to each of `ports`: into the port when it is installed, or else for the first
/// time it is played.
pub fn carry(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    source: &Source,
    ports: &[String],
) -> Carried {
    let mut done = Carried::default();
    for id in ports {
        let place = || -> Result<bool, String> {
            let folder = saves_ops::save_dir(local_root, settings, catalog, id);
            if saves_ops::same_path(&folder, &source.place) {
                return Ok(true);
            }
            let (_, archive) = saves_ops::keep_copy(
                local_root,
                id,
                &source.place,
                &format!("From {}", source.name),
                "Carried over.",
            )?;
            if install::is_installed(local_root, settings, id) {
                saves_ops::place_kept(
                    local_root,
                    settings,
                    catalog,
                    id,
                    &archive,
                    "before carrying saves over",
                )?;
                return Ok(true);
            }
            set_waiting(local_root, id, Some(&archive))?;
            Ok(false)
        };
        match place() {
            Ok(true) => done.now += 1,
            Ok(false) => done.later += 1,
            Err(error) => done
                .failed
                .push(format!("{}: {error}", saves_ops::port_name(catalog, id))),
        }
    }
    done
}

/// Puts the saves that were carried over to a port in place, just before it is first played.
pub(crate) fn before_play(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    port_id: &str,
    progress: &Reporter,
) -> Result<(), String> {
    // Read from disk: what the caller holds can be older than the last time this ran.
    let Some(archive) = waiting(&store::load_settings(local_root))
        .into_iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(port_id))
        .and_then(|(_, archive)| archive.as_str().map(str::to_owned))
    else {
        return Ok(());
    };
    // Once only, or a second try could replace what was played in between.
    set_waiting(local_root, port_id, None)?;
    // Several ports share one folder, so another of them may have been played on since.
    let folder = saves_ops::save_dir(local_root, settings, catalog, port_id);
    let kept = saves_ops::library_root(local_root, port_id).join(&archive);
    let carried = std::fs::metadata(kept)
        .and_then(|file| file.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|at| at.as_secs() as i64);
    let played = save_progress::scan_folder(&folder).last_write_unix;
    if let (Some(played), Some(carried)) = (played, carried)
        && played > carried
    {
        progress.log(
            "This port already has newer saves, so the ones you carried over were not put in place. They are on its Saves page."
                .to_owned(),
        );
        return Ok(());
    }
    saves_ops::place_kept(
        local_root,
        settings,
        catalog,
        port_id,
        &archive,
        "before carrying saves over",
    )
    .map_err(|error| {
        format!(
            "The saves you carried over could not be put in place: {error}\n\nThey are kept on the Saves page of this port. Press Play again to start without them."
        )
    })?;
    progress.log("The saves you carried over are in place.".to_owned());
    Ok(())
}

fn waiting(settings: &Settings) -> Map<String, Value> {
    settings
        .raw(WAITING)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn set_waiting(local_root: &Path, port_id: &str, archive: Option<&str>) -> Result<(), String> {
    store::update_settings(local_root, |settings| {
        put_waiting(settings, port_id, archive);
    })
    .map(|_| ())
    .map_err(|error| error.to_string())
}

fn put_waiting(settings: &mut Settings, port_id: &str, archive: Option<&str>) {
    let mut all = waiting(settings);
    all.retain(|id, _| !id.eq_ignore_ascii_case(port_id));
    if let Some(archive) = archive {
        all.insert(port_id.to_owned(), Value::from(archive));
    }
    settings.set(WAITING, Value::Object(all));
}

/// The player chose other saves for a port, so the ones that wait must not replace them.
pub(crate) fn forget(local_root: &Path, port_id: &str) -> Result<(), String> {
    if waiting(&store::load_settings(local_root))
        .keys()
        .any(|id| id.eq_ignore_ascii_case(port_id))
    {
        set_waiting(local_root, port_id, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetLayout;
    use serde_json::json;
    use std::fs;

    fn header(progress: f64) -> Vec<u8> {
        let mut data = vec![0u8; 296];
        data[16..24].copy_from_slice(&1_796_000_000i64.to_le_bytes());
        data[24..28].copy_from_slice(&((progress * 4_294_967_296.0) as u32).to_le_bytes());
        data
    }

    fn save(folder: &Path, progress: f64) {
        let slot = folder.join("SARC0004/v7");
        fs::create_dir_all(&slot).unwrap();
        fs::write(slot.join("1"), header(progress)).unwrap();
    }

    fn progress(folder: &Path) -> u32 {
        (save_progress::story(folder).progress * 100.0).round() as u32
    }

    struct Pc {
        root: PathBuf,
        local: PathBuf,
        settings: Settings,
        catalog: Catalog,
    }

    impl Drop for Pc {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    impl Pc {
        fn saves(&self, id: &str) -> PathBuf {
            self.root.join(id).join("7952987A/saves")
        }
    }

    /// VODKA has saves, Coroq is installed with other saves, Darner is not installed.
    fn pc(name: &str) -> Pc {
        let root = std::env::temp_dir().join(format!("vl-carry-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = |id: &str| root.join(id).join("7952987A/saves");
        let settings = Settings::parse(
            &json!({
                "workspaceRoot": root.join("ports"),
                "saveOverrides": {
                    "vodka": folder("vodka"), "coroq": folder("coroq"), "darner": folder("darner"),
                },
            })
            .to_string(),
        )
        .unwrap();
        let local = root.join("local");
        fs::create_dir_all(&local).unwrap();
        store::save_settings(&local, &settings).unwrap();
        fs::create_dir_all(root.join("ports/coroq")).unwrap();
        store::save_state(&local, &settings, "coroq", &json!({"phase": "Ready"})).unwrap();
        save(&folder("vodka"), 0.38);
        save(&folder("coroq"), 0.12);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap();
        Pc {
            local,
            settings,
            catalog: crate::catalog::load_catalog(&AssetLayout::from_root(repo)).unwrap(),
            root,
        }
    }

    fn quiet() -> Reporter {
        Reporter::new(std::sync::mpsc::channel().0, "saves", None)
    }

    fn ports() -> Vec<(String, String)> {
        ["vodka", "coroq", "darner"]
            .map(|id| (id.to_owned(), id.to_uppercase()))
            .to_vec()
    }

    #[test]
    fn saves_go_to_every_port_and_nothing_is_lost() {
        let pc = pc("every");
        let (settings, catalog) = (&pc.settings, &pc.catalog);
        let found = find(&pc.local, settings, catalog, &ports());
        let source = found
            .sources
            .iter()
            .find(|source| saves_ops::same_path(&source.place, &pc.saves("vodka")))
            .unwrap();
        assert!((source.story.progress - 0.38).abs() < 0.001);
        assert!(found.targets[0].uses(source));
        assert!(found.targets[1].installed && found.targets[1].has_saves());
        assert!(!found.targets[2].installed && !found.targets[2].has_saves());

        let done = carry(&pc.local, settings, catalog, source, &ids_of(&ports()));
        assert_eq!((done.now, done.later, done.failed), (2, 1, vec![]));
        assert_eq!(progress(&pc.saves("vodka")), 38);
        assert_eq!(progress(&pc.saves("coroq")), 38);
        let backups = fs::read_dir(pc.local.join("saves/coroq/auto"))
            .unwrap()
            .flatten()
            .filter(|file| file.path().extension().is_some_and(|end| end == "zip"))
            .map(|file| save_progress::scan_zip(&file.path()).progress)
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert!((backups[0] - 0.12).abs() < 0.001);

        // Darner gets them the first time it starts, and only then.
        assert!(!pc.saves("darner").exists());
        assert!(
            find(
                &pc.local,
                &store::load_settings(&pc.local),
                catalog,
                &ports()
            )
            .targets[2]
                .waiting
        );
        let start = || before_play(&pc.local, settings, catalog, "darner", &quiet());
        start().unwrap();
        assert_eq!(progress(&pc.saves("darner")), 38);
        save(&pc.saves("darner"), 0.5);
        start().unwrap();
        assert_eq!(progress(&pc.saves("darner")), 50);
    }

    #[test]
    fn saves_that_wait_give_way_to_a_later_choice() {
        let pc = pc("later");
        let source = Source {
            name: "VODKA".to_owned(),
            place: pc.saves("vodka"),
            ..Source::default()
        };
        let darner = ["darner".to_owned()];
        let start = || before_play(&pc.local, &pc.settings, &pc.catalog, "darner", &quiet());
        carry(&pc.local, &pc.settings, &pc.catalog, &source, &darner);
        saves_ops::import_saves(
            &pc.local,
            &pc.settings,
            &pc.catalog,
            "darner",
            &pc.saves("coroq"),
            &quiet(),
        )
        .unwrap();
        start().unwrap();
        assert_eq!(progress(&pc.saves("darner")), 12);

        // A copy that is gone is said once; the port starts the next time.
        carry(&pc.local, &pc.settings, &pc.catalog, &source, &darner);
        for file in fs::read_dir(pc.local.join("saves/darner"))
            .unwrap()
            .flatten()
        {
            let _ = fs::remove_file(file.path());
        }
        assert!(start().is_err());
        start().unwrap();
        assert_eq!(progress(&pc.saves("darner")), 12);
    }

    #[test]
    fn save_sync_follows_the_newest_saves_and_never_goes_back_in_the_story() {
        let mut pc = pc("sync");
        fs::create_dir_all(pc.root.join("ports/vodka")).unwrap();
        store::save_state(&pc.local, &pc.settings, "vodka", &json!({"phase": "Ready"})).unwrap();
        let play = |pc: &Pc, id: &str, story: f64, day: i64| {
            let mut data = header(story);
            data[16..24].copy_from_slice(&(1_796_000_000i64 + day * 86_400).to_le_bytes());
            fs::write(pc.saves(id).join("SARC0004/v7/1"), data).unwrap();
        };
        let start = |pc: &Pc, id: &str| {
            saves_ops::sync_before_play(&pc.local, &pc.settings, &pc.catalog, id, &quiet());
        };
        play(&pc, "vodka", 0.38, 1);
        start(&pc, "coroq");
        assert_eq!(progress(&pc.saves("coroq")), 12, "sync is off");

        pc.settings = saves_ops::set_save_sync_enabled(&pc.local, true).unwrap();
        start(&pc, "coroq");
        assert_eq!(progress(&pc.saves("coroq")), 38);
        play(&pc, "coroq", 0.41, 2);
        start(&pc, "vodka");
        assert_eq!(progress(&pc.saves("vodka")), 41);

        play(&pc, "coroq", 0.02, 3);
        start(&pc, "vodka");
        assert_eq!(progress(&pc.saves("vodka")), 41, "a new game stays apart");

        pc.settings =
            saves_ops::set_save_sync_assignment(&pc.local, "vodka", Some(("vodka", "a.zip")))
                .unwrap();
        play(&pc, "coroq", 0.60, 4);
        start(&pc, "vodka");
        assert_eq!(progress(&pc.saves("vodka")), 41, "another save was chosen");
    }

    #[test]
    fn ports_that_share_a_folder_do_not_undo_each_other() {
        let mut pc = pc("shared");
        let shared = pc.saves("darner");
        let folders = json!({"vodka": pc.saves("vodka"), "darner": shared, "tequila": shared});
        pc.settings = store::set_setting(&pc.local, "saveOverrides", folders).unwrap();
        let source = Source {
            name: "VODKA".to_owned(),
            place: pc.saves("vodka"),
            ..Source::default()
        };
        let both = ["darner".to_owned(), "tequila".to_owned()];
        let done = carry(&pc.local, &pc.settings, &pc.catalog, &source, &both);
        assert_eq!((done.later, done.failed), (2, vec![]));
        let start = |id: &str| before_play(&pc.local, &pc.settings, &pc.catalog, id, &quiet());
        start("darner").unwrap();
        assert_eq!(progress(&shared), 38);
        save(&shared, 0.6);
        let slot = fs::File::options()
            .write(true)
            .open(shared.join("SARC0004/v7/1"))
            .unwrap();
        slot.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
            .unwrap();
        start("tequila").unwrap();
        assert_eq!(progress(&shared), 60);
    }

    #[test]
    fn only_real_saves_can_be_picked() {
        let pc = pc("pick");
        let pick = |place: &Path| pick(&pc.local, &pc.settings, &pc.catalog, &ports(), place);
        assert_eq!(
            pick(&pc.root.join("vodka")).unwrap()[0].place,
            pc.saves("vodka")
        );
        assert_eq!(pick(&pc.saves("vodka")).unwrap().len(), 1);
        fs::write(pc.root.join("local/notes.txt"), "x").unwrap();
        assert!(pick(&pc.root.join("local")).is_err());
        assert!(pick(&pc.root.join("local/notes.txt")).is_err());

        let (_, archive) =
            saves_ops::keep_copy(&pc.local, "vodka", &pc.saves("vodka"), "a", "").unwrap();
        let zip = pick(&pc.local.join("saves/vodka").join(archive)).unwrap();
        let done = carry(
            &pc.local,
            &pc.settings,
            &pc.catalog,
            &zip[0],
            &["coroq".to_owned()],
        );
        assert_eq!((done.now, done.failed), (1, vec![]));
        assert_eq!(progress(&pc.saves("coroq")), 38);
    }
}
