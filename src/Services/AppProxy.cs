using System;
using System.Collections.Generic;
using System.Net;
using System.Net.Http;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// One proxy for everything the launcher fetches: the board, port lists, updates and the files an
/// install downloads. It also goes into the environment, so git, cargo and curl run through it when
/// an install shells out. With no proxy chosen the system's own is left exactly as it was.
/// </summary>
public sealed class AppProxy : IWebProxy
{
    public static AppProxy Instance { get; } = new();

    private static readonly string[] Variables =
    {
        "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"
    };
    private static readonly Dictionary<string, string?> Original = new();
    private static IWebProxy? _system;
    private static bool _captured;

    private Uri? _address;
    private ICredentials? _credentials;

    /// <summary>Point HttpClient's default at this object once, before any client is made.</summary>
    public static void Install()
    {
        if (ReferenceEquals(HttpClient.DefaultProxy, Instance)) return;
        _system = HttpClient.DefaultProxy;
        HttpClient.DefaultProxy = Instance;
    }

    /// <summary>Take the settings as they are now; safe to call again for a live change.</summary>
    public static void Apply(Settings s)
    {
        var normalized = s.ProxyEnabled ? Normalize(s.ProxyUrl) : null;
        Instance._address = normalized?.Address;
        Instance._credentials = normalized?.Credentials;

        if (!_captured)
        {
            foreach (var name in Variables) Original[name] = Environment.GetEnvironmentVariable(name);
            _captured = true;
        }
        foreach (var name in Variables)
        {
            Environment.SetEnvironmentVariable(name,
                normalized is null ? Original[name] : normalized.Value.Text);
        }
    }

    /// <summary>True for an http:// or https:// proxy, with or without the scheme.</summary>
    public static bool IsValid(string? raw) => Normalize(raw) is not null;

    private static (Uri Address, ICredentials? Credentials, string Text)? Normalize(string? raw)
    {
        var text = (raw ?? "").Trim();
        if (text.Length == 0) return null;
        if (!text.Contains("://")) text = "http://" + text;
        if (!Uri.TryCreate(text, UriKind.Absolute, out var uri)) return null;
        if (uri.Scheme != Uri.UriSchemeHttp && uri.Scheme != Uri.UriSchemeHttps) return null;
        if (string.IsNullOrWhiteSpace(uri.Host)) return null;

        ICredentials? credentials = null;
        if (!string.IsNullOrEmpty(uri.UserInfo))
        {
            var parts = uri.UserInfo.Split(':', 2);
            credentials = new NetworkCredential(
                Uri.UnescapeDataString(parts[0]),
                parts.Length > 1 ? Uri.UnescapeDataString(parts[1]) : "");
        }
        // The address never carries the login: the handler sends the credentials itself.
        var address = new UriBuilder(uri.Scheme, uri.Host, uri.Port).Uri;
        return (address, credentials, text);
    }

    public Uri GetProxy(Uri destination) =>
        _address ?? _system?.GetProxy(destination) ?? destination;

    public bool IsBypassed(Uri host) => _address is null && (_system?.IsBypassed(host) ?? true);

    public ICredentials? Credentials
    {
        get => _address is not null ? _credentials : _system?.Credentials;
        set => _credentials = value;
    }
}
