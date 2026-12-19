using System.Collections.Generic;

namespace ViceLauncher.Model;

public enum FlagKind
{
    Switch,
    Value,
    Env
}

public sealed class FlagOption
{
    public string Key { get; set; } = "";
    public string Label { get; set; } = "";
    public string Desc { get; set; } = "";
    public FlagKind Kind { get; set; }
    public string? Default { get; set; }
    public bool IsChecked { get; set; }
    public string? Value { get; set; }

    /// <summary>For an environment switch that is on by default: the value to send when unchecked.</summary>
    public string? OffValue { get; set; }

    public string Section { get; set; } = "Options";
}

public sealed class RecipeFile
{
    public string Path { get; set; } = "";
    public string Text { get; set; } = "";
}

/// <summary>A page the port needs a file from, opened in the browser.</summary>
public sealed class RecipeLink
{
    public string Label { get; set; } = "";
    public string Url { get; set; } = "";
}

/// <summary>A caution shown above the port's actions, with the page that has the fixes.</summary>
public sealed class RecipeNotice
{
    public string Title { get; set; } = "";
    public string Text { get; set; } = "";
    public string Url { get; set; } = "";
    public string Link { get; set; } = "";
}

public sealed class SourceSpec
{
    public string Type { get; set; } = "git";
    public string Asset { get; set; } = "*";
    public string Dest { get; set; } = "app";

    /// <summary>For type "release": a glob for the release tag, when the build ships on its own
    /// channel (e.g. *-linux). Empty means the repository's latest stable release.</summary>
    public string Tag { get; set; } = "";

    /// <summary>For type "url": the file to download, e.g. a build the launcher hosts itself.</summary>
    public string Url { get; set; } = "";

    /// <summary>For type "url": the file's SHA-256, lower-case hex. A download that does not match is deleted.</summary>
    public string Sha256 { get; set; } = "";
}

/// <summary>A file the port needs at build time but does not ship (its asset policy forbids it).</summary>
public sealed class PrepFile
{
    /// <summary>Where it goes, relative to the port's app folder.</summary>
    public string Path { get; set; } = "";
    public string Url { get; set; } = "";
    /// <summary>Expected SHA-256, lower-case hex. A download that does not match is deleted.</summary>
    public string Sha256 { get; set; } = "";

    /// <summary>
    /// The port's own docs say this file is Windows-only (VODKA's Agility runtime), so a Linux
    /// install skips it: Proton uses vkd3d-proton instead.
    /// </summary>
    public bool WindowsOnly { get; set; }
}

public sealed class PrepSpec
{
    public string Type { get; set; } = "none";
    public string Args { get; set; } = "";
    public System.Collections.Generic.List<PrepFile> Files { get; set; } = new();

    /// <summary>The build needs the DirectX Shader Compiler (dxc.exe), fetched before cargo runs.</summary>
    public bool Dxc { get; set; }
}

/// <summary>Optional "warm the shader cache" command, run before the first play.</summary>
public sealed class ShaderPrepSpec
{
    public string Exe { get; set; } = "";
    public string Args { get; set; } = "";
    public string Env { get; set; } = "";
    public string Label { get; set; } = "Prepare shaders";

    public bool IsConfigured => !string.IsNullOrWhiteSpace(Exe);
}

/// <summary>A named set of environment variables and extra arguments.</summary>
public sealed class LaunchPreset
{
    public string Name { get; set; } = "";
    public Dictionary<string, string> Env { get; set; } = new();
    public string Args { get; set; } = "";
}

public sealed class RunSpec
{
    public string Exe { get; set; } = "";
    public string Args { get; set; } = "";
    public string WorkingDir { get; set; } = "";

    /// <summary>Answer sent to a first-run prompt on stdin. Empty closes stdin, which most tools read as "no".</summary>
    public string Stdin { get; set; } = "";
}

public sealed class Recipe
{
    public string Id { get; set; } = "";
    public string Repo { get; set; } = "";

    /// <summary>Where the project lives when it is not on GitHub (a mirror, for a taken-down repo).</summary>
    public string Homepage { get; set; } = "";

    /// <summary>The URL git clones, when the repository is a mirror and not the GitHub pair in Repo.</summary>
    public string Clone { get; set; } = "";

    /// <summary>
    /// The name Build Watch uses for the build this recipe installs, when the recipe has no
    /// repository of its own (Whiplash, hosted here). One name can carry more than one recipe.
    /// </summary>
    public string BuildWatch { get; set; } = "";
    /// <summary>The name to show in the launcher, when the tracker's name is not the display name.</summary>
    public string Display { get; set; } = "";
    /// <summary>Old Build Watch names for this same build, kept out of the list after a rename.</summary>
    public List<string> BuildWatchAlias { get; set; } = new();
    public string Branch { get; set; } = "main";
    public string Readme { get; set; } = "README.md";
    public SourceSpec Source { get; set; } = new();
    public PrepSpec Prep { get; set; } = new();
    public RunSpec Run { get; set; } = new();
    public List<FlagOption> Flags { get; set; } = new();
    public List<string> Writable { get; set; } = new();

    /// <summary>Small files a project's own setup expects, written into its folder before the build.
    /// {game}, {gameExe} and {port} are filled in.</summary>
    public List<RecipeFile> Files { get; set; } = new();

    /// <summary>Commands a project's own setup script needs, installed with the distribution's package.</summary>
    public List<string> SetupTools { get; set; } = new();

    /// <summary>pkg-config modules a project's setup script checks, installed with the distribution's
    /// development package when one is missing.</summary>
    public List<string> SetupPkgConfig { get; set; } = new();
    public string Notes { get; set; } = "";

