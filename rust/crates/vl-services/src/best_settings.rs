//! Finds the best graphics preset for this PC: short test flights through the city, each with
//! another preset, until the best one that still reaches the wanted frame rate is known.
//!
//! The flights are flown by VIrage (GPL-3.0-or-later), a benchmark of its own that is fetched
//! when needed and only lies in the port's mods folder while a test runs. It starts the game
//! without a save, so the player's story is not touched.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use vl_core::recipe::{FlagSpec, Recipe};
use vl_core::settings::Settings;

use crate::catalog::Catalog;
use crate::option_menu;
use crate::progress::Reporter;
use crate::quality;
use crate::score::Rig;
use crate::store;

/// The preset that brings the options back from before the last test.
pub const BACKUP: &str = "Before the graphics test";
/// The frame rates to choose from.
pub const GOALS: [u32; 5] = [30, 40, 60, 90, 120];
pub const GOAL_SETTING: &str = "bestSettingsGoal";
pub const PROJECT: &str = "https://github.com/VIrage-bench/VIrage";
const RESULT_KEY: &str = "bestSettings";

const DOWNLOAD: &str = "https://github.com/VIrage-bench/VIrage/releases/download/v1.0.0/virage-v1.0.0-headless-win-x64.zip";
const DOWNLOAD_SHA: &str = "6349c732b1658376436b6b7ad213a1a1cd4df438bfdd2c5229542698dcdf62a0";
const DLL_SHA: &str = "ea953503209a1b5439a56950408894ff0be76fbc5c580fc081c5ad9d2f63a5de";
const ROUTE: &str = "routes/city_30s_smoke.flight";
/// Says that a mods folder holds the test and nothing of the player's.
const MARKER: &str = "ViceLauncher-graphics-test.txt";

static CANCEL: AtomicBool = AtomicBool::new(false);

/// What one test flight measured. `None` when it did not finish.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// Frames the game drew itself, without generated ones.
    pub fps: f64,
    /// The average of the slowest one percent.
    pub low: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub goal: u32,
    /// The preset that was set.
    pub picked: usize,
    /// Every preset that was tried, in that order.
    pub tried: Vec<(usize, Option<Measured>)>,
}

/// Why this port cannot be tested, or `None` when it can.
pub fn unavailable(
    local_root: &Path,
    settings: &Settings,
    id: &str,
    recipe: &Recipe,
    flags: &[FlagSpec],
    rig: &Rig,
) -> Option<&'static str> {
    if !cfg!(windows) {
        return Some("The test runs on Windows only for now.");
    }
    if quality::options_for(flags, rig, 0).options.is_empty() {
        return Some("This port has no picture options a test could set.");
    }
    if crate::install::plays_native(local_root, settings, id, recipe) == Some(true) {
        return Some("The test works with Classic only. Switch the port to Classic first.");
    }
    crate::mods_actions::test_folder(local_root, settings, id)
        .is_none()
        .then_some("This port cannot load the test.")
}

/// Stops the test after the flight that runs now has been closed.
pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

fn reaches(measured: Option<Measured>, goal: u32) -> bool {
    // A few slow frames are normal; a second at half the rate is not smooth any more.
    measured
        .is_some_and(|got| got.fps >= f64::from(goal) * 0.97 && got.low >= f64::from(goal) * 0.5)
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Test(usize),
    Done(usize),
}

/// Starts in the middle and goes up or down from there, so three flights are the most.
fn next(tried: &[(usize, Option<Measured>)], goal: u32) -> Next {
    let best = quality::LEVELS.len() - 1;
    let good = tried
        .iter()
        .filter(|(_, got)| reaches(*got, goal))
        .map(|(level, _)| *level)
        .max();
    let bad = tried
        .iter()
        .filter(|(_, got)| !reaches(*got, goal))
        .map(|(level, _)| *level)
        .min();
    match (good, bad) {
        (None, None) => Next::Test(best / 2),
        (Some(good), bad) if good == best || bad == Some(good + 1) => Next::Done(good),
        (Some(good), _) => Next::Test(good + 1),
        (None, Some(0)) => Next::Done(0),
        (None, Some(bad)) => Next::Test(bad - 1),
    }
}

