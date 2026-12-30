//! What other players report on the Vice Board: the reviews of each port, and what people with
//! the same graphics card typically get.

use crate::net;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use vl_core::settings::Settings;

const REVIEWS_CACHE: &str = "board-reviews.json";
const SESSIONS_CACHE: &str = "board-sessions.json";
const MODS_CACHE: &str = "board-mods.json";
const TTL_SECS: i64 = 60 * 60;
/// A port changes fast, so a rating only counts reviews of the last seven days.
pub const VERDICT_SECS: i64 = 7 * 24 * 60 * 60;
/// With fewer reports than this from the very same card, close cards count too.
pub const ENOUGH: usize = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Review {
    pub port: String,
    /// 1 (broken) to 5 (great).
    pub verdict: i64,
    pub fps: Option<f64>,
    pub resolution: String,
    pub issues: Vec<String>,
    pub reached: String,
    pub gpu: String,
    pub cpu: String,
    pub ram_gb: i64,
    pub os: String,
    pub at: i64,
    /// Read once: the page looks at every review each time it is drawn.
    cards: Vec<Model>,
}

/// A shared session, measured by the launcher.
#[derive(Debug, Clone, Default, PartialEq)]
struct Run {
    port: String,
    gpu: String,
    cards: Vec<Model>,
    median: f64,
    low1: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Community {
    reviews: Vec<Review>,
    runs: Vec<Run>,
    /// By mod and port, how many players say it works there and how many answered.
    mods: HashMap<String, HashMap<String, (i64, i64)>>,
}

/// What people with a certain card get in a port.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typical {
    /// Close cards were counted as well.
    pub similar: bool,
    pub reviews: usize,
    pub runs: usize,
    pub fps: Option<Spread>,
    /// The slowest 1% of the frames in shared sessions.
    pub low1: Option<f64>,
    /// From the reviews of the last week.
    pub verdict: Option<f64>,
    /// Issue ids and in how many reviews they are, most common first.
    pub issues: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    /// How many reports it comes from; many reviews name no frame rate.
    pub count: usize,
    pub middle: f64,
    pub low: f64,
    pub high: f64,
}

/// The reviews of a port from the last week.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Week {
    pub count: usize,
    pub verdict: f64,
    /// How many gave one star, two stars and so on.
    pub stars: [usize; 5],
}

fn week_of<'a>(reviews: impl IntoIterator<Item = &'a Review>, now: i64) -> Option<Week> {
    let mut stars = [0; 5];
    for review in reviews {
        if review.at >= now - VERDICT_SECS
            && let Some(count) = usize::try_from(review.verdict - 1)
                .ok()
                .and_then(|at| stars.get_mut(at))
        {
            *count += 1;
        }
    }
    let count = stars.iter().sum();
    let sum: usize = stars
        .iter()
        .zip(1..)
        .map(|(count, star)| count * star)
        .sum();
    (count > 0).then(|| Week {
        count,
        verdict: sum as f64 / count as f64,
        stars,
    })
}

/// Reads the reviews and sessions into the cache.
pub fn refresh(cache: &Path, base: &str, settings: &Settings) -> Result<(), String> {
    for (path, list, file) in [
        ("reviews/all", "reviews", REVIEWS_CACHE),
        ("sessions?limit=200", "sessions", SESSIONS_CACHE),
        ("mods", "mods", MODS_CACHE),
    ] {
        net::get_text_cached_with(
            &format!("{base}/api/{path}"),
            Some(settings),
            &cache.join(file),
            TTL_SECS,
            false,
            &|body| serde_json::from_str::<Value>(body).is_ok_and(|answer| answer[list].is_array()),
        )?;
    }
    Ok(())
}

pub fn cached(cache: &Path) -> Community {
    let read = |file: &str| -> Value {
        std::fs::read_to_string(cache.join(file))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    };
    Community {
        mods: mod_answers(&read(MODS_CACHE)),
        ..parse(&read(REVIEWS_CACHE), &read(SESSIONS_CACHE))
    }
}

