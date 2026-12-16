"""McpServer: a loopback MCP (Streamable HTTP) endpoint so Claude / OpenCode can control ViceLauncher."""

from __future__ import annotations

import json
import threading
import urllib.parse
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Optional

from .. import VERSION

SUPPORTED_VERSIONS = ("2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25", "2026-07-28")

INSTRUCTIONS = (
    "ViceLauncher is a GTA VI port launcher on this PC. Use get_app_state, list_ports and get_port "
    "to see what is installed and how it is doing. Use verify_port and read_logs / read_console "
    "to diagnose a problem, fix_port to repair or reinstall a port, install_port to install or "
    "update one, launch_port / stop_port to control a running game, get_console_stats for live "
    "performance, refresh_ports to refresh the list and get_settings / set_setting for launcher "
    "preferences. Explain what you are doing before changing anything; destructive actions need "
    "the user's consent."
)


def prompt(port: int = 8765) -> str:
    url = f"http://127.0.0.1{':' + str(port)}/mcp"
    return (
        "ViceLauncher is running a local MCP server at " + url + ".\n\n"
        "In OpenCode, add to opencode.json:\n"
        "{\n"
        '  "$schema": "https://opencode.ai/config.json",\n'
        '  "mcp": {\n'
        '    "vicelauncher": { "type": "remote", "url": "' + url + '", "enabled": true }\n'
        "  }\n"
        "}\n\n"
        "In Claude Code, run:\n"
        "  claude mcp add --transport http vicelauncher " + url + "\n"
        "or add to .mcp.json:\n"
        "{\n"
        '  "mcpServers": { "vicelauncher": { "type": "http", "url": "' + url + '" } }\n'
        "}\n\n"
        "Then ask:\n"
        "You have the ViceLauncher MCP tools for this PC. Start with get_app_state, list_ports and "
        "get_port. Use verify_port and read_logs / read_console to diagnose ports, fix_port to "
        "repair or update one, launch_port / stop_port to control a game, get_console_stats for "
        "live performance, refresh_ports to refresh the list, and get_settings / set_setting for "
        "preferences. Tell me what you are going to do before changing anything.\n"
    )


def _prop(kind: str, desc: str, **extra) -> dict:
    out = {"type": kind, "description": desc}
    out.update(extra)
    return out