    /// <summary>Optional shader warm-up command for this port.</summary>
    public ShaderPrepSpec ShaderPrep { get; set; } = new();

    /// <summary>Where the port keeps its saves, relative to the port folder. Empty means game\Saves.</summary>
    public string Saves { get; set; } = "";

    /// <summary>Where the Linux package keeps its saves, when that is not the Windows path.
    /// The Linux front end uses this instead of Saves.</summary>
    public string SavesLinux { get; set; } = "";

    /// <summary>Presets shipped with the recipe, beyond the user's own.</summary>
    public List<LaunchPreset> Presets { get; set; } = new();

    /// <summary>Pages to open for files the port asks for but does not ship.</summary>
    public List<RecipeLink> Links { get; set; } = new();

    /// <summary>A known-issue caution shown above the actions, with a link to the fixes.</summary>
    public RecipeNotice Notice { get; set; } = new();

    /// <summary>Show the NATIVE LINUX badge even though the port installs on Windows too.</summary>
    public bool LinuxBadge { get; set; }

    /// <summary>The fit this port gets on Linux when LinuxBadge is set; 0 uses 96.</summary>
    public int LinuxFit { get; set; }

    /// <summary>GB of video memory the build is tuned for; 0 when it does not say. A build tuned
    /// for a small card scores higher on one, because that tuning is why it stays inside it.</summary>
    public int Vram { get; set; }

    /// <summary>
    /// A port normally lives on GitHub as "owner/name". A full URL is used as it is, which is how a
    /// port that only survives on a mirror (Forgejo, GitLab, a private server) can be installed.
    /// </summary>
    private bool HasScheme => Repo.Contains("://", System.StringComparison.Ordinal);

    private bool IsRadicle => (Repo ?? "").Trim().StartsWith("rad:", System.StringComparison.OrdinalIgnoreCase);

    /// <summary>A host path written without its scheme, such as git.gtahub.st/owner/name.</summary>
    private bool IsForgePath
    {
        get
        {
            if (HasScheme || IsRadicle) return false;
            var parts = Repo.Trim().TrimEnd('/').Split('/', System.StringSplitOptions.RemoveEmptyEntries);
            return parts.Length >= 3 && parts[0].Contains('.');
        }
    }

    public bool IsUrl => HasScheme || IsForgePath || IsRadicle;

    /// <summary>rad:&lt;id&gt;[@&lt;host&gt;]: the repository id and the Radicle seed that serves it.</summary>
    private static (string Id, string Host) RadicleParts(string text)
    {
        var raw = (text ?? "").Trim();
        if (raw.StartsWith("rad:", System.StringComparison.OrdinalIgnoreCase)) raw = raw[4..];
        var at = raw.IndexOf('@');
        var id = (at >= 0 ? raw[..at] : raw).Trim();
        var host = (at >= 0 ? raw[(at + 1)..] : "").Trim();
        return (id, host.Length > 0 ? host : "iris.radicle.network");
    }

    private string RepoBaseUrl
    {
        get
        {
            var repo = (Repo ?? "").Trim().TrimEnd('/');
            if (repo.Length == 0) return "";
            if (IsRadicle)
            {
                var (id, host) = RadicleParts(repo);
                return id.Length == 0 ? "" : $"https://radicle.network/nodes/{host}/{System.Uri.EscapeDataString("rad:" + id)}";
            }
            if (!HasScheme) repo = (IsForgePath ? "https://" : "https://github.com/") + repo;
            return repo.EndsWith(".git", System.StringComparison.OrdinalIgnoreCase) ? repo[..^4] : repo;
        }
    }

    /// <summary>
    /// The environment variable a port reads to choose its own adapter, when it has one. The launcher
    /// fills it with the card chosen in Settings, so the fit score and the running game agree.
    /// </summary>
    public string GpuEnv { get; set; } = "";

    public string CloneUrl
    {
        get
        {
            if (!string.IsNullOrWhiteSpace(Clone))
                return Clone.TrimEnd('/') + (Clone.EndsWith(".git", System.StringComparison.OrdinalIgnoreCase) ? "" : ".git");
            var repo = (Repo ?? "").Trim().TrimEnd('/');
            if (repo.Length == 0) return "";
            if (IsRadicle)
            {
                var (id, host) = RadicleParts(repo);
                return id.Length == 0 ? "" : $"https://{host}/rad:{id}.git";
            }
            if (!HasScheme) repo = (IsForgePath ? "https://" : "https://github.com/") + repo;
            return repo.EndsWith(".git", System.StringComparison.OrdinalIgnoreCase) ? repo : repo + ".git";
        }
    }

    /// <summary>The page a user opens in a browser: the repository itself on any host.</summary>
    public string WebUrl => !string.IsNullOrWhiteSpace(Homepage) ? Homepage : RepoBaseUrl;

    /// <summary>The README as plain text, read for the options a build documents.</summary>
    public string ReadmeUrl
    {
        get
        {
            var repo = (Repo ?? "").Trim().TrimEnd('/');
            if (repo.Length == 0 || IsRadicle) return "";
            if (HasScheme)
            {
                var gh = repo.IndexOf("github.com/", System.StringComparison.OrdinalIgnoreCase);
                if (gh >= 0)
                    return $"https://raw.githubusercontent.com/{repo[(gh + "github.com/".Length)..]}/{Branch}/{Readme}";
                return $"{RepoBaseUrl}/raw/branch/{Branch}/{Readme}";
            }
            if (IsForgePath) return $"{RepoBaseUrl}/raw/branch/{Branch}/{Readme}";
            return $"https://raw.githubusercontent.com/{repo}/{Branch}/{Readme}";
        }
    }
}
