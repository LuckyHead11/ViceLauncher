//! Frame rates of every port, read from outside the game: PresentMon on Windows, MangoHud on
//! Linux. Without them a session has only what the port says itself.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// The setting that turns this off.
pub const SETTING: &str = "measureFrames";
/// How long the slowest frames are looked for, in milliseconds.
const LOWS_MS: f64 = 10_000.0;

/// One frame a game handed over.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    /// Time since the one before it.
    ms: f64,
    /// The graphics driver made it, and says so.
    generated: bool,
    /// The game moved on for it. A generated frame shows a moment that was already counted.
    step: bool,
}

/// One second of a game.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reading {
    /// Frames the game drew itself.
    pub fps: f64,
    pub generated: f64,
    pub low5: Option<f64>,
    pub low1: Option<f64>,
    pub frames: i64,
}

/// Makes readings out of frames, and remembers what it learned about them.
#[derive(Debug)]
struct Reader {
    /// Frames shown for each one the game drew.
    times: f64,
    recent: VecDeque<f64>,
    recent_ms: f64,
}

impl Reader {
    fn new() -> Self {
        Self {
            times: 1.0,
            recent: VecDeque::new(),
            recent_ms: 0.0,
        }
    }

    /// `said` is the frame rate the port itself printed lately, if it does that.
    fn read(&mut self, frames: &[Frame], said: Option<f64>) -> Option<Reading> {
        let shown: Vec<f64> = frames
            .iter()
            .filter(|frame| !frame.generated)
            .map(|frame| frame.ms)
            .collect();
        let ms: f64 = shown.iter().sum();
        if shown.is_empty() || ms <= 0.0 {
            return None;
        }
        let rate = |count: usize| count as f64 * 1000.0 / ms;
        let handed_over = rate(shown.len());
        let by_driver = rate(frames.len() - shown.len());
        // DLSS and FSR hand their frames over like the game's own, without a word about it.
        let steps = frames.iter().filter(|frame| frame.step).count();
        let drawn = (steps > 0).then(|| rate(steps)).or(said);
        if let Some(times) = drawn.and_then(|drawn| whole_times(handed_over / drawn)) {
            self.times = times;
        }
        let fps = handed_over / self.times;
        let generated = handed_over - fps + by_driver;

        for ms in shown.iter().copied() {
            self.recent.push_back(ms);
            self.recent_ms += ms;
        }
        while self.recent_ms > LOWS_MS
            && let Some(ms) = self.recent.pop_front()
        {
            self.recent_ms -= ms;
        }
        // The time between generated frames says nothing about the game's own.
        let low = |share: f64| {
            let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
            sorted.sort_by(f64::total_cmp);
            let slow = sorted[((sorted.len() - 1) as f64 * share).round() as usize];
            (self.times == 1.0 && slow > 0.0).then(|| (1000.0 / slow).min(fps))
        };
        Some(Reading {
            fps,
            generated,
            low5: low(0.95),
            low1: low(0.99),
            frames: (shown.len() as f64 / self.times).round() as i64,
        })
    }
}

/// Frame generation shows two to six frames for each drawn one. `None` when it is neither that
/// nor plainly without.
fn whole_times(ratio: f64) -> Option<f64> {
    let whole = ratio.round();
    if ratio < 1.3 {
        return Some(1.0);
    }
    ((2.0..=6.0).contains(&whole) && (ratio - whole).abs() <= 0.2).then_some(whole)
}

/// The columns of a table whose first line names them.
#[derive(Debug, Default)]
struct Table {
    columns: Vec<String>,
}

impl Table {
    /// The row's cells, or `None` for the line with the names. A comma in the first cell, the
    /// program's name, does not move the others.
    fn row<'a>(&mut self, line: &'a str, first: &str) -> Option<Vec<&'a str>> {
        let cells: Vec<&str> = line.trim().split(',').map(str::trim).collect();
        if cells[0].eq_ignore_ascii_case(first) {
            self.columns = cells.iter().map(|&cell| cell.to_owned()).collect();
            return None;
        }
        let extra = cells.len().checked_sub(self.columns.len())?;
        (!self.columns.is_empty()).then(|| cells[extra..].to_vec())
    }

    fn cell<'a>(&self, row: &[&'a str], name: &str) -> Option<&'a str> {
        let index = self
            .columns
            .iter()
            .position(|column| column.eq_ignore_ascii_case(name))?;
        row.get(index).copied()
    }
}

