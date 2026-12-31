//! The public servers of AmericasM (https://americasm.tech), a multiplayer mod with its own program.
//! The launcher downloads nothing of it: it shows the list, and hands a server to the program that
//! AmericasM's installer registered for `americasm://` links.

use serde_json::Value;
use vl_core::settings::Settings;

pub const DOWNLOAD_PAGE: &str = "https://americasm.tech/download";
const LIST: &str = "https://americasm.tech/v1/directory";
const NAME_CHARS: usize = 80;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Server {
    /// `cta:` and 32 hex digits. Many servers show no address, so they are joined by this.
    pub id: String,
    pub name: String,
    pub players: u64,
    pub max_players: u64,
    pub version: String,
    pub whitelist: bool,
}

/// The servers that are online, the fullest first.
pub fn servers(settings: &Settings) -> Result<Vec<Server>, String> {
    parse(&crate::net::get_json(LIST, Some(settings))?)
}

fn parse(list: &Value) -> Result<Vec<Server>, String> {
    let rows = list
        .as_array()
        .ok_or_else(|| "the server list has another format".to_owned())?;
    let mut servers: Vec<Server> = rows.iter().filter_map(server).collect();
    servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
    Ok(servers)
}

fn server(row: &Value) -> Option<Server> {
    let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default();
    let number = |key: &str| row.get(key).and_then(Value::as_u64).unwrap_or_default();
    let name: String = text("name")
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_CHARS)
        .collect();
    let server = Server {
        id: text("server_id").to_owned(),
        name: name.trim().to_owned(),
        players: number("players"),
        max_players: number("max_players"),
        version: text("server_version").chars().take(24).collect(),
        whitelist: row.get("whitelisted").and_then(Value::as_bool) == Some(true),
    };
    (valid_id(&server.id) && !server.name.is_empty()).then_some(server)
}

fn valid_id(id: &str) -> bool {
    id.strip_prefix("cta:").is_some_and(|hex| {
        hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The program behind `americasm://` links is on this PC.
pub fn installed() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::score::registry_text(r"Software\Classes\americasm\shell\open\command", "")
            .and_then(|command| program_of(&command).map(|exe| std::path::Path::new(exe).is_file()))
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// The program in a registered command such as `"C:\AmericasM\AmericasM.exe" --connect-uri "%1"`.
#[cfg(any(target_os = "windows", test))]
fn program_of(command: &str) -> Option<&str> {
    command.strip_prefix('"')?.split('"').next()
}

/// Opens AmericasM on a server. It uses the game and the port that are set up in AmericasM.
pub fn join(id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(format!("not a server id: {id}"));
    }
    vl_platform::open_app_link("americasm", &format!("americasm://connect/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "cta:c489a4bb8439d697fb90a48f0c5f634e";

    #[test]
    fn the_list_is_sorted_and_keeps_only_servers_that_can_be_joined() {
        let list = json!([
            {"server_id": "cta:5b93045dfc3199275f5e966fea8e69ac", "name": "Quiet", "players": 0, "max_players": 64},
            {"server_id": ID, "name": " Busy\n", "players": 6, "max_players": 128,
             "server_version": "6.5.1", "whitelisted": true},
            {"server_id": "cta:1234", "name": "Short id", "players": 9},
            {"server_id": "cta:0b93045dfc3199275f5e966fea8e69ac", "name": "  "},
            {"name": "No id"},
            7
        ]);
        let servers = parse(&list).unwrap();
        assert_eq!(
            servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["Busy", "Quiet"]
        );
        assert_eq!(servers[0].version, "6.5.1");
        assert!(servers[0].whitelist && !servers[1].whitelist);
        assert!(parse(&json!({"error": "down"})).is_err());
    }

    #[test]
    fn only_a_server_id_is_ever_opened() {
        assert!(valid_id(ID));
        for bad in [
            "",
            "cta:",
            "127.0.0.1:30120",
            "cta:C489A4BB8439D697FB90A48F0C5F634E",
            "cta:c489a4bb8439d697fb90a48f0c5f634e --hub",
        ] {
            assert!(!valid_id(bad), "{bad}");
            assert!(join(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_program_is_read_from_the_registered_command() {
        assert_eq!(
            program_of(r#""C:\Games\AmericasM.exe" --connect-uri "%1""#),
            Some(r"C:\Games\AmericasM.exe")
        );
        assert_eq!(program_of("AmericasM.exe %1"), None);
    }
}