def tool_definitions() -> list:
    return [
        {
            "name": "get_app_state",
            "description": "Current launcher state: version, selected port, busy/running flags, paths and MCP URL.",
            "inputSchema": {"type": "object", "properties": {}},
        },
        {
            "name": "list_ports",
            "description": "List ports with install state, version, update availability and last error.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "filter": _prop("string", "Which ports to return.",
                                    enum=["all", "installed", "available"], default="all")
                },
            },
        },
        {
            "name": "get_port",
            "description": "Full state of one port: recipe, paths, executable, playtime, update status and last error.",
            "inputSchema": {
                "type": "object",
                "properties": {"port_id": _prop("string", "Port id from list_ports.")},
                "required": ["port_id"],
            },
        },
        {
            "name": "select_port",
            "description": "Select a port in the launcher so its detail card is on screen.",
            "inputSchema": {
                "type": "object",
                "properties": {"port_id": _prop("string", "Port id from list_ports.")},
                "required": ["port_id"],
            },
        },
        {
            "name": "install_port",
            "description": "Install, update or reinstall a port from its recipe. Runs in the launcher; returns at once.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port_id": _prop("string", "Port id from list_ports."),
                    "mode": _prop("string", "install, update or reinstall (all do a full install).",
                                  enum=["install", "update", "reinstall"], default="install")
                },
                "required": ["port_id"],
            },
        },
        {
            "name": "fix_port",
            "description": "Repair a port: clear a failed state and reinstall its build/source, resetting dirty source.",
            "inputSchema": {
                "type": "object",
                "properties": {"port_id": _prop("string", "Port id from list_ports.")},
                "required": ["port_id"],
            },
        },
        {
            "name": "verify_port",
            "description": "Diagnose a port: state, files, game folder/exe, changed game files, disk space and tools.",
            "inputSchema": {
                "type": "object",
                "properties": {"port_id": _prop("string", "Port id from list_ports.")},
                "required": ["port_id"],
            },
        },
        {
            "name": "launch_port",
            "description": "Launch an installed port through the launcher (optionally with mods disabled).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port_id": _prop("string", "Port id from list_ports."),
                    "no_mods": _prop("boolean", "Launch with the port's mods parked.", default=False)
                },
                "required": ["port_id"],
            },
        },
        {
            "name": "stop_port",
            "description": "Stop the port that is currently running.",
            "inputSchema": {"type": "object", "properties": {}},
        },
        {
            "name": "cancel_task",
            "description": "Cancel the current install or launch if one is in progress.",
            "inputSchema": {"type": "object", "properties": {}},
        },
        {
            "name": "read_console",
            "description": "Read the tail of the live console output from the running port.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "lines": _prop("integer", "Number of lines to return.", default=120),
                    "contains": _prop("string", "Only lines containing this text (case-insensitive).")
                },
            },
        },
        {
            "name": "read_logs",
            "description": "Read a launcher debug log or a port's log files.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port_id": _prop("string", "Port id (required for source=port)."),
                    "source": _prop("string", "debug (newest launcher log) or port (newest port log).",
                                    enum=["debug", "port"], default="debug"),
                    "lines": _prop("integer", "Number of lines to return.", default=120),
                    "contains": _prop("string", "Only lines containing this text (case-insensitive).")
                },
            },
        },
        {
            "name": "get_console_stats",
            "description": "Live console statistics: FPS average/median/1% low, bands, CPU/GPU/RAM/VRAM and game memory.",
            "inputSchema": {"type": "object", "properties": {}},
        },
        {
            "name": "refresh_ports",
            "description": "Reload the port list from the trackers and optionally re-check installed ports for updates.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "check_updates": _prop("boolean", "Also check installed ports for updates.", default=True)
                },
            },
        },
        {
            "name": "get_settings",
            "description": "Read launcher settings and the MCP server address/status.",
            "inputSchema": {"type": "object", "properties": {}},
        },
        {
            "name": "set_setting",
            "description": ("Change one launcher setting. Keys: show_console, auto_update_ports, check_on_start, "
                            "check_interval_minutes, minimise_on_launch, session_reports, "
                            "proxy_enabled, proxy_url, cache_folder, output_folder, log_level, theme, "
                            "mcp_enabled, mcp_port."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": _prop("string", "Setting name."),
                    "value": _prop("string", "New value (booleans/numbers may be sent as text).")
                },
                "required": ["key", "value"],
            },
        },
    ]


class _RpcError(Exception):
    def __init__(self, code: int, message: str) -> None:
        super().__init__(message)
        self.code = code


class _Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True
    window = None
    session_id = ""
    instance = None