/// A row of PresentMon: the program, its picture, and the frame.
#[cfg(any(target_os = "windows", test))]
fn present_row(table: &mut Table, line: &str) -> Option<((u32, String), Frame)> {
    let row = table.row(line, "Application")?;
    let kind = table.cell(&row, "FrameType").unwrap_or_default();
    // The same picture once more is no new frame.
    if kind == "Repeated" {
        return None;
    }
    let ms: f64 = table.cell(&row, "MsBetweenPresents")?.parse().ok()?;
    if !ms.is_finite() || ms < 0.0 {
        return None;
    }
    Some((
        (
            table.cell(&row, "ProcessID")?.parse().ok()?,
            table.cell(&row, "SwapChainAddress")?.to_owned(),
        ),
        Frame {
            ms,
            generated: kind.contains("AFMF") || kind.contains("XeSS"),
            step: table
                .cell(&row, "MsBetweenSimulationStart")
                .is_some_and(|cell| cell.parse::<f64>().is_ok_and(|ms| ms > 0.0)),
        },
    ))
}

/// A row of a MangoHud log. Its own names come after two lines about the computer.
#[cfg(any(not(target_os = "windows"), test))]
fn mangohud_row(table: &mut Table, line: &str) -> Option<Frame> {
    let row = table.row(line, "fps")?;
    let ms: f64 = table.cell(&row, "frametime")?.parse().ok()?;
    (ms.is_finite() && ms > 0.0).then_some(Frame {
        ms,
        generated: false,
        step: false,
    })
}

/// Reads the frames of the game that is running.
pub(crate) struct Meter {
    source: source::Source,
    reader: Reader,
    chosen: Option<source::Key>,
}

impl Meter {
    /// `None` where frames cannot be read from outside.
    pub(crate) fn start(logs: &Path) -> Option<Self> {
        Some(Self {
            source: source::Source::start(logs)?,
            reader: Reader::new(),
            chosen: None,
        })
    }

    /// What came since the last call. `ours` says whether a program belongs to the port.
    pub(crate) fn read(
        &mut self,
        ours: impl Fn(u32) -> bool,
        said: Option<f64>,
    ) -> Option<Reading> {
        // A port can show more than one picture; the game is the busiest.
        let (key, frames) = self
            .source
            .take()
            .into_iter()
            .filter(|(key, _)| source::program(key).is_none_or(&ours))
            .max_by_key(|(_, frames)| frames.len())?;
        if self.chosen.as_ref() != Some(&key) {
            self.reader = Reader::new();
            self.chosen = Some(key);
        }
        self.reader.read(&frames, said)
    }
}

#[cfg(target_os = "windows")]
pub(crate) use source::{can_read, program_path, stop};

#[cfg(target_os = "windows")]
mod source {
    use super::{Frame, HashMap, Path, PathBuf, Table, present_row};
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    pub(super) type Key = (u32, String);
    type Frames = HashMap<Key, Vec<Frame>>;
    const SESSION: &str = "ViceLauncher";
    static MEASURING: AtomicBool = AtomicBool::new(false);

    pub(super) struct Source(Arc<Mutex<Frames>>);

    pub(super) fn program(key: &Key) -> Option<u32> {
        Some(key.0)
    }

    pub(crate) fn program_path() -> PathBuf {
        vl_platform::app_local_root()
            .join("tools")
            .join("presentmon")
            .join("PresentMon.exe")
    }

    pub(crate) fn can_read() -> bool {
        program_path().is_file() && vl_platform::may_read_frames()
    }

