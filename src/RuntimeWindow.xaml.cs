using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>One place for the runtimes and tools a port can ask for, and what to do about each.</summary>
public partial class RuntimeWindow : Window
{
    private static readonly (string Label, string Url) Streamline =
        ("Open NVIDIA's releases", "https://github.com/NVIDIA-RTX/Streamline/releases/latest");
    private static readonly (string Label, string Url) Agility =
        ("Open Microsoft's page", "https://devblogs.microsoft.com/directx/directx12agility/");
    private static readonly (string Label, string Url) Proton =
        ("Open the Proton guide", "https://github.com/ValveSoftware/Proton/wiki/Using-a-Non-Steam-Game-or-Application-with-Proton");

    public RuntimeWindow()
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        Fill();
    }

    private void Fill()
    {
        PacksPanel.Children.Clear();
        Add("Visual C++ x64 runtime", () => Toolchain.HasVcRuntime,
            "Needed by ports that ship a prebuilt binary. Installed by this launcher, no restart.",
            "Install", () => Toolchain.EnsureVcRuntimeAsync(Log, CancellationToken.None).GetAwaiter().GetResult());
        Add(".NET Desktop Runtime 6", HasDotnet6,
            "Needed by a few launchers that are not self-contained.",
            "Get it", () => Winget("--id Microsoft.DotNet.DesktopRuntime.6 -e"));
        Add("Git", () => Toolchain.FindGit(),
            "Clones a port's source for a build.",
            "Install", () => Toolchain.EnsureGitAsync(Log, CancellationToken.None).GetAwaiter().GetResult());
        Add("Rust toolchain", () => Toolchain.HasCargo,
            "Builds a port from source.",
            "Install", () => Toolchain.EnsureRustAsync(Log, CancellationToken.None).GetAwaiter().GetResult());
        Add("C++ build tools", () => Toolchain.HasMsvcLinker,
            "The MSVC linker Rust builds need on Windows. winget opens its own installer.",
            "Install", () => Winget(Toolchain.BuildToolsWinget));
        Add("Streamline (NVIDIA DLSS)", () => false,
            "Some ports ask for it beside their executable. Download the release the port names.",
            Streamline.Label, () => Open(Streamline.Url), perPort: true);
        Add("D3D12 Agility SDK", () => false,
            "Whiplash and other Direct3D 12 ports may carry D3D12Core.dll. Windows 11 has it built in.",
            Agility.Label, () => Open(Agility.Url), perPort: true);
        Add("DXVK / VKD3D", () => false,
            "On Linux these come with Proton; the launcher's own Proton handling picks them up.",
            Proton.Label, () => Open(Proton.Url), perPort: true);
    }

    private static bool HasDotnet6()
    {
        var roots = new[]
        {
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "dotnet"),
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "dotnet")
        };
        foreach (var root in roots)
        {
            try
            {
                var shared = Path.Combine(root, "shared", "Microsoft.WindowsDesktop.App");
                if (Directory.Exists(shared) &&
                    Directory.EnumerateDirectories(shared).Any(d => Path.GetFileName(d).StartsWith("6.", StringComparison.Ordinal)))
                    return true;
            }
            catch
            {
                // an unreadable or absent folder is simply not an install
            }
        }
        return false;
    }

    private void Add(string name, Func<bool> check, string detail, string action, Action run, bool perPort = false)
    {
        var ok = check();
        var row = new Grid { Margin = new Thickness(0, 0, 0, 10) };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(20) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        row.Children.Add(new TextBlock
        {
            Text = ok ? "✓" : perPort ? "↗" : "—",
            Foreground = (Brush)FindResource(ok ? "SuccessBrush" : perPort ? "MutedBrush" : "WarnBrush"),
            FontSize = 14,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(0, 1, 0, 0)
        });

        var text = new StackPanel();
        text.Children.Add(new TextBlock { Text = name, FontSize = 12.5, FontWeight = FontWeights.SemiBold });
        text.Children.Add(new TextBlock
        {
            Text = detail,
            Style = (Style)FindResource("Meta"),
            FontSize = 11,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 2, 12, 0)
        });
        Grid.SetColumn(text, 1);
        row.Children.Add(text);

        var button = new Button
        {
            Content = ok ? "Installed" : action,
            Style = (Style)FindResource(ok ? "Ghost" : "Secondary"),
            Padding = new Thickness(12, 4, 12, 4),
            VerticalAlignment = VerticalAlignment.Top,
            IsEnabled = !ok
        };
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            button.Content = "Working…";
            StatusText.Text = "Working on " + name + "…";
            try
            {
                await Task.Run(run);
                Toolchain.Refresh();
                var ready = perPort || check();
                Fill();
                StatusText.Text = perPort
                    ? name + ": opened in your browser."
                    : ready
                        ? name + " is installed."
                        : name + " is still not installed. Finish its installer or install it by hand.";
            }
            catch (Exception ex)
            {
                Fill();
                StatusText.Text = name + ": " + ex.Message;
            }
        };
        Grid.SetColumn(button, 2);
        row.Children.Add(button);

        PacksPanel.Children.Add(row);
    }

    private void Log(string line) => Dispatcher.Invoke(() => StatusText.Text = line);

    private static void Winget(string installArgs)
    {
        var args = installArgs.Trim();
        if (!args.StartsWith("install ", StringComparison.OrdinalIgnoreCase)) args = "install " + args;
        if (!args.Contains("--accept-package-agreements", StringComparison.OrdinalIgnoreCase))
            args += " --accept-package-agreements --accept-source-agreements";

        try
        {
            using var p = Process.Start(new ProcessStartInfo("winget", args)
            {
                UseShellExecute = false,
                CreateNoWindow = true
            });
            if (p is not null && p.WaitForExit(900_000) && p.ExitCode == 0) return;
        }
        catch
        {
            // fall through to winget with the elevation prompt
        }

        using var elevated = Process.Start(new ProcessStartInfo("winget", args)
        {
            UseShellExecute = true,
            Verb = "runas"
        }) ?? throw new InvalidOperationException("winget did not start.");
        elevated.WaitForExit(900_000);
    }

    private static void Open(string url) =>
        Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });

    private void Close_Click(object sender, RoutedEventArgs e) => Close();
}