fn is_frame_cap(key: &str) -> bool {
    // JaXe runs too fast above its own rate.
    key == "--fps {value}" || (key.ends_with("_FRAME_RATE") && !key.starts_with("JAXE_"))
}

/// The highest frame rate cap a port offers, or the lowest one that still allows `goal`.
fn cap(flag: &FlagSpec, goal: Option<u32>) -> String {
    let Some(known) = option_menu::own_choices(flag) else {
        let wide = !flag.desc.contains("40 or 60") && goal.is_none_or(|goal| goal > 60);
        return if wide { "120" } else { "60" }.to_owned();
    };
    let mut rates: Vec<u32> = known
        .iter()
        .filter_map(|choice| choice.value.parse().ok())
        .collect();
    rates.sort_unstable();
    let fits = goal.and_then(|goal| rates.iter().find(|rate| **rate >= goal).copied());
    let open = known
        .iter()
        .find(|choice| choice.value.starts_with("unl"))
        .map(|choice| choice.value.to_string());
    fits.map(|rate| rate.to_string())
        .or(open)
        .or_else(|| rates.last().map(u32::to_string))
        .unwrap_or_else(|| "60".to_owned())
}

fn set_caps(options: &mut BTreeMap<String, String>, flags: &[FlagSpec], goal: Option<u32>) {
    for flag in flags {
        let key = flag.key.trim();
        if is_frame_cap(key) {
            options.insert(key.to_owned(), "1".to_owned());
            options.insert(format!("{key}:value"), cap(flag, goal));
        } else if goal.is_none() && key.ends_with("_VSYNC") {
            let off = option_menu::own_choices(flag)
                .is_some_and(|known| known.iter().any(|choice| choice.value == "off"));
            options.insert(key.to_owned(), if off { "1" } else { "0" }.to_owned());
            if off {
                options.insert(format!("{key}:value"), "off".to_owned());
            }
        }
    }
}

fn as_values(options: &BTreeMap<String, String>) -> Map<String, Value> {
    options
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect()
}

/// The options to play with once `level` turned out best. The presets stop at 60 by themselves.
fn final_options(
    before: &Map<String, Value>,
    flags: &[FlagSpec],
    rig: &Rig,
    level: usize,
    goal: u32,
) -> Map<String, Value> {
    let mut options = quality::apply(before, flags, rig, level);
    if goal > 60 {
        set_caps(&mut options, flags, Some(goal));
    }
    as_values(&options)
}

fn tool_dir(local_root: &Path) -> PathBuf {
    local_root.join("tools").join("virage-1.0.0")
}

fn fetch(local_root: &Path, settings: &Settings, progress: &Reporter) -> Result<PathBuf, String> {
    let dir = tool_dir(local_root);
    let dll = dir.join("mods").join("VIrage.asi");
    let ready = || crate::updater::verify_sha256_file(&dll, DLL_SHA);
    if dll.is_file() && ready().is_ok() && dir.join("mods").join(ROUTE).is_file() {
        return Ok(dir);
    }
    let file = dir.join("virage.zip.download");
    crate::net::download_to(DOWNLOAD, &file, Some(settings), &mut |done, total| {
        progress.progress(
            total
                .filter(|total| *total > 0)
                .map(|total| done as f64 * 100.0 / total as f64),
            "Downloading the test",
        );
    })?;
    let unpacked = crate::updater::verify_sha256_file(&file, DOWNLOAD_SHA).and_then(|()| {
        if crate::virus::wanted(settings)
            && let Some(why) = crate::virus::check_download(&file, "VIrage")?
        {
            progress.log(format!("Not checked for viruses: {why}."));
        }
        unpack(&file, &dir)
    });
    let _ = fs::remove_file(&file);
    unpacked?;
    ready().map_err(|_| {
        "The test was taken away after the download. An antivirus program may have done that."
            .to_owned()
    })?;
    Ok(dir)
}