fn mod_answers(board: &Value) -> HashMap<String, HashMap<String, (i64, i64)>> {
    let mut found: HashMap<String, HashMap<String, (i64, i64)>> = HashMap::new();
    for entry in board["mods"].as_array().into_iter().flatten() {
        for build in entry["builds"].as_array().into_iter().flatten() {
            let count = |key: &str| build[key].as_i64().unwrap_or(0).max(0);
            let said = count("said_n");
            if said > 0
                && let (Some(id), Some(port)) = (entry["id"].as_str(), build["id"].as_str())
            {
                found
                    .entry(id.to_lowercase())
                    .or_default()
                    .insert(port.to_lowercase(), (count("said_yes").min(said), said));
            }
        }
    }
    found
}

fn parse(reviews: &Value, sessions: &Value) -> Community {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or("").trim().to_owned();
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    Community {
        reviews: list(&reviews["reviews"])
            .iter()
            .map(|item| Review {
                cards: models(&text(item, "gpu")),
                port: text(item, "port"),
                verdict: item["verdict"].as_i64().unwrap_or(0).clamp(0, 5),
                fps: item["fps"].as_f64().filter(|fps| *fps > 0.0),
                resolution: text(item, "resolution"),
                issues: list(&item["issues"])
                    .iter()
                    .filter_map(|issue| Some(issue.as_str()?.to_owned()))
                    .collect(),
                reached: text(item, "reached"),
                gpu: text(item, "gpu"),
                cpu: text(item, "cpu"),
                ram_gb: item["ram_gb"].as_i64().unwrap_or(0),
                os: text(item, "os"),
                at: item["at"].as_i64().unwrap_or(0),
            })
            .collect(),
        runs: list(&sessions["sessions"])
            .iter()
            .map(|item| {
                // "card · processor · memory"
                let machine = text(item, "machine");
                let gpu = machine.split(" \u{b7} ").next().unwrap_or("").to_owned();
                Run {
                    port: text(item, "port"),
                    cards: models(&gpu),
                    gpu,
                    median: item["median"].as_f64().unwrap_or(0.0),
                    low1: item["low1"].as_f64().unwrap_or(0.0),
                }
            })
            // Some ports never tell their frame rate.
            .filter(|run| run.median > 0.0)
            .collect(),
        mods: HashMap::new(),
    }
}

impl Community {
    /// How many players say a mod works on a port, and how many answered.
    pub fn mod_on_port(&self, mod_id: &str, port: &str) -> Option<(i64, i64)> {
        self.mods
            .get(&mod_id.to_lowercase())?
            .get(&port.to_lowercase())
            .copied()
    }

    /// The reviews of a port, newest first.
    pub fn reviews_of(&self, port: &str) -> Vec<&Review> {
        let mut found: Vec<&Review> = self
            .reviews
            .iter()
            .filter(|review| review.port.eq_ignore_ascii_case(port))
            .collect();
        found.sort_by_key(|review| std::cmp::Reverse(review.at));
        found
    }

    /// How players rate a port now; `None` without a review in the last week.
    pub fn week(&self, port: &str, now: i64) -> Option<Week> {
        week_of(self.reviews_of(port), now)
    }

    /// The newest reviews of every port.
    pub fn newest(&self, count: usize) -> Vec<&Review> {
        let mut all: Vec<&Review> = self.reviews.iter().collect();
        all.sort_by_key(|review| std::cmp::Reverse(review.at));
        all.truncate(count);
        all
    }

