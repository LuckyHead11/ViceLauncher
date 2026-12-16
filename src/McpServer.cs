using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace ViceLauncher.Services;

/// <summary>
/// A loopback-only MCP server (Streamable HTTP, JSON responses) so Claude Code / OpenCode can read
/// the launcher's state and call its tools. Off unless the setting is on. The tool implementation is
/// a delegate, so the protocol can be self-tested without a window.
/// </summary>
public sealed class McpServer : IDisposable
{
    private const string Instructions =
        "ViceLauncher is a GTA VI port launcher on this PC. Use get_app_state, list_ports and get_port " +
        "to see what is installed and how it is doing. Use verify_port and read_logs / read_console " +
        "to diagnose a problem, fix_port to repair or reinstall a port, install_port to install or " +
        "update one, launch_port / stop_port to control a running game, get_console_stats for live " +
        "performance, refresh_ports to refresh the list and get_settings / set_setting for launcher " +
        "preferences. Explain what you are doing before changing anything; destructive actions need " +
        "the user's consent.";

    private static readonly string[] SupportedVersions =
        { "2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25", "2026-07-28" };

    private readonly Func<string, JsonElement, string> _callTool;
    private readonly string _sessionId = Guid.NewGuid().ToString("N");
    private TcpListener? _listener;
    private CancellationTokenSource? _cts;
    private Thread? _thread;

    public int Port { get; set; } = 8765;
    public string Url => $"http://127.0.0.1:{Port}/mcp";
    public bool Running { get; private set; }
    public string LastError { get; private set; } = "";

    public McpServer(Func<string, JsonElement, string> callTool)
    {
        _callTool = callTool;
    }

    public static string Prompt(int port = 8765)
    {
        var url = $"http://127.0.0.1:{port}/mcp";
        return
            "ViceLauncher is running a local MCP server at " + url + ".\n\n" +
            "In OpenCode, add to opencode.json:\n" +
            "{\n" +
            "  \"$schema\": \"https://opencode.ai/config.json\",\n" +
            "  \"mcp\": {\n" +
            "    \"vicelauncher\": { \"type\": \"remote\", \"url\": \"" + url + "\", \"enabled\": true }\n" +
            "  }\n" +
            "}\n\n" +
            "In Claude Code, run:\n" +
            "  claude mcp add --transport http vicelauncher " + url + "\n" +
            "or add to .mcp.json:\n" +
            "{\n" +
            "  \"mcpServers\": { \"vicelauncher\": { \"type\": \"http\", \"url\": \"" + url + "\" } }\n" +
            "}\n\n" +
            "Then ask:\n" +
            "You have the ViceLauncher MCP tools for this PC. Start with get_app_state, list_ports and " +
            "get_port. Use verify_port and read_logs / read_console to diagnose ports, fix_port to " +
            "repair or update one, launch_port / stop_port to control a game, get_console_stats for " +
            "live performance, refresh_ports to refresh the list, and get_settings / set_setting for " +
            "preferences. Tell me what you are going to do before changing anything.\n";
    }

    public bool Start(int port)
    {
        Stop();
        Port = port is >= 1024 and <= 65535 ? port : 8765;
        try
        {
            var listener = new TcpListener(IPAddress.Loopback, Port);
            listener.Start();
            _listener = listener;
            _cts = new CancellationTokenSource();
            var token = _cts.Token;
            Running = true;
            LastError = "";
            _thread = new Thread(() => AcceptLoop(listener, token))
            {
                IsBackground = true,
                Name = "ViceLauncher MCP"
            };
            _thread.Start();
            return true;
        }
        catch (Exception ex)
        {
            LastError = ex.Message;
            Running = false;
            _listener = null;
            return false;
        }
    }

    public void Stop()
    {
        Running = false;
        var cts = _cts;
        _cts = null;
        try { cts?.Cancel(); } catch { }
        var listener = _listener;
        _listener = null;
        try { listener?.Stop(); } catch { }
        try { cts?.Dispose(); } catch { }
        _thread = null;
    }

    public void Dispose() => Stop();

