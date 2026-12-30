//! Read-only PortWatch mod catalogue, rules and local installed-mod state.

use crate::assets::AssetLayout;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Categories whose mods drop into a port's mods folder (see `ModEntry.IsInstallable`).
pub const INSTALLABLE_CATEGORIES: [&str; 7] = [
    "menus",
    "fun",
    "hooks",
    "graphics",
    "fixes",
    "multiplayer",
    "other",
];

/// One build a PortWatch tester said a mod worked (or did not work) on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModAnswer {
    pub build: String,
    pub name: String,
    pub yes: i64,
    pub n: i64,
    pub dev: bool,
}

impl ModAnswer {
    /// At least three quarters of testers got it working.
    pub fn works(&self) -> bool {
        self.n > 0 && self.yes * 4 >= self.n * 3
    }

    /// Half or fewer of testers got it working.
    pub fn broken(&self) -> bool {
        self.n > 0 && self.yes * 2 <= self.n
    }

    /// Three answers make the site's verdict; one is a developer's word.
    pub fn confirmed(&self) -> bool {
        self.n >= 3
    }
}

/// A mod in PortWatch's catalogue, with the builds testers ran it on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModEntry {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub category: String,
    pub summary: String,
    pub lead: String,
    pub image: String,
    /// Cached banner file under `<local_root>/cache/mod-images`, when present.
    pub image_path: Option<PathBuf>,
    pub licence: String,
    pub stars: i64,
    pub release_tag: String,
    pub listed_at: String,
    /// Where it lives when that is not GitHub: the site's short name and the page.
    pub forge: String,
    pub repo_url: String,
    pub ports: Vec<ModAnswer>,
    pub installable: bool,
}

impl ModEntry {
    /// Card blurb: the short repository description, else the lead paragraph.
    pub fn blurb(&self) -> &str {
        if self.summary.trim().is_empty() {
            &self.lead
        } else {
            &self.summary
        }
    }

    /// Hero line: the lead paragraph, else the blurb.
    pub fn lead_text(&self) -> &str {
        if self.lead.trim().is_empty() {
            self.blurb()
        } else {
            &self.lead
        }
    }

    /// About card body: the summary unless it is empty or repeats the lead.
    pub fn about_text(&self) -> &str {
        if !self.summary.trim().is_empty() && self.summary != self.lead {
            &self.summary
        } else if !self.blurb().trim().is_empty() {
            self.blurb()
        } else {
            "No description in the catalogue."
        }
    }

    /// The mod's own page; empty when the list has none.
    pub fn web_url(&self) -> String {
        let repo = self.repo.trim();
        if !self.repo_url.is_empty() {
            self.repo_url.clone()
        } else if repo.is_empty() || repo.starts_with("https://") {
            repo.to_owned()
        } else {
            format!("https://github.com/{repo}")
        }
    }

    pub fn owner(&self) -> &str {
        let repo = self.repo.trim();
        repo.split_once('/').map_or(repo, |(owner, _)| owner)
    }

    pub fn answer_for(&self, port_id: &str, port_name: &str) -> Option<&ModAnswer> {
        for build in build_ids(port_id) {
            if let Some(hit) = self
                .ports
                .iter()
                .find(|answer| answer.build.eq_ignore_ascii_case(build))
            {
                return Some(hit);
            }
        }
        let name = port_name.trim().to_lowercase();
        if name.is_empty() {
            return None;
        }
        self.ports
            .iter()
            .find(|answer| answer.name.trim().to_lowercase() == name)
    }

    pub fn works_on(&self, port_id: &str, port_name: &str) -> bool {
        self.answer_for(port_id, port_name)
            .is_some_and(ModAnswer::works)
    }
}

