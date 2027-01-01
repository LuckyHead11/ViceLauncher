//! The live server list of the multiplayer mods, from PortWatch's Multiplayer page. The mods are
//! programs of their own: the launcher shows their servers and hands one over, and installs none.

use serde_json::Value;
use vl_core::settings::Settings;

const LIST: &str = "https://portwatch-vi.xyz/api/servers/live";
pub const FAVORITES: &str = "favoriteServers";

#[derive(Debug, PartialEq)]
pub struct Mod {
    /// Its id on PortWatch.
    pub id: &'static str,
    pub name: &'static str,
    pub site: &'static str,
    /// The kind of link its installer registers, for the ones that connect by link.
    scheme: Option<&'static str>,
    pub how: &'static str,
}

pub const MODS: [Mod; 4] = [
    Mod {
        id: "fastermp",
        name: "FasterMP",
        site: "https://fastermp.app/",
        // Another mod answers to its sixm:// links too, so the wrong one could open.
        scheme: None,
        how: "Join installs FasterMP into your port, starts it and connects you when the world has loaded.",
    },
    Mod {
        id: "vimp",
        name: "VI:MP",
        site: "https://vimp.app/",
        scheme: Some("vimp"),
        how: "Join installs VI:MP into your port. VI:MP then starts the game and connects you.",
    },
    Mod {
        id: "americasm",
        name: "AmericasM",
        site: "https://americasm.tech/",
        scheme: Some("americasm"),
        how: "Join installs AmericasM. It then starts the game and connects you.",
    },
    Mod {
        id: "leonidamp",
        name: "LeonidaMP",
        site: "https://leonidamp.org/",
        scheme: None,
        how: "Join installs LeonidaMP into your port and starts it on this server.",
    },
];

