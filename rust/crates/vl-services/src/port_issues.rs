//! The open problem reports on a port's own project page, to tell a problem of the port from one
//! of this PC.

use serde_json::Value;
use std::path::Path;
use vl_core::settings::Settings;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PortIssue {
    pub title: String,
    pub url: String,
    pub comments: i64,
    /// When something last happened there, as the site wrote it.
    pub updated: String,
    /// It names the version that is installed here.
    pub this_version: bool,
}

/// Whether the project page of a port has a list of reports the launcher can read.
pub fn available(repo: &str) -> bool {
    crate::updater::issues_api(repo).is_some()
}

/// The reports of a port, the ones about the installed version first.
pub fn fetch(
    local_root: &Path,
    settings: &Settings,
    repo: &str,
    installed: &str,
) -> Result<Vec<PortIssue>, String> {
    let api = crate::updater::issues_api(repo)
        .ok_or("This port's project page has no list of reports the launcher can read.")?;
    let answer = crate::updater::port_json(local_root, settings, &api, "installed")?;
    Ok(parse(&answer, installed))
}

fn parse(answer: &Value, installed: &str) -> Vec<PortIssue> {
    let version = version_number(installed);
    let text = |item: &Value, key: &str| item[key].as_str().unwrap_or("").trim().to_owned();
    let mut found: Vec<PortIssue> = answer
        .as_array()
        .into_iter()
        .flatten()
        // GitHub counts pull requests as reports.
        .filter(|item| item.get("pull_request").is_none_or(Value::is_null))
        .map(|item| {
            let title = text(item, "title");
            let all = format!("{title}\n{}", text(item, "body"));
            PortIssue {
                this_version: version.is_some_and(|version| names(&all, version)),
                url: text(item, "html_url"),
                comments: item["comments"].as_i64().unwrap_or(0),
                updated: text(item, "updated_at"),
                title,
            }
        })
        .filter(|issue| !issue.title.is_empty() && issue.url.starts_with("https://"))
        .collect();
    found.sort_by_key(|issue| {
        (
            std::cmp::Reverse(issue.this_version),
            std::cmp::Reverse(issue.comments),
        )
    });
    found
}

/// "0.7.2" from "tequila-v0.7.2-win64". A number without a dot could mean anything.
fn version_number(tag: &str) -> Option<&str> {
    tag.split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|part| part.trim_matches('.'))
        .find(|part| part.contains('.'))
}

/// Whether a text names this version, not a longer one that contains it.
fn names(text: &str, version: &str) -> bool {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    text.match_indices(version).any(|(at, _)| {
        let before = &text[..at];
        let mut after = text[at + version.len()..].chars();
        let next = after.next();
        !digit(before.chars().next_back())
            && !(before.ends_with('.') && digit(before.chars().rev().nth(1)))
            && !digit(next)
            && !(next == Some('.') && digit(after.next()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_about_this_version_come_first() {
        let item = |title: &str, body: &str, comments: i64| {
            serde_json::json!({"title": title, "body": body, "comments": comments,
                "html_url": "https://example.test/1", "updated_at": "2026-12-28T10:00:00Z"})
        };
        let mut pull = item("A change", "0.7.2", 90);
        pull["pull_request"] = serde_json::json!({"url": "x"});
        let mut odd = item("Odd link", "", 1);
        odd["html_url"] = "file:///c".into();
        let answer = Value::Array(vec![
            item("Black screen", "on 0.7.21 and 10.7.2", 9),
            item("Crash in 0.7.2", "", 0),
            pull,
            odd,
        ]);
        let found = parse(&answer, "tequila-v0.7.2");
        let titles: Vec<_> = found.iter().map(|issue| issue.title.as_str()).collect();
        assert_eq!(titles, ["Crash in 0.7.2", "Black screen"]);
        assert!(found[0].this_version && !found[1].this_version);
        assert!(!parse(&answer, "nightly-20")[0].this_version);
        assert!(parse(&Value::Null, "1.0").is_empty());
        assert!(available("recompdev/tequila"));
        assert!(available(
            "https://git.gtahub.st/ClemEsBot1/vodka-continued"
        ));
        assert!(!available("") && !available("rad:z2K8@iris.radicle.network"));
    }
}