    /// The middle FPS each graphics card gets in a port, with how many reports it comes from,
    /// the most reported card first.
    pub fn cards(&self, port: &str) -> Vec<(String, f64, usize)> {
        let mut found: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let reviews = self
            .reviews
            .iter()
            .filter_map(|review| Some((&review.port, &review.gpu, review.fps?)));
        let runs = self
            .runs
            .iter()
            .map(|run| (&run.port, &run.gpu, run.median));
        for (on, gpu, fps) in reviews.chain(runs) {
            if on.eq_ignore_ascii_case(port) && !gpu.is_empty() {
                found.entry(gpu.clone()).or_default().push(fps);
            }
        }
        let mut cards: Vec<(String, f64, usize)> = found
            .into_iter()
            .filter_map(|(gpu, values)| {
                let spread = spread(values)?;
                Some((gpu, spread.middle, spread.count))
            })
            .collect();
        cards.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.total_cmp(&a.1)));
        cards
    }

    /// `None` when nobody with this card or a close one said anything about the port.
    pub fn typical(&self, port: &str, gpu: &str, now: i64) -> Option<Typical> {
        let mine = models(gpu);
        let same = |name: &str, cards: &[Model]| {
            gpu.trim().eq_ignore_ascii_case(name) || shares(&mine, cards)
        };
        let with = |fits: &dyn Fn(&str, &[Model]) -> bool| -> (Vec<&Review>, Vec<&Run>) {
            (
                self.reviews_of(port)
                    .into_iter()
                    .filter(|review| fits(&review.gpu, &review.cards))
                    .collect(),
                self.runs
                    .iter()
                    .filter(|run| run.port.eq_ignore_ascii_case(port) && fits(&run.gpu, &run.cards))
                    .collect(),
            )
        };
        let exact = with(&same);
        let held = exact.0.len() + exact.1.len();
        let mut similar = false;
        let (reviews, runs) = if held >= ENOUGH {
            exact
        } else {
            let wide = with(&|name, cards| same(name, cards) || close(&mine, cards));
            similar = wide.0.len() + wide.1.len() > held;
            wide
        };
        if reviews.is_empty() && runs.is_empty() {
            return None;
        }
        let mut issues: BTreeMap<&str, usize> = BTreeMap::new();
        for issue in reviews.iter().flat_map(|review| &review.issues) {
            *issues.entry(issue).or_default() += 1;
        }
        let mut issues: Vec<(String, usize)> = issues
            .into_iter()
            .map(|(id, count)| (id.to_owned(), count))
            .collect();
        issues.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        Some(Typical {
            similar,
            reviews: reviews.len(),
            runs: runs.len(),
            fps: spread(
                reviews
                    .iter()
                    .filter_map(|review| review.fps)
                    .chain(runs.iter().map(|run| run.median))
                    .collect(),
            ),
            low1: spread(
                runs.iter()
                    .map(|run| run.low1)
                    .filter(|low| *low > 0.0)
                    .collect(),
            )
            .map(|low| low.middle),
            verdict: week_of(reviews, now).map(|week| week.verdict),
            issues,
        })
    }
}

/// The median, and the half of the reports around it, so one odd report does not count for much.
/// Below four reports it is the lowest and the highest.
fn spread(mut values: Vec<f64>) -> Option<Spread> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let last = values.len() - 1;
    let at = |part: f64| {
        let place = part * last as f64;
        let (low, high) = (
            values[place.floor() as usize],
            values[place.ceil() as usize],
        );
        low + (high - low) * place.fract()
    };
    let edge = if values.len() < 4 { 0.0 } else { 0.25 };
    Some(Spread {
        count: values.len(),
        middle: at(0.5),
        low: at(edge),
        high: at(1.0 - edge),
    })
}

/// One card out of a name: "RTX 5070 Ti Laptop" is 5070 with "ti laptop".
#[derive(Debug, Clone, PartialEq)]
struct Model {
    brand: char,
    number: i32,
    variant: String,
}

