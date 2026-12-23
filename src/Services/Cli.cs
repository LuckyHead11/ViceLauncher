using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>Headless commands: the same services the window uses, with no window and no prompts.</summary>
public static class Cli
{
    [DllImport("kernel32.dll")]
    private static extern bool AttachConsole(int processId);

    private static readonly string[] Commands = { "--list", "--install", "--run", "--update", "--shortcut", "--help", "--version", "-h" };

    public static bool Wants(string[] args) =>
        args.Length > 0 && Commands.Contains(args[0], StringComparer.OrdinalIgnoreCase);

    public static int Run(string[] args)
    {
        AttachConsole(-1);
        // The app's dispatcher captured a SynchronizationContext before this ran: an awaited install
        // would post its continuation there, and nothing pumps that queue while the CLI blocks on it.
        SynchronizationContext.SetSynchronizationContext(null);
        try
        {
            var command = args[0].ToLowerInvariant();
            var json = args.Any(a => a.Equals("--json", StringComparison.OrdinalIgnoreCase));
            var rest = args.Skip(1)
                .Where(a => !a.Equals("--json", StringComparison.OrdinalIgnoreCase))
                .ToArray();
            var settings = PortStore.LoadSettings();

            return command switch
            {
                "--help" or "-h" => Help(),
                "--version" => Version(),
                "--list" => List(settings, json),
                "--install" => rest.Length == 1 ? Install(settings, rest[0]) : Usage("--install needs a port id"),
                "--run" => rest.Length == 1 ? Launch(settings, rest[0]) : Usage("--run needs a port id"),
                "--shortcut" => Shortcut(settings, rest),
                "--update" => Update(settings, rest.FirstOrDefault(), json),
                _ => Usage("Unknown command")
            };
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("error: " + ex.Message);
            return 1;
        }
    }

    private static int Version()
    {
        Console.WriteLine("ViceLauncher " + AppUpdater.Current.ToString(3));
        return 0;
    }

