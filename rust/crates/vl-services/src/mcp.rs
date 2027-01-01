//! A loopback-only MCP server (Streamable HTTP, JSON answers), the counterpart of the C# client's
//! `McpServer`. The tools themselves are a closure, so the protocol runs without a window.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use vl_core::settings::Settings;

pub const DEFAULT_PORT: u16 = 8765;

const MAX_HEADERS: usize = 128 * 1024;
const MAX_BODY: usize = 4_000_000;
const MAX_CLIENTS: usize = 16;
const VERSIONS: [&str; 5] = [
    "2024-11-05",
    "2025-03-26",
    "2025-06-18",
    "2025-11-25",
    "2026-07-28",
];
const FALLBACK_VERSION: &str = "2025-06-18";
const INSTRUCTIONS: &str = "ViceLauncher is a GTA VI port launcher on this PC. Use get_app_state, \
list_ports and get_port to see what is installed and how it is doing. Use verify_port and \
read_logs / read_console to diagnose a problem, fix_port to repair or reinstall a port, \
install_port to install or update one, launch_port / stop_port to control a running game, \
get_console_stats for live performance, refresh_ports to refresh the list and get_settings / \
set_setting for launcher preferences. Explain what you are doing before changing anything; \
destructive actions need the user's consent.";

type CallTool = dyn Fn(&str, &Value) -> Result<String, String> + Send + Sync;

/// The port from Settings, or the default when it is not a usable one.
pub fn configured_port(settings: &Settings) -> u16 {
    u16::try_from(settings.integer("mcpPort", i64::from(DEFAULT_PORT)))
        .ok()
        .filter(|port| *port >= 1024)
        .unwrap_or(DEFAULT_PORT)
}

pub fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// Text that tells an assistant how to connect and what to do first.
pub fn prompt(port: u16) -> String {
    let url = url(port);
    format!(
        "ViceLauncher is running a local MCP server at {url}.\n\n\
In OpenCode, add to opencode.json:\n\
{{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"mcp\": {{\n    \"vicelauncher\": {{ \"type\": \"remote\", \"url\": \"{url}\", \"enabled\": true }}\n  }}\n}}\n\n\
In Claude Code, run:\n  claude mcp add --transport http vicelauncher {url}\n\
or add to .mcp.json:\n\
{{\n  \"mcpServers\": {{ \"vicelauncher\": {{ \"type\": \"http\", \"url\": \"{url}\" }} }}\n}}\n\n\
Then ask:\nYou have the ViceLauncher MCP tools for this PC. Start with get_app_state, list_ports and \
get_port. Use verify_port and read_logs / read_console to diagnose ports, fix_port to repair or \
update one, launch_port / stop_port to control a game, get_console_stats for live performance, \
refresh_ports to refresh the list, and get_settings / set_setting for preferences. Tell me what \
you are going to do before changing anything.\n"
    )
}