/// Its mods folder and its licences; the rest of the download is not needed.
fn unpack(file: &Path, dir: &Path) -> Result<(), String> {
    let error = |error: &dyn std::fmt::Display| format!("The test could not be unpacked: {error}");
    let mut archive = fs::File::open(file)
        .map_err(|e| error(&e))
        .and_then(|file| zip::ZipArchive::new(file).map_err(|e| error(&e)))?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| error(&e))?;
        let Some(name) = entry
            .enclosed_name()
            .map(|name| name.to_string_lossy().replace('\\', "/"))
        else {
            continue;
        };
        let wanted = match name.find("mods/") {
            Some(at) if at == 0 || name[..at].ends_with('/') => &name[at..],
            _ => match name.rsplit('/').next() {
                Some(own @ ("LICENSE" | "THIRD_PARTY_LICENSES.txt" | "SOURCE.txt")) => own,
                _ => continue,
            },
        };
        if entry.is_dir() {
            continue;
        }
        let target = dir.join(wanted);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| error(&e))?;
        }
        fs::File::create(&target)
            .and_then(|mut out| std::io::copy(&mut entry, &mut out))
            .map_err(|e| error(&e))?;
    }
    Ok(())
}

/// Puts the test into a port's mods folder, whose own mods were set aside before.
fn place(tool: &Path, mods: &Path) -> Result<(), String> {
    let failed =
        |error: std::io::Error| format!("The test could not be put into the port: {error}");
    let from = tool.join("mods");
    let routes = mods.join("routes");
    fs::create_dir_all(&routes).map_err(failed)?;
    fs::write(
        mods.join(MARKER),
        "ViceLauncher removes this folder's files after its graphics test.\n",
    )
    .map_err(failed)?;
    // Ports load .dll files themselves; an .asi would need a loader.
    for (source, target) in [
        (from.join("VIrage.asi"), mods.join("VIrage.dll")),
        (from.join("VIrage.ini"), mods.join("VIrage.ini")),
        (from.join(ROUTE), mods.join(ROUTE)),
    ] {
        fs::copy(source, target).map_err(failed)?;
    }
    Ok(())
}

/// Takes the test out again, also one that was left behind by a crash. The mods folder it is in
/// must not go back into use with it: this version would fly at every start.
pub(crate) fn clear(mods: &Path) -> Result<(), String> {
    if !mods.join(MARKER).is_file() {
        return Ok(());
    }
    let failed = |error: std::io::Error| {
        format!(
            "The graphics test could not be removed from {}: {error}",
            mods.display()
        )
    };
    for name in ["VIrage.dll", "VIrage.ini"] {
        let file = mods.join(name);
        if file.exists() {
            fs::remove_file(file).map_err(failed)?;
        }
    }
    for name in ["routes", "VIrage"] {
        let folder = mods.join(name);
        if folder.exists() {
            fs::remove_dir_all(folder).map_err(failed)?;
        }
    }
    // Last, so an attempt that stopped half way is taken up again.
    fs::remove_file(mods.join(MARKER)).map_err(failed)?;
    // Only when nothing else came into it.
    let _ = fs::remove_dir(mods);
    Ok(())
}

/// The numbers of a finished flight.
fn read_result(folder: &Path) -> Result<Measured, String> {
    let file = crate::saves_ops::collect_files(folder)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, path)| path)
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("run_01.json"))
        });
    let Some(file) = file else {
        return Err(if folder.join("virage-loaded.txt").is_file() {
            "The game closed before the test was over.".to_owned()
        } else {
            "The port did not load the test.".to_owned()
        });
    };
    let run: Value = fs::read_to_string(&file)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))?;
    if run["valid"].as_bool() != Some(true) {
        return Err(format!(
            "The test flight does not count ({}).",
            run["invalid_reason"].as_str().unwrap_or("no reason given")
        ));
    }
    match (
        run["native_engine_fps"].as_f64(),
        run["low_1pct_avg_fps"].as_f64(),
    ) {
        (Some(fps), Some(low)) if fps > 0.0 => Ok(Measured { fps, low }),
        _ => Err("The test did not measure anything.".to_owned()),
    }
}

/// The last test of a port.
pub fn last(state: &Value) -> Option<Outcome> {
    let saved = state.get(RESULT_KEY)?;
    let level = |value: &Value| {
        usize::try_from(value.as_u64()?)
            .ok()
            .filter(|level| *level < quality::LEVELS.len())
    };
    Some(Outcome {
        goal: saved["goal"].as_u64()? as u32,
        picked: level(&saved["picked"])?,
        tried: saved["tried"]
            .as_array()?
            .iter()
            .filter_map(|run| {
                let got = run["fps"].as_f64().zip(run["low"].as_f64());
                Some((
                    level(&run["level"])?,
                    got.map(|(fps, low)| Measured { fps, low }),
                ))
            })
            .collect(),
    })
}