class _Handler(BaseHTTPRequestHandler):
    server_version = "ViceLauncherMCP/1.0"
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args) -> None:  # noqa: D401 - quiet server
        return

    def _send(self, status: int, payload: Optional[dict]) -> None:
        body = b"" if payload is None else json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Mcp-Session-Id", self.server.session_id)
        if payload is not None:
            self.send_header("Content-Type", "application/json; charset=utf-8")
        self.end_headers()
        if body:
            self.wfile.write(body)

    @staticmethod
    def _local_host(value: str) -> bool:
        host = (value or "").strip().lower()
        if host.startswith("["):
            host = host.split("]")[0].lstrip("[")
        else:
            host = host.rsplit(":", 1)[0] if host.count(":") == 1 else host
        return host in ("127.0.0.1", "localhost", "::1")

    def _allowed(self) -> bool:
        if not self._local_host(self.headers.get("Host", "")):
            return False
        origin = self.headers.get("Origin")
        if origin:
            parsed = urllib.parse.urlparse(origin)
            if parsed.hostname not in ("127.0.0.1", "localhost", "::1"):
                return False
        return True

    def do_OPTIONS(self) -> None:  # noqa: N802
        self._send(204, None)

    def do_GET(self) -> None:  # noqa: N802
        self._send(405, {"error": "Use POST /mcp for MCP Streamable HTTP."})

    def do_POST(self) -> None:  # noqa: N802
        path = urllib.parse.urlparse(self.path).path.rstrip("/") or "/"
        if path != "/mcp":
            self._send(404, {"error": "not found"})
            return
        if not self._allowed():
            self._send(403, {"error": "loopback Host/Origin required"})
            return
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            length = 0
        if length < 0 or length > 4_000_000:
            self._send(413, {"error": "request too large"})
            return
        raw = self.rfile.read(length) if length else b""
        try:
            message = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            self._send(400, {"jsonrpc": "2.0", "id": None,
                             "error": {"code": -32700, "message": "Parse error"}})
            return
        if not isinstance(message, dict):
            self._send(400, {"jsonrpc": "2.0", "id": None,
                             "error": {"code": -32600, "message": "Invalid Request"}})
            return
        has_id = "id" in message and message.get("id") is not None
        method = message.get("method") or ""
        params = message.get("params")
        if not isinstance(params, dict):
            params = {}
        if not has_id:
            # Notifications (notifications/initialized, ...) are accepted without a body.
            self._send(202, None)
            return
        msg_id = message.get("id")
        try:
            result = self._dispatch(method, params)
            self._send(200, {"jsonrpc": "2.0", "id": msg_id, "result": result})
        except _RpcError as ex:
            self._send(200, {"jsonrpc": "2.0", "id": msg_id,
                             "error": {"code": ex.code, "message": str(ex)}})
        except Exception as ex:  # noqa: BLE001 - protocol must always answer
            self._send(200, {"jsonrpc": "2.0", "id": msg_id,
                             "error": {"code": -32603, "message": "Internal error: " + str(ex)}})

    def _dispatch(self, method: str, params: dict) -> dict:
        if method == "initialize":
            requested = str(params.get("protocolVersion") or "")
            version = requested if requested in SUPPORTED_VERSIONS else "2025-06-18"
            return {
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": False}},
                "serverInfo": {"name": "ViceLauncher", "version": VERSION},
                "instructions": INSTRUCTIONS,
            }
        if method == "ping":
            return {}
        if method == "tools/list":
            return {"tools": tool_definitions()}
        if method == "tools/call":
            name = params.get("name")
            args = params.get("arguments")
            if not isinstance(args, dict):
                args = {}
            if not isinstance(name, str) or not name:
                raise _RpcError(-32602, "Missing tool name")
            try:
                text = self.server.window.mcp_call_tool(name, args)
                return {"content": [{"type": "text", "text": str(text)}], "isError": False}
            except Exception as ex:  # noqa: BLE001 - a tool error is a result, not a protocol error
                return {"content": [{"type": "text", "text": "Error: " + str(ex)}], "isError": True}
        raise _RpcError(-32601, "Method not found: " + method)


class McpServer:
    def __init__(self, window, port: int = 8765) -> None:
        self.window = window
        self.port = int(port or 8765)
        self.running = False
        self.last_error = ""
        self._httpd: Optional[_Server] = None
        self._thread: Optional[threading.Thread] = None
        self.session_id = uuid.uuid4().hex

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.port}/mcp"

    def start(self) -> bool:
        self.stop()
        try:
            httpd = _Server(("127.0.0.1", self.port), _Handler)
            httpd.window = self.window
            httpd.session_id = self.session_id
            httpd.instance = self
            self._httpd = httpd
            self._thread = threading.Thread(target=httpd.serve_forever, name="vicelauncher-mcp", daemon=True)
            self._thread.start()
            self.running = True
            self.last_error = ""
        except OSError as ex:
            self.running = False
            self.last_error = str(ex)
            self._httpd = None
        return self.running

    def stop(self) -> None:
        self.running = False
        httpd, self._httpd = self._httpd, None
        if httpd is not None:
            try:
                httpd.shutdown()
            except Exception:  # noqa: BLE001
                pass
            try:
                httpd.server_close()
            except Exception:  # noqa: BLE001
                pass
        self._thread = None