    fn presentmon() -> std::process::Command {
        let mut command = vl_platform::command(program_path());
        command
            .args(["--session_name", SESSION])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Ends what [`Source::start`] began. Ending the program itself would leave Windows recording.
    pub(crate) fn stop() {
        if MEASURING.swap(false, Ordering::SeqCst) {
            let _ = presentmon()
                .arg("--terminate_existing_session")
                .stdout(Stdio::null())
                .status();
        }
    }

    impl Source {
        pub(super) fn start(_logs: &Path) -> Option<Self> {
            if !can_read() {
                return None;
            }
            let mut child = presentmon()
                .args([
                    "--stop_existing_session",
                    "--output_stdout",
                    "--no_console_stats",
                    "--track_frame_type",
                    "--track_pc_latency",
                    "--no_track_input",
                    "--no_track_gpu",
                ])
                .stdout(Stdio::piped())
                .spawn()
                .ok()?;
            MEASURING.store(true, Ordering::SeqCst);
            let output = child.stdout.take()?;
            let frames = Arc::new(Mutex::new(Frames::new()));
            let into = frames.clone();
            std::thread::spawn(move || {
                let mut table = Table::default();
                for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                    // It writes UTF-16; what matters here is plain letters and figures.
                    let line: String = line
                        .into_iter()
                        .filter(|byte| (b' '..=b'~').contains(byte))
                        .map(char::from)
                        .collect();
                    if let Some((key, frame)) = present_row(&mut table, &line)
                        && let Ok(mut frames) = into.lock()
                    {
                        frames.entry(key).or_default().push(frame);
                    }
                }
                let _ = child.wait();
            });
            Some(Self(frames))
        }

        pub(super) fn take(&mut self) -> Frames {
            self.0
                .lock()
                .map(|mut frames| std::mem::take(&mut *frames))
                .unwrap_or_default()
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) use source::{can_read, prepare};

#[cfg(not(target_os = "windows"))]
mod source {
    use super::{Frame, HashMap, Path, PathBuf, Table, mangohud_row};
    use std::fs;
    use std::io::{Read, Seek, SeekFrom};

    pub(super) type Key = PathBuf;

    pub(super) struct Source {
        folder: PathBuf,
        logs: HashMap<PathBuf, (u64, String, Table)>,
    }

    /// Every log in the folder is the port's.
    pub(super) fn program(_key: &Key) -> Option<u32> {
        None
    }

    fn folder(logs: &Path) -> PathBuf {
        logs.join("frames")
    }

    /// True when MangoHud is on this PC. A Mac has nothing like it.
    pub(crate) fn can_read() -> bool {
        if crate::mac::ON_MAC {
            return false;
        }
        let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
        ["/usr/share", "/usr/local/share", "/etc"]
            .into_iter()
            .map(PathBuf::from)
            .chain(home)
            .filter_map(|root| fs::read_dir(root.join("vulkan/implicit_layer.d")).ok())
            .flat_map(|files| files.flatten())
            .any(|file| {
                file.file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("mangohud")
            })
    }

    /// Has MangoHud write down the frames of the port about to start, without showing itself.
    /// Players who use it already keep theirs.
    pub(crate) fn prepare(logs: &Path, env: &mut std::collections::BTreeMap<String, String>) {
        let folder = folder(logs);
        let _ = fs::remove_dir_all(&folder);
        let used = ["MANGOHUD", "MANGOHUD_CONFIG", "MANGOHUD_CONFIGFILE"]
            .iter()
            .any(|key| env.contains_key(*key) || std::env::var_os(key).is_some());
        // Its options are parted by commas.
        let named = folder.to_string_lossy().into_owned();
        if used || named.contains(',') || !can_read() || fs::create_dir_all(&folder).is_err() {
            return;
        }
        env.insert("MANGOHUD".to_owned(), "1".to_owned());
        env.insert(
            "MANGOHUD_CONFIG".to_owned(),
            format!("no_display,autostart_log=1,log_interval=0,output_folder={named}"),
        );
    }

    impl Source {
        pub(super) fn start(logs: &Path) -> Option<Self> {
            let folder = folder(logs);
            folder.is_dir().then(|| Self {
                folder,
                logs: HashMap::new(),
            })
        }

        pub(super) fn take(&mut self) -> HashMap<Key, Vec<Frame>> {
            let mut out = HashMap::new();
            for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
                let path = file.path();
                let (read, rest, table) = self.logs.entry(path.clone()).or_default();
                let mut text = Vec::new();
                let more = fs::File::open(&path).and_then(|mut log| {
                    log.seek(SeekFrom::Start(*read))?;
                    log.read_to_end(&mut text)
                });
                let Ok(more) = more else { continue };
                *read += more as u64;
                rest.push_str(&String::from_utf8_lossy(&text));
                let whole = rest.rfind('\n').map_or(0, |end| end + 1);
                let frames: Vec<Frame> = rest[..whole]
                    .lines()
                    .filter_map(|line| mangohud_row(table, line))
                    .collect();
                rest.drain(..whole);
                if !frames.is_empty() {
                    out.insert(path, frames);
                }
            }
            out
        }
    }

    impl Drop for Source {
        fn drop(&mut self) {
            // One line for every frame adds up.
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn second(count: usize, step_every: usize) -> Vec<Frame> {
        (0..count)
            .map(|index| Frame {
                ms: 1000.0 / count as f64,
                generated: false,
                step: step_every > 0 && index % step_every == 0,
            })
            .collect()
    }

    #[test]
    fn presentmon_rows_are_read_by_the_names_of_their_columns() {
        let mut table = Table::default();
        let head = "Application,ProcessID,SwapChainAddress,FrameType,MsBetweenSimulationStart,MsBetweenPresents";
        assert!(present_row(&mut table, head).is_none());
        let ((pid, chain), frame) =
            present_row(&mut table, "a, b.exe,42,0x1F,Application,33.3,16.6").unwrap();
        assert_eq!((pid, chain.as_str()), (42, "0x1F"));
        assert_eq!((frame.ms, frame.generated, frame.step), (16.6, false, true));
        let (_, made) = present_row(&mut table, "a.exe,42,0x1F,AMD AFMF,NA,16.6").unwrap();
        assert!(made.generated && !made.step);
        for bad in [
            "a.exe,42,0x1F,Repeated,NA,16.6",
            "a.exe,42",
            "",
            "a.exe,42,0x1F,NotSet,NA,NA",
        ] {
            assert!(present_row(&mut table, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn mangohud_rows_start_after_its_two_lines_about_the_computer() {
        let mut table = Table::default();
        for line in [
            "os,cpu,gpu",
            "Fedora,Ryzen,Radeon",
            "fps,frametime,cpu_load",
        ] {
            assert!(mangohud_row(&mut table, line).is_none());
        }
        assert_eq!(mangohud_row(&mut table, "60.1,16.64,20").unwrap().ms, 16.64);
    }

    #[test]
    fn generated_frames_are_told_apart() {
        // Nothing says there are any.
        let plain = Reader::new().read(&second(60, 0), None).unwrap();
        assert_eq!((plain.fps.round(), plain.generated), (60.0, 0.0));
        assert_eq!(plain.low1.unwrap().round(), 60.0);
        // The game moved on for every second frame.
        let dlss = Reader::new().read(&second(120, 2), None).unwrap();
        assert_eq!((dlss.fps.round(), dlss.generated.round()), (60.0, 60.0));
        assert_eq!((dlss.low1, dlss.frames), (None, 60));
        // The port says how many it drew; a second it says nothing in stays the same.
        let mut reader = Reader::new();
        let said = reader.read(&second(120, 0), Some(41.0)).unwrap();
        assert_eq!((said.fps.round(), said.generated.round()), (40.0, 80.0));
        assert_eq!(
            reader.read(&second(120, 0), None).unwrap().fps.round(),
            40.0
        );
        assert_eq!(
            reader.read(&second(40, 0), Some(40.0)).unwrap().generated,
            0.0
        );
        // The driver names its own.
        let mut frames = second(60, 0);
        frames.extend(second(60, 0).into_iter().map(|frame| Frame {
            generated: true,
            ..frame
        }));
        let afmf = Reader::new().read(&frames, None).unwrap();
        assert_eq!((afmf.fps.round(), afmf.generated.round()), (60.0, 60.0));
    }
}
