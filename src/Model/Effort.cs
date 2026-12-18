using System;
using System.Linq;

namespace ViceLauncher.Model;

public sealed class GroundworkInfo
{
    public double Loader { get; set; }
    public double Shaders { get; set; }
    public double Graphics { get; set; }
    public double Proven { get; set; }
}

public sealed class Effort
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Repo { get; set; } = "";
    public string Approach { get; set; } = "";
    public string Target { get; set; } = "";
    public string Summary { get; set; } = "";
    public string[] Gpu { get; set; } = Array.Empty<string>();
    public string[] Highlights { get; set; } = Array.Empty<string>();
    public string[] Blockers { get; set; } = Array.Empty<string>();
    public string[] BasedOn { get; set; } = Array.Empty<string>();

    public double Fps { get; set; }
    public double Story { get; set; }
    public double Render { get; set; }
    public double Stability { get; set; }

    /// <summary>Listed by vi.hails.app rather than a real tracker, and not tested by this launcher.</summary>
    public bool FromHails { get; set; }

    /// <summary>Carried by buildwatch.online, whose numbers win over any other source.</summary>
    public bool FromBuildWatch { get; set; }

    /// <summary>Carried by PortWatch's tracker/Lab data files.</summary>
    public bool FromPortwatch { get; set; }

    /// <summary>Kept from the old Build Watch list by the migration choice.</summary>
    public bool Legacy { get; set; }

    /// <summary>Marks a port that is not carried by PortWatch as old Build Watch data.</summary>
    public void MarkBuildWatchOnly()
    {
        FromBuildWatch = true;
        Legacy = true;
        Percent = 0;
        ManualScore = null;
    }

    /// <summary>PortWatch Lab's measured Memory use: VRAM GB, RAM GB and memory track 0-1.</summary>
    public double VramGb { get; set; }
    public double RamGb { get; set; }
    public double MemoryScore { get; set; }

    /// <summary>The source has run this build itself, rather than estimating it.</summary>
    public bool Verified { get; set; }

    /// <summary>No longer supported: still shown when it is installed, so the warning is visible.</summary>
    public bool Retired { get; set; }

    /// <summary>"linux" when the build is native to Linux and cannot run on Windows.</summary>
    public string Platform { get; set; } = "";

    /// <summary>The fit floor on Linux for a native build; 0 uses the platform default.</summary>
    public int LinuxFit { get; set; }

    /// <summary>A port with its own Linux build beside its Windows one: shows the NATIVE LINUX badge
    /// and takes the Linux fit floor, but is still installed from here on Windows.</summary>
    public bool LinuxBadge { get; set; }

    /// <summary>The repository is gone (404, DMCA'd or blocked): the build is NUKED.</summary>
    public bool RepoGone { get; set; }

    /// <summary>
    /// A build its author has not published (the tracker calls it "kelvaroq (private)", or GitHub
    /// answers 451). There is nothing to download, so the card offers neither Install nor Launch.
    /// </summary>
    public bool Private { get; set; }

    /// <summary>True when a tracker name marks the build as private.</summary>
    public static bool LooksPrivate(string name) =>
        (name ?? "").Contains("(private)", StringComparison.OrdinalIgnoreCase);

    /// <summary>How many reviews the Vice Board carries for this port.</summary>
    public int BoardReviews { get; set; }

    /// <summary>The board's mean verdict for this port, out of five; 0 when it has none.</summary>
    public double BoardVerdict { get; set; }

    /// <summary>+1 when the port moved up since yesterday, -1 down, 0 unchanged or unknown.</summary>
    public int Trend { get; set; }

    public double Loads { get; set; }
    public double Boots { get; set; }
    public double Menu { get; set; }
    public double World { get; set; }
    public double Playable { get; set; }

    public GroundworkInfo? Groundwork { get; set; }
    public double? ManualScore { get; set; }
    public bool Nuked { get; set; }

    public int Stars { get; set; }
    public bool Missing { get; set; }
    public string ProofUrl { get; set; } = "";
    public int Rank { get; set; }

    /// <summary>Filled by TrackerClient: the tracker's own 0-100 score.</summary>
    public double Percent { get; set; }

    /// <summary>GB of video memory this build is tuned for, from its recipe; 0 when unknown.</summary>
    public int Vram { get; set; }

    /// <summary>Filled by the window once the machine is detected: 0-100 fit for this rig.</summary>
    public int Fit { get; set; }

    public string Meta
    {
        get
        {
            var gpu = Gpu.Length > 0 ? string.Join("/", Gpu) : "any GPU";
            var fps = Fps > 0 ? $"{Fps:0} fps" : "not running";
            var pct = Percent > 0 ? $"{Percent:0.#}%" : "—";
            return $"{gpu} · {fps} · {pct}";
        }
    }

    public string StatusLine
    {
        get
        {
            if (Fps <= 0) return "No playable build yet";
            var reach = Story >= 0.5 ? "plays into the story" : Story > 0 ? "reaches the opening" : "no story progress";
            return $"Runs at about {Fps:0} fps, {reach}";
        }
    }
}