/// The cards a name stands for. Linux drivers name a whole family: "Radeon RX 9070/9070 XT".
fn models(name: &str) -> Vec<Model> {
    let lower = name.to_lowercase().replace("(tm)", " ").replace("(r)", " ");
    let brand = if lower.contains("nvidia") || lower.contains("geforce") {
        'n'
    } else if lower.contains("radeon") {
        'a'
    } else if lower.contains("arc") {
        'i'
    } else {
        return Vec::new();
    };
    let mut found: Vec<Model> = Vec::new();
    for word in lower.split([' ', '/']).filter(|word| !word.is_empty()) {
        let bare = word.trim_start_matches(['a', 'b']);
        let digits = bare.len() - bare.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if (3..=4).contains(&digits)
            && let Ok(number) = bare[..digits].parse()
        {
            // The letters round the number: A770, 7900M.
            let letters = format!("{}{}", &word[..word.len() - bare.len()], &bare[digits..]);
            found.push(Model {
                brand,
                number,
                variant: letters,
            });
        } else if matches!(word, "ti" | "super" | "xt" | "xtx" | "gre")
            && let Some(model) = found.last_mut()
        {
            model.variant.push_str(word);
        }
    }
    if lower.contains("laptop") {
        for model in &mut found {
            model.variant.push_str("laptop");
        }
    }
    found
}

fn shares(mine: &[Model], theirs: &[Model]) -> bool {
    mine.iter().any(|model| theirs.contains(model))
}

/// Another version of a card, or the next one up or down in its series.
fn close(mine: &[Model], theirs: &[Model]) -> bool {
    mine.iter().any(|a| {
        theirs.iter().any(|b| {
            // Radeon RX 5000 to 7000 count in hundreds, all others in tens.
            let (series, step) = if a.brand == 'a' && (5000..8000).contains(&a.number) {
                (1000, 100)
            } else {
                (100, 10)
            };
            a.brand == b.brand
                && a.number / series == b.number / series
                && (a.number - b.number).abs() <= step
        })
    })
}