/// A running server; dropping it stops listening.
pub struct McpServer {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl McpServer {
    pub fn start(
        port: u16,
        call: impl Fn(&str, &Value) -> Result<String, String> + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|error| format!("Port {port} cannot be used: {error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let call: Arc<CallTool> = Arc::new(call);
        let thread = std::thread::Builder::new()
            .name("mcp".to_owned())
            .spawn(move || accept_loop(&listener, &stopped, &call))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            port,
            stop,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The listener waits in accept(); one connection wakes it so it can close.
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let woken = TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok();
        if let Some(thread) = self.thread.take()
            && woken
        {
            let _ = thread.join();
        }
    }
}

fn accept_loop(listener: &TcpListener, stop: &AtomicBool, call: &Arc<CallTool>) {
    let clients = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
            clients.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (call, count) = (call.clone(), clients.clone());
        std::thread::spawn(move || {
            let _ = handle_client(stream, call.as_ref());
            count.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn read_request(stream: &mut impl Read) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 8192];
    let head_end = loop {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        // The blank line can straddle two reads.
        let from = data.len().saturating_sub(3);
        data.extend_from_slice(&buffer[..read]);
        if let Some(at) = data[from..].windows(4).position(|part| part == b"\r\n\r\n") {
            break from + at;
        }
        if data.len() > MAX_HEADERS {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_ascii_uppercase();
    let target = first.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let mut request = Request {
        method,
        target,
        headers,
        body: data[head_end + 4..].to_vec(),
    };
    let length = match request.header("Content-Length") {
        Some(text) => text.parse::<usize>().ok()?,
        None => 0,
    };
    if length > MAX_BODY {
        return None;
    }
    while request.body.len() < length {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        request.body.extend_from_slice(&buffer[..read]);
    }
    request.body.truncate(length);
    Some(request)
}

/// A web page can reach a loopback port through its own domain name; only local names may ask.
fn is_local_host(value: &str) -> bool {
    let host = value.trim().to_ascii_lowercase();
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else if host.matches(':').count() == 1 {
        host.split(':').next().unwrap_or_default()
    } else {
        host.as_str()
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

fn is_local_origin(value: &str) -> bool {
    value
        .split_once("://")
        .is_some_and(|(_, rest)| is_local_host(rest.split('/').next().unwrap_or_default()))
}

fn handle_client(mut stream: TcpStream, call: &CallTool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let Some(request) = read_request(&mut stream) else {
        return Ok(());
    };
    let (status, body) = respond(&request, call);
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Method Not Allowed",
    };
    let body = body.map(|body| body.to_string()).unwrap_or_default();
    let kind = if body.is_empty() {
        ""
    } else {
        "Content-Type: application/json; charset=utf-8\r\n"
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nConnection: close\r\nContent-Length: {}\r\n{kind}\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn respond(request: &Request, call: &CallTool) -> (u16, Option<Value>) {
    if !is_local_host(request.header("Host").unwrap_or_default()) {
        return (403, Some(json!({"error": "loopback Host required"})));
    }
    if request
        .header("Origin")
        .is_some_and(|origin| !origin.is_empty() && !is_local_origin(origin))
    {
        return (403, Some(json!({"error": "loopback Origin required"})));
    }
    let path = request.target.split('?').next().unwrap_or_default();
    if path.trim_end_matches('/') != "/mcp" {
        return (404, Some(json!({"error": "not found"})));
    }
    match request.method.as_str() {
        "POST" => {}
        "OPTIONS" | "DELETE" => return (204, None),
        _ => {
            return (
                405,
                Some(json!({"error": "Use POST /mcp for MCP Streamable HTTP."})),
            );
        }
    }
    let Ok(message) = serde_json::from_slice::<Value>(&request.body) else {
        return (400, Some(rpc_error(&Value::Null, -32700, "Parse error")));
    };
    if !message.is_object() {
        return (
            400,
            Some(rpc_error(&Value::Null, -32600, "Invalid Request")),
        );
    }
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    if id.is_null() {
        // A notification has no answer.
        return (202, None);
    }
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let answer = match dispatch(method, message.get("params").unwrap_or(&Value::Null), call) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, text)) => rpc_error(&id, code, &text),
    };
    (200, Some(answer))
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn dispatch(method: &str, params: &Value, call: &CallTool) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let version = if VERSIONS.contains(&asked) {
                asked
            } else {
                FALLBACK_VERSION
            };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "ViceLauncher", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions()})),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if name.is_empty() {
                return Err((-32602, "Missing tool name".to_owned()));
            }
            let arguments = params.get("arguments").unwrap_or(&Value::Null);
            let (text, failed) = match call(name, arguments) {
                Ok(text) => (text, false),
                Err(error) => (format!("Error: {error}"), true),
            };
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
        }
        other => Err((-32601, format!("Method not found: {other}"))),
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({"type": "object", "properties": properties});
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    json!({"name": name, "description": description, "inputSchema": schema})
}

fn tool_definitions() -> Vec<Value> {
    let port = json!({"type": "string", "description": "Port id from list_ports."});
    let lines =
        json!({"type": "integer", "description": "Number of lines to return.", "default": 120});
    let contains = json!({"type": "string", "description": "Only lines containing this text (case-insensitive)."});
    vec![
        tool(
            "get_app_state",
            "Current launcher state: version, selected port, busy/running flags, paths and MCP URL.",
            json!({}),
            &[],
        ),
        tool(
            "list_ports",
            "List ports with install state, version, update availability and last error.",
            json!({"filter": {"type": "string", "description": "Which ports to return.", "enum": ["all", "installed", "available"], "default": "all"}}),
            &[],
        ),
        tool(
            "get_port",
            "Full state of one port: recipe, paths, executable, playtime, update status and last error.",
            json!({"port_id": port}),
            &["port_id"],
        ),
        tool(
            "select_port",
            "Select a port in the launcher so its detail card is on screen.",
            json!({"port_id": port}),
            &["port_id"],
        ),
        tool(
            "install_port",
            "Install, update or reinstall a port from its recipe. Runs in the launcher; returns at once.",
            json!({"port_id": port, "mode": {"type": "string", "description": "install, update or reinstall (all do a full install).", "enum": ["install", "update", "reinstall"], "default": "install"}}),
            &["port_id"],
        ),
        tool(
            "fix_port",
            "Repair a port: clear a failed state and reinstall its build/source, resetting dirty source.",
            json!({"port_id": port}),
            &["port_id"],
        ),
        tool(
            "verify_port",
            "Diagnose a port: state, files, game folder/exe, changed game files, disk space and tools.",
            json!({"port_id": port}),
            &["port_id"],
        ),
        tool(
            "launch_port",
            "Launch an installed port through the launcher (optionally with mods disabled).",
            json!({"port_id": port, "no_mods": {"type": "boolean", "description": "Launch with the port's mods parked.", "default": false}}),
            &["port_id"],
        ),
        tool(
            "stop_port",
            "Stop the port that is currently running.",
            json!({}),
            &[],
        ),
        tool(
            "cancel_task",
            "Cancel the current install or launch if one is in progress.",
            json!({}),
            &[],
        ),
        tool(
            "read_console",
            "Read the tail of the live console output from the running port.",
            json!({"lines": lines, "contains": contains}),
            &[],
        ),
        tool(
            "read_logs",
            "Read a launcher debug log or a port's log files.",
            json!({"port_id": {"type": "string", "description": "Port id (required for source=port)."}, "source": {"type": "string", "description": "debug (newest launcher log) or port (newest port log).", "enum": ["debug", "port"], "default": "debug"}, "lines": lines, "contains": contains}),
            &[],
        ),
        tool(
            "get_console_stats",
            "Live console statistics: FPS average/median/1% low, bands, CPU/GPU/RAM/VRAM and game memory.",
            json!({}),
            &[],
        ),
        tool(
            "refresh_ports",
            "Reload the port list from the trackers and optionally re-check installed ports for updates.",
            json!({"check_updates": {"type": "boolean", "description": "Also check installed ports for updates.", "default": true}}),
            &[],
        ),
        tool(
            "get_settings",
            "Read launcher settings and the MCP server address/status.",
            json!({}),
            &[],
        ),
        tool(
            "set_setting",
            "Change one launcher setting. Keys: show_console, auto_update_ports, check_on_start, check_interval_minutes, minimise_on_launch, session_reports, session_screenshots, proxy_enabled, proxy_url, github_token, cache_folder, output_folder, log_level, theme, mcp_enabled, mcp_port.",
            json!({"key": {"type": "string", "description": "Setting name."}, "value": {"type": "string", "description": "New value (booleans/numbers may be sent as text)."}}),
            &["key", "value"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> McpServer {
        McpServer::start(0, |name, arguments| match name {
            "echo" => Ok(arguments["text"].as_str().unwrap_or("").to_owned()),
            _ => Err(format!("Unknown tool: {name}")),
        })
        .unwrap()
    }

    fn send(server: &McpServer, head: &str, body: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        write!(
            stream,
            "{head}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    fn post(server: &McpServer, body: Value) -> Value {
        let text = send(
            server,
            "POST /mcp HTTP/1.1\r\nHost: localhost",
            &body.to_string(),
        );
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        serde_json::from_str(text.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[test]
    fn speaks_the_protocol() {
        let server = server();
        let hello = post(
            &server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}),
        );
        assert_eq!(hello["result"]["protocolVersion"], "2025-11-25");
        let list = post(
            &server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        );
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 16);
        let echo = post(
            &server,
            json!({"jsonrpc": "2.0", "id": "x", "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "hé"}}}),
        );
        assert_eq!(echo["id"], "x");
        assert_eq!(echo["result"]["content"][0]["text"], "hé");
        let unknown = post(
            &server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "nope"}}),
        );
        assert_eq!(unknown["result"]["isError"], true);
        let missing = post(
            &server,
            json!({"jsonrpc": "2.0", "id": 4, "method": "nope"}),
        );
        assert_eq!(missing["error"]["code"], -32601);
    }

    #[test]
    fn refuses_other_hosts_and_origins() {
        let server = server();
        for (head, status) in [
            ("POST /mcp HTTP/1.1\r\nHost: evil.test", "403"),
            (
                "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.test",
                "403",
            ),
            ("GET /mcp HTTP/1.1\r\nHost: 127.0.0.1", "405"),
            ("POST /other HTTP/1.1\r\nHost: [::1]:80", "404"),
            ("POST /mcp HTTP/1.1\r\nHost: localhost", "400"),
        ] {
            let text = send(&server, head, "nonsense");
            assert!(
                text.starts_with(&format!("HTTP/1.1 {status}")),
                "{head}: {text}"
            );
        }
        let note = send(
            &server,
            "POST /mcp HTTP/1.1\r\nHost: localhost",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert!(note.starts_with("HTTP/1.1 202"));
    }

    #[test]
    fn stops_listening_when_dropped() {
        let server = server();
        let port = server.port();
        drop(server);
        assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok());
    }
}