pub const MODES: [(&str, &str); 5] = [
    ("roleplay", "Roleplay"),
    ("freeroam", "Freeroam"),
    ("racing", "Racing"),
    ("pvp", "PvP"),
    ("coop", "Co-op"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Open,
    Password,
    Whitelist,
}

/// What pressing Join does.
#[derive(Debug, Clone, PartialEq)]
pub enum Join {
    /// The mod's own join page.
    Page(String),
    /// A link that the installed mod answers to.
    App(&'static str, String),
    /// FasterMP is handed the address and the server's fingerprint at the game's start.
    Sixm(String, String),
    /// LeonidaMP reads the server from a file: this is its address.
    Address(String),
    /// Nothing the launcher can hand over.
    CopyName,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub id: String,
    pub on: &'static Mod,
    pub name: String,
    pub about: String,
    pub players: u64,
    pub max: u64,
    pub peak: u64,
    /// How much of the time it was online, in percent.
    pub uptime: Option<u64>,
    /// An id from `MODES`, or empty.
    pub mode: String,
    pub langs: Vec<String>,
    pub access: Access,
    pub version: String,
    pub address: Option<String>,
    pub join: Join,
    pub invite: Option<String>,
    pub website: Option<String>,
}

impl Server {
    /// Anyone can get in right now.
    pub fn free(&self) -> bool {
        self.access == Access::Open && self.players < self.max
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    /// The fullest first.
    pub servers: Vec<Server>,
    /// Ids of the mods whose own list PortWatch could not read.
    pub missing: Vec<&'static str>,
    /// Ids of the mods that answer to join links on this PC.
    pub installed: Vec<&'static str>,
}

/// The mods whose links something on this PC answers.
pub fn installed_mods() -> Vec<&'static str> {
    MODS.iter()
        .filter(|item| item.scheme.is_some_and(answers_links))
        .map(|item| item.id)
        .collect()
}

/// Reads the list. Blocks, so not for the window's thread.
pub fn fetch(settings: &Settings) -> Result<Listing, String> {
    let mut listing = parse(&crate::net::get_json(LIST, Some(settings))?)?;
    listing.installed = installed_mods();
    Ok(listing)
}

fn parse(list: &Value) -> Result<Listing, String> {
    let rows = list
        .get("servers")
        .and_then(Value::as_array)
        .ok_or("the server list has another format")?;
    let mut servers: Vec<Server> = rows.iter().filter_map(server).collect();
    servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
    let states = list.get("platforms").and_then(Value::as_array);
    let missing = MODS
        .iter()
        .map(|item| item.id)
        .filter(|id| {
            states.into_iter().flatten().any(|state| {
                state.get("id").and_then(Value::as_str) == Some(id)
                    && state.get("ok").and_then(Value::as_bool) == Some(false)
            })
        })
        .collect();
    Ok(Listing {
        servers,
        missing,
        installed: Vec::new(),
    })
}

/// Strangers wrote these texts: one line, no invisible or direction-changing characters.
fn clean(row: &Value, key: &str, max: usize) -> String {
    let text = row.get(key).and_then(Value::as_str).unwrap_or_default();
    let text: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200c}' | '\u{200e}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .take(max)
        .collect();
    text.trim().to_owned()
}

fn server(row: &Value) -> Option<Server> {
    let raw = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default();
    let number = |key: &str| row.get(key).and_then(Value::as_u64).unwrap_or_default();
    let web = |key: &str| {
        let link = raw(key);
        (link.starts_with("https://") && plain(link)).then(|| link.to_owned())
    };
    let on = MODS.iter().find(|item| item.id == raw("p"))?;
    let address = Some(raw("addr"))
        .filter(|text| is_address(text))
        .map(str::to_owned);
    let link = raw("join");
    let join = match on.scheme {
        Some(scheme) => {
            let target = link
                .strip_prefix(scheme)
                .and_then(|rest| rest.strip_prefix("://connect/"));
            if target.is_some_and(is_address) {
                Join::App(scheme, link.to_owned())
            } else if link
                .strip_prefix(on.site)
                .and_then(|rest| rest.strip_prefix("join/"))
                .is_some_and(|code| {
                    !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric())
                })
            {
                Join::Page(link.to_owned())
            } else {
                Join::CopyName
            }
        }
        None if on.id == "leonidamp" => address.clone().map_or(Join::CopyName, Join::Address),
        None => sixm(link).map_or(Join::CopyName, |(address, print)| {
            Join::Sixm(address, print)
        }),
    };
    let server = Server {
        id: raw("id").to_owned(),
        on,
        name: clean(row, "name", 80),
        about: clean(row, "desc", 400),
        players: number("n"),
        max: number("max"),
        peak: number("peak"),
        uptime: row.get("up").and_then(Value::as_u64),
        mode: raw("mode").to_owned(),
        langs: row
            .get("langs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_uppercase)
            .collect(),
        access: match raw("access") {
            "password" => Access::Password,
            "whitelist" => Access::Whitelist,
            _ => Access::Open,
        },
        version: clean(row, "version", 24),
        address,
        join,
        invite: web("invite"),
        website: web("web"),
    };
    (!server.id.is_empty() && !server.name.is_empty()).then_some(server)
}

/// The address and fingerprint of `mod sixm join <address> <fingerprint>`.
fn sixm(command: &str) -> Option<(String, String)> {
    let (address, print) = command.strip_prefix("mod sixm join ")?.split_once(' ')?;
    (is_address(address) && print.len() == 64 && print.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| (address.to_owned(), print.to_ascii_lowercase()))
}

fn plain(link: &str) -> bool {
    link.len() <= 300 && link.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
}

/// `host:port`, and nothing that a program could read as an option.
pub(crate) fn is_address(text: &str) -> bool {
    text.rsplit_once(':').is_some_and(|(host, port)| {
        !host.is_empty()
            && !host.starts_with('-')
            && host.len() <= 253
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port > 0)
    })
}

/// What Windows runs for links of this kind, which names the folder a mod was installed in.
pub(crate) fn link_command(scheme: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let key = format!(r"Software\Classes\{scheme}\shell\open\command");
        crate::score::registry_text(&key, "").or_else(|| crate::pc_check::registry_text(&key, ""))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = scheme;
        None
    }
}