/// Whether two names mean the same graphics card.
pub fn same_card(mine: &str, other: &str) -> bool {
    mine.trim().eq_ignore_ascii_case(other.trim()) || shares(&models(mine), &models(other))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close_names(mine: &str, other: &str) -> bool {
        close(&models(mine), &models(other))
    }

    #[test]
    fn cards_are_told_apart_and_families_understood() {
        let mine = "NVIDIA GeForce RTX 5070";
        assert!(same_card(mine, "nvidia geforce rtx 5070"));
        for other in [
            "NVIDIA GeForce RTX 5070 Ti",
            "NVIDIA GeForce RTX 5070 Laptop GPU",
            "NVIDIA GeForce RTX 5060",
            "NVIDIA GeForce RTX 5080",
        ] {
            assert!(!same_card(mine, other), "{other}");
            assert!(close_names(mine, other), "{other}");
        }
        for other in [
            "NVIDIA GeForce RTX 5090",
            "NVIDIA GeForce RTX 4070",
            "AMD Radeon RX 9070",
            "Meta Virtual Monitor",
        ] {
            assert!(!close_names(mine, other), "{other}");
        }
        let family = "Radeon RX 9070/9070 XT/9070 GRE";
        assert!(same_card("AMD Radeon RX 9070 XT", family));
        assert!(!same_card("AMD Radeon RX 9060 XT", family));
        assert!(close_names("AMD Radeon RX 6700 XT", "AMD Radeon RX 6800"));
        assert!(!close_names(
            "AMD Radeon RX 6900 XT",
            "AMD Radeon RX 7900 XT"
        ));
        assert!(same_card("AMD Custom GPU 0405", "AMD Custom GPU 0405"));
        assert!(!close_names("AMD Custom GPU 0405", "AMD Custom GPU 0932"));
        assert!(!close_names("", "Unknown GPU"));
        assert!(!same_card(
            "NVIDIA GeForce GTX 1060 6GB",
            "NVIDIA GeForce GTX 1660"
        ));
    }

    #[test]
    fn typical_figures_prefer_the_same_card() {
        let review = |gpu: &str, fps: Value, verdict: i64, issues: Value| json!({"port": "cnf", "gpu": gpu, "fps": fps, "verdict": verdict, "issues": issues, "at": verdict});
        let mut reviews = vec![
            review("NVIDIA GeForce RTX 5070", json!(40), 4, json!(["stutter"])),
            review(
                "NVIDIA GeForce RTX 5070",
                json!(null),
                2,
                json!(["crash", "stutter"]),
            ),
            review("NVIDIA GeForce RTX 5080", json!(90), 5, json!([])),
            review("NVIDIA GeForce RTX 3060", json!(20), 1, json!([])),
        ];
        let runs = json!({"sessions": [
            {"port": "cnf", "machine": "NVIDIA GeForce RTX 5070 \u{b7} CPU \u{b7} 32 GB", "median": 0.0, "low1": 0.0}
        ]});
        let of = |reviews: &[Value], runs: &Value| {
            parse(&json!({"reviews": reviews}), runs).typical("CNF", "NVIDIA GeForce RTX 5070", 10)
        };
        // Two reports and an unmeasured session are too few, so the 5080 counts too.
        let wide = of(&reviews, &runs).unwrap();
        assert!(wide.similar);
        assert_eq!((wide.reviews, wide.runs), (3, 0));
        assert_eq!(wide.fps.unwrap().middle, 65.0);

        let runs = json!({"sessions": [
            {"port": "cnf", "machine": "NVIDIA GeForce RTX 5070 \u{b7} CPU \u{b7} 32 GB", "median": 50.0, "low1": 22.0}
        ]});
        let exact = of(&reviews, &runs).unwrap();
        assert!(!exact.similar);
        assert_eq!((exact.reviews, exact.runs), (2, 1));
        let fps = exact.fps.unwrap();
        assert_eq!((fps.low, fps.middle, fps.high), (40.0, 45.0, 50.0));
        assert_eq!(fps.count, 2);
        assert_eq!(exact.low1, Some(22.0));
        assert_eq!(exact.verdict, Some(3.0));
        assert_eq!(exact.issues[0], ("stutter".to_owned(), 2));

        reviews.drain(..3);
        assert!(of(&reviews, &json!({})).is_none());
    }

    #[test]
    fn a_rating_counts_the_last_week_only() {
        let now = 100 * 24 * 60 * 60;
        let review = |verdict: i64, days: i64| json!({"port": "cnf", "gpu": "Card", "fps": 30 * verdict, "verdict": verdict, "at": now - days * 24 * 60 * 60});
        let all = parse(
            &json!({"reviews": [review(5, 1), review(2, 6), review(1, 8), review(1, 60)]}),
            &json!({}),
        );
        let week = all.week("CNF", now).unwrap();
        assert_eq!((week.count, week.verdict), (2, 3.5));
        assert_eq!(week.stars, [0, 1, 0, 0, 1]);
        assert_eq!(all.typical("cnf", "Card", now).unwrap().verdict, Some(3.5));
        assert_eq!(all.week("cnf", now + VERDICT_SECS), None);
        assert_eq!(all.week("darner", now), None);
        assert_eq!(all.newest(1)[0].verdict, 5);
        assert_eq!(all.cards("cnf"), [("Card".to_owned(), 45.0, 4)]);
    }

    #[test]
    fn answers_about_mods_are_read_by_port() {
        let board = json!({"mods": [{"id": "trainer", "builds": [
            {"id": "cnf", "yes": 4, "n": 5, "said_yes": 7, "said_n": 8},
            {"id": "darner", "yes": 1, "n": 1}]}]});
        let all = Community {
            mods: mod_answers(&board),
            ..Community::default()
        };
        assert_eq!(all.mod_on_port("Trainer", "CNF"), Some((7, 8)));
        assert_eq!(all.mod_on_port("trainer", "darner"), None);
        assert!(mod_answers(&Value::Null).is_empty());
    }
}