/// Builds a local port id maps to in PortWatch's tester answers.
pub fn build_ids(port_id: &str) -> Vec<&str> {
    let id = port_id.trim();
    if id.eq_ignore_ascii_case("cnf-amd") {
        // LarpCity's AMD release is its own tag; testers also answer on the main cnf build.
        vec!["larp-amd", "cnf"]
    } else if id.eq_ignore_ascii_case("gimzzy") {
        vec!["gimmzy"]
    } else {
        vec![id]
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledMod {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub port_id: String,
    /// Switched off: its files wait outside the port until it is switched on again.
    pub off: bool,
    /// The version of the port it is for: "native", "classic", or empty for both.
    pub engine: String,
    /// Set aside because the port plays its other version. It counts as on.
    pub waiting: bool,
}

/// One entry from `Data/mod-rules.json` as far as the catalogue pages need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModRuleInfo {
    pub kind: String,
    pub blocked: bool,
    pub note: String,
}

impl ModRuleInfo {
    pub fn blocked_reason(&self) -> String {
        if !self.note.trim().is_empty() {
            return self.note.trim().to_owned();
        }
        match self.kind.as_str() {
            "no-release" => "No GitHub release file to download; see the repository.".to_owned(),
            "external" => {
                "This is a separate program or installer, not a mod for a port's mods folder."
                    .to_owned()
            }
            _ => {
                "This mod has to be installed following its own instructions on GitHub.".to_owned()
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSort {
    MostUsed,
    MostStars,
    Newest,
    Name,
}

/// Read-only snapshot of PortWatch's catalogue and this PC's installed mods.
#[derive(Debug, Clone, Default)]
pub struct ModsSnapshot {
    pub mods: Vec<ModEntry>,
    pub installed: Vec<InstalledMod>,
    pub installed_ports: Vec<String>,
    pub rules: HashMap<String, ModRuleInfo>,
    /// True when the shipped fallback was read instead of a live cache copy.
    pub offline: bool,
}

impl ModsSnapshot {
    pub fn load(local_root: &Path, assets: Option<&AssetLayout>) -> Self {
        let mut mods = read_mods(&local_root.join("cache").join("mods.json"));
        let mut offline = false;
        if mods.is_empty()
            && let Some(assets) = assets
        {
            for path in [
                assets.data_dir().join("mods-fallback.json"),
                assets.root().join("mods-fallback.json"),
            ] {
                if path.is_file() {
                    mods = read_mods(&path);
                    if !mods.is_empty() {
                        offline = true;
                        break;
                    }
                }
            }
        }

        // Mods PortWatch does not list. Its own entry wins once it does.
        if let Some(assets) = assets {
            // Two of ours can come from one repository, so they are not compared with each other.
            let listed = mods.len();
            for extra in read_mods(&assets.data_dir().join("extra-mods.json")) {
                let known = mods[..listed].iter().any(|entry| {
                    entry.id.eq_ignore_ascii_case(&extra.id)
                        || entry.repo.eq_ignore_ascii_case(&extra.repo)
                });
                if !known {
                    mods.push(extra);
                }
            }
        }

        let image_dir = local_root.join("cache").join("mod-images");
        for entry in &mut mods {
            let url = entry.image.trim();
            if url.is_empty() {
                continue;
            }
            let path = image_dir.join(small_image_name(url));
            if path.is_file() {
                entry.image_path = Some(path);
            }
        }

        let mut rules = HashMap::new();
        if let Some(assets) = assets {
            for path in [
                assets.data_dir().join("mod-rules.json"),
                assets.root().join("mod-rules.json"),
            ] {
                if path.is_file() {
                    rules = read_rules(&path);
                    if !rules.is_empty() {
                        break;
                    }
                }
            }
        }

        mods.retain(|entry| !is_launcher(entry, rules.get(&entry.id.to_lowercase())));

        let mut installed = installed(local_root);
        for entry in &mut installed {
            let aside =
                crate::mods_actions::off_dir(local_root, &entry.port_id, &entry.mod_id).is_dir();
            entry.off = aside && !entry.waiting;
            entry.waiting &= aside;
        }
        let mut installed_ports = Vec::new();
        for entry in &installed {
            let port = entry.port_id.trim();
            if !port.is_empty()
                && !installed_ports
                    .iter()
                    .any(|known: &String| known.eq_ignore_ascii_case(port))
            {
                installed_ports.push(port.to_owned());
            }
        }

        Self {
            mods,
            installed,
            installed_ports,
            rules,
            offline,
        }
    }

    pub fn rule(&self, mod_id: &str) -> Option<&ModRuleInfo> {
        self.rules.get(&mod_id.to_lowercase())
    }

    pub fn is_installed(&self, port_id: &str, mod_id: &str) -> bool {
        self.installed.iter().any(|entry| {
            entry.port_id.eq_ignore_ascii_case(port_id.trim())
                && entry.mod_id.eq_ignore_ascii_case(mod_id.trim())
        })
    }

    pub fn on_port<'a>(&'a self, port_id: &'a str) -> impl Iterator<Item = &'a InstalledMod> {
        self.installed
            .iter()
            .filter(move |entry| entry.port_id.eq_ignore_ascii_case(port_id.trim()))
    }

    /// Mods on other ports that this one does not have, each with the ports that do.
    pub fn elsewhere(&self, port_id: &str) -> Vec<(&ModEntry, Vec<&str>)> {
        let mut found: Vec<(&ModEntry, Vec<&str>)> = Vec::new();
        for entry in self.mods.iter().filter(|entry| entry.installable) {
            let on: Vec<&str> = self
                .installed
                .iter()
                .filter(|item| item.mod_id.eq_ignore_ascii_case(&entry.id))
                .map(|item| item.port_id.as_str())
                .collect();
            if !on.is_empty() && !on.iter().any(|id| id.eq_ignore_ascii_case(port_id)) {
                found.push((entry, on));
            }
        }
        found.sort_by_key(|(entry, _)| entry.name.to_lowercase());
        found
    }

    /// Why a mod cannot be added with a click, in two words. None when it can.
    pub fn by_hand(&self, entry: &ModEntry) -> Option<&'static str> {
        if !entry.installable {
            return Some("Own app");
        }
        let rule = self.rule(&entry.id).filter(|rule| rule.blocked)?;
        Some(match rule.kind.as_str() {
            "external" => "Own app",
            "no-release" => "No download yet",
            _ => "Install by hand",
        })
    }

    /// Cards after the toolbar's search, port filter and sort.
    pub fn catalogue(
        &self,
        search: &str,
        port: Option<(&str, &str)>,
        sort: ModSort,
    ) -> Vec<&ModEntry> {
        let query = search.trim().to_lowercase();
        let mut list: Vec<&ModEntry> = self
            .mods
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.blurb().to_lowercase().contains(&query)
                    || entry.repo.to_lowercase().contains(&query)
            })
            .filter(|entry| match port {
                Some((id, name)) => entry.works_on(id, name),
                None => true,
            })
            .collect();
        match sort {
            ModSort::MostUsed => list.sort_by_cached_key(|entry| std::cmp::Reverse(sum_yes(entry))),
            ModSort::MostStars => list.sort_by_cached_key(|entry| std::cmp::Reverse(entry.stars)),
            ModSort::Newest => list.sort_by(|a, b| b.listed_at.cmp(&a.listed_at)),
            ModSort::Name => list.sort_by_cached_key(|entry| entry.name.to_lowercase()),
        }
        list
    }
}

fn sum_yes(entry: &ModEntry) -> i64 {
    entry.ports.iter().map(|answer| answer.yes).sum()
}

/// PortWatch lists other launchers between the mods, some of them as multiplayer.
fn is_launcher(entry: &ModEntry, rule: Option<&ModRuleInfo>) -> bool {
    entry.category.eq_ignore_ascii_case("launchers")
        || rule.is_some_and(|rule| {
            // "ViceLauncher" in a note is this program.
            let note = rule.note.to_lowercase().replace("vicelauncher", "");
            rule.kind == "external" && note.contains("launcher")
        })
}

/// The reduced copy of a mod's picture, the only one the pages load.
pub(crate) fn small_image_name(url: &str) -> String {
    format!("{}.small", image_cache_key(url))
}

pub(crate) fn image_cache_key(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    let mut key = String::with_capacity(64);
    for byte in digest {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// The most mods one board report may name; the board refuses a longer list.
const REPORT_MAX: usize = 100;

/// The mods switched on in a port, for the board: only ids on PortWatch's public list, so a
/// file of the player's own is never named.
pub(crate) fn listed_on_port(local_root: &Path, port_id: &str) -> Vec<String> {
    let mut on: Vec<String> = installed(local_root)
        .into_iter()
        .filter(|entry| {
            entry.port_id.eq_ignore_ascii_case(port_id.trim())
                && !entry.mod_id.is_empty()
                && !crate::mods_actions::off_dir(local_root, &entry.port_id, &entry.mod_id).is_dir()
        })
        .map(|entry| entry.mod_id.to_lowercase())
        .collect();
    if on.is_empty() {
        return on;
    }
    let listed: std::collections::HashSet<String> =
        read_mods(&local_root.join("cache").join("mods.json"))
            .into_iter()
            .map(|entry| entry.id.to_lowercase())
            .collect();
    on.retain(|id| listed.contains(id));
    on.sort();
    on.dedup();
    on.truncate(REPORT_MAX);
    on
}

fn read_mods(path: &Path) -> Vec<ModEntry> {
    let Some(root) = read_json(path) else {
        return Vec::new();
    };
    let Some(items) = root.get("mods").and_then(Json::as_arr) else {
        return Vec::new();
    };
    items.iter().filter_map(parse_mod).collect()
}

fn parse_mod(item: &Json) -> Option<ModEntry> {
    if item.as_obj().is_none() || item.get("hidden").is_some() {
        return None;
    }
    let id = item.text("id").trim();
    if id.is_empty() {
        return None;
    }
    let category = item.text("category").trim();
    let mut entry = ModEntry {
        id: id.to_owned(),
        name: item.text("name").to_owned(),
        repo: item.text("repo").to_owned(),
        category: category.to_owned(),
        listed_at: item.text("listedAt").to_owned(),
        forge: item.text("forge").trim().to_owned(),
        repo_url: Some(item.text("repoUrl").trim())
            .filter(|url| url.starts_with("https://"))
            .unwrap_or("")
            .to_owned(),
        installable: INSTALLABLE_CATEGORIES
            .iter()
            .any(|allowed| category.eq_ignore_ascii_case(allowed)),
        ..ModEntry::default()
    };
    if let Some(gh) = item.get("gh")
        && gh.as_obj().is_some()
    {
        entry.summary = gh.text("description").to_owned();
        entry.lead = gh.text("lead").to_owned();
        entry.image = gh.text("image").to_owned();
        entry.licence = gh.text("licence").to_owned();
        entry.stars = gh.int("stars");
        if let Some(release) = gh.get("release") {
            entry.release_tag = release.text("tag").to_owned();
        }
    }
    if let Some(releases) = item.get("releases").and_then(Json::as_arr)
        && entry.release_tag.is_empty()
        && let Some(first) = releases.first()
    {
        entry.release_tag = first.text("version").to_owned();
    }
    if let Some(works) = item.get("works").and_then(Json::as_arr) {
        for work in works {
            if work.as_obj().is_none() {
                continue;
            }
            let build = work.text("build").trim();
            if build.is_empty() {
                continue;
            }
            entry.ports.push(ModAnswer {
                build: build.to_owned(),
                name: work.text("name").to_owned(),
                yes: work.int("yes"),
                n: work.int("n"),
                dev: work.get("dev").and_then(Json::as_bool).unwrap_or(false),
            });
        }
    }
    Some(entry)
}

fn read_rules(path: &Path) -> HashMap<String, ModRuleInfo> {
    let mut map = HashMap::new();
    let Some(root) = read_json(path) else {
        return map;
    };
    let Some(mods) = root.get("mods").and_then(Json::as_obj) else {
        return map;
    };
    for (id, rule) in mods {
        if rule.as_obj().is_none() {
            continue;
        }
        let kind = rule.text("kind");
        let flag = rule.get("blocked").and_then(Json::as_bool).unwrap_or(false);
        let blocked = flag
            || matches!(
                kind.trim().to_ascii_lowercase().as_str(),
                "manual" | "external" | "no-release" | "blocked"
            );
        map.insert(
            id.to_lowercase(),
            ModRuleInfo {
                kind: kind.trim().to_owned(),
                blocked,
                note: rule.text("note").to_owned(),
            },
        );
    }
    map
}

/// The mods on every port, as the launcher put them there.
pub(crate) fn installed(local_root: &Path) -> Vec<InstalledMod> {
    read_installed(&local_root.join("mods").join("installed.json"))
}

fn read_installed(path: &Path) -> Vec<InstalledMod> {
    let Some(items) = read_json(path).and_then(|root| match root {
        Json::Arr(items) => Some(items),
        _ => None,
    }) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            item.as_obj()?;
            let port_id = item
                .get_ci("PortId")
                .and_then(Json::as_str)
                .unwrap_or("")
                .trim();
            if port_id.is_empty() {
                return None;
            }
            Some(InstalledMod {
                mod_id: item
                    .get_ci("ModId")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned(),
                name: item
                    .get_ci("Name")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_owned(),
                version: item
                    .get_ci("Version")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_owned(),
                port_id: port_id.to_owned(),
                off: false,
                engine: item
                    .get_ci("Engine")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_owned(),
                waiting: item.get_ci("Waiting").and_then(Json::as_bool) == Some(true),
            })
        })
        .collect()
}

fn read_json(path: &Path) -> Option<Json> {
    let raw = fs::read_to_string(path).ok()?;
    parse_json(&raw)
}

fn parse_json(raw: &str) -> Option<Json> {
    let raw = raw.trim_start_matches('\u{feff}');
    let mut parser = Parser {
        bytes: raw.as_bytes(),
        at: 0,
    };
    let value = parser.value(0)?;
    parser.ws();
    (parser.at == parser.bytes.len()).then_some(value)
}

/// Small strict JSON tree so this crate needs no serde dependency.
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Num(number) => Some(*number as i64),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Self::Arr(items) => Some(items),
            _ => None,
        }
    }

    fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Self::Obj(entries) => Some(entries),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Json> {
        self.as_obj()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    fn get_ci(&self, key: &str) -> Option<&Json> {
        self.as_obj()?
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    fn text(&self, key: &str) -> &str {
        self.get(key).and_then(Self::as_str).unwrap_or("")
    }

    fn int(&self, key: &str) -> i64 {
        self.get(key).and_then(Self::as_i64).unwrap_or(0)
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.bytes.get(self.at) == Some(&byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: u16) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        self.ws();
        match *self.bytes.get(self.at)? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string().map(Json::Str),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Option<Json> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while matches!(
            self.bytes.get(self.at),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        ) {
            self.at += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()?
            .parse::<f64>()
            .ok()
            .map(Json::Num)
    }

    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') {
            return None;
        }
        let mut out = String::new();
        loop {
            let start = self.at;
            while let Some(&byte) = self.bytes.get(self.at) {
                if byte == b'"' || byte == b'\\' {
                    break;
                }
                if byte < 0x20 {
                    return None;
                }
                self.at += 1;
            }
            if self.at > start {
                out.push_str(std::str::from_utf8(&self.bytes[start..self.at]).ok()?);
            }
            let byte = *self.bytes.get(self.at)?;
            self.at += 1;
            if byte == b'"' {
                return Some(out);
            }
            let escape = *self.bytes.get(self.at)?;
            self.at += 1;
            match escape {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000c}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let code = self.hex4()?;
                    if (0xd800..=0xdbff).contains(&code) {
                        if !(self.eat(b'\\') && self.eat(b'u')) {
                            return None;
                        }
                        let low = self.hex4()?;
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return None;
                        }
                        let scalar = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                        out.push(char::from_u32(scalar)?);
                    } else if (0xdc00..=0xdfff).contains(&code) {
                        return None;
                    } else {
                        out.push(char::from_u32(code)?);
                    }
                }
                _ => return None,
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = *self.bytes.get(self.at)?;
            self.at += 1;
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return None,
            };
            value = value * 16 + u32::from(digit);
        }
        Some(value)
    }

    fn object(&mut self, depth: u16) -> Option<Json> {
        self.at += 1;
        let mut entries = Vec::new();
        self.ws();
        if self.eat(b'}') {
            return Some(Json::Obj(entries));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if !self.eat(b':') {
                return None;
            }
            let value = self.value(depth + 1)?;
            entries.push((key, value));
            self.ws();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b'}') {
                return Some(Json::Obj(entries));
            }
            return None;
        }
    }

    fn array(&mut self, depth: u16) -> Option<Json> {
        self.at += 1;
        let mut items = Vec::new();
        self.ws();
        if self.eat(b']') {
            return Some(Json::Arr(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.ws();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b']') {
                return Some(Json::Arr(items));
            }
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-mods-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, relative: &str, text: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn answer(build: &str, name: &str, yes: i64, n: i64) -> ModAnswer {
        ModAnswer {
            build: build.to_owned(),
            name: name.to_owned(),
            yes,
            n,
            dev: false,
        }
    }

    fn installable_mod(id: &str, name: &str, repo: &str) -> ModEntry {
        ModEntry {
            id: id.to_owned(),
            name: name.to_owned(),
            repo: repo.to_owned(),
            installable: true,
            ..ModEntry::default()
        }
    }

    #[test]
    fn works_and_broken_thresholds_use_tester_shares() {
        assert!(answer("cnf", "LarpCity", 3, 4).works());
        assert!(!answer("cnf", "LarpCity", 3, 4).broken());
        assert!(!answer("cnf", "LarpCity", 2, 3).works());
        assert!(!answer("cnf", "LarpCity", 2, 3).broken());
        assert!(answer("cnf", "LarpCity", 1, 2).broken());
        assert!(!answer("cnf", "LarpCity", 1, 2).works());
        assert!(answer("cnf", "LarpCity", 2, 4).broken());
        assert!(!answer("cnf", "LarpCity", 0, 0).works());
        assert!(!answer("cnf", "LarpCity", 0, 0).broken());
        assert!(answer("cnf", "LarpCity", 1, 1).works());
        assert!(!answer("cnf", "LarpCity", 2, 2).confirmed());
        assert!(answer("cnf", "LarpCity", 3, 3).confirmed());
    }

    #[test]
    fn mods_of_other_ports_are_offered_until_this_port_has_them() {
        let entry = |id: &str, installable| ModEntry {
            id: id.to_owned(),
            name: id.to_owned(),
            installable,
            ..Default::default()
        };
        let here = |id: &str, port: &str| InstalledMod {
            mod_id: id.to_owned(),
            port_id: port.to_owned(),
            ..Default::default()
        };
        let mods = ModsSnapshot {
            mods: vec![
                entry("b", true),
                entry("a", true),
                entry("tool", false),
                entry("c", true),
            ],
            installed: vec![
                here("A", "vodka"),
                here("b", "vodka"),
                here("b", "cnf"),
                here("tool", "vodka"),
            ],
            ..Default::default()
        };
        let names = |port| -> Vec<&str> {
            mods.elsewhere(port)
                .iter()
                .map(|(entry, _)| entry.id.as_str())
                .collect()
        };
        assert_eq!(names("cnf"), ["a"]);
        assert_eq!(names("darner"), ["a", "b"]);
        assert!(names("vodka").is_empty());
    }

    #[test]
    fn answer_lookup_uses_build_aliases_then_port_name() {
        assert_eq!(build_ids("cnf-amd"), ["larp-amd", "cnf"]);
        assert_eq!(build_ids("CNF-AMD"), ["larp-amd", "cnf"]);
        assert_eq!(build_ids("gimzzy"), ["gimmzy"]);
        assert_eq!(build_ids("vodka"), ["vodka"]);

        let mut entry = installable_mod("kerosene", "Kerosene", "ACDevkit/Kerosene");
        entry.ports = vec![
            answer("larp-amd", "LarpCity", 3, 4),
            answer("cnf", "LarpCity", 0, 4),
            answer("gimmzy", "Gimzzy", 1, 1),
            answer("something", "Custom Port", 2, 2),
        ];
        // The first alias with a matching build wins.
        assert_eq!(
            entry
                .answer_for("cnf-amd", "LarpCity")
                .map(|hit| hit.build.as_str()),
            Some("larp-amd")
        );
        assert!(entry.works_on("cnf-amd", "LarpCity"));
        assert_eq!(
            entry
                .answer_for("gimzzy", "Gimzzy")
                .map(|hit| hit.build.as_str()),
            Some("gimmzy")
        );
        // No build match: fall back to a case-insensitive port-name match.
        assert_eq!(
            entry
                .answer_for("unknown", "  custom port ")
                .map(|hit| hit.build.as_str()),
            Some("something")
        );
        assert!(entry.answer_for("unknown", "   ").is_none());
        assert!(entry.answer_for("vodka", "vodka").is_none());

        let mut fallback = installable_mod("two", "Two", "x/two");
        fallback.ports = vec![answer("cnf", "LarpCity", 1, 4)];
        assert_eq!(
            fallback
                .answer_for("cnf-amd", "LarpCity")
                .map(|hit| hit.build.as_str()),
            Some("cnf")
        );
        assert!(!fallback.works_on("cnf-amd", "LarpCity"));
    }

    #[test]
    fn blurb_lead_and_about_text_follow_the_reference_precedence() {
        let mut entry = installable_mod("m", "Mod", "owner/repo");
        assert_eq!(entry.owner(), "owner");
        entry.summary = "Short summary".to_owned();
        entry.lead = "Lead paragraph".to_owned();
        assert_eq!(entry.blurb(), "Short summary");
        assert_eq!(entry.lead_text(), "Lead paragraph");
        assert_eq!(entry.about_text(), "Short summary");

        entry.summary = "Lead paragraph".to_owned();
        assert_eq!(entry.about_text(), "Lead paragraph");

        entry.summary.clear();
        assert_eq!(entry.blurb(), "Lead paragraph");
        assert_eq!(entry.about_text(), "Lead paragraph");

        entry.lead.clear();
        assert_eq!(entry.about_text(), "No description in the catalogue.");
        let mut bare = installable_mod("bare", "Bare", "single");
        assert_eq!(bare.owner(), "single");
        assert_eq!(bare.about_text(), "No description in the catalogue.");
        bare.lead = "Only lead".to_owned();
        assert_eq!(bare.blurb(), "Only lead");
    }

    #[test]
    fn shipped_list_has_every_mod_and_each_can_be_added_or_says_why() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let raw = fs::read_to_string(repo_root.join("Data/mods-fallback.json")).unwrap();
        let parsed = parse_json(&raw).expect("shipped fallback is valid JSON");
        let raw_mods = parsed
            .get("mods")
            .and_then(Json::as_arr)
            .expect("mods array");
        assert_eq!(raw_mods.len(), 386);

        let local = temp_root("fallback");
        let layout = AssetLayout::from_root(&repo_root);
        let snapshot = ModsSnapshot::load(&local, Some(&layout));

        assert!(snapshot.offline);
        // The 45 launchers and four multiplayer launchers are left out, the mods of ours added.
        let extra = read_mods(&repo_root.join("Data/extra-mods.json"));
        assert!(extra.iter().all(|entry| snapshot.mods.contains(entry)));
        assert_eq!(snapshot.mods.len(), raw_mods.len() - 49 + extra.len());
        for launcher in ["americaslauncher", "6mp-smp-launcher", "grass"] {
            assert!(snapshot.mods.iter().all(|entry| entry.id != launcher));
        }
        assert!(
            snapshot
                .mods
                .iter()
                .any(|entry| entry.id == "discord-rich-presence-gta-vi")
        );
        for entry in snapshot.mods.iter().filter(|entry| entry.installable) {
            assert!(
                snapshot.rule(&entry.id).is_some(),
                "{} has no rule",
                entry.id
            );
        }
        assert!(
            snapshot
                .mods
                .iter()
                .all(|entry| entry.id != "lucia-bust-fit")
        );
        assert!(snapshot.mods.iter().any(|entry| entry.id == "kerosene"));
        let kerosene = snapshot
            .mods
            .iter()
            .find(|entry| entry.id == "kerosene")
            .unwrap();
        assert!(kerosene.installable);
        assert!(!kerosene.repo.is_empty());
        assert!(
            snapshot
                .mods
                .iter()
                .filter(|entry| !entry.installable)
                .all(|entry| !INSTALLABLE_CATEGORIES.contains(&entry.category.as_str()))
        );

        let normal = snapshot.rule("ez-kerosene").expect("rule exists");
        assert!(!normal.blocked);
        assert!(!normal.note.is_empty());
        let external = snapshot.rule("vexar-discordport-vi").expect("rule exists");
        assert!(external.blocked);
        assert!(external.blocked_reason().contains("separate desktop app"));
        let no_release = snapshot.rule("keyboard-rgb").expect("rule exists");
        assert!(no_release.blocked);
        assert!(no_release.blocked_reason().contains("Source only"));
        let manual = snapshot.rule("minepunk-vi-gta-vi-minecraft").unwrap();
        assert!(manual.blocked);
        let default_reason = ModRuleInfo {
            kind: "no-release".to_owned(),
            blocked: true,
            note: String::new(),
        };
        assert_eq!(
            default_reason.blocked_reason(),
            "No GitHub release file to download; see the repository."
        );
        assert!(snapshot.installed.is_empty());
        assert!(snapshot.installed_ports.is_empty());

        let _ = fs::remove_dir_all(local);
    }

    #[test]
    fn local_cache_wins_reads_pascal_installed_and_missing_or_bad_files_survive() {
        let local = temp_root("cache");
        let assets = temp_root("assets");
        write(
            &assets,
            "Data/mods-fallback.json",
            r#"{"mods":[{"id":"fallback","name":"Fallback","repo":"f/fallback","category":"fun","gh":{"description":"from shipped copy"}}]}"#,
        );
        write(
            &assets,
            "Data/mod-rules.json",
            r#"{"mods":{"one":{"kind":"mods","note":"Native mod."},"tool":{"kind":"external","note":"Own app."},"stopper":{"kind":"mods","blocked":true}}}"#,
        );
        write(
            &local,
            "cache/mods.json",
            r#"{
                "mods": [
                    {"id":"one","name":"One","repo":"a/one","category":"menus",
                     "works":[{"build":"larp-amd","name":"LarpCity","yes":3,"n":4}],
                     "gh":{"description":"desc one","lead":"lead one","image":"img://one","stars":5,"licence":"MIT","release":{"tag":"v1"}},
                     "listedAt":"2026-01-01T00:00:00Z"},
                    {"id":"hidden-one","name":"Hidden","hidden":"gone","category":"menus"},
                    {"id":"tool","name":"Tool","repo":"c/tool","category":"vise","works":[]},
                    {"id":"two","name":"Two","repo":"b/two","category":"other",
                     "works":[{"build":"cnf","name":"LarpCity","yes":1,"n":2}],
                     "gh":{"lead":"lead two"}}
                ]
            }"#,
        );
        let image_key = image_cache_key("img://one");
        assert_eq!(image_key.len(), 64);
        assert!(
            image_key
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
        write(
            &local,
            &format!("cache/mod-images/{image_key}.small"),
            "PNG",
        );
        write(
            &local,
            "mods/installed.json",
            r#"[
                {"ModId":"one","PortId":"cnf-amd","Name":"One","Version":"v1","Files":[]},
                {"ModId":"one","PortId":"cnf-amd","Name":"One","Version":"v1"},
                {"ModId":"x","PortId":"gimzzy","Name":"X","Version":"v"}
            ]"#,
        );

        let layout = AssetLayout::from_root(&assets);
        let snapshot = ModsSnapshot::load(&local, Some(&layout));

        assert!(!snapshot.offline, "local cache is preferred over fallback");
        assert_eq!(snapshot.mods.len(), 3);
        assert_eq!(
            snapshot
                .mods
                .iter()
                .filter(|entry| entry.installable)
                .count(),
            2
        );
        assert!(snapshot.mods.iter().all(|entry| entry.id != "hidden-one"));
        assert_eq!(snapshot.installed.len(), 3);
        assert_eq!(snapshot.installed_ports, ["cnf-amd", "gimzzy"]);
        assert!(snapshot.is_installed("CNF-AMD", "ONE"));
        assert!(!snapshot.is_installed("vodka", "one"));

        let one = snapshot
            .mods
            .iter()
            .find(|entry| entry.id == "one")
            .unwrap();
        assert!(one.image_path.is_some());
        assert_eq!(one.release_tag, "v1");
        assert_eq!(one.summary, "desc one");
        assert_eq!(one.lead, "lead one");
        assert!(one.works_on("cnf-amd", "LarpCity"));
        let two = snapshot
            .mods
            .iter()
            .find(|entry| entry.id == "two")
            .unwrap();
        assert!(two.image_path.is_none());
        assert!(!two.works_on("cnf-amd", "LarpCity"));
        assert!(two.answer_for("cnf-amd", "LarpCity").unwrap().broken());

        assert!(snapshot.rule("one").is_some_and(|rule| !rule.blocked));
        assert_eq!(snapshot.rule("one").unwrap().note, "Native mod.");
        assert!(snapshot.rule("tool").is_some_and(|rule| rule.blocked));
        assert_eq!(snapshot.rule("tool").unwrap().blocked_reason(), "Own app.");
        assert!(snapshot.rule("stopper").is_some_and(|rule| rule.blocked));

        // A corrupt cache falls back to the shipped copy.
        write(&local, "cache/mods.json", "{ not json");
        let reloaded = ModsSnapshot::load(&local, Some(&layout));
        assert!(reloaded.offline);
        assert_eq!(
            reloaded
                .mods
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["fallback"]
        );

        // Both corrupt or missing never panic.
        write(&assets, "Data/mods-fallback.json", "[broken");
        let empty = ModsSnapshot::load(&local, Some(&layout));
        assert!(empty.mods.is_empty());
        let no_assets = ModsSnapshot::load(&local, None);
        assert!(no_assets.mods.is_empty());
        assert!(no_assets.installed_ports == ["cnf-amd", "gimzzy"]);

        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(assets);
    }

    #[test]
    fn a_board_report_names_only_listed_mods_that_are_on() {
        let local = temp_root("report");
        write(
            &local,
            "cache/mods.json",
            r#"{"mods":[{"id":"vise","name":"VISE"},{"id":"trainer","name":"T"},{"id":"other","name":"O"}]}"#,
        );
        write(
            &local,
            "mods/installed.json",
            r#"[{"ModId":"VISE","PortId":"darner"},{"ModId":"trainer","PortId":"darner"},
                {"ModId":"my-own-file","PortId":"darner"},{"ModId":"other","PortId":"vodka"}]"#,
        );
        assert_eq!(listed_on_port(&local, "Darner"), ["trainer", "vise"]);
        std::fs::create_dir_all(crate::mods_actions::off_dir(&local, "darner", "trainer")).unwrap();
        assert_eq!(listed_on_port(&local, "darner"), ["vise"]);
        std::fs::remove_file(local.join("cache/mods.json")).unwrap();
        assert!(listed_on_port(&local, "darner").is_empty());
    }

    #[test]
    fn empty_cache_array_falls_back_to_shipped_copy() {
        let local = temp_root("empty");
        let assets = temp_root("assets-empty");
        write(
            &assets,
            "Data/mods-fallback.json",
            r#"{"mods":[{"id":"fb","name":"FB","category":"other"}]}"#,
        );
        write(&local, "cache/mods.json", r#"{"mods":[]}"#);
        let snapshot = ModsSnapshot::load(&local, Some(&AssetLayout::from_root(&assets)));
        assert!(snapshot.offline);
        assert_eq!(snapshot.mods.len(), 1);
        assert_eq!(snapshot.mods[0].id, "fb");
        let _ = fs::remove_dir_all(local);
        let _ = fs::remove_dir_all(assets);
    }

    #[test]
    fn json_parser_decodes_strings_unicode_and_rejects_garbage() {
        let parsed = parse_json(
            "\u{feff}{\"a\":\"line\\n\\\"quoted\\\" \\u00b7 \\ud83d\\ude00\",\"b\":[true,false,null,-12.5e1]}",
        )
        .unwrap();
        assert_eq!(parsed.text("a"), "line\n\"quoted\" \u{00b7} \u{1f600}");
        assert_eq!(parsed.get("b").and_then(Json::as_arr).unwrap().len(), 4);
        assert!(parse_json("{\"a\":}").is_none());
        assert!(parse_json("{\"a\":1} trailing").is_none());
        assert!(parse_json("").is_none());
        assert!(
            parse_json("[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[")
                .is_none()
        );
    }

    #[test]
    fn catalogue_filters_search_port_and_sort_without_dropping_installable_mods() {
        let mut alpha = installable_mod("alpha", "Alpha", "x/alpha");
        alpha.stars = 5;
        alpha.listed_at = "2026-01-01".to_owned();
        alpha.summary = "Plain blurb".to_owned();
        alpha.ports = vec![answer("vodka", "VODKA", 2, 4)];
        let mut beta = installable_mod("beta", "Beta", "y/beta");
        beta.stars = 10;
        beta.listed_at = "2026-02-01".to_owned();
        beta.summary = "Quest helper".to_owned();
        beta.ports = vec![answer("cnf", "LarpCity", 5, 5)];
        let mut gamma = installable_mod("gamma", "Gamma", "z/gamma");
        gamma.stars = 1;
        gamma.listed_at = "2025-12-01".to_owned();
        gamma.ports = vec![answer("cnf", "LarpCity", 3, 4)];
        let tool = ModEntry {
            id: "tool".to_owned(),
            name: "Tool".to_owned(),
            repo: "t/tool".to_owned(),
            category: "vise".to_owned(),
            installable: false,
            ..ModEntry::default()
        };

        let snapshot = ModsSnapshot {
            mods: vec![alpha, beta, gamma, tool],
            ..ModsSnapshot::default()
        };

        let ids = |list: Vec<&ModEntry>| {
            list.into_iter()
                .map(|entry| entry.id.clone())
                .collect::<Vec<_>>()
        };
        // Most used is the sum of yes across every build.
        assert_eq!(
            ids(snapshot.catalogue("", None, ModSort::MostUsed)),
            ["beta", "gamma", "alpha", "tool"]
        );
        assert_eq!(
            ids(snapshot.catalogue("", None, ModSort::MostStars)),
            ["beta", "alpha", "gamma", "tool"]
        );
        assert_eq!(
            ids(snapshot.catalogue("", None, ModSort::Newest)),
            ["beta", "alpha", "gamma", "tool"]
        );
        assert_eq!(
            ids(snapshot.catalogue("", None, ModSort::Name)),
            ["alpha", "beta", "gamma", "tool"]
        );
        assert_eq!(
            ids(snapshot.catalogue("quest", None, ModSort::MostUsed)),
            ["beta"]
        );
        assert_eq!(
            ids(snapshot.catalogue("Z/GAMMA", None, ModSort::MostUsed)),
            ["gamma"]
        );
        assert_eq!(
            ids(snapshot.catalogue("ALPHA", None, ModSort::MostUsed)),
            ["alpha"]
        );
        // Port filter keeps only working answers, using the cnf-amd alias.
        assert_eq!(
            ids(snapshot.catalogue("", Some(("cnf-amd", "LarpCity")), ModSort::MostUsed)),
            ["beta", "gamma"]
        );
        assert!(
            snapshot
                .catalogue("", Some(("vodka", "VODKA")), ModSort::MostUsed)
                .is_empty()
        );
        assert!(
            snapshot
                .catalogue("", Some(("cnf", "LarpCity")), ModSort::MostUsed)
                .iter()
                .all(|entry| entry.installable)
        );
    }
}