/// A program on this PC opens links of this kind.
fn answers_links(scheme: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        link_command(scheme).is_some_and(|command| !command.trim().is_empty())
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-mime")
            .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
            .output()
            .is_ok_and(|out| !out.stdout.trim_ascii().is_empty())
    }
    // shortcut: macOS is not asked, so a missing mod shows the message of macOS instead of ours.
    #[cfg(target_os = "macos")]
    {
        !scheme.is_empty()
    }
}

/// The ids of the servers the player starred.
pub fn favorites(settings: &Settings) -> Vec<String> {
    settings
        .raw(FAVORITES)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_list_is_sorted_cleaned_and_knows_how_to_join() {
        let list = parse(&json!({
            "platforms": [{"id": "fastermp", "ok": true}, {"id": "leonidamp", "ok": false}],
            "servers": [
                {"id": "lm-1", "p": "leonidamp", "name": "Quiet", "n": 0, "max": 9, "addr": "1.2.3.4:49251"},
                {"id": "vi-1", "p": "vimp", "name": " Bu\u{202e}sy\n", "n": 9, "max": 9, "langs": ["de"],
                 "addr": "1.2.3.4:7788", "join": "vimp://connect/1.2.3.4:7788"},
                {"id": "am-1", "p": "americasm", "name": "Page", "n": 3, "max": 9, "access": "whitelist",
                 "join": "https://americasm.tech/join/wpufwfrsqergrcku", "web": "http://plain.example"},
                {"id": "fm-1", "p": "fastermp", "name": "Faster", "n": 1, "max": 9, "addr": "a.b.c:30120",
                 "join": "mod sixm join a.b.c:30120 00ff"},
                {"id": "xx-1", "p": "unknown", "name": "Other mod", "n": 99},
                {"id": "fm-2", "p": "fastermp", "name": " "},
                7
            ]
        }))
        .unwrap();
        let names: Vec<_> = list.servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Busy", "Page", "Faster", "Quiet"]);
        assert_eq!(list.missing, ["leonidamp"]);
        let joins: Vec<_> = list.servers.iter().map(|s| s.join.clone()).collect();
        assert_eq!(
            joins,
            [
                Join::App("vimp", "vimp://connect/1.2.3.4:7788".to_owned()),
                Join::Page("https://americasm.tech/join/wpufwfrsqergrcku".to_owned()),
                Join::CopyName,
                Join::Address("1.2.3.4:49251".to_owned()),
            ]
        );
        assert_eq!(list.servers[0].langs, ["DE"]);
        assert!(!list.servers[0].free(), "it is full");
        assert!(!list.servers[1].free(), "it has a whitelist");
        assert!(list.servers[2].free());
        assert_eq!(list.servers[1].website, None);
        assert!(parse(&json!({"error": "down"})).is_err());
    }

    #[test]
    fn only_a_plain_address_reaches_another_program() {
        assert!(is_address("cried-implied.tun.ply.gg:30120"));
        for bad in [
            "",
            "1.2.3.4",
            ":7788",
            "1.2.3.4:0",
            "1.2.3.4:99999",
            "1.2.3.4:+80",
            "-x:7788",
            "1.2.3.4 --run:7788",
            "a/b:7788",
            "a\":7788",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
        let print = "ab".repeat(32);
        assert_eq!(
            sixm(&format!("mod sixm join a.b:30120 {print}")),
            Some(("a.b:30120".to_owned(), print.clone()))
        );
        assert_eq!(sixm("mod sixm join a.b:30120 00ff"), None);
        let odd = parse(&json!({"servers": [
            {"id": "vi-1", "p": "vimp", "name": "Odd", "join": "vimp://connect/1.2.3.4:7788 --x"},
            {"id": "am-1", "p": "americasm", "name": "Odd", "join": "https://americasm.tech.example/join/abc"}
        ]}))
        .unwrap();
        assert!(odd.servers.iter().all(|s| s.join == Join::CopyName));
    }
}