    private void AcceptLoop(TcpListener listener, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            TcpClient client;
            try { client = listener.AcceptTcpClient(); }
            catch { break; }
            _ = Task.Run(() => HandleClient(client));
        }
    }

    private sealed record HttpRequest(string Method, string Target, Dictionary<string, string> Headers, byte[] Body);

    private static HttpRequest? ReadRequest(NetworkStream stream)
    {
        var data = new MemoryStream();
        var buffer = new byte[8192];
        var headerEnd = -1;
        while (headerEnd < 0)
        {
            var read = stream.Read(buffer, 0, buffer.Length);
            if (read <= 0) return null;
            data.Write(buffer, 0, read);
            var len = (int)data.Length;
            if (len > 131_072) return null;
            var arr = data.GetBuffer();
            for (var i = 0; i <= len - 4; i++)
            {
                if (arr[i] == 13 && arr[i + 1] == 10 && arr[i + 2] == 13 && arr[i + 3] == 10)
                {
                    headerEnd = i;
                    break;
                }
            }
        }
        var all = data.ToArray();
        var headerText = Encoding.ASCII.GetString(all, 0, headerEnd);
        var lines = headerText.Split(new[] { "\r\n" }, StringSplitOptions.None);
        var first = lines.Length > 0 ? lines[0].Split(' ') : Array.Empty<string>();
        if (first.Length < 2) return null;
        var headers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        for (var i = 1; i < lines.Length; i++)
        {
            var colon = lines[i].IndexOf(':');
            if (colon <= 0) continue;
            headers[lines[i][..colon].Trim()] = lines[i][(colon + 1)..].Trim();
        }
        var contentLength = 0;
        if (headers.TryGetValue("Content-Length", out var cl)) int.TryParse(cl, out contentLength);
        if (contentLength < 0 || contentLength > 4_000_000) return null;
        var bodyStart = headerEnd + 4;
        var have = all.Length - bodyStart;
        var body = new byte[contentLength];
        var copied = Math.Min(have, contentLength);
        if (copied > 0) Array.Copy(all, bodyStart, body, 0, copied);
        while (copied < contentLength)
        {
            var read = stream.Read(body, copied, contentLength - copied);
            if (read <= 0) return null;
            copied += read;
        }
        return new HttpRequest(first[0].ToUpperInvariant(), first[1], headers, body);
    }

    private void Send(NetworkStream stream, int status, string? json)
    {
        var body = json is null ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(json);
        var reason = status switch
        {
            200 => "OK", 202 => "Accepted", 204 => "No Content", 400 => "Bad Request",
            403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed",
            413 => "Payload Too Large", _ => "Status"
        };
        var head = new StringBuilder();
        head.Append("HTTP/1.1 ").Append(status).Append(' ').Append(reason).Append("\r\n");
        head.Append("Connection: close\r\n");
        head.Append("Content-Length: ").Append(body.Length).Append("\r\n");
        head.Append("Mcp-Session-Id: ").Append(_sessionId).Append("\r\n");
        if (json is not null) head.Append("Content-Type: application/json; charset=utf-8\r\n");
        head.Append("\r\n");
        var headBytes = Encoding.ASCII.GetBytes(head.ToString());
        stream.Write(headBytes, 0, headBytes.Length);
        if (body.Length > 0) stream.Write(body, 0, body.Length);
        stream.Flush();
    }

    private static bool IsLocalHostName(string? value)
    {
        var host = (value ?? "").Trim().ToLowerInvariant();
        if (host.StartsWith("["))
        {
            var end = host.IndexOf(']');
            if (end > 0) host = host[1..end];
        }
        else if (host.Count(c => c == ':') == 1)
        {
            host = host[..host.LastIndexOf(':')];
        }
        return host is "127.0.0.1" or "localhost" or "::1";
    }

    private void HandleClient(TcpClient client)
    {
        try
        {
            using var _ = client;
            client.ReceiveTimeout = 15000;
            client.SendTimeout = 15000;
            using var stream = client.GetStream();
            var request = ReadRequest(stream);
            if (request is null) return;
            if (!IsLocalHostName(request.Headers.TryGetValue("Host", out var host) ? host : ""))
            {
                Send(stream, 403, "{\"error\":\"loopback Host required\"}");
                return;
            }
            if (request.Headers.TryGetValue("Origin", out var origin) && !string.IsNullOrWhiteSpace(origin))
            {
                var okOrigin = Uri.TryCreate(origin, UriKind.Absolute, out var ou)
                               && (ou.Host is "127.0.0.1" or "localhost" or "::1");
                if (!okOrigin)
                {
                    Send(stream, 403, "{\"error\":\"loopback Origin required\"}");
                    return;
                }
            }
            var path = request.Target.Split('?')[0].TrimEnd('/');
            if (path.Length == 0) path = "/";
            if (path != "/mcp")
            {
                Send(stream, 404, "{\"error\":\"not found\"}");
                return;
            }
            if (request.Method == "GET")
            {
                Send(stream, 405, "{\"error\":\"Use POST /mcp for MCP Streamable HTTP.\"}");
                return;
            }
            if (request.Method == "OPTIONS" || request.Method == "DELETE")
            {
                Send(stream, 204, null);
                return;
            }
            if (request.Method != "POST")
            {
                Send(stream, 405, "{\"error\":\"method not allowed\"}");
                return;
            }

            JsonDocument doc;
            try { doc = JsonDocument.Parse(request.Body); }
            catch
            {
                Send(stream, 400, "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32700,\"message\":\"Parse error\"}}");
                return;
            }
            using (doc)
            {
                var root = doc.RootElement;
                if (root.ValueKind != JsonValueKind.Object)
                {
                    Send(stream, 400, "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request\"}}");
                    return;
                }
                var hasId = root.TryGetProperty("id", out var idEl) && idEl.ValueKind != JsonValueKind.Null;
                if (!hasId)
                {
                    Send(stream, 202, null);
                    return;
                }
                var method = root.TryGetProperty("method", out var mEl) && mEl.ValueKind == JsonValueKind.String
                    ? mEl.GetString() ?? "" : "";
                var hasParams = root.TryGetProperty("params", out var pEl) && pEl.ValueKind == JsonValueKind.Object;
                try
                {
                    var result = Dispatch(method, hasParams ? pEl : default);
                    var response = new Dictionary<string, object?>
                    {
                        ["jsonrpc"] = "2.0",
                        ["id"] = idEl,
                        ["result"] = result
                    };
                    Send(stream, 200, JsonSerializer.Serialize(response));
                }
                catch (RpcException ex)
                {
                    var response = new Dictionary<string, object?>
                    {
                        ["jsonrpc"] = "2.0",
                        ["id"] = idEl,
                        ["error"] = new Dictionary<string, object?> { ["code"] = ex.Code, ["message"] = ex.Message }
                    };
                    Send(stream, 200, JsonSerializer.Serialize(response));
                }
                catch (Exception ex)
                {
                    var response = new Dictionary<string, object?>
                    {
                        ["jsonrpc"] = "2.0",
                        ["id"] = idEl,
                        ["error"] = new Dictionary<string, object?>
                        {
                            ["code"] = -32603,
                            ["message"] = "Internal error: " + ex.Message
                        }
                    };
                    Send(stream, 200, JsonSerializer.Serialize(response));
                }
            }
        }
        catch
        {
            // A dropped client is not a reason to stop the server.
        }
    }

    private sealed class RpcException : Exception
    {
        public int Code { get; }
        public RpcException(int code, string message) : base(message) => Code = code;
    }

    private object Dispatch(string method, JsonElement p)
    {
        if (method == "initialize")
        {
            var requested = p.ValueKind == JsonValueKind.Object &&
                            p.TryGetProperty("protocolVersion", out var pv) &&
                            pv.ValueKind == JsonValueKind.String
                ? pv.GetString() ?? ""
                : "";
            var version = SupportedVersions.Contains(requested) ? requested : "2025-06-18";
            return new Dictionary<string, object?>
            {
                ["protocolVersion"] = version,
                ["capabilities"] = new Dictionary<string, object?>
                {
                    ["tools"] = new Dictionary<string, object?> { ["listChanged"] = false }
                },
                ["serverInfo"] = new Dictionary<string, object?>
                {
                    ["name"] = "ViceLauncher",
                    ["version"] = AppUpdater.Current.ToString(3)
                },
                ["instructions"] = Instructions
            };
        }
        if (method == "ping") return new Dictionary<string, object?>();
        if (method == "tools/list") return new Dictionary<string, object?> { ["tools"] = ToolDefinitions() };
        if (method == "tools/call")
        {
            var name = p.ValueKind == JsonValueKind.Object &&
                       p.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String
                ? n.GetString() ?? ""
                : "";
            if (name.Length == 0) throw new RpcException(-32602, "Missing tool name");
            var args = p.ValueKind == JsonValueKind.Object &&
                       p.TryGetProperty("arguments", out var a) && a.ValueKind == JsonValueKind.Object
                ? a
                : default;
            try
            {
                var text = _callTool(name, args);
                return new Dictionary<string, object?>
                {
                    ["content"] = new[] { new Dictionary<string, object?> { ["type"] = "text", ["text"] = text } },
                    ["isError"] = false
                };
            }
            catch (Exception ex)
            {
                return new Dictionary<string, object?>
                {
                    ["content"] = new[]
                    {
                        new Dictionary<string, object?> { ["type"] = "text", ["text"] = "Error: " + ex.Message }
                    },
                    ["isError"] = true
                };
            }
        }
        throw new RpcException(-32601, "Method not found: " + method);
    }

    private static Dictionary<string, object?> Prop(string type, string description,
                                                    string[]? values = null, object? defaultValue = null)
    {
        var prop = new Dictionary<string, object?> { ["type"] = type, ["description"] = description };
        if (values is not null) prop["enum"] = values;
        if (defaultValue is not null) prop["default"] = defaultValue;
        return prop;
    }

    private static Dictionary<string, object?> Tool(string name, string description,
                                                    Dictionary<string, object?> properties,
                                                    params string[] required)
    {
        var schema = new Dictionary<string, object?> { ["type"] = "object", ["properties"] = properties };
        if (required.Length > 0) schema["required"] = required;
        return new Dictionary<string, object?>
        {
            ["name"] = name,
            ["description"] = description,
            ["inputSchema"] = schema
        };
    }

    private static List<Dictionary<string, object?>> ToolDefinitions()
    {
        var none = new Dictionary<string, object?>();
        return new List<Dictionary<string, object?>>
        {
            Tool("get_app_state",
                "Current launcher state: version, selected port, busy/running flags, paths and MCP URL.",
                new Dictionary<string, object?>()),
            Tool("list_ports",
                "List ports with install state, version, update availability and last error.",
                new Dictionary<string, object?>
                {
                    ["filter"] = Prop("string", "Which ports to return.",
                        new[] { "all", "installed", "available" }, "all")
                }),
            Tool("get_port",
                "Full state of one port: recipe, paths, executable, playtime, update status and last error.",
                new Dictionary<string, object?> { ["port_id"] = Prop("string", "Port id from list_ports.") },
                "port_id"),
            Tool("select_port",
                "Select a port in the launcher so its detail card is on screen.",
                new Dictionary<string, object?> { ["port_id"] = Prop("string", "Port id from list_ports.") },
                "port_id"),
            Tool("install_port",
                "Install, update or reinstall a port from its recipe. Runs in the launcher; returns at once.",
                new Dictionary<string, object?>
                {
                    ["port_id"] = Prop("string", "Port id from list_ports."),
                    ["mode"] = Prop("string", "install, update or reinstall (all do a full install).",
                        new[] { "install", "update", "reinstall" }, "install")
                }, "port_id"),
            Tool("fix_port",
                "Repair a port: clear a failed state and reinstall its build/source, resetting dirty source.",
                new Dictionary<string, object?> { ["port_id"] = Prop("string", "Port id from list_ports.") },
                "port_id"),
            Tool("verify_port",
                "Diagnose a port: state, files, game folder/exe, changed game files, disk space and tools.",
                new Dictionary<string, object?> { ["port_id"] = Prop("string", "Port id from list_ports.") },
                "port_id"),
            Tool("launch_port",
                "Launch an installed port through the launcher (optionally with mods disabled).",
                new Dictionary<string, object?>
                {
                    ["port_id"] = Prop("string", "Port id from list_ports."),
                    ["no_mods"] = Prop("boolean", "Launch with the port's mods parked.", null, false)
                }, "port_id"),
            Tool("stop_port", "Stop the port that is currently running.", none),
            Tool("cancel_task", "Cancel the current install or launch if one is in progress.",
                new Dictionary<string, object?>()),
            Tool("read_console", "Read the tail of the live console output from the running port.",
                new Dictionary<string, object?>
                {
                    ["lines"] = Prop("integer", "Number of lines to return.", null, 120),
                    ["contains"] = Prop("string", "Only lines containing this text (case-insensitive).")
                }),
            Tool("read_logs", "Read a launcher debug log or a port's log files.",
                new Dictionary<string, object?>
                {
                    ["port_id"] = Prop("string", "Port id (required for source=port)."),
                    ["source"] = Prop("string", "debug (newest launcher log) or port (newest port log).",
                        new[] { "debug", "port" }, "debug"),
                    ["lines"] = Prop("integer", "Number of lines to return.", null, 120),
                    ["contains"] = Prop("string", "Only lines containing this text (case-insensitive).")
                }),
            Tool("get_console_stats",
                "Live console statistics: FPS average/median/1% low, bands, CPU/GPU/RAM/VRAM and game memory.",
                new Dictionary<string, object?>()),
            Tool("refresh_ports",
                "Reload the port list from the trackers and optionally re-check installed ports for updates.",
                new Dictionary<string, object?>
                {
                    ["check_updates"] = Prop("boolean", "Also check installed ports for updates.", null, true)
                }),
            Tool("get_settings", "Read launcher settings and the MCP server address/status.",
                new Dictionary<string, object?>()),
            Tool("set_setting",
                "Change one launcher setting. Keys: show_console, auto_update_ports, check_on_start, " +
                "check_interval_minutes, minimise_on_launch, session_reports, proxy_enabled, proxy_url, " +
                "cache_folder, output_folder, log_level, theme, mcp_enabled, mcp_port.",
                new Dictionary<string, object?>
                {
                    ["key"] = Prop("string", "Setting name."),
                    ["value"] = Prop("string", "New value (booleans/numbers may be sent as text).")
                }, "key", "value")
        };
    }
}
