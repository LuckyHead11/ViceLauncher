//! Fills "About this build" from the project's own repository when PortWatch has no
//! summary (GitHub, Gitea/Forgejo and GitLab metadata plus the README's first paragraph).
//! Results are cached under `<local_root>/cache/repo-info.json`.

use crate::net;
use crate::ports::{PortRow, is_placeholder_notes, repo_key};
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vl_core::settings::Settings;

const FRESH_SECONDS: i64 = 7 * 24 * 3600;
const MISS_SECONDS: i64 = 6 * 3600;
const FETCH_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_ABOUT_CHARS: usize = 720;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoInfo {
    pub about: String,
    pub checked_at: i64,
    /// Unix second before which a rate-limited lookup is not retried.
    pub retry_at: i64,
}

fn cache_path(local_root: &Path) -> PathBuf {
    local_root.join("cache").join("repo-info.json")
}

fn load_cache(local_root: &Path) -> HashMap<String, RepoInfo> {
    let Ok(raw) = fs::read_to_string(cache_path(local_root)) else {
        return HashMap::new();
    };
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default()
}

fn save_cache(local_root: &Path, cache: &HashMap<String, RepoInfo>) {
    if let Ok(text) = serde_json::to_string_pretty(cache) {
        let _ = store::atomic_write(&cache_path(local_root), text.as_bytes());
    }
}