    private static int Help()
    {
        Console.WriteLine(@"ViceLauncher, headless

  --list [--json]            Ports this launcher can install, and their state
  --install <id>             Install or reinstall one port, waiting for it to finish
  --update [id|--all]        Reinstall every installed port, or one of them
  --run <id>                 Start an installed port and wait for it to exit
  --shortcut <id> [--name N] Put a desktop shortcut on the Desktop that runs the port
  --version                  Print the version
  --help                     This text

Exit codes: 0 ok, 1 failed, 2 usage.");
        return 0;
    }

    private static int Usage(string message)
    {
        Console.Error.WriteLine(message + ". Try --help.");
        return 2;
    }

    private static List<(string Id, string Name, bool Installed)> Ports(Settings settings)
    {
        var ids = new List<string>();
        var dir = Path.Combine(PathService.Assets, "Recipes");
        if (Directory.Exists(dir))
            ids.AddRange(Directory.EnumerateFiles(dir, "*.json")
                .Select(f => Path.GetFileNameWithoutExtension(f)!));
        foreach (var entry in RunnerCatalog.All())
            if (!ids.Contains(entry.Id, StringComparer.OrdinalIgnoreCase)) ids.Add(entry.Id);

        return ids
            .Where(id => !id.StartsWith("_", StringComparison.Ordinal))
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .OrderBy(id => id, StringComparer.OrdinalIgnoreCase)
            .Select(id => (id,
                RunnerCatalog.Find(id)?.Name ?? id,
                PortStore.PortExists(settings, id)))
            .ToList();
    }


    private static int Shortcut(Settings settings, string[] rest)
    {
        if (rest.Length == 0) return Usage("--shortcut needs a port id");
        var id = rest[0];
        var custom = rest.Length > 2 && rest[1].Equals("--name", StringComparison.OrdinalIgnoreCase)
            ? string.Join(" ", rest.Skip(2))
            : null;

        var result = DesktopShortcuts.Create(settings, id, custom);
        if (!result.Ok)
        {
            Console.Error.WriteLine(result.Message);
            return 1;
        }
        Console.WriteLine(result.Path);
        return 0;
    }

    private static int List(Settings settings, bool json)
    {
        var rows = Ports(settings);
        if (json)
        {
            Console.WriteLine(JsonSerializer.Serialize(rows.Select(r => new
            {
                id = r.Id,
                name = r.Name,
                installed = r.Installed
            })));
            return 0;
        }

        foreach (var (id, name, installed) in rows)
            Console.WriteLine($"{id,-32} {name,-34} {(installed ? "installed" : "")}");
        return 0;
    }

    private static int Install(Settings settings, string id)
    {
        if (!RecipeStore.HasRecipe(id))
        {
            Console.Error.WriteLine($"No recipe for '{id}' in this build. Try --list.");
            return 1;
        }

        if (string.IsNullOrWhiteSpace(settings.GameFolder) || !Directory.Exists(settings.GameFolder))
        {
            Console.Error.WriteLine("Set the game folder in the app's Settings first; headless installs never prompt.");
            return 1;
        }

        var recipe = RecipeStore.Load(id);
        var effort = new Effort
        {
            Id = id,
            Name = RunnerCatalog.Find(id)?.Name ?? id,
            Repo = recipe.Repo
        };
        var disk = DiskCheck.Check(settings, recipe);
        if (!disk.Ok)
        {
            Console.Error.WriteLine(disk.Message);
            return 1;
        }

        var state = PortStore.LoadState(settings, id);
        var engine = new InstallEngine(settings, effort, recipe);
        var progress = new Progress<InstallProgress>(p =>
            Console.WriteLine($"{(p.Percent is { } percent ? $"{percent:0}% " : "")}{p.Detail}"));
        try
        {
            var done = engine.InstallAsync(state, progress, line => Console.WriteLine(line), CancellationToken.None)
                .GetAwaiter().GetResult();
            PortStore.SaveState(settings, id, done);
            Console.WriteLine($"{id}: {done.Phase}");
            return done.Phase is "Ready" or "Stopped" ? 0 : 1;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("install failed: " + ex.Message);
            return 1;
        }
    }

    private static int Launch(Settings settings, string id)
    {
        if (!RecipeStore.HasRecipe(id))
        {
            Console.Error.WriteLine($"No recipe for '{id}' in this build. Try --list.");
            return 1;
        }

        var recipe = RecipeStore.Load(id);
        var state = PortStore.LoadState(settings, id);
        var exe = InstallEngine.ResolvePath(settings, id, recipe.Run.Exe);
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe)) exe = state.Exe;
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe))
        {
            Console.Error.WriteLine($"{id} is not installed. Run --install {id} first.");
            return 1;
        }

        var game = PathService.GameDir(settings, id);
        var flags = FlagScanner.Merge(PortStore.LoadFlagCache(settings, id), recipe.Flags);
        var args = Runner.BuildArgs(recipe, flags, game, InstallEngine.FindLaunchGameExe(settings, id));
        var preset = PortTools.ActivePreset(settings, recipe, id);
        if (preset is not null)
        {
            var extra = PortTools.LaunchArgs(settings, recipe, id);
            if (extra.Length > 0) args = args.Length > 0 ? args + " " + extra : extra;
        }

        var env = Runner.BuildEnv(flags);
        foreach (var pair in PortTools.LaunchEnv(settings, id, recipe)) env[pair.Key] = pair.Value;

        var work = InstallEngine.ResolvePath(settings, id, recipe.Run.WorkingDir)
                   ?? state.WorkDir
                   ?? PathService.PortDir(settings, id);

        var (file, launchArgs) = Runner.ScriptHost(exe, args);
        var info = new ProcessStartInfo(file, launchArgs)
        {
            WorkingDirectory = work,
            UseShellExecute = false
        };
        foreach (var pair in env) info.Environment[pair.Key] = pair.Value;

        using var process = Process.Start(info);
        if (process is null)
        {
            Console.Error.WriteLine("the port did not start");
            return 1;
        }
        Console.WriteLine($"{id}: started, pid {process.Id}");
        process.WaitForExit();
        return process.ExitCode == 0 ? 0 : 1;
    }

    private static int Update(Settings settings, string? id, bool json)
    {
        var targets = id is null || id.Equals("--all", StringComparison.OrdinalIgnoreCase)
            ? Ports(settings).Where(p => p.Installed).Select(p => p.Id).ToList()
            : new List<string> { id };

        if (targets.Count == 0)
        {
            Console.WriteLine("Nothing is installed.");
            return 0;
        }

        var failures = 0;
        foreach (var target in targets)
        {
            var code = Install(settings, target);
            if (code != 0) failures++;
        }
        return failures == 0 ? 0 : 1;
    }
}