fn remember(local_root: &Path, settings: &Settings, id: &str, outcome: &Outcome) {
    let tried: Vec<Value> = outcome
        .tried
        .iter()
        .map(|(level, got)| {
            json!({"level": level, "fps": got.map(|got| got.fps), "low": got.map(|got| got.low)})
        })
        .collect();
    let saved = json!({"goal": outcome.goal, "picked": outcome.picked, "tried": tried});
    let _ = store::update_state(local_root, settings, id, &[(RESULT_KEY, saved)]);
}

struct Tester<'a> {
    local_root: &'a Path,
    /// The player's settings, without what must not count as playing.
    settings: Settings,
    catalog: &'a Catalog,
    id: &'a str,
    tool: PathBuf,
    mods: PathBuf,
    /// Coroq is told which file to load.
    by_name: bool,
    progress: &'a Reporter,
}

impl Tester<'_> {
    fn fly(&self, options: &Map<String, Value>, number: usize) -> Result<Measured, String> {
        let folder = self
            .local_root
            .join("tools")
            .join("graphics-test")
            .join(format!("run-{number}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        let text = folder.to_string_lossy().into_owned();
        let mut env: Vec<(&str, String)> = vec![
            ("VIRAGE_AUTO", "1".to_owned()),
            ("VIRAGE_EXIT", "1".to_owned()),
            ("VIRAGE_ROUTE", ROUTE.to_owned()),
            ("VIRAGE_SERIES_DIR", text.clone()),
            ("BENCHMARK_RUN_DIR", text),
            ("VIRAGE_RUNS", "1".to_owned()),
            // The same way once before it counts, so no shader is made while it measures.
            ("VIRAGE_WARMUP_RUNS", "1".to_owned()),
            // A slow PC is what the test is for.
            ("VIRAGE_MAX_STREAMING_PAUSE_MS", "10000".to_owned()),
        ];
        if self.by_name {
            let dll = self.mods.join("VIrage.dll");
            env.push(("COROQ_MODS", String::new()));
            env.push(("COROQ_LOAD_DLLS", dll.to_string_lossy().into_owned()));
        }
        crate::install::launch_test(
            self.local_root,
            &self.settings,
            self.catalog,
            self.id,
            crate::install::TestRun {
                options,
                env: &env,
                place: &|| place(&self.tool, &self.mods),
            },
            self.progress,
        )?;
        // The first start of a version can make its shaders for a long time.
        let most = Duration::from_secs(if number == 1 { 40 * 60 } else { 15 * 60 });
        let started = Instant::now();
        let (mut late, mut stopped) = (false, false);
        while crate::install::session_open() {
            if !late && started.elapsed() > most {
                late = true;
                let _ = crate::install::stop(self.id);
                CANCEL.store(false, Ordering::SeqCst);
            }
            // Stopped while the game was still being started.
            if !stopped && CANCEL.load(Ordering::SeqCst) && crate::install::is_running(self.id) {
                stopped = true;
                let _ = crate::install::stop(self.id);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // A folder the game still held when it closed.
        crate::mods_actions::unpark_mods(self.local_root, &self.settings, self.id)?;
        if CANCEL.load(Ordering::SeqCst) {
            return Err(CANCELLED.to_owned());
        }
        if late {
            return Err("The test took too long and was stopped.".to_owned());
        }
        let result = read_result(&folder);
        if result.is_ok() {
            let _ = fs::remove_dir_all(&folder);
        }
        result
    }
}

pub const CANCELLED: &str = "The graphics test was stopped. Your options are as they were.";

/// Tests, sets the best preset and gives back a line about it.
pub fn run(
    local_root: &Path,
    settings: &Settings,
    catalog: &Catalog,
    id: &str,
    rig: &Rig,
    goal: u32,
    progress: &Reporter,
) -> Result<String, String> {
    CANCEL.store(false, Ordering::SeqCst);
    let recipe = store::recipe_for_id(catalog, id)
        .ok_or_else(|| format!("No recipe for port '{id}' in this build."))?;
    let flags = store::effective_flags(local_root, settings, id, &recipe);
    if let Some(reason) = unavailable(local_root, settings, id, &recipe, &flags, rig) {
        return Err(reason.to_owned());
    }
    let mods = crate::mods_actions::test_folder(local_root, settings, id)
        .ok_or("This port cannot load the test.")?;
    let tool = fetch(local_root, settings, progress)?;
    progress.progress(None, "Backing up your saves");
    let keep = settings.integer("autoSaveKeep", 5).clamp(1, 50) as usize;
    crate::saves_ops::auto_backup(
        local_root,
        settings,
        catalog,
        id,
        "before the graphics test",
        keep,
    )
    .map_err(|error| format!("The saves could not be backed up, so nothing was tested: {error}"))?;

    let mut quiet = settings.clone();
    for key in [
        "sessionReports",
        "sessionScreenshots",
        "autoSaveBefore",
        "autoSaveAfter",
        crate::frames::SETTING,
    ] {
        quiet.set(key, Value::Bool(false));
    }
    let tester = Tester {
        local_root,
        settings: quiet,
        catalog,
        id,
        tool,
        mods,
        by_name: id.eq_ignore_ascii_case("coroq"),
        progress,
    };
    if let Err(error) = crate::port_settings::take_menu_changes(local_root, settings, id, &recipe) {
        progress.log(format!("Could not read the port's own settings: {error}"));
    }
    let before = store::load_options(local_root, settings, id);
    let mut tried: Vec<(usize, Option<Measured>)> = Vec::new();
    let mut flown: Vec<(BTreeMap<String, String>, Option<Measured>)> = Vec::new();
    let picked = loop {
        let level = match next(&tried, goal) {
            Next::Done(level) => break level,
            Next::Test(level) => level,
        };
        if CANCEL.load(Ordering::SeqCst) {
            return Err(CANCELLED.to_owned());
        }
        let picture = quality::options_for(&flags, rig, level).options;
        // Ports with few options have presets that are the same on this PC.
        if let Some((_, got)) = flown.iter().find(|(options, _)| *options == picture) {
            tried.push((level, *got));
            continue;
        }
        let number = flown.len() + 1;
        progress.progress(
            Some(flown.len() as f64 * 100.0 / 3.0),
            format!(
                "Test {number} of up to 3: {}. Leave the game alone, it closes by itself.",
                quality::LEVELS[level]
            ),
        );
        let mut options = quality::apply(&before, &flags, rig, level);
        set_caps(&mut options, &flags, None);
        let got = match tester.fly(&as_values(&options), number) {
            Ok(got) => {
                progress.log(format!(
                    "{}: {:.0} fps, slowest {:.0}",
                    quality::LEVELS[level],
                    got.fps,
                    got.low
                ));
                Some(got)
            }
            Err(error) if error == CANCELLED => return Err(error),
            // The first one shows whether the test works here at all.
            Err(error) if flown.is_empty() => {
                return Err(format!("{error} Your options are as they were."));
            }
            Err(error) => {
                progress.log(format!("{}: {error}", quality::LEVELS[level]));
                None
            }
        };
        flown.push((picture, got));
        tried.push((level, got));
    };
    let options = final_options(&before, &flags, rig, picked, goal);
    crate::option_sync::replace_options(local_root, settings, id, BACKUP, &options)?;
    let reached = tried
        .iter()
        .any(|(level, got)| *level == picked && reaches(*got, goal));
    remember(
        local_root,
        settings,
        id,
        &Outcome {
            goal,
            picked,
            tried,
        },
    );
    let name = quality::LEVELS[picked];
    Ok(if reached {
        format!("{name} is the best preset that holds {goal} fps on this PC. It is set now.")
    } else {
        format!("{goal} fps is out of reach on this PC. {name} comes closest and is set now.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flights(speeds: [f64; 5], goal: u32) -> (usize, usize) {
        let mut tried = Vec::new();
        loop {
            match next(&tried, goal) {
                Next::Done(level) => return (level, tried.len()),
                Next::Test(level) => {
                    let fps = speeds[level];
                    let got = (fps > 0.0).then_some(Measured {
                        fps,
                        low: fps * 0.7,
                    });
                    tried.push((level, got));
                }
            }
        }
    }

    #[test]
    fn finds_the_best_preset_in_three_flights() {
        assert_eq!(flights([200.0, 150.0, 110.0, 80.0, 45.0], 60), (3, 3));
        assert_eq!(flights([200.0, 150.0, 110.0, 80.0, 61.0], 60), (4, 3));
        assert_eq!(flights([70.0, 61.0, 50.0, 40.0, 30.0], 60), (1, 2));
        assert_eq!(flights([20.0, 18.0, 15.0, 10.0, 5.0], 60), (0, 3));
        // A preset the game crashes with is one that does not work.
        assert_eq!(flights([90.0, 80.0, 70.0, 0.0, 0.0], 60), (2, 2));
        let stutters = Measured {
            fps: 61.0,
            low: 20.0,
        };
        assert!(!reaches(Some(stutters), 60));
    }

    #[test]
    fn tests_run_without_a_cap_and_playing_gets_the_one_that_fits() {
        let flag = |key: &str, choices: &[&str]| -> FlagSpec {
            let mut raw = json!({"key": key, "label": key, "kind": "Env", "value": "60"});
            if !choices.is_empty() {
                raw["choices"] = json!(choices);
            }
            serde_json::from_value(raw).unwrap()
        };
        let coroq = flag(
            "COROQ_FRAME_RATE",
            &["30|30 fps", "60|60 fps", "144|144 fps", "unlocked|No cap"],
        );
        assert_eq!(cap(&coroq, None), "unlocked");
        assert_eq!(cap(&coroq, Some(90)), "144");
        let vodka = flag("LARP_FRAME_RATE", &["30", "60", "120"]);
        assert_eq!(cap(&vodka, None), "120");
        assert_eq!(cap(&flag("AMER_FRAME_RATE", &[]), None), "120");
        let mut options = BTreeMap::new();
        set_caps(
            &mut options,
            &[
                vodka,
                flag("LARP_VSYNC", &[]),
                flag("VICTORY_FORCE_VSYNC", &["off", "on"]),
            ],
            None,
        );
        assert_eq!(options["LARP_FRAME_RATE:value"], "120");
        assert_eq!(options["LARP_VSYNC"], "0");
        assert_eq!(options["VICTORY_FORCE_VSYNC:value"], "off");
    }

    #[test]
    fn the_test_leaves_a_mods_folder_as_it_was() {
        let root = std::env::temp_dir().join(format!("vl-best-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (tool, mods) = (root.join("tool"), root.join("mods"));
        fs::create_dir_all(tool.join("mods/routes")).unwrap();
        for name in ["VIrage.asi", "VIrage.ini", ROUTE] {
            fs::write(tool.join("mods").join(name), name).unwrap();
        }
        // The player's own copy of the benchmark is not the launcher's to remove.
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("VIrage.dll"), "theirs").unwrap();
        clear(&mods).unwrap();
        assert!(mods.join("VIrage.dll").is_file());
        fs::remove_dir_all(&mods).unwrap();

        place(&tool, &mods).unwrap();
        assert!(mods.join("VIrage.dll").is_file() && mods.join(ROUTE).is_file());
        fs::create_dir_all(mods.join("VIrage")).unwrap();
        clear(&mods).unwrap();
        assert!(!mods.exists());

        let run = root.join("run");
        fs::create_dir_all(run.join("series")).unwrap();
        assert!(read_result(&run).unwrap_err().contains("did not load"));
        let write = |value: Value| fs::write(run.join("series/run_01.json"), value.to_string());
        write(json!({"valid": true, "native_engine_fps": 71.5, "low_1pct_avg_fps": 50.0})).unwrap();
        assert_eq!(
            read_result(&run),
            Ok(Measured {
                fps: 71.5,
                low: 50.0
            })
        );
        write(json!({"valid": false, "invalid_reason": "paused"})).unwrap();
        assert!(read_result(&run).unwrap_err().contains("paused"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_result_is_remembered() {
        let state = json!({"bestSettings": {"goal": 60, "picked": 3, "tried": [
            {"level": 2, "fps": 90.0, "low": 60.0}, {"level": 4, "fps": null, "low": null}
        ]}});
        let last = last(&state).unwrap();
        assert_eq!((last.goal, last.picked, last.tried.len()), (60, 3, 2));
        assert_eq!(last.tried[1], (4, None));
    }
}