/// Cached repo descriptions keyed by the canonical owner/name key.
pub fn about_map(local_root: &Path) -> HashMap<String, String> {
    load_cache(local_root)
        .into_iter()
        .filter_map(|(key, info)| {
            let about = info.about.trim();
            (!about.is_empty()).then(|| (key, about.to_owned()))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Forge {
    GitHub,
    Gitea,
    GitLab,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    forge: Forge,
    host: String,
    owner: String,
    name: String,
}

fn strip_git_suffix(text: &str) -> &str {
    if text.len() >= 4 && text.as_bytes()[text.len() - 4..].eq_ignore_ascii_case(b".git") {
        &text[..text.len() - 4]
    } else {
        text
    }
}

fn parse_target(raw: &str) -> Option<Target> {
    let mut text = raw.trim();
    if text.is_empty() || text.starts_with("rad:") {
        return None;
    }
    if let Some(at) = text.find("://") {
        text = &text[at + 3..];
    }
    let text = text.trim_end_matches('/');
    let parts: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
    let (host, owner, name) = match parts.as_slice() {
        [owner, name] if name.contains('.') && owner.contains('.') => return None,
        [owner, name] => ("github.com".to_owned(), (*owner).to_owned(), *name),
        [host, owner, name, ..] => {
            let host = host.to_ascii_lowercase();
            let name = if host == "git.gtahub.st"
                && owner.eq_ignore_ascii_case("github")
                && let Some((left, right)) = name.split_once("--")
            {
                return Some(Target {
                    forge: Forge::GitHub,
                    host: "github.com".to_owned(),
                    owner: left.to_owned(),
                    name: strip_git_suffix(right).to_owned(),
                });
            } else {
                *name
            };
            (host, (*owner).to_owned(), name)
        }
        _ => return None,
    };
    let name = strip_git_suffix(name);
    let owner = owner.trim();
    if host.is_empty() || owner.is_empty() || name.is_empty() {
        return None;
    }
    let forge = if host == "github.com" {
        Forge::GitHub
    } else if host.contains("gitlab") {
        Forge::GitLab
    } else {
        Forge::Gitea
    };
    Some(Target {
        forge,
        host,
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

fn collapse_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_inline(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        // Drop images entirely: ![alt](url)
        if c == '!' && chars.get(i + 1) == Some(&'[') {
            let mut depth = 0usize;
            let mut j = i + 1;
            while j < chars.len() {
                match chars[j] {
                    '[' => depth += 1,
                    ']' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            if chars.get(j) == Some(&'(') {
                let mut paren = 0usize;
                while j < chars.len() {
                    match chars[j] {
                        '(' => paren += 1,
                        ')' => {
                            paren -= 1;
                            if paren == 0 {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
            }
            i = j;
            continue;
        }
        // Links: [label](url) -> label
        if c == '['
            && let Some(close_rel) = chars[i + 1..].iter().position(|&ch| ch == ']')
            && chars.get(i + close_rel + 2) == Some(&'(')
        {
            let close = i + 1 + close_rel;
            let label: String = chars[i + 1..close].iter().collect();
            let mut j = close + 2;
            let mut paren = 1usize;
            while j < chars.len() && paren > 0 {
                match chars[j] {
                    '(' => paren += 1,
                    ')' => paren -= 1,
                    _ => {}
                }
                j += 1;
            }
            out.push_str(&strip_inline(&label));
            i = j;
            continue;
        }
        // HTML tags
        if c == '<'
            && let Some(close) = chars[i + 1..].iter().position(|&ch| ch == '>')
        {
            let inner: String = chars[i + 1..i + 1 + close].iter().collect();
            if inner.starts_with("http") {
                out.push_str(&inner);
            }
            i = i + 2 + close;
            continue;
        }
        if matches!(c, '`' | '*' | '_' | '~') {
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// First real paragraph of a README, with headings, badges, images and markdown links cleaned.
pub fn clean_readme_about(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut index = 0usize;
    if lines.first().is_some_and(|line| line.trim() == "---") {
        index = 1;
        while index < lines.len() && lines[index].trim() != "---" {
            index += 1;
        }
        index += 1;
    }
    let mut paragraph: Vec<String> = Vec::new();
    while index < lines.len() {
        let raw = lines[index].trim();
        index += 1;
        if raw.is_empty() {
            if !paragraph.is_empty() {
                break;
            }
            continue;
        }
        let lower = raw.to_lowercase();
        let skipped = raw.starts_with('#')
            || raw.starts_with("![")
            || raw.starts_with("[![")
            || raw.starts_with('<')
            || raw.starts_with('|')
            || raw.starts_with("```")
            || raw.starts_with("---")
            || raw.starts_with("===")
            || raw.starts_with('>')
            || lower.contains("shields.io")
            || lower.contains("badge.svg");
        if skipped {
            continue;
        }
        let cleaned = collapse_space(&strip_inline(raw));
        if !cleaned.is_empty() {
            paragraph.push(cleaned);
        }
    }
    cap_about(paragraph.join(" "))
}

fn cap_about(text: String) -> String {
    if text.chars().count() <= MAX_ABOUT_CHARS {
        return text;
    }
    let mut cut: String = text.chars().take(MAX_ABOUT_CHARS).collect();
    if let Some(end) = cut.rfind(". ") {
        cut.truncate(end + 1);
        return cut;
    }
    while cut.chars().count() >= MAX_ABOUT_CHARS {
        cut.pop();
    }
    cut.push('…');
    cut
}

fn compose_about(description: &str, readme: &str) -> String {
    let description = collapse_space(description);
    let readme = collapse_space(readme);
    let combined = if description.is_empty() {
        readme
    } else if readme.is_empty() {
        description
    } else if readme.to_lowercase().contains(&description.to_lowercase()) {
        readme
    } else {
        format!("{description} {readme}")
    };
    cap_about(combined)
}

fn metadata_url(target: &Target) -> String {
    match target.forge {
        Forge::GitHub => format!(
            "https://api.github.com/repos/{}/{}",
            target.owner, target.name
        ),
        Forge::Gitea => format!(
            "https://{}/api/v1/repos/{}/{}",
            target.host, target.owner, target.name
        ),
        Forge::GitLab => format!(
            "https://gitlab.com/api/v4/projects/{}%2F{}",
            target.owner, target.name
        ),
    }
}

fn readme_url(target: &Target, branch: &str) -> String {
    match target.forge {
        Forge::GitHub => format!(
            "https://raw.githubusercontent.com/{}/{}/{branch}/README.md",
            target.owner, target.name
        ),
        Forge::Gitea => format!(
            "https://{}/{}/{}/raw/branch/{branch}/README.md",
            target.host, target.owner, target.name
        ),
        Forge::GitLab => format!(
            "https://gitlab.com/{}/{}/-/raw/{branch}/README.md",
            target.owner, target.name
        ),
    }
}

fn lookup(settings: &Settings, repo: &str, now: i64) -> (RepoInfo, bool) {
    let empty = |now| RepoInfo {
        about: String::new(),
        checked_at: now,
        retry_at: 0,
    };
    let Some(target) = parse_target(repo) else {
        return (empty(now), false);
    };
    let url = metadata_url(&target);
    let text = match net::get_text_short(&url, Some(settings), FETCH_TIMEOUT) {
        Ok(text) => text,
        Err(error) => {
            let limited = net::is_rate_limit_error(&error);
            return (empty(now), limited);
        }
    };
    let Ok(json) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return (empty(now), false);
    };
    let description = json
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let default_branch = json
        .get("default_branch")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|branch| !branch.is_empty())
        .unwrap_or("main")
        .to_owned();
    let mut branches: Vec<String> = Vec::new();
    for branch in [default_branch.as_str(), "main", "master"] {
        if !branch.is_empty() && !branches.iter().any(|known| known == branch) {
            branches.push(branch.to_owned());
        }
    }
    let mut readme = String::new();
    for branch in branches {
        let raw_url = readme_url(&target, &branch);
        if let Ok(raw) = net::get_text_short(&raw_url, Some(settings), FETCH_TIMEOUT) {
            readme = clean_readme_about(&raw);
            if !readme.is_empty() {
                break;
            }
        }
    }
    (
        RepoInfo {
            about: compose_about(&description, &readme),
            checked_at: now,
            retry_at: 0,
        },
        false,
    )
}

fn needs_repo_about(row: &PortRow) -> bool {
    let summary = row.summary.trim();
    let has_summary = !summary.is_empty() && !is_placeholder_notes(summary);
    let recipe_notes = row
        .recipe
        .as_ref()
        .map(|recipe| recipe.notes.trim())
        .unwrap_or("");
    let has_notes = !recipe_notes.is_empty() && !is_placeholder_notes(recipe_notes);
    !has_summary && !has_notes
}

/// Looks up repos for rows whose About section would otherwise be empty, caching the results.
pub fn refresh_missing(local_root: &Path, settings: &Settings, rows: &[PortRow]) {
    let mut cache = load_cache(local_root);
    let now = store::now_unix();
    let mut dirty = false;
    let mut seen: HashSet<String> = HashSet::new();
    for row in rows {
        if !needs_repo_about(row) {
            continue;
        }
        let repo = row.repo.trim();
        if repo.is_empty() {
            continue;
        }
        let key = repo_key(repo);
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        if let Some(entry) = cache.get(&key) {
            if entry.retry_at > now {
                continue;
            }
            if entry.retry_at == 0 {
                let ttl = if entry.about.trim().is_empty() {
                    MISS_SECONDS
                } else {
                    FRESH_SECONDS
                };
                if now.saturating_sub(entry.checked_at) < ttl {
                    continue;
                }
            }
        }
        let (info, rate_limited) = lookup(settings, repo, now);
        if rate_limited {
            let mut kept = cache.remove(&key).unwrap_or_default();
            kept.checked_at = now;
            kept.retry_at = net::github_rate_limit_reset_unix()
                .unwrap_or(now + 900)
                .max(now + 60);
            cache.insert(key, kept);
            dirty = true;
            // GitHub's limit is shared by every request from this connection: stop here.
            break;
        }
        cache.insert(key, info);
        dirty = true;
    }
    if dirty {
        save_cache(local_root, &cache);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_target_handles_github_gitea_gitlab_and_radicle() {
        let t = parse_target("skuza-oss/vodka").expect("github owner/name");
        assert_eq!(t.forge, Forge::GitHub);
        assert_eq!(t.host, "github.com");
        assert_eq!((t.owner.as_str(), t.name.as_str()), ("skuza-oss", "vodka"));

        let t = parse_target("https://git.larpcity.xyz/larpcity/larp").expect("gitea url");
        assert_eq!(t.forge, Forge::Gitea);
        assert_eq!(t.host, "git.larpcity.xyz");
        assert_eq!((t.owner.as_str(), t.name.as_str()), ("larpcity", "larp"));

        let t = parse_target("git.gtahub.st/github/iceboerg00--larp-amd").expect("gtahub mirror");
        assert_eq!(t.forge, Forge::GitHub);
        assert_eq!(
            (t.owner.as_str(), t.name.as_str()),
            ("iceboerg00", "larp-amd")
        );

        assert!(parse_target("rad:zAcnoYcDAjaT2pVwiEwrtdHZ2DRk@iris.radicle.network").is_none());
        assert!(parse_target("").is_none());
    }

    #[test]
    fn clean_readme_keeps_first_real_paragraph() {
        let readme = "---\ntitle: x\n---\n# Project\n\n[![Build](https://img.shields.io/badge/x)]\n![shot](a.png)\n\n**A port** that runs the game on [Windows](https://example.test) with `D3D12`.\nSecond line.\n\nNext paragraph ignored.\n";
        assert_eq!(
            clean_readme_about(readme),
            "A port that runs the game on Windows with D3D12. Second line."
        );
    }

    #[test]
    fn compose_about_avoids_duplicate_and_caps_length() {
        assert_eq!(
            compose_about("A port for Windows", "A port for Windows. More detail."),
            "A port for Windows. More detail."
        );
        assert_eq!(
            compose_about("Short description", "More text."),
            "Short description More text."
        );
        let long = clean_readme_about(&"word ".repeat(400));
        assert!(long.chars().count() <= MAX_ABOUT_CHARS);
    }

    #[test]
    fn cache_round_trip_and_about_map() {
        let root = std::env::temp_dir().join(format!(
            "vl-repo-info-test-{}",
            std::process::id() as u64 + store::now_unix() as u64
        ));
        let _ = fs::create_dir_all(root.join("cache"));
        let mut cache = HashMap::new();
        cache.insert(
            "owner/name".to_owned(),
            RepoInfo {
                about: "An example port.".to_owned(),
                checked_at: 42,
                retry_at: 0,
            },
        );
        save_cache(&root, &cache);
        let map = about_map(&root);
        assert_eq!(
            map.get("owner/name").map(String::as_str),
            Some("An example port.")
        );
        let _ = fs::remove_dir_all(&root);
    }
}
