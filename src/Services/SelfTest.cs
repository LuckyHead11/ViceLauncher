using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Documents;
using ViceLauncher.Controls;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public static class SelfTest
{
    public static int Run()
    {
        var lines = new List<string>();
        var failures = 0;

        void Check(string name, bool ok, string detail = "")
        {
            lines.Add((ok ? "PASS  " : "FAIL  ") + name + (detail.Length > 0 ? "  :: " + detail : ""));
            if (!ok) failures++;
        }

        var extraThemes = new[]
        {
            ("nord", "Nord.xaml"), ("tokyo", "TokyoNight.xaml"), ("catppuccin", "Catppuccin.xaml"),
            ("gruvbox", "Gruvbox.xaml"), ("rosepine", "RosePine.xaml")
        };
        var extrasOk = App.ThemeOptions.Length == 8 && App.NormalizeTheme("custom:old") == "dark";
        foreach (var (pref, file) in extraThemes)
        {
            if (!App.ThemeOptions.Any(o => o.Pref == pref)) extrasOk = false;
            try
            {
                var dict = new ResourceDictionary
                {
                    Source = new Uri("pack://application:,,,/ViceLauncher;component/Theme/" + file, UriKind.Absolute)
                };
                foreach (var key in new[] { "WindowBrush", "PanelBrush", "AccentBrush", "ProgressBrush",
                                            "OutlineBrush", "FestiveBrush", "RailBrush" })
                    if (!dict.Contains(key)) extrasOk = false;
            }
            catch { extrasOk = false; }
        }
        Check("five extra built-in themes are selectable and load complete WPF palettes", extrasOk);

        Check("Christmas decorations follow the toggle and end on January 2",
            !FestiveOverlay.SeasonActive(new DateTime(2026, 11, 14)) &&
            FestiveOverlay.SeasonActive(new DateTime(2026, 11, 15)) &&
            FestiveOverlay.SeasonActive(new DateTime(2026, 12, 25)) &&
            FestiveOverlay.SeasonActive(new DateTime(2027, 1, 1)) &&
            !FestiveOverlay.SeasonActive(new DateTime(2027, 1, 2)) &&
            !FestiveOverlay.SeasonActive(new DateTime(2027, 7, 1)) &&
            !FestiveOverlay.IsActive(new Settings { ChristmasDecorations = false }));

        // tracker: repo-less, missing and watchlist efforts are dropped
        const string fixture =
            "{\"efforts\":[" +
            "{\"id\":\"a\",\"name\":\"A\",\"repo\":\"x/a\",\"tier\":\"tracked\",\"stats\":{\"stars\":1,\"missing\":false},\"gta\":{\"fps\":9}}," +
            "{\"id\":\"b\",\"name\":\"B\",\"repo\":\"\",\"tier\":\"tracked\",\"stats\":{\"stars\":1,\"missing\":false}}," +
            "{\"id\":\"c\",\"name\":\"C\",\"repo\":\"x/c\",\"tier\":\"tracked\",\"stats\":{\"stars\":1,\"missing\":true}}," +
            "{\"id\":\"d\",\"name\":\"D\",\"repo\":\"x/d\",\"tier\":\"watchlist\",\"stats\":{\"stars\":1,\"missing\":false}}" +
            "]}";
        var top = TrackerClient.Parse(fixture);
        Check("tracker keeps tracked and watchlist repos, drops empty ones", top.Count == 2, $"count={top.Count}");
        Check("tracker ranks from one", top.Count == 2 && top[0].Rank == 1);
        Check("tracker reads fps", top.Any(t => Math.Abs(t.Fps - 9) < 0.01));

        // Saves: a port that keeps them in %LOCALAPPDATA% resolves to the user profile, and the
        // folder the user chose wins over the recipe.
        var savesTest = new Settings { WorkspaceRoot = Path.Combine(Path.GetTempPath(), "vl-saves-test") };
        var darner = new Recipe { Saves = "%LOCALAPPDATA%\\darner\\data\\7952987A\\saves" };
        var expected = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "darner", "data", "7952987A", "saves");
        var resolved = PortTools.SaveDir(savesTest, "darner", darner);
        Check("a LOCALAPPDATA save folder resolves to the user profile",
            string.Equals(resolved, expected, StringComparison.OrdinalIgnoreCase), resolved);
        savesTest.SaveOverrides["darner"] = Path.Combine(Path.GetTempPath(), "chosen-saves");
        Check("a save folder the user chose wins over the recipe",
            PortTools.SaveDir(savesTest, "darner", darner) == savesTest.SaveOverrides["darner"]);

        // App-wide tasks: two tasks running together both stay listed with their own detail,
        // and deleting a tree reports a running file count.
        var actA = ActivityCenter.Shared.Start("selftest install", "Preparing");
        var actB = ActivityCenter.Shared.Start("selftest mod install", "Finding release");
        ActivityCenter.Shared.Update(actA, 25, "A quarter");
        ActivityCenter.Shared.Update(actB, null, "B working");
        var active = ActivityCenter.Shared.Snapshot(keepFinishedSeconds: 60);
        Check("activity center lists two concurrent tasks with their detail",
            active.Any(t => t.Id == actA.Id && t.State == ActivityState.Running && t.Percent == 25 && t.Detail == "A quarter")
            && active.Any(t => t.Id == actB.Id && t.State == ActivityState.Running && t.Percent is null && t.Detail == "B working"));
        ActivityCenter.Shared.Complete(actA, "A done");
        ActivityCenter.Shared.Fail(actB, "B failed");
        active = ActivityCenter.Shared.Snapshot(keepFinishedSeconds: 60);
        Check("activity center keeps done and failed tasks",
            active.Any(t => t.Id == actA.Id && t.State == ActivityState.Done && t.Percent == 100)
            && active.Any(t => t.Id == actB.Id && t.State == ActivityState.Failed && t.Detail == "B failed"));
        Check("one task shows its title and current step; multiple tasks count running",
            ActivityCenter.ShowOverall(1) && ActivityCenter.ShowOverall(2)
            && ActivityCenter.Summary(1, "Installing larp-more-better") == "INSTALLING LARP-MORE-BETTER"
            && ActivityCenter.Summary(1) == "1 TASK RUNNING"
            && ActivityCenter.Summary(3) == "3 TASKS RUNNING"
            && ActivityCenter.Progress(new ActivityItem(1, "t", "Unpacking files…", 42, ActivityState.Running,
                                                       DateTime.UtcNow, null)) == "Unpacking files… · 42%"
            && ActivityCenter.Progress(new ActivityItem(2, "t", "Reading mod list…", null, ActivityState.Running,
                                                        DateTime.UtcNow, null)) == "Reading mod list… · Working…");

        // Warning cards can be dismissed per port; an edited warning shows again.
        var noticeSettings = new Settings();
        PortStore.DismissNotice(noticeSettings, "selftest-port", "recipe", "Known issue", "Details");
        Check("a dismissed port warning stays hidden for the same words",
            PortStore.NoticeDismissed(noticeSettings, "selftest-port", "recipe", "Known issue", "Details")
            && !PortStore.NoticeDismissed(noticeSettings, "selftest-port", "recipe", "Known issue", "New details")
            && !PortStore.NoticeDismissed(noticeSettings, "other-port", "recipe", "Known issue", "Details"));

        // Download progress gets an estimated time left from the average speed so far.
        var eta = TransferEta.Seconds(50, 100, TimeSpan.FromSeconds(10));
        Check("download ETA uses the average speed so far",
            Math.Abs((eta ?? 0) - 10) < 0.01 && TransferEta.Seconds(0, 100, TimeSpan.FromSeconds(10)) is null
            && TransferEta.Seconds(100, 100, TimeSpan.FromSeconds(10)) is null
            && TransferEta.Seconds(50, 100, TimeSpan.FromSeconds(0.5)) is null,
            eta?.ToString() ?? "none");
        Check("download ETA reads in seconds, minutes and hours",
            TransferEta.Text(45) == "about 45s left" && TransferEta.Text(125) == "about 2m 05s left"
            && TransferEta.Text(3725) == "about 1h 02m left"
            && TransferEta.Suffix(50, 100, TimeSpan.FromSeconds(10)) == " · about 10s left");
        var delDir = Path.Combine(Path.GetTempPath(), "vl-delete-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(delDir, "sub"));
        for (var i = 0; i < 5; i++) File.WriteAllText(Path.Combine(delDir, "sub", $"f{i}.txt"), "x");
        var reports = new ProgressProbe<DeleteProgress>();
        FsUtil.DeleteTreeAsync(delDir, reports).GetAwaiter().GetResult();
        Check("delete with progress reports every file and removes the tree",
            !Directory.Exists(delDir) && reports.Reports.Any(p => p.Total == 5 && p.Done == 5),
            string.Join(",", reports.Reports.Select(p => p.Done + "/" + p.Total)));

        // Controller: the pad drives the same keys as the keyboard, without repeating a held button.
        var padA = GamePad.MapForTest(0, 0x1000, 0, 0);
        Check("a controller's A is Enter", padA.Count == 1 && padA[0] == System.Windows.Input.Key.Enter,
            string.Join(",", padA));
        var padBack = GamePad.MapForTest(0, 0x0020, 0, 0);
        Check("a controller's View button is Back",
            padBack.Count == 1 && padBack[0] == System.Windows.Input.Key.Escape, string.Join(",", padBack));
        var padDown = GamePad.MapForTest(0, 0x0002, 0, 0);
        Check("a controller's d-pad down is Down",
            padDown.Contains(System.Windows.Input.Key.Down), string.Join(",", padDown));
        var padStick = GamePad.MapForTest(0, 0, 0, 20000);
        Check("the left stick up is Up", padStick.Contains(System.Windows.Input.Key.Up),
            string.Join(",", padStick));
        var diagonal = GamePad.MapForTest(0, 0, 30000, 12000);
        Check("a diagonal stick moves on its dominant axis",
            diagonal.Count == 1 && diagonal[0] == System.Windows.Input.Key.Right, string.Join(",", diagonal));
        Check("a light push on the stick stays still", !GamePad.MapForTest(0, 0, 0, 8000).Any(),
            string.Join(",", GamePad.MapForTest(0, 0, 0, 8000)));
        Check("a third of the stick's travel moves it", GamePad.MapForTest(0, 0, 0, 11000).Any());
        var padHeld = GamePad.MapForTest(0x1000, 0x1000, 0, 0);
        Check("a held controller button is not repeated",
            !padHeld.Contains(System.Windows.Input.Key.Enter));

        // tracker: a payload with no stats block, a null one and an unsafe id must not empty the list
        const string noStats =
            "{\"efforts\":[" +
            "{\"id\":\"a\",\"name\":\"A\",\"repo\":\"x/a\",\"tier\":\"tracked\",\"gta\":{\"fps\":4}}," +
            "{\"id\":\"b\",\"name\":\"B\",\"repo\":\"x/b\",\"tier\":\"tracked\",\"stats\":null}," +
            "{\"id\":\"../evil\",\"name\":\"E\",\"repo\":\"x/e\",\"tier\":\"tracked\",\"stats\":{}}," +
            "{\"id\":\"c\",\"name\":\"C\",\"repo\":\"x/c\",\"tier\":\"tracked\",\"stats\":{\"missing\":false}}" +
            "]}";
        var tolerant = TrackerClient.Parse(noStats);
        Check("tracker survives a missing or null stats block", tolerant.Count == 3, $"count={tolerant.Count}");
        Check("tracker drops an id that is not a folder name", tolerant.All(t => t.Id != "../evil"));

        // The snapshot shipped for a network that cannot reach the tracker: if it ever stops being
        // copied into the build, a first start would show one port and nothing else.
        var fallback = Path.Combine(PathService.Assets, "tracker-fallback.json");
        var builtIn = File.Exists(fallback) ? TrackerClient.Parse(File.ReadAllText(fallback)) : new List<Effort>();
        Check("the app ships a fallback port list", builtIn.Count > 5, $"count={builtIn.Count} at {fallback}");

        // A port hosted somewhere other than GitHub (a mirror on Forgejo) is a full URL, not "owner/name".
        var mirror = new Recipe { Repo = "https://git.example.test/owner/port", Branch = "a-publier" };
        Check("a full URL is cloned as it is",
              mirror.CloneUrl == "https://git.example.test/owner/port.git", mirror.CloneUrl);
        Check("a full URL is linked as it is", mirror.WebUrl == "https://git.example.test/owner/port", mirror.WebUrl);
        Check("a mirror's README comes from its own host",
              mirror.ReadmeUrl == "https://git.example.test/owner/port/raw/branch/a-publier/README.md",
              mirror.ReadmeUrl);
        Check("a .git URL is not doubled",
              new Recipe { Repo = "https://git.example.test/owner/port.git" }.CloneUrl.EndsWith("/port.git"));
        var hosted = new Recipe { Repo = "owner/port", Branch = "main" };
        Check("owner/name still means GitHub",
              hosted.CloneUrl == "https://github.com/owner/port.git", hosted.CloneUrl);
        Check("and its README still comes from raw.githubusercontent",
              hosted.ReadmeUrl == "https://raw.githubusercontent.com/owner/port/main/README.md", hosted.ReadmeUrl);
        Check("Larpcity's display name matches the board",
              RecipeStore.TryLoad("cnf")?.Display == "Larpcity", RecipeStore.TryLoad("cnf")?.Display ?? "none");
        Check("GIMZZY's display name matches the board",
              RecipeStore.TryLoad("gimzzy")?.Display == "GIMZZY", RecipeStore.TryLoad("gimzzy")?.Display ?? "none");

        // A port's version picker lists pre-releases and never a draft.
        var portReleases = PortReleases.Parse(
            "[{\"tag_name\":\"v2\",\"name\":\"Two\",\"prerelease\":true,\"published_at\":\"2026-12-01T10:00:00Z\"}," +
            "{\"tag_name\":\"v1\",\"name\":\"One\",\"prerelease\":false}," +
            "{\"tag_name\":\"draft\",\"draft\":true}]");
        Check("a port's releases include pre-releases and skip drafts",
              portReleases.Count == 2 && portReleases[0].Tag == "v2" && portReleases[0].PreRelease
              && !portReleases[1].PreRelease,
              string.Join(",", portReleases.Select(r => r.Tag)));

        // Larpcity's Linux build ships on its own -linux pre-release tags: the update check must
        // compare with that channel, not the stable release /releases/latest returns.
        var channel = PortReleases.Parse(
            "[{\"tag_name\":\"v1.3.1-rc.3-test1\",\"assets\":[{\"name\":\"larp-v1.3.1-rc.3-test1-windows-nvidia-UPDATE.zip\"}]}," +
            "{\"tag_name\":\"v1.3.1-linux-rc.2\",\"assets\":[{\"name\":\"larp-v1.3.1-linux-rc.2-linux-FULL.zip\"}]}," +
            "{\"tag_name\":\"v1.3.1-rc.2\",\"assets\":[{\"name\":\"larp-v1.3.1-rc.2-windows-FULL.zip\"}]}," +
            "{\"tag_name\":\"v1.3.0\",\"assets\":[{\"name\":\"larp-v1.3.0-linux-linux-FULL.zip\"}]}]");
        var channelRecipe = new Recipe
        {
            Source = new SourceSpec { Type = "release", Tag = "*", Asset = "larp-*-linux-FULL.zip" }
        };
        var onChannel = UpdateChecker.ChannelRelease(channel, channelRecipe);
        Check("a channel update takes the newest release that carries its package",
              onChannel?.Tag == "v1.3.1-linux-rc.2", onChannel?.Tag ?? "none");

        // GIMZZY lives on the Gitea host; its API is different and its latest stable must win.
        Check("a Gitea repository is recognised",
              PortReleases.IsGitea("git.gtahub.st/gimzzy/GimzzyLarp")
              && !PortReleases.IsGitea("owner/name"), PortReleases.ApiUrl("git.gtahub.st/gimzzy/GimzzyLarp"));
        Check("its release API is the Gitea one",
              PortReleases.ApiUrl("git.gtahub.st/gimzzy/GimzzyLarp")
              == "https://git.gtahub.st/api/v1/repos/gimzzy/GimzzyLarp/releases?limit=50",
              PortReleases.ApiUrl("git.gtahub.st/gimzzy/GimzzyLarp"));
        Check("Larpcity's new host is used for its releases",
              PortReleases.IsGitea("https://git.larpcity.xyz/larpcity/larp")
              && PortReleases.ApiUrl("https://git.larpcity.xyz/larpcity/larp")
                 == "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases?limit=50",
              PortReleases.ApiUrl("https://git.larpcity.xyz/larpcity/larp"));
        Check("Larpcity, Vodka, Larp-AMD and VIctory xmem links moved to their new hosts",
              RecipeStore.TryLoad("cnf")?.Repo == "https://git.larpcity.xyz/larpcity/larp"
              && RunnerCatalog.Find("vodka")?.Recipe.Repo == "https://git.gtahub.st/github/skuza-oss--vodka"
              && RunnerCatalog.Find("cnf-amd")?.Recipe.Repo == "https://git.gtahub.st/github/iceboerg00--larp-amd"
              && RunnerCatalog.Find("victory-xmem")?.Recipe.Repo == "https://git.gtahub.st/github/lobomfz--VIctory-xmem",
              RecipeStore.TryLoad("cnf")?.Repo ?? "none");
        var xmem = RunnerCatalog.Find("victory-xmem");
        Check("VIctory xmem clones and reads its README from the Gitea mirror",
              xmem?.Repo == "https://git.gtahub.st/github/lobomfz--VIctory-xmem"
              && xmem?.Recipe.Homepage == "https://git.gtahub.st/github/lobomfz--VIctory-xmem"
              && xmem?.Recipe.CloneUrl == "https://git.gtahub.st/github/lobomfz--VIctory-xmem.git"
              && xmem?.Recipe.ReadmeUrl == "https://git.gtahub.st/github/lobomfz--VIctory-xmem/raw/branch/main/README.md",
              xmem?.Recipe.CloneUrl ?? "none");
        var gimzzyForge = RecipeStore.TryLoad("gimzzy");
        Check("a Gitea repo written without a scheme clones and reads its README there",
              gimzzyForge is not null && gimzzyForge.IsUrl
              && gimzzyForge.CloneUrl == "https://git.gtahub.st/gimzzy/GimzzyLarp.git"
              && gimzzyForge.ReadmeUrl == "https://git.gtahub.st/gimzzy/GimzzyLarp/raw/branch/main/README.md",
              gimzzyForge?.ReadmeUrl ?? "none");
        var bogdyRecipe = RecipeStore.TryLoad("victory-bogdy");
        Check("victory-bogdy points to its Gitea archive and releases",
              bogdyRecipe?.Repo == "https://git.gtahub.st/ByBogdy/victory-bogdy"
              && bogdyRecipe.Homepage == "https://git.gtahub.st/ByBogdy/victory-bogdy/releases"
              && bogdyRecipe.CloneUrl == "https://git.gtahub.st/ByBogdy/victory-bogdy.git"
              && bogdyRecipe.ReadmeUrl == "https://git.gtahub.st/ByBogdy/victory-bogdy/raw/branch/main/README.md"
              && bogdyRecipe.Source.Type == "url"
              && bogdyRecipe.Source.Url.EndsWith("victory-bogdy-v3.1.0-windows-x64-x86-64-v3.zip", StringComparison.Ordinal),
              bogdyRecipe?.Repo ?? "none");
        var rdnaRecipe = RecipeStore.TryLoad("vodka-rdna");
        Check("vodka-rdna points to its Gitea mirror and clones there",
              rdnaRecipe?.Repo == "https://git.gtahub.st/github/VGLALALA--vodka-rdna"
              && rdnaRecipe.Homepage == "https://git.gtahub.st/github/VGLALALA--vodka-rdna/releases"
              && rdnaRecipe.CloneUrl == "https://git.gtahub.st/github/VGLALALA--vodka-rdna.git"
              && rdnaRecipe.ReadmeUrl == "https://git.gtahub.st/github/VGLALALA--vodka-rdna/raw/branch/main/README.md"
              && rdnaRecipe.Source.Type == "git",
              rdnaRecipe?.Repo ?? "none");
        var plainGitHub = new Recipe { Repo = "owner/name" };
        Check("a plain GitHub pair still clones and reads its README from GitHub",
              !plainGitHub.IsUrl
              && plainGitHub.CloneUrl == "https://github.com/owner/name.git"
              && plainGitHub.ReadmeUrl == "https://raw.githubusercontent.com/owner/name/main/README.md",
              plainGitHub.ReadmeUrl);
        Check("star counts read owner/name from Gitea mirrors and host paths",
              StarCounts.ApiRepo("https://git.gtahub.st/github/lobomfz--VIctory-xmem") == "lobomfz/VIctory-xmem"
              && StarCounts.ApiRepo("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy/GimzzyLarp"
              && StarCounts.ApiRepo("https://github.com/owner/name.git") == "owner/name"
              && StarCounts.ApiRepo("owner/name") == "owner/name",
              StarCounts.ApiRepo("https://git.gtahub.st/github/lobomfz--VIctory-xmem"));
        Check("gone-repo checks ask a Gitea host path directly",
              RepoCheck.RepoUrl("git.gtahub.st/gimzzy/GimzzyLarp") == "https://git.gtahub.st/gimzzy/GimzzyLarp"
              && RepoCheck.RepoUrl("https://git.gtahub.st/github/skuza-oss--vodka") == "https://git.gtahub.st/github/skuza-oss--vodka"
              && RepoCheck.RepoUrl("owner/name") == "https://github.com/owner/name"
              && RepoCheck.RepoUrl("https://discord.gg/abc") is not null
              && RepoCheck.RepoUrl("") is null,
              RepoCheck.RepoUrl("git.gtahub.st/gimzzy/GimzzyLarp") ?? "none");
        Check("a moved repository still matches its old GitHub link",
              RecipeStore.IdForRepo("https://github.com/larpcity/larp") == "cnf"
              && RecipeStore.IdForRepo("https://github.com/skuza-oss/vodka") == "vodka"
              && RecipeStore.IdForRepo("https://github.com/iceboerg00/larp-amd") == "cnf-amd"
              && RecipeStore.IdForRepo("https://github.com/lobomfz/VIctory-xmem") == "victory-xmem"
              && HailsClient.RepoKey("https://git.gtahub.st/github/skuza-oss--vodka") == "skuza-oss/vodka"
              && HailsClient.RepoKey("https://git.gtahub.st/github/lobomfz--VIctory-xmem") == "lobomfz/victory-xmem",
              RecipeStore.IdForRepo("https://github.com/skuza-oss/vodka") ?? "none");
        Check("a Gitea host path resolves to its recipe as well",
              RecipeStore.IdForRepo("https://git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy"
              && RecipeStore.IdForRepo("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy",
              RecipeStore.IdForRepo("https://git.gtahub.st/gimzzy/GimzzyLarp") ?? "none");
        var gimzzyReleases = PortReleases.Parse(
            "[{\"tag_name\":\"v4.5.2\",\"assets\":[{\"name\":\"GimzzyLarpV4.5.2.zip\"}]}," +
            "{\"tag_name\":\"v4.5.1\",\"prerelease\":true,\"assets\":[{\"name\":\"GIMZZY-larp-V4.5.1.zip\"}]}]");
        var gimzzyRecipe = new Recipe
        {
            Source = new SourceSpec { Type = "release", Asset = "*.zip" }
        };
        var gimzzyPick = PortReleases.PickRelease(gimzzyReleases, gimzzyRecipe);
        Check("GIMZZY's newest stable release is the 4.5 package",
              gimzzyPick?.Tag == "v4.5.2" && gimzzyPick.Assets.Contains("GimzzyLarpV4.5.2.zip"),
              gimzzyPick?.Tag ?? "none");

        var mini = RunnerCatalog.Find("minixs");
        Check("MiniXS ships with no progress score until Build Watch ranks it",
              mini is not null && mini.Percent < 0 && mini.Fps > 0, mini?.Percent.ToString() ?? "none");
        var amer = RunnerCatalog.Find("amer");
        Check("AMER ships as a 6 GB-tuned runner with its release recipe",
              amer is not null && amer.Repo == "MorizBrasco/amer"
              && amer.Recipe.Source.Type == "release" && amer.Recipe.Source.Asset == "AMER-*-Win64.zip"
              && amer.Recipe.Vram == 6 && amer.Recipe.Run.Exe == "app\\run-vicelauncher.cmd"
              && (amer.Recipe.Saves ?? "").Replace('\\', '/').TrimEnd('/') == "app/data/7952987A/saves",
              (amer?.Repo ?? "none") + " " + (amer?.Recipe.Saves ?? ""));
        var amerRun = amer?.Recipe.Files.FirstOrDefault(f => f.Path == "run-vicelauncher.cmd")?.Text ?? "";
        Check("AMER's wrapper picks its standard/No-RT/Legacy cores and applies VRAM tiers",
              amerRun.Contains("bin\\larp.exe") && amerRun.Contains("bin\\legacy\\larp-legacy.exe")
              && amerRun.Contains("LARP_TIER_A_TUNE") && amerRun.Contains("LARP_KEPT_MIPS_MB")
              && amerRun.Contains("series-s") && amerRun.Contains("series-x") && amerRun.Contains("--execute"),
              amerRun.Length.ToString());
        Check("AMER ships a shader compile action",
              amer?.Recipe.ShaderPrep.IsConfigured == true && (amer.Recipe.ShaderPrep.Args ?? "").Contains("{game}"),
              amer?.Recipe.ShaderPrep.Args ?? "none");
        if (amer is not null)
        {
            var amerFit = RunnerCatalog.ToEffort(amer);
            amerFit.Percent = 0;
            amerFit.Vram = amer.Recipe.Vram;
            var six = new Rig { GpuVendor = "NVIDIA", GpuName = "test card", VramGb = 6 };
            var eight = new Rig { GpuVendor = "NVIDIA", GpuName = "test card", VramGb = 8 };
            var big = new Rig { GpuVendor = "NVIDIA", GpuName = "test card", VramGb = 12 };
            Check("AMER's 6 GB tuning raises fit on 6 GB and 8 GB cards",
                Score.Fit(amerFit, six) >= Score.Fit(amerFit, big) + 10
                && Score.Fit(amerFit, eight) >= Score.Fit(amerFit, big) + 10,
                $"{Score.Fit(amerFit, six)} {Score.Fit(amerFit, eight)} vs {Score.Fit(amerFit, big)}");
        }
        // PengVIn: native Linux, AMD RDNA only, served over Radicle. Windows must not install or launch it.
        var pengvin = RunnerCatalog.Find("pengvin");
        var pengvinRecipe = pengvin?.Recipe;
        Check("PengVIn ships as a native Linux, AMD-only runner",
            pengvin is not null && pengvin.Platform == "linux" && pengvin.LinuxFit == 98
            && pengvin.Gpu.Length == 1 && pengvin.Gpu[0] == "AMD"
            && (pengvinRecipe?.Repo ?? "").StartsWith("rad:", StringComparison.OrdinalIgnoreCase),
            (pengvin?.Platform ?? "none") + " " + string.Join("/", pengvin?.Gpu ?? Array.Empty<string>()));
        Check("PengVIn clones and links through Radicle over HTTPS",
            pengvinRecipe is not null && pengvinRecipe.IsUrl
            && pengvinRecipe.CloneUrl == "https://iris.radicle.network/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b.git"
            && pengvinRecipe.WebUrl == "https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b"
            && pengvinRecipe.ReadmeUrl == "",
            (pengvinRecipe?.CloneUrl ?? "none") + " | " + (pengvinRecipe?.WebUrl ?? "none"));
        var radRecipe = new Recipe { Repo = "rad:z2Test@seed.example.net" };
        Check("a Radicle recipe maps its id and seed to a clone URL",
            radRecipe.IsUrl && radRecipe.CloneUrl == "https://seed.example.net/rad:z2Test.git"
            && radRecipe.WebUrl.StartsWith("https://radicle.network/nodes/seed.example.net/", StringComparison.Ordinal)
            && radRecipe.ReadmeUrl == "",
            radRecipe.CloneUrl);
        var pvSetup = pengvinRecipe?.Files.FirstOrDefault(f => f.Path == "setup.sh")?.Text ?? "";
        var pvRun = pengvinRecipe?.Files.FirstOrDefault(f => f.Path == "run.sh")?.Text ?? "";
        var pvShaders = pengvinRecipe?.Files.FirstOrDefault(f => f.Path == "shaders.sh")?.Text ?? "";
        Check("PengVIn builds with cargo and installs with its own installer",
            pengvinRecipe?.Prep.Type == "setup-cmd"
            && pvSetup.Contains("cargo build --release --locked -p pengvin", StringComparison.Ordinal)
            && pvSetup.Contains("install --source", StringComparison.Ordinal)
            && pvSetup.Contains("worktree add", StringComparison.Ordinal)
            && pvSetup.Contains("XDG_DATA_HOME", StringComparison.Ordinal)
            && pengvinRecipe.SetupTools.Contains("glslangValidator")
            && pengvinRecipe.SetupTools.Contains("cc"),
            pengvinRecipe?.Prep.Type ?? "none");
        Check("PengVIn runs its installed binary against the linked game folder",
            pengvinRecipe is not null && pengvinRecipe.Run.Exe == "app/run.sh"
            && pengvinRecipe.Run.Args == "run --game \"{game}\""
            && pvRun.Contains("current/pengvin", StringComparison.Ordinal)
            && pvRun.Contains("exec \"$exe\" \"$@\"", StringComparison.Ordinal),
            pengvinRecipe?.Run.Args ?? "none");
        Check("PengVIn prepares shaders ahead of a run",
            pengvinRecipe?.ShaderPrep.IsConfigured == true && pengvinRecipe.ShaderPrep.Exe == "app/shaders.sh"
            && pvShaders.Contains("shaders --game \"$port/game\" compile", StringComparison.Ordinal)
            && pvShaders.Contains("current/pengvin", StringComparison.Ordinal),
            pengvinRecipe?.ShaderPrep.Exe ?? "none");
        Check("PengVIn keeps its saves and native mods in the XDG data folder",
            (pengvinRecipe?.Saves ?? "") == "$XDG_DATA_HOME/PengVIn/saves"
            && ModLayout.For(new Settings(), "pengvin").Family == "pengvin"
            && ModRules.FamilyLabel("pengvin") == "PengVIn",
            pengvinRecipe?.Saves ?? "none");
        Check("PengVIn options pass --precompile and --set to its run command",
            pengvinRecipe is not null
            && pengvinRecipe.Flags.Any(f => f.Key == "--precompile {value}" && f.Kind == FlagKind.Value)
            && pengvinRecipe.Flags.Any(f => f.Key == "--set display.upscaler={value}" && f.Value == "fsr4")
            && pengvinRecipe.Flags.Any(f => f.Key == "--set display.ray_tracing={value}" && f.Value == "off"),
            pengvinRecipe is null ? "none" : pengvinRecipe.Flags.Count.ToString());
        var pvGta = "{\"loads\":1,\"boots\":1,\"menu\":1,\"world\":1,\"playable\":1,\"render\":0.99,\"fps\":33.7,\"vramGb\":10,\"ramGb\":10}";
        var pvMode = "{\"testers\":85,\"gta\":" + pvGta + ",\"lab\":{\"score\":98,\"playable\":true,\"tracks\":{\"memory\":0.88}}}";
        var pvCommunity = "{\"builds\":{\"pengvin\":{\"name\":\"PengVIn\",\"status\":\"testing\",\"repo\":\"rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b@iris.radicle.network\"," +
            "\"gta\":" + pvGta + ",\"lab\":{\"score\":98,\"playable\":true,\"tracks\":{\"memory\":0.88}},\"testers\":85,\"rt\":\"on\"," +
            "\"byVendor\":{\"NVIDIA\":{\"reports\":7},\"AMD\":{\"reports\":78}},\"byOs\":{\"Windows\":{\"reports\":20},\"Linux\":{\"reports\":65}}," +
            "\"modes\":{\"on\":" + pvMode + "}}}}";
        var pvParsed = PortWatchClient.Parse("{\"efforts\":[]}", pvCommunity, new Dictionary<string, string[]>());
        var pvRow = pvParsed.FirstOrDefault(e => e.Id == "pengvin");
        Check("PortWatch lists PengVIn as a native Linux AMD-only port",
            pvRow is not null && pvRow.Platform == "linux"
            && pvRow.Gpu.Length == 1 && pvRow.Gpu[0] == "AMD"
            && pvRow.LinuxFit == 98 && Math.Abs(pvRow.Percent - 98) < 0.01,
            pvRow is null ? "missing" : pvRow.Platform + " " + string.Join("/", pvRow.Gpu));
        Check("Windows rates PengVIn zero for fit, whoever's card it is",
            pvRow is not null
            && Score.Fit(pvRow, new Rig { GpuVendor = "AMD", GpuName = "Radeon", VramGb = 16 }) == 0
            && Score.Fit(pvRow, new Rig { GpuVendor = "NVIDIA", GpuName = "GeForce", VramGb = 12 }) == 0);
        var pvRefusal = "";
        try
        {
            new InstallEngine(new Settings(), new Effort { Id = "pengvin", Platform = "linux" }, pengvinRecipe ?? new Recipe())
                .InstallAsync(new PortState(), new Progress<InstallProgress>(), _ => { }, CancellationToken.None)
                .GetAwaiter().GetResult();
        }
        catch (InvalidOperationException ex) { pvRefusal = ex.Message; }
        Check("Windows refuses to install PengVIn", pvRefusal.Contains("native to Linux", StringComparison.Ordinal), pvRefusal);
        Check("only Build Watch-only ports get a warning sign",
            new PortRow(new Effort { Id = "bw-probe", FromBuildWatch = true, FromPortwatch = false }, new PortState(), false).Warned
            && !new PortRow(new Effort { Id = "retired-probe", Retired = true }, new PortState(), false).Warned
            && !new PortRow(new Effort { Id = "custom-probe", FromBuildWatch = false, FromPortwatch = false }, new PortState(), false).Warned);

        Check("an unrated port shows a dash, not 0%",
              new Effort { Percent = 0, Fps = 30, Gpu = new[] { "NVIDIA" } }.Meta.Contains("\u2014"),
              new Effort { Percent = 0, Fps = 30, Gpu = new[] { "NVIDIA" } }.Meta);

        // A 32-bit repack installer named game_scarlett_master.exe must not be launched as the game
        // (#299): the real 64-bit game is preferred, or found nearby when the chosen folder has only
        // the stub. Gitea/lucia.st downloads also keep their original GitHub URL as a fallback (#290/#291).
        byte[] FakePe(bool x64)
        {
            var bytes = new byte[0x200];
            bytes[0] = (byte)'M'; bytes[1] = (byte)'Z';
            BitConverter.GetBytes(0x80).CopyTo(bytes, 0x3C);
            bytes[0x80] = (byte)'P'; bytes[0x81] = (byte)'E';
            BitConverter.GetBytes((ushort)(x64 ? 0x20B : 0x10B)).CopyTo(bytes, 0x98);
            return bytes;
        }
        var peRoot = Path.Combine(Path.GetTempPath(), "vl-pe-test-" + Guid.NewGuid().ToString("N"));
        try
        {
            var stubDir = Path.Combine(peRoot, "shortcut");
            var realDir = Path.Combine(peRoot, "Game Files");
            Directory.CreateDirectory(stubDir);
            Directory.CreateDirectory(realDir);
            var stub = Path.Combine(stubDir, "game_scarlett_master.exe");
            var real = Path.Combine(realDir, "game_scarlett_master.exe");
            File.WriteAllBytes(stub, FakePe(false));
            File.WriteAllBytes(real, FakePe(true));
            Check("PE header check tells a 32-bit stub from the 64-bit game",
                  InstallEngine.Is32BitProgram(stub) && InstallEngine.Is64BitExe(real) == true,
                  InstallEngine.Is64BitExe(stub)?.ToString() + " / " + InstallEngine.Is64BitExe(real)?.ToString());
            Check("find_game_exe prefers the 64-bit game over a same-named 32-bit stub",
                  InstallEngine.FindGameExe(peRoot) == real, InstallEngine.FindGameExe(peRoot) ?? "none");
            var onlyStubRoot = Path.Combine(peRoot, "only-stub");
            Directory.CreateDirectory(onlyStubRoot);
            var onlyStub = Path.Combine(onlyStubRoot, "game_scarlett_master.exe");
            File.WriteAllBytes(onlyStub, FakePe(false));
            Check("a folder with only the 32-bit stub finds the real game nearby",
                  InstallEngine.FindRealGameExe(onlyStubRoot, 0) == real,
                  InstallEngine.FindRealGameExe(onlyStubRoot, 0) ?? "none");
            var launchSettings = new Settings { GameFolder = realDir, WorkspaceRoot = Path.Combine(peRoot, "workspace") };
            Check("launch_game_exe falls back to the chosen folder when the workspace has no game",
                  InstallEngine.FindLaunchGameExe(launchSettings, "victory-bogdy") == real,
                  InstallEngine.FindLaunchGameExe(launchSettings, "victory-bogdy") ?? "none");
        }
        finally
        {
            try { Directory.Delete(peRoot, true); } catch { }
        }
        Check("mirror asset URLs fall back to their original GitHub downloads",
              InstallEngine.MirrorFallbacks(
                  "https://git.gtahub.st/github/skuza-oss--vodka/releases/download/v0.7.7/vodka-win64.zip")
              .SequenceEqual(new[] { "https://github.com/skuza-oss/vodka/releases/download/v0.7.7/vodka-win64.zip" })
              && InstallEngine.MirrorFallbacks(
                  "https://lucia.st/releases/skuza-oss--vodka/v0.7.7/vodka-win64.zip")
              .SequenceEqual(new[] { "https://github.com/skuza-oss/vodka/releases/download/v0.7.7/vodka-win64.zip" }),
              string.Join(",", InstallEngine.MirrorFallbacks(
                  "https://git.gtahub.st/github/skuza-oss--vodka/releases/download/v0.7.7/vodka-win64.zip")));

        // A 16 GB PC must not start four rustc jobs at once; Vice-Tay ran out of memory (#174).
        Check("cargo is capped on a 16 GB, 4-core PC", Toolchain.CargoJobsFor(16, 4) == 2,
              Toolchain.CargoJobsFor(16, 4).ToString());
        Check("and on an 8 GB PC", Toolchain.CargoJobsFor(8, 8) == 1,
              Toolchain.CargoJobsFor(8, 8).ToString());
        Check("a big PC still uses its cores", Toolchain.CargoJobsFor(32, 8) == 4,
              Toolchain.CargoJobsFor(32, 8).ToString());

        // The what's-new popup draws the release notes' markdown.
        var notes = Markdown.Parse(
            "# Title\n\n- **bold** item\n  continued\n- second\n\n### Sub\n\n1. one\n2. two\n\n"
            + "> quote\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n[link](https://x) and *it*");
        Check("release notes parse into headings, lists, quotes, code and tables",
              string.Join(",", notes.Select(b => b.Kind)) ==
              "Heading1,Bullet,Bullet,Heading3,Numbered,Numbered,Quote,Code,Table,Paragraph",
              string.Join(",", notes.Select(b => b.Kind)));
        Check("a wrapped line joins the bullet above it",
              notes[1].Text == "**bold** item continued", notes[1].Text);
        Check("a table keeps its rows together",
              notes.First(b => b.Kind == MdKind.Table).Text.Split('\n').Length == 2,
              notes.First(b => b.Kind == MdKind.Table).Text.Replace('\n', '/'));

        var inline = new Paragraph();
        Markdown.AddInlines(inline.Inlines, "**b** `c` [l](u) *i*");
        Check("markdown inline makes bold, code, link and italics",
              inline.Inlines.OfType<Bold>().Count() == 1 && inline.Inlines.OfType<Italic>().Count() == 1
              && inline.Inlines.OfType<Hyperlink>().Count() == 1
              && inline.Inlines.OfType<Run>().Any(r => r.FontFamily.Source.Contains("Mono")
                                                        || r.FontFamily.Source.Contains("Consolas")),
              inline.Inlines.Count + " inline(s)");

        // The release notes' HTML header must read as text on the Play screen, not as tags.
        var htmlNote = new ReleaseNote("v2.3.2", "ViceLauncher 2.3.2", null,
            "<p align=\"center\"><img src=\"x\"></p>\n" +
            "<p align=\"center\"><strong>ViceLauncher 2.3.2</strong> - notes</p>\n\n- **One** thing", "");
        Check("What's New strips the HTML header",
              !htmlNote.BodyText.Contains("<p", StringComparison.OrdinalIgnoreCase)
              && htmlNote.BodyText.Contains("ViceLauncher 2.3.2", StringComparison.Ordinal),
              htmlNote.BodyText);
        Check("What's New summary is text, not HTML",
              !htmlNote.Summary.Contains('<') && htmlNote.Summary.Contains("ViceLauncher 2.3.2"),
              htmlNote.Summary);

        // globs
        Check("glob: Saves/** matches a nested file", Hardlinker.GlobMatch("Saves/slot1.zip", "Saves/**"));
        Check("glob: *.log matches at the root", Hardlinker.GlobMatch("victory.log", "*.log"));
        Check("glob: *.log does not match .rpf", !Hardlinker.GlobMatch("levels.rpf", "*.log"));

        // hardlinks + snapshot
        var root = Path.Combine(PathService.LocalRoot, "selftest");
        if (Directory.Exists(root)) Directory.Delete(root, true);
        var src = Path.Combine(root, "game");
        var dst = Path.Combine(root, "work");
        Directory.CreateDirectory(src);
        Directory.CreateDirectory(dst);
        File.WriteAllText(Path.Combine(src, "big.rpf"), new string('x', 4096));
        File.WriteAllText(Path.Combine(src, "note.txt"), "hello");
        File.WriteAllText(Path.Combine(src, "victory.log"), "log");

        var result = Hardlinker.Link(src, dst, new[] { "*.log" }, null, default);
        Check("link copies only declared writable files", result.Linked == 2 && result.Copied == 1,
            $"linked={result.Linked} copied={result.Copied}");

        File.AppendAllText(Path.Combine(dst, "victory.log"), " more");
        Check("writable copy does not touch the source",
            File.ReadAllText(Path.Combine(src, "victory.log")) == "log");

        var snapshot = Hardlinker.Snapshot(src);
        Check("snapshot covers every source file", snapshot.Count == 3, $"count={snapshot.Count}");
        Check("verify is clean before any write", Hardlinker.Verify(src, snapshot).Count == 0);

        // a hardlink shares the file record: this is the write-through case we must report
        File.AppendAllText(Path.Combine(dst, "big.rpf"), "!");
        var changed = Hardlinker.Verify(src, snapshot);
        Check("verify reports a write through the link", changed.Count == 1 && changed[0] == "big.rpf",
            string.Join(",", changed));

        // readme scan
        const string readme =
            "Usage:\n" +
            "--rt                 enable ray tracing\n" +
            "--no-rt              disable ray tracing on NVIDIA\n" +
            "--fsr-quality        tested upscaler profile\n" +
            "--console <profile>  series-x or another profile\n" +
            "Build with `cargo build --release --features diagnostics`.";
        var scanned = FlagScanner.FromReadme(readme);
        var keys = scanned.Select(f => f.Key).ToHashSet(StringComparer.OrdinalIgnoreCase);
        Check("readme scan finds --rt", keys.Contains("--rt"));
        Check("readme scan finds --no-rt", keys.Contains("--no-rt"));
        Check("readme scan finds --fsr-quality", keys.Contains("--fsr-quality"));
        Check("readme scan marks a value flag", scanned.Any(f => f.Key == "--console" && f.Kind == FlagKind.Value));
        Check("readme scan skips build flags", !keys.Contains("--release") && !keys.Contains("--features"));
        Check("readme scan keeps the text after the flag as description",
            scanned.Any(f => f.Key == "--rt" && f.Desc.Contains("ray tracing", StringComparison.OrdinalIgnoreCase)));

        // argv
        var recipe = new Recipe
        {
            Run = new RunSpec { Args = "run \"{gameExe}\" --execute" }
        };
        var flags = new List<FlagOption>
        {
            new() { Key = "--rt", Kind = FlagKind.Switch, IsChecked = false },
            new() { Key = "--validate", Kind = FlagKind.Switch, IsChecked = true },
            new() { Key = "--console", Kind = FlagKind.Value, IsChecked = true, Value = "series-x" },
            new() { Key = "VICTORY_BVH", Kind = FlagKind.Env, IsChecked = true, Value = "0" }
        };
        var args = Runner.BuildArgs(recipe, flags, @"C:\Games\GTA VI", @"C:\Games\GTA VI\game.exe");
        Check("argv keeps the template order", args.StartsWith("run \"C:\\Games\\GTA VI\\game.exe\" --execute", StringComparison.Ordinal), args);
        Check("argv appends only checked switches", args.Contains("--validate") && !args.Contains("--rt "), args);
        Check("argv quotes a value flag", args.Contains("--console series-x"), args);
        var env = Runner.BuildEnv(flags);
        Check("env flags become environment variables", env.TryGetValue("VICTORY_BVH", out var v) && v == "0");

        var setFlag = new FlagOption
        {
            Key = "--set VICTORY_BVH_BUILDER={value}",
            Kind = FlagKind.Value,
            IsChecked = true,
            Value = "0"
        };
        var setArgs = Runner.BuildArgs(new Recipe { Run = new RunSpec { Args = "play" } }, new[] { setFlag }, "g", null);
        Check("value-in-key flags substitute {value}", setArgs.Contains("--set VICTORY_BVH_BUILDER=0"), setArgs);

        // Detection: the picker lists what Windows loaded, and the chosen one is what the fit uses.
        var adapters = SystemInfo.Adapters();
        Check("the machine's loaded adapters are listed", adapters.Count > 0, adapters.Count.ToString());
        if (adapters.Count > 0)
        {
            var wanted = adapters[^1].Name;
            var picked = SystemInfo.Detect(wanted);
            Check("the chosen card is the one the rig reports", picked.GpuName == wanted,
                  picked.GpuName + " vs " + wanted);
        }

        // The card chosen in Settings reaches a port that documents its own adapter switch.
        var gpuRecipe = new Recipe { Id = "probe", GpuEnv = "VICTORY_D3D12_ADAPTER", Flags = new List<FlagOption>() };
        var gpuSettings = new Settings { GpuAdapter = "AMD Radeon RX 9070 XT" };
        var gpuEnv = PortTools.LaunchEnv(gpuSettings, "probe", gpuRecipe);
        Check("the chosen card is passed to a port that can pick one",
              gpuEnv.TryGetValue("VICTORY_D3D12_ADAPTER", out var gpuEnvValue) &&
              gpuEnvValue == "AMD Radeon RX 9070 XT", gpuEnvValue ?? "");
        Check("automatic passes no adapter at all",
              !PortTools.LaunchEnv(new Settings(), "probe", gpuRecipe).ContainsKey("VICTORY_D3D12_ADAPTER"));
        Check("a recipe without the switch passes nothing",
              !PortTools.LaunchEnv(gpuSettings, "probe", new Recipe { Id = "probe" }).ContainsKey("VICTORY_D3D12_ADAPTER"));

        // Settings → Cache folder reaches the Larp core as LARP_CACHE_DIR; empty stays unset.
        var cacheDir = Path.Combine(Path.GetTempPath(), "vl-cache-test-" + Guid.NewGuid().ToString("N"));
        try
        {
            var cacheEnv = PortTools.LaunchEnv(new Settings { CacheFolder = cacheDir }, "probe", new Recipe { Id = "probe" });
            Check("a chosen cache folder is passed to the port",
                  cacheEnv.TryGetValue("LARP_CACHE_DIR", out var cacheValue) && cacheValue == cacheDir, cacheValue ?? "");
            Check("the cache folder is created for the port", Directory.Exists(cacheDir));
        }
        finally { try { Directory.Delete(cacheDir, true); } catch { } }
        Check("no cache folder passes none",
              !PortTools.LaunchEnv(new Settings(), "probe", new Recipe { Id = "probe" }).ContainsKey("LARP_CACHE_DIR"));

        var quoted = Runner.Quote(@"C:\Games\GTA VI\");
        Check("quote doubles a trailing backslash", quoted == "\"C:\\Games\\GTA VI\\\\\"", quoted);

        // scoring and rig fit
        var rig = new Rig { GpuVendor = "NVIDIA", GpuName = "test card", VramGb = 12 };
        var nvidia = new Effort { Fps = 20, Stability = 0.8, Gpu = new[] { "NVIDIA" }, Playable = 1 };
        var amd = new Effort { Fps = 20, Stability = 0.8, Gpu = new[] { "AMD" }, Playable = 1 };
        Check("fit rewards the matching GPU vendor",
            Score.Fit(nvidia, rig) > Score.Fit(amd, rig) + 20,
            $"{Score.Fit(nvidia, rig)} vs {Score.Fit(amd, rig)}");
        Check("fit is zero for a build that does not run", Score.Fit(new Effort { Fps = 0 }, rig) == 0);
        var vodkaFit = new Effort { Id = "vodka", Fps = 28.8, Gpu = new[] { "NVIDIA", "AMD" }, Playable = 1, Percent = 92.5 };
        var kelvFit = new Effort { Id = "kelvaroq", Fps = 22.2, Stability = 0.8, Story = 0.25, Gpu = new[] { "NVIDIA", "AMD" }, Playable = 1, Percent = 86 };
        Check("best speed and progress beats lower stats with extra fields",
            Score.Fit(vodkaFit, rig) > Score.Fit(kelvFit, rig) + 3,
            $"{Score.Fit(vodkaFit, rig)} vs {Score.Fit(kelvFit, rig)}");
        var minixsFit = new Effort { Id = "minixs", Fps = 30, Stability = 0.85, Story = 0.5, Gpu = new[] { "NVIDIA", "AMD" }, Playable = 1 };
        var genericFit = new Effort { Id = "other", Fps = 30, Stability = 0.85, Story = 0.5, Gpu = new[] { "NVIDIA", "AMD" }, Playable = 1 };
        Check("MiniXS fit is rated below the same raw stats",
            Score.Fit(minixsFit, rig) <= Score.Fit(genericFit, rig) - 10,
            $"{Score.Fit(minixsFit, rig)} vs {Score.Fit(genericFit, rig)}");

        // The combination that matters: the best build for each card and platform.
        var radeon = new Rig { GpuVendor = "AMD", GpuName = "test Radeon", VramGb = 16 };
        Check("an AMD build wins on an AMD card", Score.Fit(amd, radeon) > Score.Fit(nvidia, radeon),
            $"{Score.Fit(amd, radeon)} vs {Score.Fit(nvidia, radeon)}");
        var nativeLinux = new Effort { Fps = 25, Gpu = new[] { "AMD" }, Playable = 1, Platform = "linux" };
        Check("a native Linux build cannot fit Windows", Score.Fit(nativeLinux, radeon) == 0);
        var bigTuned = new Effort { Fps = 25, Gpu = new[] { "NVIDIA" }, Playable = 1, Percent = 80, Vram = 16 };
        var smallTuned = new Effort { Fps = 25, Gpu = new[] { "NVIDIA" }, Playable = 1, Percent = 80, Vram = 8 };
        var twelveGb = new Rig { GpuVendor = "NVIDIA", VramGb = 12 };
        Check("a card below a build's tuning is penalised",
            Score.Fit(bigTuned, twelveGb) < Score.Fit(smallTuned, twelveGb),
            $"{Score.Fit(bigTuned, twelveGb)} vs {Score.Fit(smallTuned, twelveGb)}");

        // Two builds with the same speed, the later one further along: it has to score higher,
        // which is the whole point of counting progress.
        var early = new Effort { Fps = 19, Stability = 0.8, Story = 0.05, Gpu = new[] { "NVIDIA" }, Playable = 1, Percent = 45 };
        var later = new Effort { Fps = 19, Stability = 0.8, Story = 0.05, Gpu = new[] { "NVIDIA" }, Playable = 1, Percent = 85 };
        Check("a build that is further along scores higher",
            Score.Fit(later, rig) > Score.Fit(early, rig) + 4,
            $"{Score.Fit(later, rig)} vs {Score.Fit(early, rig)}");

        // A build tuned for a 6 GB card must win on one, and must not gain on a card far above it.
        var small = new Rig { GpuVendor = "NVIDIA", GpuName = "test card", VramGb = 6 };
        var lowmem = new Effort
        {
            Fps = 16, Stability = 0.85, Story = 0.2, Gpu = new[] { "NVIDIA" },
            Playable = 1, Percent = 68, Vram = 6
        };
        var untuned = new Effort
        {
            Fps = 16, Stability = 0.85, Story = 0.2, Gpu = new[] { "NVIDIA" },
            Playable = 1, Percent = 68
        };
        Check("a build tuned for a 6 GB card fits one better",
            Score.Fit(lowmem, small) >= Score.Fit(untuned, small) + 10,
            $"{Score.Fit(lowmem, small)} vs {Score.Fit(untuned, small)}");
        Check("and gains nothing on a card far above it",
            Score.Fit(lowmem, rig) == Score.Fit(untuned, rig),
            $"{Score.Fit(lowmem, rig)} vs {Score.Fit(untuned, rig)}");

        var kelv = new Effort
        {
            Loads = 1, Boots = 1, Menu = 1, World = 1, Playable = 1,
            Story = 0.25, Render = 0.25, Fps = 10, Stability = 0.8
        };
        Check("percent follows the tracker's ladder", Math.Abs(Score.Percent(kelv) - 68.8) < 0.3,
            Score.Percent(kelv).ToString("0.0"));

        const string nukedJson =
            "{\"efforts\":[" +
            "{\"id\":\"a\",\"name\":\"A\",\"repo\":\"x/a\",\"tier\":\"tracked\",\"stats\":{},\"gta\":{}}," +
            "{\"id\":\"n\",\"name\":\"N\",\"repo\":\"x/n\",\"tier\":\"tracked\",\"stats\":{},\"nuked\":{\"keepScore\":false}}" +
            "]}";
        Check("tracker drops nuked entries", TrackerClient.Parse(nukedJson).Count == 1);

        // vi.hails.app: the ladder table as plain text, an entry with no repository, and overlap.
        var hailsText =
            "| 1 | [Vice-Tay](https://github.com/TaynanGT/Vice-Tay) | 72% | 15 of 25 | x |\n" +
            "| 2 | [ZSlayerHQ/victory-world-runtime]() | 22% | 3 of 25 | x |\n" +
            "| 3 | [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) | 63% | 9 of 25 | x |";
        var ladder = HailsClient.Parse(hailsText);
        Check("hails keeps only rows that name a repository", ladder.Count == 2, ladder.Count.ToString());
        Check("hails reads the repository and the percent",
            ladder[0].Repo == "TaynanGT/Vice-Tay" && Math.Abs(ladder[0].Percent - 72) < 0.01,
            ladder[0].Repo + " " + ladder[0].Percent);
        Check("every hails row is marked untested", ladder.All(e => e.FromHails));
        Check("hails rows carry the site's ranking as their progress", Math.Abs(ladder[1].Percent - 63) < 0.01);
        Check("the same port on two sites shares one key",
            HailsClient.RepoKey("https://github.com/TaynanGT/Vice-Tay.git") ==
            HailsClient.RepoKey("TaynanGT/Vice-Tay"));
        Check("hails adds at most fifteen ports", HailsClient.Parse(string.Concat(
            Enumerable.Range(1, 20).Select(i =>
                $"| {i} | [p{i}](https://github.com/o/p{i}) | {90 - i}% | {i} of 25 | x |\n"))).Count == 15);

        // recipes ship with the build
        foreach (var id in new[] { "kelvaroq", "victory-nvidia", "dexnom", "vitoriabr", "victory-gta6" })
        {
            var r = RecipeStore.Load(id);
            Check($"recipe {id}", r.Id == id && r.Repo.Length > 0, r.Repo);
        }

        // VIvidia's build calls the DirectX Shader Compiler, which this PC may not have: the recipe
        // says so and the launcher fetches it (issue #169).
        Check("VIvidia's build is marked as needing dxc",
            RecipeStore.TryLoad("vividia")?.Prep.Dxc == true,
            RecipeStore.TryLoad("vividia")?.Prep.Dxc.ToString() ?? "no recipe");
        var dxcEntry = RunnerCatalog.ParseList(
            "{\"id\":\"dxc-probe\",\"repo\":\"a/b\",\"recipe\":{\"prep\":{\"type\":\"cargo\",\"dxc\":true}}}");
        Check("a recipe's dxc flag survives the JSON loader",
            dxcEntry.Count == 1 && dxcEntry[0].Recipe.Prep.Dxc && dxcEntry[0].Recipe.Prep.Type == "cargo",
            dxcEntry.Count + " entry");

        // A malformed recipe file silently strands its port, so every shipped one must parse.
        foreach (var file in Directory.GetFiles(Path.Combine(PathService.Assets, "Recipes"), "*.json"))
        {
            var name = Path.GetFileName(file);
            var ok = true;
            string why = "";
            try { RecipeStore.Load(Path.GetFileNameWithoutExtension(file)); }
            catch (Exception ex) { ok = false; why = ex.Message; }
            Check("recipe parses: " + name, ok, why);
            if (ok && !name.StartsWith("_", StringComparison.Ordinal))
            {
                var shipped = RecipeStore.Load(Path.GetFileNameWithoutExtension(file));
                var saves = (shipped.Saves ?? "").Replace('\\', '/').TrimEnd('/');
                Check("recipe saves folder: " + name,
                    saves.Length > 0 && saves != "app/saves" && saves != "saves" && saves != "game/Saves", saves);
            }
        }

        // Runners carry their own recipe; the save manager needs the same per-title folder there.
        foreach (var runner in RunnerCatalog.All())
        {
            var saves = (runner.Recipe.Saves ?? "").Replace('\\', '/').TrimEnd('/');
            Check("runner saves folder: " + runner.Id,
                saves.Length > 0 && saves != "app/saves" && saves != "saves" && saves != "game/Saves", saves);
        }

        var buildList = string.Join(",", Enumerable.Range(0, 12).Select(i =>
            $"\"b{i}\":{{\"name\":\"B{i}\",\"repo\":\"o/b{i}\",\"status\":\"testing\",\"rt\":\"on\",\"testers\":30," +
            $"\"lab\":{{\"score\":{90 - i},\"playable\":false}},\"modes\":{{\"on\":{{\"testers\":30}}}}}}"));
        var topTen = PortWatchClient.Parse("{\"efforts\":[]}", "{\"builds\":{" + buildList + "}}",
            new Dictionary<string, string[]>());
        var topIds = topTen.Select(e => e.Id).ToList();
        Check("PortWatch trims the list to the front-page top ten plus victory-xmem",
            topIds.Count == 11 && topIds.Contains("b0") && !topIds.Contains("b11") && topIds.Contains("victory-xmem"),
            string.Join(",", topIds));
        Check("PortWatch rows are not marked as Build Watch",
            topTen.All(e => e.FromPortwatch && !e.FromBuildWatch));
        var gpuMerged = PortWatchClient.Parse(
            "{\"efforts\":[{\"id\":\"larp-more-better\",\"name\":\"larp-more-better\",\"repo\":\"larp-more-better/larp-more-better\",\"tier\":\"tracked\",\"gpu\":[\"NVIDIA\"]}]}",
            "{\"builds\":{\"larp-more-better\":{\"name\":\"larp-more-better\",\"repo\":\"larp-more-better/larp-more-better\",\"status\":\"testing\",\"rt\":\"on\",\"testers\":30,\"lab\":{\"score\":88,\"playable\":false},\"modes\":{\"on\":{\"testers\":30}},\"byVendor\":{\"NVIDIA\":{\"reports\":4}}}}}",
            new Dictionary<string, string[]>());
        var lmb = gpuMerged.FirstOrDefault(e => e.Id == "larp-more-better");
        Check("PortWatch merges runner GPU targets the tracker omitted",
            lmb is not null && lmb.Gpu.Contains("AMD") && lmb.Gpu.Contains("NVIDIA"),
            lmb is null ? "missing" : string.Join("/", lmb.Gpu));

        var bwSnapshot = LegacyPorts.BuildWatchSnapshot();
        var bwIds = bwSnapshot.Select(e => e.Id.ToLowerInvariant()).ToList();
        Check("saved Build Watch 2026-12-17 snapshot maps every saved project",
            bwSnapshot.Count >= 12 && bwIds.Count == bwIds.Distinct().Count()
            && new[] { "vesper", "shadder", "jaxe", "oceandrive", "revictory", "mandy", "darner" }.All(bwIds.Contains)
            && bwIds.Count(id => id == "cnf") == 1,
            string.Join(",", bwIds.OrderBy(x => x)));
        Check("Build Watch-only ports carry no progress score and are marked Build Watch",
            bwSnapshot.All(e => e.FromBuildWatch && !e.FromPortwatch && e.Percent == 0 && e.ManualScore is null),
            string.Join(",", bwSnapshot.Where(e => e.Percent != 0 || !e.FromBuildWatch).Select(e => e.Id)));

        var legacyTemp = Path.Combine(Path.GetTempPath(), "vl-legacy-" + Guid.NewGuid().ToString("N")[..6]);
        try
        {
            var legacyWorkspace = Path.Combine(legacyTemp, "ws");
            Directory.CreateDirectory(Path.Combine(legacyWorkspace, "cnf"));
            var legacySnapshot = Path.Combine(legacyTemp, "legacy.json");
            File.WriteAllText(legacySnapshot,
                "[{\"Id\":\"cnf\",\"Name\":\"CNF\"},{\"Id\":\"vesper\",\"Name\":\"Vesper\"}]");
            var legacySettings = new Settings { WorkspaceRoot = legacyWorkspace, LegacyPortsEnabled = false };
            var hiddenLegacy = LegacyPorts.Load(legacySettings, legacySnapshot);
            Check("old ports switch off keeps only installed legacy rows",
                hiddenLegacy.Count == 1 && hiddenLegacy[0].Id == "cnf",
                string.Join(",", hiddenLegacy.Select(e => e.Id)));
            legacySettings.LegacyPortsEnabled = true;
            var shownLegacy = LegacyPorts.Load(legacySettings, legacySnapshot);
            Check("old ports switch on shows the legacy snapshot", shownLegacy.Count == 2,
                string.Join(",", shownLegacy.Select(e => e.Id)));
            var reset = new Settings { LegacyPortsEnabled = true, ShowBuildwatchPorts = true };
            var firstReset = LegacyPorts.HideOldOnce(reset);
            Check("existing old port lists are hidden once",
                firstReset && reset.OldPortsResetDone && !reset.LegacyPortsEnabled && !reset.ShowBuildwatchPorts);
            reset.LegacyPortsEnabled = true;
            LegacyPorts.HideOldOnce(reset);
            Check("the old port list reset leaves a later choice alone", reset.LegacyPortsEnabled);
            var bwFilter = new Settings { WorkspaceRoot = legacyWorkspace, HideBuildwatchPorts = true };
            var rows = new List<Effort>
            {
                new() { Id = "pw", FromPortwatch = true },
                new() { Id = "cnf", FromBuildWatch = true },
                new() { Id = "vesper", FromBuildWatch = true }
            };
            var visibleRows = LegacyPorts.FilterOutdatedBuildWatch(bwFilter, rows);
            Check("hiding outdated Build Watch ports keeps PortWatch and installed ones",
                string.Join(",", visibleRows.Select(e => e.Id)) == "pw,cnf",
                string.Join(",", visibleRows.Select(e => e.Id)));
            bwFilter.HideBuildwatchPorts = false;
            Check("Build Watch ports return when the hide option is off",
                LegacyPorts.FilterOutdatedBuildWatch(bwFilter, rows).Count == 3);
        }
        finally
        {
            try { Directory.Delete(legacyTemp, true); } catch { }
        }

        var runnerOld = new Effort { Id = "whiskey", Percent = 94, ManualScore = 94 };
        runnerOld.MarkBuildWatchOnly();
        Check("a runner not on PortWatch is marked Build Watch-only with no progress",
            runnerOld.FromBuildWatch && !runnerOld.FromPortwatch && runnerOld.Percent == 0
            && runnerOld.ManualScore is null);

        // The LARP ports were renamed for display only: the id and save folder are what existing
        // installs and save backups are keyed by, so neither may move with the name.
        foreach (var (id, name, wantSave) in new[]
                 {
                     ("cnf", "Larpcity", "app/data/7952987A/saves"),
                     ("larp-dilih", "larp-dilih", "%LOCALAPPDATA%/dilih-stable/data/7952987A/saves")
                 })
        {
            var larp = RecipeStore.TryLoad(id);
            var saves = (larp?.Saves ?? "").Replace('\\', '/').TrimEnd('/');
            Check($"{name} keeps its id and save folder",
                larp is not null && larp.Id == id && saves == wantSave,
                (larp?.Id ?? "none") + " " + saves);
        }
        var larpAmd = RunnerCatalog.Find("cnf-amd");
        Check("Larpcity AMD keeps its runner id and save folder",
            larpAmd is not null && larpAmd.Name == "Larpcity AMD"
            && (larpAmd.Recipe.Saves ?? "").Replace('\\', '/').TrimEnd('/') == "app/data/7952987A/saves",
            (larpAmd?.Name ?? "none") + " " + (larpAmd?.Recipe.Saves ?? ""));

        // The AMD release renamed its asset: the old fix-*.zip name must not hide the new one.
        var amdRecipe = larpAmd?.Recipe;
        Check("Larpcity AMD's asset matches the renamed release",
            amdRecipe is not null
            && Hardlinker.GlobMatch("larp-amd-4.6.1.zip", amdRecipe.Source.Asset)
            && Hardlinker.GlobMatch("larp-amd-fix-1.0.zip", amdRecipe.Source.Asset),
            amdRecipe?.Source.Asset ?? "none");
        var amdRun = amdRecipe?.Files.FirstOrDefault(f => f.Path == "run-vicelauncher.cmd")?.Text ?? "";
        Check("Larpcity AMD starts the package's bin\\launch.ps1",
            amdRun.Contains("bin\\launch.ps1") && !amdRun.Contains("series-x.cmd"), amdRun);
        var reviveRecipe = RecipeStore.Load("victoryx");
        Check("ReVive installs its portable release and runs revive-runtime.exe",
            reviveRecipe.Source.Type == "release"
            && Hardlinker.GlobMatch("ReVIve-AMD-dev-2026.12.16-124-6372f99.zip", reviveRecipe.Source.Asset)
            && !Hardlinker.GlobMatch("ReVIve-AMD-diagnostic-dev-2026.12.16-124-6372f99.zip",
                                     reviveRecipe.Source.Asset)
            && reviveRecipe.Prep.Type == "none"
            && reviveRecipe.Run.Exe == "app\\revive-runtime.exe"
            && reviveRecipe.Run.Args == "run \"{gameExe}\" --execute",
            reviveRecipe.Source.Asset + " " + reviveRecipe.Run.Exe);
        var lmbRecipe = RunnerCatalog.Find("larp-more-better")?.Recipe;
        Check("larp-more-better accepts its renamed release asset",
            lmbRecipe is not null
            && Hardlinker.GlobMatch("LarpMoreBetter-0.8.1.zip", lmbRecipe.Source.Asset)
            && Hardlinker.GlobMatch("larp-more-better-v0.6.0-universal.zip", lmbRecipe.Source.Asset)
            && !Hardlinker.GlobMatch("LarpMoreBetter-0.8.1.SHA256SUMS.txt", lmbRecipe.Source.Asset),
            lmbRecipe?.Source.Asset ?? "none");
        Check("a glob pattern with | alternates",
            Hardlinker.GlobMatch("b.zip", "a.zip|b.zip")
            && !Hardlinker.GlobMatch("c.zip", "a.zip|b.zip"));

        // A build can rename its zip (larp-dilih 1.4: Larp-dilih-*.zip became dilih-stable-*.zip).
        // One zip in the release is that build; two stay ambiguous.
        var renamedRecipe = new Recipe { Source = new SourceSpec { Type = "release", Asset = "Larp-dilih-*.zip" } };
        var renamed = new PortRelease("v1.4", "1.4", false, null, new List<string> { "dilih-stable-1.4.zip" });
        var ambiguous = new PortRelease("v9", "9", false, null,
            new List<string> { "one.zip", "two.zip" });
        Check("a renamed single zip still counts as the build (#211)",
            UpdateChecker.CarriesBuild(renamed, renamedRecipe)
            && PortReleases.PickRelease(new[] { renamed }, renamedRecipe)?.Tag == "v1.4",
            PortReleases.PickRelease(new[] { renamed }, renamedRecipe)?.Tag ?? "none");
        Check("two zips are not guessed between (#211)",
            !UpdateChecker.CarriesBuild(ambiguous, renamedRecipe)
            && PortReleases.PickRelease(new[] { ambiguous }, renamedRecipe) is null);

        // A release can ship AMD and NVIDIA, Windows and Linux builds. The chosen build keeps its
        // variant when a newer release changes the version number.
        Check("the chosen AMD build wins over the NVIDIA build of the same release",
            InstallEngine.AssetAffinity("larpcity-amd-windows-1.4.zip", "larpcity-amd-windows-1.3.zip")
            > InstallEngine.AssetAffinity("larpcity-nvidia-windows-1.4.zip", "larpcity-amd-windows-1.3.zip"));
        Check("and the version number does not decide it",
            InstallEngine.AssetAffinity("larpcity-amd-windows-1.4.zip", "larpcity-amd-windows-1.3.zip")
            == InstallEngine.AssetAffinity("larpcity-amd-windows-9.9.zip", "larpcity-amd-windows-1.3.zip"));
        Check("a generic Windows build stays generic when the release moves on",
            InstallEngine.AssetKind("larp-v1.3.2-windows-FULL.zip")
            == InstallEngine.AssetKind("larp-v1.3.1-windows-FULL.zip")
            && InstallEngine.AssetKind("larp-v1.3.2-amd-windows-amd-FULL.zip")
               != InstallEngine.AssetKind("larp-v1.3.1-windows-FULL.zip"));

        // The mods catalogue ships with the launcher, so the tab works before the first fetch.
        var modsFile = Path.Combine(PathService.Assets, "mods-fallback.json");
        if (File.Exists(modsFile))
        {
            var catalogue = ModsCatalog.Parse(File.ReadAllText(modsFile), null);
            Check("the mods catalogue ships with enough mods to browse", catalogue.Mods.Count > 50,
                catalogue.Mods.Count + " mods");
            var kerosene = catalogue.Mods.FirstOrDefault(m => m.Id == "kerosene");
            Check("a mod carries the builds testers ran it on",
                kerosene is not null && kerosene.ForBuild("vodka") is not null
                && kerosene.ForBuild("cnf") is not null,
                kerosene is null ? "no kerosene" : string.Join(",", kerosene.Ports.Select(p => p.Build)));
        }

        // Install rules and per-port layouts: larp forks load mods from the Larp folder (not bin),
        // VIctory/darner/MiniXS from LocalAppData, and each mod picks the right release asset.
        var kRule = ModRules.For("kerosene");
        Check("mod rules ship for the catalogue",
            ModRules.For("kerosene") is not null && ModRules.For("ez-kerosene") is not null
            && ModRules.For("modmee-character-editor") is not null);
        Check("Kerosene picks the larp and victory-darner release assets",
            kRule?.Kind == "kerosene" && kRule.Assets is not null
            && kRule.Assets.TryGetValue("larp", out var kl) && kl.Contains("larp")
            && kRule.Assets.TryGetValue("victory", out var kv) && kv.Contains("victory-darner"),
            kRule?.Asset ?? "no rule");
        Check("external tools and installers are not offered as mods-folder installs",
            ModRules.For("sixm-sixm-win")?.Blocked == true && ModRules.For("hdr-larp")?.Blocked == true);
        var larpLayout = new Func<string, ModLayout>(portId =>
        {
            var dir = Path.Combine(Path.GetTempPath(), "vl-layout-" + portId + "-" + Guid.NewGuid().ToString("N"), portId);
            if (portId == "cnf") { Directory.CreateDirectory(Path.Combine(dir, "app", "bin")); File.WriteAllText(Path.Combine(dir, "app", "bin", "larp.exe"), ""); }
            if (portId == "victory") { Directory.CreateDirectory(Path.Combine(dir, "game")); File.WriteAllText(Path.Combine(dir, "game", "victory.exe"), ""); }
            if (portId == "darner") { Directory.CreateDirectory(Path.Combine(dir, "game")); File.WriteAllText(Path.Combine(dir, "game", "darner.exe"), ""); }
            if (portId == "minixs") { Directory.CreateDirectory(Path.Combine(dir, "app")); File.WriteAllText(Path.Combine(dir, "app", "MiniXS.exe"), ""); }
            if (portId == "vodka") { Directory.CreateDirectory(Path.Combine(dir, "app")); File.WriteAllText(Path.Combine(dir, "app", "vodka.exe"), ""); }
            var ls = new Settings { WorkspaceRoot = Path.GetDirectoryName(dir) };
            var l = ModLayout.For(ls, portId);
            try { Directory.Delete(Path.GetDirectoryName(dir), true); } catch { }
            return l;
        });
        var cnfLayout = larpLayout("cnf");
        Check("a larp fork's mods folder is the Larp folder's mods, with the loader in bin",
            cnfLayout.Family == "larp" && cnfLayout.ModsDir == Path.Combine(cnfLayout.AppDir, "mods")
            && cnfLayout.LoaderDir == Path.Combine(cnfLayout.AppDir, "bin") && cnfLayout.ViseDir == cnfLayout.LoaderDir,
            cnfLayout.ModsDir + " | loader " + cnfLayout.LoaderDir);
        var winLocal = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var vodkaLayout = larpLayout("vodka");
        Check("Vodka loads mods beside vodka.exe and its loader goes there too",
            vodkaLayout.ModsDir == Path.Combine(vodkaLayout.AppDir, "mods")
            && vodkaLayout.LoaderDir == vodkaLayout.AppDir,
            vodkaLayout.ModsDir + " | loader " + vodkaLayout.LoaderDir);
        var victoryLayout = larpLayout("victory");
        var darnerLayout = larpLayout("darner");
        var minixsLayout = larpLayout("minixs");
        Check("VIctory, darner and MiniXS mods folders live in LocalAppData",
            victoryLayout.ModsDir == Path.Combine(winLocal, "victory", "mods")
            && darnerLayout.ModsDir == Path.Combine(winLocal, "darner", "mods")
            && minixsLayout.ModsDir == Path.Combine(winLocal, "larp", "mods")
            && minixsLayout.LoaderDir is null,
            victoryLayout.ModsDir);

        // A custom zip installs into the port's mods folder and Remove takes exactly those files
        // away again. Runs in a temp workspace, so no real port is touched.
        var modRoot = Path.Combine(Path.GetTempPath(), "vice-mod-test-" + Guid.NewGuid().ToString("N"));
        try
        {
            var app = Path.Combine(modRoot, "modtest", "app");
            Directory.CreateDirectory(Path.Combine(app, "bin"));
            File.WriteAllText(Path.Combine(app, "bin", "larp.exe"), "");
            var source = Path.Combine(modRoot, "src");
            Directory.CreateDirectory(Path.Combine(source, "mods", "data"));
            File.WriteAllText(Path.Combine(source, "mods", "test.asi"), "asi");
            File.WriteAllText(Path.Combine(source, "mods", "data", "note.txt"), "note");
            var zip = Path.Combine(modRoot, "testmod.zip");
            System.IO.Compression.ZipFile.CreateFromDirectory(source, zip);
            var modSettings = new Settings { WorkspaceRoot = modRoot };
            var installReports = new ProgressProbe<ModInstaller.ModProgress>();
            var installed = ModInstaller.InstallCustom(modSettings, "modtest", zip, "Test mod", installReports);
            Check("a custom mod zip lands in the larp port's mods folder",
                installed.Files >= 2 && File.Exists(Path.Combine(app, "mods", "test.asi"))
                && File.Exists(Path.Combine(app, "mods", "data", "note.txt")),
                installed.Folder);
            Check("adding a custom mod reports progress",
                installReports.Reports.Any(p => p.Detail.Contains("Copying")) && installReports.Reports.Any(p => p.Detail == "Done"),
                string.Join(" | ", installReports.Reports.Select(p => p.Detail)));
            var removeReports = new ProgressProbe<ModInstaller.ModProgress>();
            var removed = ModInstaller.RemoveAsync(modSettings, "modtest", "custom-testmod", removeReports)
                .GetAwaiter().GetResult();
            Check("removing a mod deletes the files it wrote",
                removed >= 2 && !File.Exists(Path.Combine(app, "mods", "test.asi")), removed + " removed");
            Check("removing a mod reports progress",
                removeReports.Reports.Any(p => p.Detail.Contains("Removing files"))
                && removeReports.Reports.LastOrDefault()?.Detail.StartsWith("Removed") == true,
                string.Join(" | ", removeReports.Reports.Select(p => p.Detail)));
        }
        finally
        {
            try { Directory.Delete(modRoot, true); } catch { }
        }

        // VODKA refuses to start without the Direct3D 12 redist beside it, and its switch has to pick
        // the console profile; both are easy to lose in a recipe edit.
        var vodka = RunnerCatalog.Find("vodka");
        Check("VODKA installs the release's own package",
            vodka is not null && vodka.Recipe.Source.Type == "release"
            && vodka.Recipe.Source.Asset == "vodka-win64.zip",
            vodka?.Recipe.Source.Asset ?? "none");
        Check("VODKA fetches the Direct3D 12 runtime beside the executable",
            vodka?.Recipe.Prep.Files.Any(f => f.Path == "D3D12/D3D12Core.dll"
                                              && f.Sha256.Length == 64 && f.Url.Length > 0) == true,
            string.Join(",", vodka?.Recipe.Prep.Files.Select(f => f.Path) ?? Array.Empty<string>()));
        var vodkaRun = vodka?.Recipe.Files.FirstOrDefault(f => f.Path == "run-vicelauncher.cmd")?.Text ?? "";
        Check("VODKA's switch picks the console profile",
            vodkaRun.Contains("series-s") && vodkaRun.Contains("series-x")
            && vodkaRun.Contains("--execute"), vodkaRun);

        // A user's index file can hold one entry on its own, without the list around it.
        var lone = RunnerCatalog.ParseList(
            "{\"id\":\"solo\",\"repo\":\"a/b\",\"recipe\":{\"source\":{\"type\":\"release\"}}}");
        Check("a lone runner object is read",
            lone.Count == 1 && lone[0].Recipe.Source.Type == "release", lone.Count + " entry");

        var darnerRecipe = RunnerCatalog.TryRecipe("darner");
        Check("Darner follows its GitHub releases, so it can update",
            darnerRecipe is not null && darnerRecipe.Source.Type == "release"
            && darnerRecipe.Source.Asset == "darner.exe",
            darnerRecipe?.Source.Type ?? "none");

        // The gold outline belongs to the furthest-along port that can actually be installed.
        var lead = Score.FurthestAlong(new List<Effort>
        {
            new() { Id = "hosted", Percent = 99, Repo = "" },
            new() { Id = "linked", Percent = 80, Repo = "owner/linked" },
            new() { Id = "behind", Percent = 70, Repo = "owner/behind" }
        });
        Check("the gold outline skips a port with no repository", lead?.Id == "linked", lead?.Id ?? "none");
        Check("and nothing is marked when no port has a repository",
            Score.FurthestAlong(new List<Effort> { new() { Id = "hosted", Percent = 50 } }) is null);
        var goldRig = new Rig { GpuVendor = "AMD", GpuName = "test Radeon", VramGb = 16 };
        var linuxBest = new Effort { Id = "linux-best", Percent = 98, Repo = "rad:x", Platform = "linux", Gpu = new[] { "AMD" } };
        var amdNext = new Effort { Id = "amd-next", Percent = 80, Repo = "owner/amd", Gpu = new[] { "AMD" } };
        var nvBest = new Effort { Id = "nv-best", Percent = 95, Repo = "owner/nv", Gpu = new[] { "NVIDIA" } };
        Check("the gold outline skips Linux-only ports on Windows",
            Score.FurthestAlong(new[] { linuxBest, amdNext }, goldRig, windows: true)?.Id == "amd-next");
        Check("and takes the Linux-only lead on Linux",
            Score.FurthestAlong(new[] { linuxBest, amdNext }, goldRig, windows: false)?.Id == "linux-best");
        Check("the gold outline skips a wrong-vendor port",
            Score.FurthestAlong(new[] { nvBest, amdNext }, goldRig, windows: true)?.Id == "amd-next"
            && Score.FurthestAlong(new[] { nvBest, amdNext }, new Rig { GpuVendor = "NVIDIA" }, windows: true)?.Id == "nv-best");

        // A switch that is on by default needs its off value, or unchecking it changes nothing.
        var cnf = RecipeStore.Load("cnf");
        var stuck = cnf.Flags
            .Where(f => f.Kind == FlagKind.Env && f.Default == "1" && string.IsNullOrWhiteSpace(f.OffValue))
            .Select(f => f.Key).ToList();
        Check("every default-on CNF switch can be turned off", cnf.Flags.Count > 50 && stuck.Count == 0,
            string.Join(",", stuck));
        foreach (var id in new[] { "cnf", "jaxe", "leila", "whiplash-amd", "whiplash-nvidia" })
        {
            var writableRecipe = RecipeStore.TryLoad(id);
            var copied = writableRecipe?.Writable
                .Where(g => Hardlinker.GlobMatch("data/ttdb/graphics/ttdb_graphics.ttpf", g))
                .ToList() ?? new List<string>();
            Check(id + " leaves the game's data folder linked, not copied",
                writableRecipe is not null && copied.Count == 0, string.Join(",", copied));
        }

        // save manager: a slot is a zip of the save folder; the pre-made layout's "saves" folder is
        // dropped; restoring replaces the save folder rather than merging into it.
        var saveTemp = Path.Combine(Path.GetTempPath(), "vl-saves-" + Guid.NewGuid().ToString("N"));
        try
        {
            var saveSettings = new Settings
            {
                WorkspaceRoot = saveTemp,
                GameFolder = saveTemp,
                OutputFolder = Path.Combine(saveTemp, "output")
            };
            var saveRecipe = new Recipe { Id = "test", Saves = "game/Saves" };
            try { Directory.Delete(SaveManager.Root(saveSettings, "test"), true); } catch { }
            var saveDir = SaveManager.SaveFolder(saveSettings, "test", saveRecipe);
            Directory.CreateDirectory(Path.Combine(saveDir, "profile"));
            File.WriteAllText(Path.Combine(saveDir, "profile", "one.dat"), "one");

            var kept = SaveManager.Capture(saveSettings, "test", saveRecipe, "First save", "a note");
            Check("the save manager keeps the save folder as a named slot",
                SaveManager.Slots(saveSettings, "test").Count == 1
                && File.Exists(Path.Combine(SaveManager.Root(saveSettings, "test"), kept.Archive)), kept.Archive);

            var premadeZip = Path.Combine(saveTemp, "premade.zip");
            using (var archive = ZipFile.Open(premadeZip, ZipArchiveMode.Create))
            {
                var entry = archive.CreateEntry("saves/profile/two.dat");
                using var writer = new StreamWriter(entry.Open());
                writer.Write("two");
            }
            var added = SaveManager.Import(saveSettings, "test", premadeZip, "Chapter 3 - Start", "");
            using (var archive = ZipFile.OpenRead(Path.Combine(SaveManager.Root(saveSettings, "test"), added.Archive)))
                Check("a pre-made archive's saves folder is dropped",
                    archive.Entries.Any(e => e.FullName == "profile/two.dat")
                    && archive.Entries.All(e => !e.FullName.StartsWith("saves/")));

            SaveManager.Rename(saveSettings, "test", kept, "Renamed", "new note");
            Check("a slot can be renamed",
                SaveManager.Slots(saveSettings, "test").Any(s => s.Name == "Renamed" && s.Note == "new note"));

            SaveManager.Apply(saveSettings, "test", saveRecipe, added, _ => { });
            Check("restoring replaces the save folder",
                File.Exists(Path.Combine(saveDir, "profile", "two.dat"))
                && !File.Exists(Path.Combine(saveDir, "profile", "one.dat")), saveDir);

            SaveManager.Delete(saveSettings, "test", kept);
            Check("a deleted slot leaves the library",
                SaveManager.Slots(saveSettings, "test").Count == 1);

            var bundled = SaveManager.Premades("no-such-port");
            Check("pre-made saves ship with every port",
                bundled.Count >= 11 && bundled.Any(p => p.Name == "100% Story")
                && bundled.Any(p => p.Name == "Modded Starter - Maxed Everything"),
                string.Join(", ", bundled.Take(3).Select(p => p.Name)));

            // A save another port keeps can be copied here, and it arrives under its own name.
            var other = SaveManager.Import(saveSettings, "test-other", premadeZip, "Other port save",
                "kept as named");
            var offered = SaveManager.OtherSlots(saveSettings, "test");
            var picked = offered.FirstOrDefault(e => e.PortId == "test-other" && e.Slot.Id == other.Id);
            Check("another port's saves are offered with their names",
                picked is not null && picked.Slot.Name == "Other port save",
                string.Join(", ", offered.Take(3).Select(e => e.PortName + "/" + e.Slot.Name)));
            if (picked is not null)
            {
                var copy = SaveManager.AddFromOther(saveSettings, "test", picked);
                Check("copying one keeps its name and note",
                    copy.Name == "Other port save" && copy.Note == "kept as named"
                    && SaveManager.Slots(saveSettings, "test").Any(s => s.Id == copy.Id));
            }

            // Session reports: the frame-time parser, the two-minute warm-up, and the bands.
            var parsed = SessionParser.Parse(
                "INFO victory_gpu::frame_times: frame times: 687 frames, median 33.3 ms, p95 40.0, p99 50.0, longest 60",
                125);
            Check("a victory frame-time line becomes a sample",
                parsed is { } victory && Math.Abs(victory.Fps - 30.03) < 0.05
                && Math.Abs(victory.Low5!.Value - 25) < 0.05
                && Math.Abs(victory.Low1!.Value - 20) < 0.05, parsed?.ToString() ?? "none");
            var larp = SessionParser.Parse(" 73.0 fps, 13.7 ms/frame (0.1 ms preparing)", 130);
            Check("a larp fps line becomes a sample",
                larp is { } larpSample && Math.Abs(larpSample.Fps - 73) < 0.01, larp?.ToString() ?? "none");

            var titled = SessionParser.ParseTitle("Americas | larp 75 fps 13.3 ms/frame", 42);
            Check("the frame rate in the game window's title becomes a sample",
                titled is { } titleSample && Math.Abs(titleSample.Fps - 75) < 0.01
                && Math.Abs(titleSample.At - 42) < 0.01,
                titled?.ToString() ?? "none");

            var overLarp = SessionParser.Parse(" 650 fps, 1.5 ms/frame", 131);
            var overTitle = SessionParser.ParseTitle("Americas | larp 501 fps 2.0 ms/frame", 43);
            var overVictory = SessionParser.Parse(
                "frame times: 687 frames, median 1.0 ms, p95 1.2 ms, p99 1.5 ms", 126);
            var atCap = SessionParser.Parse(" 500 fps, 2.0 ms/frame", 131);
            var capStats = SessionStats.Compute(new[]
            {
                new FrameSample(1, 800, null, null, 0), new FrameSample(2, 60, null, null, 0)
            }, 10, 0);
            Check("FPS above 500 are not tracked",
                overLarp is null && overTitle is null && overVictory is null
                && atCap is { } cap && Math.Abs(cap.Fps - 500) < 0.01
                && Math.Abs(capStats.AvgFps - 60) < 0.01,
                $"cap={atCap?.Fps}, stats={capStats.AvgFps:0.0}");

            // Screenshots: the interval the player sets is clamped to something usable, and the
            // board takes at most five from one share.
            Check("the screenshot interval stays between 15 seconds and two hours",
                Math.Abs(SessionShots.IntervalSeconds(0.01) - 15) < 0.001
                && Math.Abs(SessionShots.IntervalSeconds(5) - 300) < 0.001
                && Math.Abs(SessionShots.IntervalSeconds(9999) - 7200) < 0.001,
                SessionShots.IntervalSeconds(0.01).ToString("0"));
            Check("a share carries at most five screenshots", SessionShots.UploadMax == 5);
            Check("a port report cannot be shared with anonymous sharing off",
                !BoardClient.CanShare(new Settings { ShareData = false })
                && !BoardClient.CanShare(new Settings())
                && BoardClient.CanShare(new Settings { ShareData = true }));

            // A wrapper-based port runs the game as a child: its memory is the whole tree, not the
            // few MB the wrapper itself holds.
            var treeBytes = GameWindow.TreeWorkingSet(Environment.ProcessId);
            Check("a port's peak memory covers the processes it starts", treeBytes > 0,
                treeBytes.ToString());

            Check("an HTTP proxy is accepted",
                AppProxy.IsValid("http://127.0.0.1:8080")
                && AppProxy.IsValid("127.0.0.1:3128"));
            Check("a proxy that is not an HTTP proxy is refused",
                !AppProxy.IsValid("https://proxy.example:8443")
                && !AppProxy.IsValid("socks5://127.0.0.1:1080")
                && !AppProxy.IsValid("ftp://127.0.0.1:21")
                && !AppProxy.IsValid("http://"));

            // The address the handler is handed, and the login split out of it.
            AppProxy.Apply(new Settings
            {
                ProxyEnabled = true,
                ProxyUrl = "http://user:p%40ss@127.0.0.1:8080"
            });
            var proxied = AppProxy.Instance.GetProxy(new Uri("https://example.com"));
            var login = AppProxy.Instance.Credentials as System.Net.NetworkCredential;
            Check("the chosen proxy is what HttpClient uses",
                proxied == new Uri("http://127.0.0.1:8080"), proxied.ToString());
            Check("a proxy login is kept out of the address",
                login is { UserName: "user", Password: "p@ss" },
                login is null ? "no login" : login.UserName);
            AppProxy.Apply(new Settings());
            var direct = AppProxy.Instance.GetProxy(new Uri("https://example.com/api"));
            Check("with no proxy chosen the request goes direct",
                AppProxy.Instance.IsBypassed(new Uri("https://example.com/api"))
                && direct == new Uri("https://example.com/api"), direct.ToString());

            var stats = SessionStats.Compute(new List<FrameSample>
            {
                new(0, 5, null, null, 0), new(60, 5, null, null, 0),       // warm-up, left out
                new(121, 20, null, null, 0), new(131, 40, null, null, 0), new(141, 60, null, null, 0)
            }, 151);
            Check("the first two minutes are left out of a session",
                Math.Abs(stats.MeasuredSeconds - 31) < 0.1 && stats.AvgFps > 39,
                $"{stats.MeasuredSeconds} s, {stats.AvgFps:0.#} fps");
            Check("the bands add up to the measured time",
                Math.Abs(stats.Bands.Sum(b => b.Seconds) - 30) < 1.5,
                string.Join(", ", stats.Bands.Select(b => b.Label + ":" + b.Seconds)));

            var shortSession = SessionStats.Compute(new List<FrameSample>
            {
                new(2, 10, null, null, 0), new(12, 20, null, null, 0), new(22, 30, null, null, 0)
            }, 32);
            Check("a session shorter than the warm-up keeps every reading",
                shortSession.WholeSession && Math.Abs(shortSession.AvgFps - 20) < 0.1
                && Math.Abs(shortSession.MeasuredSeconds - 32) < 0.1,
                $"{shortSession.WholeSession}, {shortSession.AvgFps:0.#} fps, {shortSession.MeasuredSeconds} s");
            var frozen = SessionStats.Compute(new List<FrameSample>
            {
                new(121, 0, null, null, 0), new(122, 60, null, null, 0), new(123, 60, null, null, 0)
            }, 124);
            Check("a frozen second counts against the average",
                frozen.AvgFps < 59 && frozen.Bands[0].Seconds >= 0.9,
                $"{frozen.AvgFps:0.#} fps, {string.Join(", ", frozen.Bands.Select(b => b.Label + ":" + b.Seconds))}");

            var reportSettings = saveSettings;
            var stored = new SessionReport
            {
                Id = "selftest-report", PortId = "selftest-sessions", PortName = "Test port",
                Started = DateTimeOffset.Now, Seconds = 300, AvgFps = 30,
                Samples = new List<FrameSample> { new(130, 30, null, null, 1) }
            };
            SessionStore.Save(reportSettings, stored);
            var reloaded = SessionStore.Load(reportSettings, "selftest-sessions", "selftest-report");
            Check("a session report round-trips with its samples",
                reloaded?.PortName == "Test port" && reloaded.Samples.Count == 1 && reloaded.AvgFps == 30);
            try { Directory.Delete(SessionStore.Root(reportSettings, "selftest-sessions"), true); } catch { }

            // Automatic save backups: the newest N kept, and one restores into the port.
            SaveManager.Backup(saveSettings, "test", saveRecipe, "before play", 2);
            SaveManager.Backup(saveSettings, "test", saveRecipe, "after play", 2);
            var auto = SaveManager.Backup(saveSettings, "test", saveRecipe, "before play", 2);
            Check("automatic save backups keep the newest few",
                auto is not null && SaveManager.AutoBackups(saveSettings, "test").Count == 2,
                string.Join(", ", SaveManager.AutoBackups(saveSettings, "test").Select(b => b.Reason)));
            var autoDir = SaveManager.AutoBackups(saveSettings, "test");
            if (autoDir.Count > 0)
            {
                SaveManager.ApplyAuto(saveSettings, "test", saveRecipe, autoDir[0], _ => { });
                Check("an automatic backup restores into the save folder",
                    File.Exists(Path.Combine(saveDir, "profile", "two.dat")), saveDir);
            }
        }
        finally
        {
            try { Directory.Delete(saveTemp, true); } catch { }
            try { Directory.Delete(SaveManager.Root(new Settings(), "test"), true); } catch { }
            try { Directory.Delete(SaveManager.Root(new Settings(), "test-other"), true); } catch { }
        }

        // Playtime is shown in hours and minutes, never as a bare seconds count.
        Check("playtime reads as hours and minutes",
            PortState.FormatPlaytime(45) == "\u2013" && PortState.FormatPlaytime(600) == "10 min"
            && PortState.FormatPlaytime(3 * 3600 + 24 * 60) == "3.4 h"
            && PortState.FormatPlaytime(12 * 3600) == "12 h",
            PortState.FormatPlaytime(3 * 3600 + 24 * 60));

        // The port keeps its own settings in victory-settings.txt (its F1 menu). Passing a value here
        // overrides that file on every launch, which is what made a changed setting look unsaved.
        var vn = RecipeStore.Load("victory-nvidia");
        var vnArgs = Runner.BuildArgs(vn, vn.Flags, @"C:\g", @"C:\g\game.exe");
        Check("victory-nvidia passes no --set until one is chosen",
            !vnArgs.Contains("--set"), vnArgs);
        var chosen = vn.Flags.Select(f => new FlagOption
        {
            Key = f.Key, Kind = f.Kind, IsChecked = true, Value = "0"
        }).ToList();
        var chosenArgs = Runner.BuildArgs(vn, chosen, @"C:\g", @"C:\g\game.exe");
        Check("and passes it once it is", chosenArgs.Contains("--set VICTORY_BVH_BUILDER=0"), chosenArgs);
        var empty = new[] { new FlagOption { Key = "--set X={value}", Kind = FlagKind.Value, IsChecked = true, Value = " " } };
        Check("an empty value is not passed at all",
            Runner.BuildArgs(new Recipe { Run = new RunSpec { Args = "play" } }, empty, "g", null) == "play",
            Runner.BuildArgs(new Recipe { Run = new RunSpec { Args = "play" } }, empty, "g", null));

        // The Suggest button opens GitHub's issue form with a title, a body and the suggestion label.
        var suggest = Suggestions.Url("Add a thing", "It should do X & Y", "1.1.0", "Windows 11");
        Check("suggestion opens the prefilled issue form",
            suggest.StartsWith("https://github.com/LuckyHead11/ViceLauncher/issues/new?labels=enhancement&title=",
                StringComparison.Ordinal), suggest);
        Check("suggestion is labelled an enhancement", suggest.Contains("labels=enhancement"));
        Check("suggestion title starts with its marker",
            suggest.Contains("title=%5BSuggestion%5D%20Add%20a%20thing"), suggest);
        Check("a title that already has the marker is not marked twice",
            Suggestions.Url("[Suggestion] Two", "b", "1", "w").Contains("title=%5BSuggestion%5D%20Two") &&
            !Suggestions.Url("[Suggestion] Two", "b", "1", "w").Contains("%5BSuggestion%5D%20%5BSuggestion%5D"));
        Check("suggestion body is encoded", suggest.Contains("X%20%26%20Y"));
        Check("suggestion names the app and version", suggest.Contains("ViceLauncher%201.1.0"));
        var longSuggestion = Suggestions.Url("t", new string('x', 5000), "1.1.1", "Windows");
        Check("a very long suggestion is capped", longSuggestion.Length < 9000, longSuggestion.Length + " chars");

        // The Visual C++ route: the classifier marks it, and the launcher carries the runtime for
        // the no-permission answer.
        var missingLib = FailureClassifier.Classify(unchecked((int)0xC0000135), "");
        Check("a missing DLL is marked as the Visual C++ runtime", missingLib.NeedsVcRuntime, missingLib.Reason);
        Check("the launcher carries the runtime for the no-permission answer", VcRuntime.CanDeployLocal,
              Path.Combine(PathService.Assets, "Redist"));

        var vcProbe = Path.Combine(Path.GetTempPath(), "vl-vc-" + Guid.NewGuid().ToString("N")[..6]);
        Directory.CreateDirectory(vcProbe);
        var placed = VcRuntime.DeployLocal(vcProbe);
        Check("and copies it beside the port",
              placed.Count == VcRuntime.Files.Length && File.Exists(Path.Combine(vcProbe, "vcruntime140.dll")),
              placed.Count + " files");
        Check("a file with no signature is not accepted as Microsoft's",
              !VcRuntime.IsSignedByMicrosoft(Path.Combine(vcProbe, "not-there.dll")));
        Directory.Delete(vcProbe, true);

        // A port that has never launched has no exe in its state, so the runtime has to find the
        // folder the port runs from instead of giving up.
        var wsRoot = Path.Combine(Path.GetTempPath(), "vl-ws-" + Guid.NewGuid().ToString("N")[..6]);
        var gameFolder = Path.Combine(wsRoot, "hails-port", "game");
        Directory.CreateDirectory(gameFolder);
        var vcSettings = new Settings { WorkspaceRoot = wsRoot };
        Check("the runtime lands in the port's game folder when the exe is unknown",
              VcRuntime.TargetFolder(vcSettings, "hails-port", new PortState()) == gameFolder,
              VcRuntime.TargetFolder(vcSettings, "hails-port", new PortState()) ?? "null");
        Check("and says so when the port has no folder at all",
              VcRuntime.TargetFolder(vcSettings, "not-installed", new PortState()) is null);
        Directory.Delete(wsRoot, true);

        // A port the launcher downloads from a fixed address: the update check compares the kept
        // archive with the recipe's checksum, never with the repository's latest commit. Comparing
        // it to a commit is what kept "Update now" on screen after the update had been installed.
        var urlPort = Path.Combine(root, "url-port");
        var urlArchive = Path.Combine(urlPort, "archive");
        Directory.CreateDirectory(urlArchive);
        var urlFile = Path.Combine(urlArchive, "build.zip");
        File.WriteAllText(urlFile, "build one");
        var urlRecipe = new Recipe
        {
            Id = "url-port",
            Repo = "owner/repo",
            Source = new SourceSpec
            {
                Type = "url",
                Url = "https://example.com/v1/build.zip",
                Sha256 = Checksums.Sha256(urlFile)
            }
        };
        var urlState = new PortState { Phase = "Ready", InstalledRef = "board:build.zip" };
        var urlStatus = UpdateChecker.UrlStatus(urlRecipe, urlPort, urlState);
        Check("a downloaded port is current when its archive matches the recipe",
            urlStatus is { Available: false }, urlStatus?.VersionLine ?? "null");
        Check("its update check names the download, not a commit",
            urlStatus?.LatestRef == "build.zip", urlStatus?.LatestRef ?? "null");
        File.WriteAllText(urlFile, "build two");
        Check("a different download in the recipe is an update",
            UpdateChecker.UrlStatus(urlRecipe, urlPort, urlState) is { Available: true });
        var noDigest = new Recipe
        {
            Id = "url-port",
            Repo = "owner/repo",
            Source = new SourceSpec { Type = "url", Url = "https://example.com/v1/build.zip" }
        };
        Check("without a checksum no update is invented",
            UpdateChecker.UrlStatus(noDigest, urlPort, urlState) is null);
        Check("checking a url port never reaches the repository",
            UpdateChecker.CheckAsync(new Effort { Id = "url-port", Name = "URL port" },
                urlRecipe, urlState, urlPort, System.Threading.CancellationToken.None)
                .GetAwaiter().GetResult() is { Available: true });

        // Release notes: the Play screen gets plain text, without markdown headings or the asset table.
        var note = new ReleaseNote("v9.9.9", "ViceLauncher 9.9.9", DateTime.UtcNow,
            "## ViceLauncher 9.9.9\n\nThe **big** one.\n\n## Downloads\n\n| Build | File |", "https://example.invalid/");
        Check("release notes lose markdown headings", !note.BodyText.Contains("##"), note.BodyText);
        Check("release notes stop before the download table",
            !note.BodyText.Contains("Downloads") && !note.BodyText.Contains("Build | File"), note.BodyText);
        Check("the first line becomes the summary", note.Summary == "ViceLauncher 9.9.9", note.Summary);

        // A recipe that runs a project's own .cmd launcher (LARP) goes through cmd.exe.
        var script = Runner.ScriptHost(@"C:\Games\Larp\series-s.cmd", "");
        Check("a .cmd launcher runs through cmd.exe", script.File.Equals("cmd.exe", StringComparison.OrdinalIgnoreCase)
              && script.Args.Contains("series-s.cmd"), script.File + " " + script.Args);
        var plain = Runner.ScriptHost(@"C:\Games\Larp\bin\larp.exe", "run game.exe");
        Check("an executable is left as it is", plain.File.EndsWith("larp.exe", StringComparison.OrdinalIgnoreCase)
              && plain.Args == "run game.exe", plain.File + " " + plain.Args);

        Directory.Delete(root, true);

        // Shaders are warm for a build, not for ever: an update makes the note say so.
        var warm = new PortState { Phase = "Ready", InstalledRef = "v2" };
        Check("a fresh install has no shader note", !ShaderStatus.Prepared(warm) && !ShaderStatus.Stale(warm));
        warm.ShadersPreparedFor = "v2";
        warm.ShadersPreparedAt = DateTime.UtcNow;
        Check("shaders prepared for this build are not stale",
            ShaderStatus.Prepared(warm) && !ShaderStatus.Stale(warm));
        warm.InstalledRef = "v3";
        Check("an updated build makes them stale", ShaderStatus.Stale(warm));

        // The star ask: a short look must never trigger it, and it must never come back once asked.
        Check("a star is asked for after a real session",
            StarAsk.Due(TimeSpan.FromMinutes(30), false) && !StarAsk.Due(TimeSpan.FromMinutes(2), false));
        Check("a star is never asked twice", !StarAsk.Due(TimeSpan.FromMinutes(30), true));
        Check("the star link is the project", StarAsk.Url == "https://github.com/" + Suggestions.Repo, StarAsk.Url);

        // Failure classification: a crash in the port must never point the user at our tracker.
        var breakpoint = FailureClassifier.Classify(-2147483645, "");
        Check("0x80000003 with no output is the port", breakpoint.Kind == FailureKind.Port && !breakpoint.OfferIssue,
            breakpoint.Reason);

        var withCrashReporter = FailureClassifier.Classify(-2147483645,
            "INFO title: BacktraceBreakpad:c:\\code\\xbox\\breakpad\\src\\src\\common\\windows\\http_upload.cc:488");
        Check("the port's own crash reporter marks it as the port",
            withCrashReporter.Kind == FailureKind.Port && !withCrashReporter.OfferIssue, withCrashReporter.Reason);

        var accessViolation = FailureClassifier.Classify(unchecked((int)0xC0000005), "");
        Check("0xC0000005 is the port", accessViolation.Kind == FailureKind.Port, accessViolation.Reason);

        var unknownStatus = FailureClassifier.Classify(unchecked((int)0xC0000001), "something broke");
        Check("an unlisted NTSTATUS code is still the port", unknownStatus.Kind == FailureKind.Port &&
              !unknownStatus.OfferIssue, unknownStatus.Reason);

        var missingDll = FailureClassifier.Classify(unchecked((int)0xC0000135), "");
        Check("a missing DLL stays an environment problem", missingDll.Kind == FailureKind.Environment &&
              !missingDll.OfferIssue, missingDll.Reason);

        var archives = FailureClassifier.Classify(1,
            "Error: 2 of the game's archives are not beside C:\\p\\game: levels.rpf; shaders.rpf. The title stops without them.");
        Check("a missing-archive stop names the archives",
            archives.Kind == FailureKind.Port && archives.Reason.Contains("archives") &&
            archives.Advice.Contains("Repair install"), archives.Reason);

        var outOfMemory = FailureClassifier.Classify(unchecked((int)0xC0000409),
            "memory allocation of 7154020 bytes failed\nnote: run with `RUST_BACKTRACE=1`");
        Check("a failed allocation is named as memory pressure",
            outOfMemory.Kind == FailureKind.Port && outOfMemory.Reason.Contains("memory") &&
            outOfMemory.Explanation.Contains("6 MB"), outOfMemory.Reason);

        Check("a game archive counts as damage", InstallEngine.IsGameAsset("pack\\story000\\story000.rpf"));
        Check("a game executable counts as damage", InstallEngine.IsGameAsset("game_scarlett_master.exe"));
        Check("a mod's state file does not", !InstallEngine.IsGameAsset("RTXMFG-Universal.status.json"));

        // The report behind issue #22: a laptop RTX 5070 Ti, a minidump written by the port's own
        // handler, frames in victory-image-*.dll, exit 0x80000003 and a blocked Backtrace upload.
        var crashReport =
            "INFO victory_hle::modules::net: HTTP connection blocked destination=submit.backtrace.io:443\n" +
            "  #0  victory-image-b99f876b74d4a77f.dll+0x247af2d\n" +
            "  #1  victory-image-b99f876b74d4a77f.dll+0x2479430\n" +
            "  #8  KERNEL32.DLL+0x2dda7\n" +
            "title file opened path=\"C:\\Users\\azrul\\AppData\\Local\\victory\\data\\7952987A\\temp\\\\324579f6-6cc6.dmp\"\n" +
            "title: BacktraceBreakpad:c:\\code\\xbox\\breakpad\\src\\src\\common\\windows\\http_upload.cc:48";
        var crasher = FailureClassifier.Classify(unchecked((int)0x80000003), crashReport);
        Check("a crash in the port's own image is named by its module",
              crasher.Kind == FailureKind.Port && crasher.Reason.Contains("victory-image-b99f876b74d4a77f.dll"),
              crasher.Reason);
        Check("and the dump it wrote is quoted back",
              crasher.Explanation.Contains("324579f6-6cc6.dmp"), crasher.Explanation);
        Check("the blocked Backtrace upload is called a consequence",
              crasher.Explanation.Contains("not its cause"), crasher.Explanation);
        Check("and no launcher issue is offered", !crasher.OfferIssue);

        var dumpOnly = FailureClassifier.Classify(unchecked((int)0xC0000005),
            "crash handler wrote \"D:\\x\\abc.dmp\"");
        Check("a dump without frames is still the port crashing",
              dumpOnly.Kind == FailureKind.Port && dumpOnly.Reason.Contains("dump"), dumpOnly.Reason);

        // The CachyOS report: exit 29, frames inside the port's image, and the port's own WER crash log
        // (on Linux under Wine, so the path keeps its drive letter). The advice must ask for that file
        // and must not call a desktop card a laptop.
        const string werReport =
            "  #12 victory-image-b99f876b74d4a77f-p2f9ea84c.dll+0x4ec11ed\n" +
            "  #17 KERNEL32.DLL+0x11719\n" +
            "INFO title: WER - Saving t:\\victory-20261129-223735-212.crash.log - 2701 bytes";
        var wer = FailureClassifier.Classify(29, werReport);
        Check("a crash with a WER log names the module",
              wer.Kind == FailureKind.Port && wer.Reason.Contains("victory-image-"), wer.Reason);
        Check("and quotes the crash log", wer.Explanation.Contains("victory-20261129-223735-212.crash.log"),
              wer.Explanation);
        Check("and asks for it without saying laptop",
              wer.Advice.Contains("that crash log") &&
              !wer.Advice.Contains("laptop", StringComparison.OrdinalIgnoreCase), wer.Advice);

        // Filing a port crash on the launcher's tracker must arrive with the form filled in.
        var crashUrl = ErrorReporter.PortCrashUrl(
            new Effort { Name = "VIctory-NVIDIA" }, 29, "  #1 victory-image-x.dll+0x1\nWER", new Settings(), rig);
        Check("the port-crash form is prefilled by field",
              crashUrl.Contains("template=port-crash.yml") && crashUrl.Contains("&code=29%20%280x0000001D%29"),
              crashUrl);
        Check("and carries the log and the PC", crashUrl.Contains("&log=") && crashUrl.Contains("&system="));
        var longCrashLog = string.Join("\n", Enumerable.Range(0, 80).Select(i => $"line {i:000} " + new string('x', 60))) +
                           "\nLAST CRASH LINE";
        var longCrashUrl = ErrorReporter.PortCrashUrl(new Effort { Name = "X" }, 5, longCrashLog, new Settings(), rig);
        Check("a long port-crash log keeps the newest lines",
            longCrashUrl.Contains(Uri.EscapeDataString("LAST CRASH LINE"))
            && !longCrashUrl.Contains(Uri.EscapeDataString("line 000")),
            "last line kept=" + longCrashUrl.Contains(Uri.EscapeDataString("LAST CRASH LINE")));

        var selfExit = FailureClassifier.Classify(3, "could not open shaders.rpf");
        Check("a small exit code is the port stopping itself", selfExit.Kind == FailureKind.Port, selfExit.Reason);
        var dmcaInstall = FailureClassifier.ClassifyInstall(
            "fatal: unable to access 'https://github.com/lobomfz/VIctory-xmem.git/': The requested URL returned error: 403\n" +
            "remote: Repository unavailable due to DMCA takedown.");
        Check("a DMCA install failure is named instead of a rate limit",
            dmcaInstall.Kind == FailureKind.Environment && dmcaInstall.Reason.Contains("DMCA"), dmcaInstall.Reason);
        var restricted = FailureClassifier.ClassifyInstall("Response status code does not indicate success: 451 (Unknown).");
        Check("HTTP 451 names a legal restriction without offering a launcher issue",
            restricted.Kind == FailureKind.Environment && restricted.Reason.Contains("451") && !restricted.OfferIssue,
            restricted.Reason);
        Check("the download error also identifies HTTP 451",
            FailureClassifier.ClassifyInstall("The download failed: HTTP 451 Unknown.").Reason.Contains("451"));
        Check("451 in a file name is not an HTTP status",
            FailureClassifier.ClassifyInstall("unexpected reply for build-451.zip").OfferIssue, "build-451.zip");

        // The running row's turning outline: a template trigger and a storyboard aimed by name at a
        // brush's transform. Animations only tick in a rendered window, so the probe needs one; it is
        // parked off the desktop and closed at once.
        System.Windows.Window? host = null;
        try
        {
            var probe = new RunningProbe { IsRunning = true };
            var item = new System.Windows.Controls.ListBoxItem
            {
                Style = (System.Windows.Style)System.Windows.Application.Current.FindResource("PortRow"),
                DataContext = probe,
                Content = "probe"
            };
            host = new System.Windows.Window
            {
                Width = 640,
                Height = 120,
                Left = -4000,
                Top = -4000,
                WindowStyle = System.Windows.WindowStyle.None,
                ShowInTaskbar = false,
                ShowActivated = false,
                Content = item
            };
            host.Show();
            host.UpdateLayout();

            var ring = item.Template?.FindName("ring", item) as System.Windows.Controls.Border;
            Check("a running row is outlined", ring is not null &&
                  ring.Visibility == System.Windows.Visibility.Visible,
                  ring is null ? "no ring in the template" : ring.Visibility.ToString());

            var spinner = item.Template?.FindName("spin", item) as System.Windows.Media.RotateTransform;
            var before = spinner?.Angle ?? 0;
            Pump(450);
            Check("and the outline stays static (no perpetual spin)", spinner is null ||
                  Math.Abs(spinner.Angle - before) <= 0.01,
                  spinner is null ? "static outline" : $"{before:0.#} -> {spinner.Angle:0.#}");

            probe.IsRunning = false;
            Pump(150);
            Check("and the outline goes when it stops",
                  ring is null || ring.Visibility != System.Windows.Visibility.Visible,
                  ring?.Visibility.ToString() ?? "no ring");
        }
        catch (Exception ex)
        {
            Check("the running row's outline animates without throwing", false, ex.Message);
        }
        finally
        {
            host?.Close();
        }

        // A tracker names a build it cannot host: the card must say private, not offer an install.
        Check("a tracker's private build is named as one",
              Effort.LooksPrivate("kelvaroq (private)") && !Effort.LooksPrivate("VODKA"),
              "kelvaroq (private)");

        // A failed update must leave a working install playable: its downloads and checksums fail
        // before anything on disk changes, so Play cannot disappear with the old build still there.
        var exe = Path.Combine(Path.GetTempPath(), "vl-failinstall-" + Guid.NewGuid().ToString("N") + ".exe");
        File.WriteAllText(exe, "stub");
        var worked = new PortState { Phase = "Ready", Exe = exe, InstalledAt = DateTime.UtcNow };
        worked.FailInstall("checksum mismatch", "Ready");
        Check("a failed update keeps the working build playable",
              worked.IsReady && worked.CanLaunch && worked.LastError == "checksum mismatch", worked.Phase);
        var missing = new PortState { Phase = "Ready", Exe = exe + ".gone" };
        missing.FailInstall("checksum mismatch", "Ready");
        Check("a failure with no build behind it is a failed install", missing.Phase == "Failed", missing.Phase);
        var fresh = new PortState { Phase = "NotInstalled" };
        fresh.FailInstall("no game folder", "NotInstalled");
        Check("a failed first install stays failed", fresh.Phase == "Failed", fresh.Phase);
        try { File.Delete(exe); } catch { }

        // MCP server: loopback handshake, tool list/call, notifications and Host rejection.
        try
        {
            var probe = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
            probe.Start();
            var mcpPort = ((System.Net.IPEndPoint)probe.LocalEndpoint).Port;
            probe.Stop();
            using var mcp = new McpServer((name, _) =>
            {
                if (name == "explode") throw new InvalidOperationException("boom");
                return name == "get_app_state" ? "{\"stub\":true}" : "ok";
            });
            var started = mcp.Start(mcpPort);
            Check("mcp server starts on a loopback port", started, started ? mcp.Url : mcp.LastError);
            if (started)
            {
                using var handler = new System.Net.Http.HttpClientHandler { UseProxy = false };
                using var http = new System.Net.Http.HttpClient(handler) { Timeout = TimeSpan.FromSeconds(10) };

                System.Net.Http.HttpResponseMessage Post(string body, string path = "/mcp", string? host = null)
                {
                    var req = new System.Net.Http.HttpRequestMessage(System.Net.Http.HttpMethod.Post,
                        $"http://127.0.0.1:{mcpPort}{path}");
                    req.Content = new System.Net.Http.StringContent(body, System.Text.Encoding.UTF8, "application/json");
                    req.Headers.TryAddWithoutValidation("Accept", "application/json, text/event-stream");
                    if (host is not null) req.Headers.Host = host;
                    return http.SendAsync(req).GetAwaiter().GetResult();
                }

                string Rpc(string body, string path = "/mcp")
                {
                    using var res = Post(body, path);
                    return res.Content.ReadAsStringAsync().GetAwaiter().GetResult();
                }

                var init = Rpc("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{},\"clientInfo\":{\"name\":\"selftest\",\"version\":\"1\"}}}");
                using (var doc = System.Text.Json.JsonDocument.Parse(init))
                {
                    var mcpRoot = doc.RootElement;
                    var mcpResult = mcpRoot.TryGetProperty("result", out var r) ? r : default;
                    Check("mcp initialize echoes the protocol and names the server",
                        mcpResult.ValueKind == System.Text.Json.JsonValueKind.Object
                        && mcpResult.GetProperty("protocolVersion").GetString() == "2025-06-18"
                        && mcpResult.GetProperty("serverInfo").GetProperty("name").GetString() == "ViceLauncher",
                        init.Length > 160 ? init[..160] : init);
                }

                using (var noteRes = Post("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}"))
                {
                    var noteBody = noteRes.Content.ReadAsStringAsync().GetAwaiter().GetResult();
                    Check("mcp notification is accepted with 202 and no body",
                        (int)noteRes.StatusCode == 202 && noteBody.Length == 0, $"{(int)noteRes.StatusCode} '{noteBody}'");
                }

                var list = Rpc("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}");
                using (var doc = System.Text.Json.JsonDocument.Parse(list))
                {
                    var tools = doc.RootElement.GetProperty("result").GetProperty("tools").EnumerateArray()
                        .Select(t => t.GetProperty("name").GetString() ?? "").ToList();
                    var wanted = new[] { "get_app_state", "list_ports", "get_port", "select_port", "install_port",
                        "fix_port", "verify_port", "launch_port", "stop_port", "cancel_task", "read_console",
                        "read_logs", "get_console_stats", "refresh_ports", "get_settings", "set_setting" };
                    var missingTools = wanted.Where(w => !tools.Contains(w)).ToList();
                    Check("mcp tools/list exposes the launcher tool set",
                        missingTools.Count == 0 && tools.Count == wanted.Length,
                        missingTools.Count > 0 ? "missing " + string.Join(",", missingTools) : $"count={tools.Count}");
                }

                var call = Rpc("{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"get_app_state\",\"arguments\":{}}}");
                using (var doc = System.Text.Json.JsonDocument.Parse(call))
                {
                    var mcpResult = doc.RootElement.GetProperty("result");
                    var text = mcpResult.GetProperty("content")[0].GetProperty("text").GetString() ?? "";
                    Check("mcp tools/call returns the tool's text",
                        mcpResult.GetProperty("isError").GetBoolean() == false && text.Contains("stub"), text);
                }

                var failed = Rpc("{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"explode\",\"arguments\":{}}}");
                using (var doc = System.Text.Json.JsonDocument.Parse(failed))
                {
                    var mcpResult = doc.RootElement.GetProperty("result");
                    var text = mcpResult.GetProperty("content")[0].GetProperty("text").GetString() ?? "";
                    Check("mcp tool errors come back as isError results",
                        mcpResult.GetProperty("isError").GetBoolean() && text.Contains("boom"), text);
                }

                using (var badHost = Post("{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}", host: "evil.example"))
                    Check("mcp rejects a non-loopback Host header", (int)badHost.StatusCode == 403,
                        ((int)badHost.StatusCode).ToString());
                using (var badPath = Post("{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"ping\"}", path: "/other"))
                    Check("mcp serves only /mcp", (int)badPath.StatusCode == 404, ((int)badPath.StatusCode).ToString());

                var unknown = Rpc("{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"nope\"}");
                using (var doc = System.Text.Json.JsonDocument.Parse(unknown))
                    Check("mcp unknown methods return -32601",
                        doc.RootElement.GetProperty("error").GetProperty("code").GetInt32() == -32601, unknown);
            }
            mcp.Stop();
            Check("mcp server stops cleanly", !mcp.Running);
        }
        catch (Exception ex)
        {
            Check("mcp server self-test runs", false, ex.Message);
        }

        lines.Add("");
        lines.Add(failures == 0 ? "ALL PASS" : failures + " FAILED");
        Directory.CreateDirectory(PathService.LocalRoot);
        File.WriteAllLines(PathService.SelfTestLog, lines);
        return failures;
    }

    /// <summary>Lets the dispatcher and the animation clock run for a moment.</summary>
    private static void Pump(int milliseconds)
    {
        var frame = new System.Windows.Threading.DispatcherFrame();
        var timer = new System.Windows.Threading.DispatcherTimer(
            TimeSpan.FromMilliseconds(milliseconds), System.Windows.Threading.DispatcherPriority.Background,
            (_, _) => frame.Continue = false, System.Windows.Threading.Dispatcher.CurrentDispatcher);
        timer.Start();
        System.Windows.Threading.Dispatcher.PushFrame(frame);
        timer.Stop();
    }

    /// <summary>Collects progress callbacks synchronously, for self-tests.</summary>
    private sealed class ProgressProbe<T> : IProgress<T>
    {
        public readonly List<T> Reports = new();

        public void Report(T value)
        {
            lock (Reports) Reports.Add(value);
        }
    }

    /// <summary>A row's data context for the outline check: IsRunning has to notify like the real one.</summary>
    private sealed class RunningProbe : System.ComponentModel.INotifyPropertyChanged
    {
        private bool _running;

        public bool IsRunning
        {
            get => _running;
            set
            {
                if (_running == value) return;
                _running = value;
                PropertyChanged?.Invoke(this, new System.ComponentModel.PropertyChangedEventArgs(nameof(IsRunning)));
            }
        }

        public event System.ComponentModel.PropertyChangedEventHandler? PropertyChanged;
    }
}