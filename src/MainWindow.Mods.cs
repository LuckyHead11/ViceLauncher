using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>The Mods tab: PortWatch's catalogue, compatibility per installed port, and install/remove.</summary>
public partial class MainWindow
{
    private ModsResult? _mods;
    private bool _modsLoading;
    private string _modPort = "";
    private string _modSort = "used";
    private string _modSearch = "";
    private Button? _noMods;
    private Button? _modsBtn;

    private Button BuildNoModsButton()
    {
        _noMods = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Launch without mods",
            Margin = new Thickness(8, 0, 0, 0),
            Visibility = Visibility.Collapsed,
            ToolTip = "Start this port with its mods folder ignored for this run"
        };
        _noMods.Click += async (_, _) =>
        {
            if (_running || _busy) return;
            await LaunchAsync(noMods: true);
        };
        return _noMods;
    }

    private void UpdateNoModsButton()
    {
        if (_noMods is null) return;
        // Always here beside Launch on a port that can start: the mods folder is parked for the run.
        _noMods.Visibility = !_running && !_busy && _state.CanLaunch
            ? Visibility.Visible
            : Visibility.Collapsed;
    }

    private static ModAnswer? AnswerFor(ModEntry mod, Effort effort) =>
        ModMatch.AnswerFor(mod, effort.Id, effort.Name);

    private List<Effort> InstalledPorts()
    {
        var list = _rows.Select(r => r.Effort)
            .Where(e => e is not null && PortStore.PortExists(_settings, e.Id))
            .ToList();
        // The list is built at startup, but the Mods tab can be the first page shown: fall back to
        // the recipes so an installed port is never invisible here.
        foreach (var runner in RunnerCatalog.All())
        {
            if (!PortStore.PortExists(_settings, runner.Id)) continue;
            if (list.Any(e => string.Equals(e.Id, runner.Id, StringComparison.OrdinalIgnoreCase))) continue;
            list.Add(new Effort { Id = runner.Id, Name = runner.Name });
        }
        // A port with a recipe but no tracker or runner entry still lives in the ports folder.
        try
        {
            foreach (var dir in Directory.EnumerateDirectories(PathService.Workspace(_settings)))
            {
                var id = Path.GetFileName(dir);
                if (!PortStore.PortExists(_settings, id)) continue;
                if (list.Any(e => string.Equals(e.Id, id, StringComparison.OrdinalIgnoreCase))) continue;
                var display = RecipeStore.TryLoad(id)?.Display;
                list.Add(new Effort
                {
                    Id = id,
                    Name = string.IsNullOrWhiteSpace(display) ? RunnerCatalog.Find(id)?.Name ?? id : display!
                });
            }
        }
        catch { }
        return list;
    }

    private static string Nice(string text) =>
        text.Length == 0 ? text : char.ToUpperInvariant(text[0]) + text[1..];

    private void RefreshMods_Click(object sender, RoutedEventArgs e) => RefreshMods(force: true);

    private void ModFilter_Changed(object sender, RoutedEventArgs e)
    {
        if (!_uiReady) return;
        _modSearch = (ModSearch.Text ?? "").Trim();
        _modPort = (ModPortFilter.SelectedItem as ModPortChoice)?.Id ?? "";
        _modSort = (ModSort.SelectedItem as ComboBoxItem)?.Tag as string ?? "used";
        RenderModCards();
    }

    private sealed record ModPortChoice(string Id, string Label)
    {
        public override string ToString() => Label;
    }

    private void RefreshMods(bool force = false) => _ = RefreshModsAsync(force);

    /// <summary>The catalogue and its cards are kept: a tab switch shows them again, it does not reload.</summary>
    private void RefreshModsIfNeeded()
    {
        if (_mods is null) RefreshMods();
    }

    /// <summary>Draw the Mods tab and the first mod's page to PNG for the README.</summary>
    public async Task PreviewMods(string folder, string? portId = null, string? modId = null)
    {
        SelectTab("mods");
        for (var i = 0; i < 60 && (_modsLoading || _mods is null); i++) await Task.Delay(250);
        // A port id, or "first" for whichever installed port the filter lists first.
        if (!string.IsNullOrWhiteSpace(portId))
        {
            var id = string.Equals(portId, "first", StringComparison.OrdinalIgnoreCase)
                ? ModPortFilter.Items.OfType<ModPortChoice>().FirstOrDefault(c => c.Id.Length > 0)?.Id
                : portId;
            var effort = _rows.Select(r => r.Effort)
                .FirstOrDefault(e => e is not null &&
                    string.Equals(e.Id, id, StringComparison.OrdinalIgnoreCase))
                // The tracker rows can still be empty; the installed ports are what the filter uses.
                ?? (string.IsNullOrWhiteSpace(id) ? null : new Effort { Id = id!, Name = id! });
            if (effort is not null) ShowModsForPort(effort);
        }
        // Let the banner images arrive before the screenshot; in the app they fade in as they load.
        await Task.Delay(2200);
        RenderContent(System.IO.Path.Combine(folder, "mods.png"));
        // Prefer a mod that can actually be installed here: its page carries the install panel.
        var ports = InstalledPorts();
        var first = _mods?.Mods.Where(m => m.IsInstallable)
            .OrderByDescending(m => ports.Count(p => AnswerFor(m, p)?.Works == true))
            .ThenByDescending(m => m.Stars)
            .ThenByDescending(m => m.Ports.Sum(p => p.Yes))
            .FirstOrDefault();
        if (!string.IsNullOrWhiteSpace(modId))
            first = _mods?.Mods.FirstOrDefault(m => string.Equals(m.Id, modId, StringComparison.OrdinalIgnoreCase))
                    ?? first;
        if (first is not null)
        {
            OpenModDetail(first);
            await Task.Delay(400);
            RenderContent(System.IO.Path.Combine(folder, "mod.png"));
        }
    }

    private async Task RefreshModsAsync(bool force = false)
    {
        if (ModCards is null || _modsLoading) return;
        _modsLoading = true;
        try
        {
            ModsHint.Text = "Reading the catalogue…";
            _mods = await ModsCatalog.LoadAsync(force);
            BuildModPortChoices();
            RenderModCards();
            if (_mods.Mods.Count == 0)
                ModsHint.Text = "The mod catalogue could not be read. Check the connection and press Refresh.";
            else if (_mods.Offline)
                ModsHint.Text = $"{_mods.Mods.Count} mods, from the copy saved with the launcher (the live one could not be read).";
            else
                ModsHint.Text = $"{_mods.Mods.Count} mods from PortWatch · add one to an installed port and it lands in that port's mods folder.";
        }
        finally
        {
            _modsLoading = false;
        }
    }

    private void BuildModPortChoices()
    {
        var ports = InstalledPorts();
        var keep = _modPort;
        ModPortFilter.Items.Clear();
        ModPortFilter.Items.Add(new ModPortChoice("", "All mods"));
        foreach (var port in ports.OrderBy(p => p.Name, StringComparer.OrdinalIgnoreCase))
            ModPortFilter.Items.Add(new ModPortChoice(port.Id, "Works on " + port.Name));
        var index = 0;
        for (var i = 1; i < ModPortFilter.Items.Count; i++)
            if ((ModPortFilter.Items[i] as ModPortChoice)?.Id == keep) index = i;
        ModPortFilter.SelectedIndex = index;
        // The filter the user picked may no longer be installed: do not leave a hidden id behind.
        _modPort = index == 0 ? "" : keep;
    }

    /// <summary>The catalogue at a glance: how many mods, how many work here, what is installed.</summary>
    private void RenderModSummary(List<Effort> ports)
    {
        if (ModSummary is null || _mods is null) return;
        ModSummary.Children.Clear();
        var all = _mods.Mods.Where(m => m.IsInstallable).ToList();
        var works = all.Count(m => ports.Any(p => AnswerFor(m, p)?.Works == true));
        var installed = ModInstaller.Installed();
        var withMods = installed.Select(m => m.PortId)
            .Distinct(StringComparer.OrdinalIgnoreCase).Count();

        void Cell(string value, string label, string color)
        {
            var cell = new StackPanel { Margin = new Thickness(0, 0, 10, 0) };
            cell.Children.Add(new TextBlock
            {
                Text = value,
                Style = (Style)FindResource("Mono"),
                FontSize = 23,
                FontWeight = FontWeights.SemiBold,
                Foreground = Brush(color)
            });
            cell.Children.Add(new TextBlock
            {
                Text = label,
                Style = (Style)FindResource("ColHead"),
                Margin = new Thickness(0, 2, 0, 0)
            });
            ModSummary.Children.Add(cell);
        }

        Cell(all.Count.ToString(), "INSTALLABLE MODS", "AccentBrush");
        Cell(works.ToString(), "WORK ON YOUR PC", "SuccessBrush");
        Cell(installed.Count.ToString(), "INSTALLED", "Chart2");
        Cell(withMods.ToString(), withMods == 1 ? "PORT WITH MODS" : "PORTS WITH MODS", "MutedBrush");
    }

    private void RenderModCards()
    {
        if (ModCards is null || _mods is null) return;
        var ports = InstalledPorts();
        RenderModSummary(ports);
        ModCards.Children.Clear();
        var query = _modSearch.ToLowerInvariant();

        var list = _mods.Mods
            .Where(m => m.IsInstallable)
            .Where(m => query.Length == 0
                        || m.Name.ToLowerInvariant().Contains(query)
                        || m.Blurb.ToLowerInvariant().Contains(query)
                        || m.Repo.ToLowerInvariant().Contains(query))
            .Where(m => _modPort.Length == 0
                        || ports.FirstOrDefault(p => p.Id == _modPort) is { } chosen && AnswerFor(m, chosen)?.Works == true)
            .ToList();

        list.Sort((a, b) => _modSort switch
        {
            "stars" => b.Stars.CompareTo(a.Stars),
            "name" => string.Compare(a.Name, b.Name, StringComparison.OrdinalIgnoreCase),
            "new" => b.ListedAt.CompareTo(a.ListedAt),
            _ => b.Ports.Sum(p => p.Yes).CompareTo(a.Ports.Sum(p => p.Yes))
        });

        var chosenPort = ports.FirstOrDefault(p => p.Id == _modPort);
        if (ModListNote is not null)
            ModListNote.Text = chosenPort is not null
                ? $"MODS FOR {chosenPort.Name.ToUpperInvariant()} · {list.Count} SHOWN"
                : $"ALL MODS · {list.Count} SHOWN";

        foreach (var mod in list) ModCards.Children.Add(ModCard(mod, ports));
        UpdateModColumns();
        if (list.Count == 0)
            ModCards.Children.Add(chosenPort is not null
                ? EmptySessionCard($"Nothing works on {chosenPort.Name} yet",
                    "No mod in the PortWatch catalogue has a working tester answer for this port. Change SHOW to see the rest.")
                : EmptySessionCard("No mods match this view",
                    "Change the search or the SHOW port, or press Refresh to read the catalogue again."));
    }

    private void UpdateModColumns()
    {
        if (ModCards is null || ModsPage is null) return;
        var width = ModsPage.ActualWidth;
        ModCards.Columns = width >= 900 ? 3 : width >= 560 ? 2 : 1;
    }

    private void ModsPage_SizeChanged(object sender, SizeChangedEventArgs e) => UpdateModColumns();

    private static readonly HttpClient ModImageHttp = new() { Timeout = TimeSpan.FromSeconds(20) };
    private static readonly Dictionary<string, BitmapImage?> ModImageCache = new(StringComparer.OrdinalIgnoreCase);
    // A card's banner is decoded once and kept on disk: the next visit, or the next start, reads
    // the file instead of downloading and decoding the full-size image again.
    private static readonly System.Threading.SemaphoreSlim ModImageGate = new(4);

    /// <summary>The banner every card gets: the mod's own image when the catalogue has one.</summary>
    private static LinearGradientBrush BannerGradient() => new()
    {
        StartPoint = new Point(0, 0),
        EndPoint = new Point(1, 1),
        GradientStops =
        {
            new GradientStop(Color.FromRgb(0x5B, 0x3F, 0xE0), 0),
            new GradientStop(Color.FromRgb(0xC9, 0x3F, 0x8C), 0.6),
            new GradientStop(Color.FromRgb(0xF2, 0x9A, 0x6B), 1)
        }
    };

    private static void ApplyModImage(Border target, string url)
    {
        if (string.IsNullOrWhiteSpace(url)) return;
        if (ModImageCache.TryGetValue(url, out var cached))
        {
            if (cached is not null)
                target.Background = new ImageBrush(cached) { Stretch = Stretch.UniformToFill };
            return;
        }
        _ = LoadModImageAsync(target, url);
    }

    private static async Task LoadModImageAsync(Border target, string url)
    {
        await ModImageGate.WaitAsync();
        try
        {
            var key = Convert.ToHexString(
                System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(url)))
                .ToLowerInvariant();
            var file = Path.Combine(PathService.LocalRoot, "cache", "mod-images", key);
            if (!File.Exists(file))
            {
                var bytes = await ModImageHttp.GetByteArrayAsync(url);
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                await File.WriteAllBytesAsync(file, bytes);
            }

            var image = new BitmapImage();
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            // 360 px is more than a card shows, and keeps the decode small.
            image.DecodePixelWidth = 360;
            image.UriSource = new Uri(file);
            image.EndInit();
            image.Freeze();

            ModImageCache[url] = image;
            target.Background = new ImageBrush(image) { Stretch = Stretch.UniformToFill };
        }
        catch
        {
            ModImageCache[url] = null;
        }
        finally
        {
            ModImageGate.Release();
        }
    }

    private static Border Pill(string text)
    {
        return new Border
        {
            Background = new SolidColorBrush(Color.FromArgb(0xB3, 0, 0, 0)),
            CornerRadius = new CornerRadius(99),
            Padding = new Thickness(8, 2, 8, 2),
            Child = new TextBlock
            {
                Text = text,
                Foreground = Brushes.White,
                FontSize = 9,
                FontWeight = FontWeights.SemiBold,
                FontFamily = new FontFamily("Consolas")
            }
        };
    }

    private UIElement ModCard(ModEntry mod, List<Effort> ports)
    {
        var banner = new Border
        {
            Height = 112,
            CornerRadius = new CornerRadius(14, 14, 0, 0),
            Background = BannerGradient()
        };
        ApplyModImage(banner, mod.Image);

        var pills = new Grid { Margin = new Thickness(10, 9, 10, 0), VerticalAlignment = VerticalAlignment.Top };
        var category = Pill(Nice(mod.Category));
        category.HorizontalAlignment = HorizontalAlignment.Left;
        var stars = Pill("★ " + mod.Stars);
        stars.HorizontalAlignment = HorizontalAlignment.Right;
        pills.Children.Add(category);
        pills.Children.Add(stars);

        var shade = new Border
        {
            VerticalAlignment = VerticalAlignment.Bottom,
            Height = 50,
            Background = new LinearGradientBrush(
                Color.FromArgb(0, 0x17, 0x1A, 0x1E),
                Color.FromArgb(0xE8, 0x17, 0x1A, 0x1E), 90)
        };

        var bannerGrid = new Grid();
        bannerGrid.Children.Add(banner);
        bannerGrid.Children.Add(shade);
        bannerGrid.Children.Add(pills);

        var body = new StackPanel { Margin = new Thickness(15, 11, 15, 14) };
        body.Children.Add(new TextBlock
        {
            Text = mod.Name,
            FontSize = 15.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        var owner = mod.Repo.Contains('/') ? mod.Repo.Split('/')[0] : mod.Repo;
        body.Children.Add(new TextBlock
        {
            Text = "by " + owner,
            Style = (Style)FindResource("Meta"),
            FontSize = 10.5,
            Margin = new Thickness(0, 2, 0, 0)
        });
        body.Children.Add(new TextBlock
        {
            Text = mod.Blurb,
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 7, 0, 0)
        });

        var works = ports.Where(p => AnswerFor(mod, p)?.Works == true).Select(p => p.Name).ToList();
        var broken = ports.Where(p => AnswerFor(mod, p)?.Broken == true).Select(p => p.Name).ToList();
        var installedOn = ports.Where(p => ModInstaller.IsInstalled(p.Id, mod.Id)).Select(p => p.Name).ToList();
        if (works.Count > 0)
            body.Children.Add(new TextBlock
            {
                Text = "Works on " + string.Join(", ", works.Take(4)),
                Style = (Style)FindResource("Meta"),
                Foreground = Brush("SuccessBrush"),
                Margin = new Thickness(0, 8, 0, 0)
            });
        else if (broken.Count > 0)
            body.Children.Add(new TextBlock
            {
                Text = "Reported broken on " + string.Join(", ", broken.Take(3)),
                Style = (Style)FindResource("Meta"),
                Foreground = Brush("DangerBrush"),
                Margin = new Thickness(0, 8, 0, 0)
            });
        else
            body.Children.Add(new TextBlock
            {
                Text = "No installed port has a tester answer yet",
                Style = (Style)FindResource("Meta"),
                Margin = new Thickness(0, 8, 0, 0)
            });
        if (installedOn.Count > 0)
            body.Children.Add(new TextBlock
            {
                Text = "Installed on " + string.Join(", ", installedOn),
                Style = (Style)FindResource("Meta"),
                Foreground = Brush("Chart2"),
                Margin = new Thickness(0, 5, 0, 0)
            });

        var content = new StackPanel();
        content.Children.Add(bannerGrid);
        content.Children.Add(body);

        var card = new Border
        {
            Style = (Style)FindResource("SessionCard"),
            CornerRadius = new CornerRadius(14),
            Padding = new Thickness(0),
            Margin = new Thickness(0, 0, 12, 12),
            Focusable = true,
            VerticalAlignment = VerticalAlignment.Top,
            Cursor = System.Windows.Input.Cursors.Hand,
            Child = content,
            ToolTip = "Open " + mod.Name
        };
        AutomationProperties.SetName(card, mod.Name + ". Open the mod.");
        // An installed mod keeps the green ring wherever it is shown, so the grid reads at a glance.
        if (installedOn.Count > 0)
        {
            card.BorderBrush = Brush("SuccessBrush");
            card.BorderThickness = new Thickness(2);
        }
        card.MouseLeftButtonUp += (_, _) => OpenModDetail(mod);
        card.KeyDown += (_, e) =>
        {
            if (e.Key is System.Windows.Input.Key.Enter or System.Windows.Input.Key.Space)
            {
                OpenModDetail(mod);
                e.Handled = true;
            }
        };
        return card;
    }

    private void OpenModDetail(ModEntry mod)
    {
        ModDetail.Children.Clear();
        ModsHome.Visibility = Visibility.Collapsed;
        ModDetailScroll.Visibility = Visibility.Visible;
        ModDetailScroll.ScrollToTop();

        var back = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "←  All mods",
            HorizontalAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(12, 6, 14, 6),
            FontWeight = FontWeights.SemiBold,
            Margin = new Thickness(0, 0, 0, 12)
        };
        back.Click += (_, _) =>
        {
            ModDetailScroll.Visibility = Visibility.Collapsed;
            ModsHome.Visibility = Visibility.Visible;
        };
        ModDetail.Children.Add(back);

        var banner = new Border
        {
            Height = 190,
            CornerRadius = new CornerRadius(14),
            Background = BannerGradient(),
            Margin = new Thickness(0, 0, 0, 16)
        };
        ApplyModImage(banner, mod.Image);
        ModDetail.Children.Add(banner);

        ModDetail.Children.Add(new TextBlock
        {
            Text = mod.Name,
            FontSize = 30,
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap
        });
        ModDetail.Children.Add(new TextBlock
        {
            Text = $"{Nice(mod.Category)} · {mod.Stars} stars · {mod.Licence}",
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 6, 0, 0)
        });
        ModDetail.Children.Add(new TextBlock
        {
            Text = mod.Lead.Length > 0 ? mod.Lead : mod.Blurb,
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            FontSize = 13,
            Margin = new Thickness(0, 12, 0, 0)
        });
        if (mod.Summary.Length > 0 && mod.Summary != mod.Lead)
            ModDetail.Children.Add(new TextBlock
            {
                Text = mod.Summary,
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 10, 0, 0)
            });

        var link = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Open on GitHub",
            HorizontalAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(12, 5, 12, 5),
            Margin = new Thickness(0, 14, 0, 0)
        };
        link.Click += (_, _) => Process.Start(new ProcessStartInfo
        {
            FileName = "https://github.com/" + mod.Repo,
            UseShellExecute = true
        });
        ModDetail.Children.Add(link);

        if (!mod.IsInstallable)
        {
            ModDetail.Children.Add(new TextBlock
            {
                Text = "This is a launcher or tool, not a mod that drops into a port, so it is opened from its repository.",
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 14, 0, 0)
            });
            return;
        }

        var ports = InstalledPorts();
        ModDetail.Children.Add(new TextBlock
        {
            Text = "COMPATIBILITY",
            Style = (Style)FindResource("ColHead"),
            Margin = new Thickness(0, 20, 0, 6)
        });
        if (ports.Count == 0)
            ModDetail.Children.Add(new TextBlock
            {
                Text = "No port is installed yet. Install one, then come back.",
                Style = (Style)FindResource("Meta")
            });

        var targets = new List<Effort>();
        foreach (var port in ports.OrderBy(p => p.Name, StringComparer.OrdinalIgnoreCase))
        {
            var answer = AnswerFor(mod, port);
            var works = answer?.Works == true;
            if (works) targets.Add(port);
            var line = new DockPanel { Margin = new Thickness(0, 0, 0, 5) };
            line.Children.Add(new TextBlock
            {
                Text = port.Name,
                Style = (Style)FindResource("Mono"),
                FontSize = 12,
                Width = 190
            });
            line.Children.Add(new TextBlock
            {
                Text = answer is null
                    ? "Not listed for this port"
                    : works
                        ? $"Works · {answer.Yes} of {answer.N} testers" + (answer.Confirmed ? "" : " (early)")
                        : answer.Broken
                            ? $"Reported broken · {answer.Yes} of {answer.N}"
                            : $"Testing · {answer.Yes} of {answer.N}",
                Style = (Style)FindResource("Meta"),
                Foreground = answer is null
                    ? Brush("MutedBrush")
                    : works ? Brush("SuccessBrush")
                    : answer.Broken ? Brush("DangerBrush") : Brush("MutedBrush")
            });
            ModDetail.Children.Add(line);
        }

        ModDetail.Children.Add(new TextBlock
        {
            Text = "INSTALL INTO",
            Style = (Style)FindResource("ColHead"),
            Margin = new Thickness(0, 16, 0, 4)
        });
        var picker = new ComboBox { Width = 260, Margin = new Thickness(0, 0, 0, 0) };
        foreach (var target in targets) picker.Items.Add(new ComboBoxItem { Content = target.Name, Tag = target.Id });
        if (picker.Items.Count > 0) picker.SelectedIndex = 0;
        else picker.Items.Add(new ComboBoxItem { Content = "No installed port is listed as working", Tag = "" });
        picker.SelectedIndex = 0;
        picker.HorizontalAlignment = HorizontalAlignment.Left;
        picker.IsEnabled = targets.Count > 0;
        ModDetail.Children.Add(picker);

        var status = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 8, 0, 0)
        };
        ModDetail.Children.Add(status);

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 10, 0, 0) };
        var install = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Download and add",
            Padding = new Thickness(14, 7, 14, 7),
            Background = new SolidColorBrush(Color.FromRgb(0x2F, 0x7D, 0x4F)),
            Foreground = Brushes.White,
            BorderBrush = new SolidColorBrush(Color.FromRgb(0x2F, 0x7D, 0x4F)),
            IsEnabled = targets.Count > 0
        };
        var remove = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Remove",
            Padding = new Thickness(10, 7, 10, 7),
            Margin = new Thickness(8, 0, 0, 0),
            IsEnabled = false
        };
        actions.Children.Add(install);
        actions.Children.Add(remove);
        ModDetail.Children.Add(actions);

        void SyncButtons()
        {
            var id = (picker.SelectedItem as ComboBoxItem)?.Tag as string ?? "";
            var entry = id.Length == 0 ? null : ModInstaller.Installed().FirstOrDefault(m =>
                m.PortId.Equals(id, StringComparison.OrdinalIgnoreCase)
                && m.ModId.Equals(mod.Id, StringComparison.OrdinalIgnoreCase));
            var update = entry is not null && mod.ReleaseTag.Length > 0
                         && !entry.Version.Equals(mod.ReleaseTag, StringComparison.OrdinalIgnoreCase);
            install.Content = update ? "Update" : entry is not null ? "Reinstall" : "Download and add";
            remove.IsEnabled = entry is not null;
            status.Text = entry is null
                ? ""
                : $"Installed ({entry.Version})" + (update ? $" · {mod.ReleaseTag} available" : "");
        }
        picker.SelectionChanged += (_, _) => SyncButtons();
        SyncButtons();

        install.Click += async (_, _) =>
        {
            var id = (picker.SelectedItem as ComboBoxItem)?.Tag as string ?? "";
            if (id.Length == 0) return;
            install.IsEnabled = false;
            install.Content = "Downloading…";
            status.Text = "";
            try
            {
                var result = await ModInstaller.InstallAsync(_settings, mod, id);
                status.Foreground = Brush("MutedBrush");
                status.Text = $"{result.Files} file(s) added to {result.Folder} ({result.Version})."
                              + (result.Skipped > 0 ? $" {result.Skipped} file(s) already belonged to another mod." : "");
                SyncButtons();
                UpdateActions();
                RenderModCards();
            }
            catch (Exception ex)
            {
                status.Foreground = Brush("DangerBrush");
                status.Text = "Could not install: " + ex.Message;
            }
            finally
            {
                install.IsEnabled = true;
                install.Content = "Download and add";
                SyncButtons();
            }
        };
        remove.Click += (_, _) =>
        {
            var id = (picker.SelectedItem as ComboBoxItem)?.Tag as string ?? "";
            if (id.Length == 0) return;
            if (MessageBox.Show($"Remove {mod.Name} from {picker.Text}? Its files are deleted from the mods folder.",
                    "ViceLauncher", MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes)
                return;
            var removed = ModInstaller.Remove(_settings, id, mod.Id);
            status.Foreground = Brush("MutedBrush");
            status.Text = $"Removed {removed} file(s).";
            SyncButtons();
            UpdateActions();
            RenderModCards();
        };
    }

    private void SuggestMod_Click(object sender, RoutedEventArgs e)
    {
        var body = Uri.EscapeDataString(
            "**Mod name:**\n\n**Port and build it is for:**\n\n" +
            "**Link** (release page, GitHub, Nexus, Discord upload):\n\n**What it does:**\n");
        var url = "https://github.com/LuckyHead11/ViceLauncher/issues/new"
                  + "?title=" + Uri.EscapeDataString("[Mod Suggestion] ")
                  + "&body=" + body;
        try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); }
        catch (Exception ex) { StatusText.Text = "Could not open GitHub: " + ex.Message; }
    }

    private void AddCustomMod_Click(object sender, RoutedEventArgs e)
    {
        var ports = InstalledPorts();
        if (ports.Count == 0)
        {
            MessageBox.Show("Install a port first, then add a mod to it.", "ViceLauncher",
                MessageBoxButton.OK, MessageBoxImage.Information);
            return;
        }
        var dialog = new OpenFileDialog
        {
            Title = "Choose a mod file or zip",
            Filter = "Mods (*.zip;*.dll;*.asi;*.luau)|*.zip;*.dll;*.asi;*.luau|All files (*.*)|*.*"
        };
        if (dialog.ShowDialog(this) != true) return;

        var choices = ports
            .OrderBy(p => p.Name, StringComparer.OrdinalIgnoreCase)
            .Select(p => new DialogChoice(p.Name, p.Id))
            .Append(new DialogChoice("Cancel", "cancel", Cancel: true))
            .ToArray();
        var ask = new QuestionWindow("Add to which port?",
            System.IO.Path.GetFileName(dialog.FileName),
            "The file is copied into that port's mods folder. Only do this with a mod you trust.",
            choices) { Owner = this };
        ask.ShowDialog();
        var id = ask.Result;
        if (string.IsNullOrEmpty(id) || id == "cancel") return;
        try
        {
            var result = ModInstaller.InstallCustom(_settings, id, dialog.FileName,
                System.IO.Path.GetFileNameWithoutExtension(dialog.FileName));
            MessageBox.Show($"{result.Files} file(s) added to {result.Folder}."
                            + (result.Skipped > 0 ? $" {result.Skipped} file(s) already belonged to another mod." : ""),
                "ViceLauncher", MessageBoxButton.OK, MessageBoxImage.Information);
            UpdateActions();
            RenderModCards();
        }
        catch (Exception ex)
        {
            MessageBox.Show("Could not add that file: " + ex.Message, "ViceLauncher",
                MessageBoxButton.OK, MessageBoxImage.Warning);
        }
    }
}
