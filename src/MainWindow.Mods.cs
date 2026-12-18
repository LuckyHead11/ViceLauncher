using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;
using ViceLauncher.Model;
using ViceLauncher.Services;
using ModProgress = ViceLauncher.Services.ModInstaller.ModProgress;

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
        // A folder is not an install: an uninstalled or failed port can leave one behind. Only a
        // port whose state says it is ready counts here, which is what "the ports I have" means.
        var ready = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
        bool Installed(string id)
        {
            if (ready.TryGetValue(id, out var known)) return known;
            var state = PortStore.PortExists(_settings, id)
                ? PortStore.LoadState(_settings, id)
                : null;
            var ok = state?.IsReady == true;
            ready[id] = ok;
            return ok;
        }

        var list = _rows.Select(r => r.Effort)
            .Where(e => e is not null && Installed(e.Id))
            .ToList();
        // The list is built at startup, but the Mods tab can be the first page shown: fall back to
        // the recipes so an installed port is never invisible here.
        foreach (var runner in RunnerCatalog.All())
        {
            if (!Installed(runner.Id)) continue;
            if (list.Any(e => string.Equals(e.Id, runner.Id, StringComparison.OrdinalIgnoreCase))) continue;
            list.Add(new Effort { Id = runner.Id, Name = runner.Name });
        }
        // A port with a recipe but no tracker or runner entry still lives in the ports folder.
        try
        {
            foreach (var dir in Directory.EnumerateDirectories(PathService.Workspace(_settings)))
            {
                var id = Path.GetFileName(dir);
                if (!Installed(id)) continue;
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
        var act = ActivityCenter.Shared.Start("Refreshing mod catalogue", "Reading PortWatch's mod list…");
        try
        {
            ModsHint.Text = "Reading the catalogue…";
            _mods = await ModsCatalog.LoadAsync(force);
            ActivityCenter.Shared.Complete(act, $"{_mods.Mods.Count} mods listed");
            BuildModPortChoices();
            RenderModCards();
            if (_mods.Mods.Count == 0)
                ModsHint.Text = "The mod catalogue could not be read. Check the connection and press Refresh.";
            else if (_mods.Offline)
                ModsHint.Text = $"{_mods.Mods.Count} mods, from the copy saved with the launcher (the live one could not be read).";
            else
                ModsHint.Text = $"{_mods.Mods.Count} mods from PortWatch · add one to an installed port and it lands in that port's mods folder.";
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            ModsHint.Text = "The mod catalogue could not be read: " + ex.Message;
            DebugLog.Write("mods", "catalogue: " + ex.Message);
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
                    "No mod in the PortWatch catalogue has a working tester answer for this port. Change SHOW to see the rest.",
                    "Change SHOW", () => ModPortFilter.Focus())
                : EmptySessionCard("No mods match this view",
                    "Change the search or the SHOW port, or press Refresh to read the catalogue again.",
                    "Refresh catalogue", () => RefreshMods(force: true)));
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
                FontSize = 11,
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
            FontSize = 11,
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

        var ports = InstalledPorts();

        // ---- top bar: back on the left, the repository on the right ----
        var top = new Grid { Margin = new Thickness(0, 0, 0, 14) };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var back = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "\u2190  All mods",
            Padding = new Thickness(12, 6, 14, 6),
            FontWeight = FontWeights.SemiBold
        };
        back.Click += (_, _) =>
        {
            ModDetailScroll.Visibility = Visibility.Collapsed;
            ModsHome.Visibility = Visibility.Visible;
        };
        top.Children.Add(back);

        var repoUrl = RepoWeb(mod.Repo);
        var repo = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = repoUrl.Contains("github.com", StringComparison.OrdinalIgnoreCase)
                ? "Open on GitHub" : "Open repository",
            Padding = new Thickness(12, 6, 14, 6)
        };
        Grid.SetColumn(repo, 2);
        repo.Click += (_, _) => Process.Start(new ProcessStartInfo
        {
            FileName = repoUrl,
            UseShellExecute = true
        });
        top.Children.Add(repo);
        ModDetail.Children.Add(top);

        // ---- hero: the banner, the name and the facts that identify it ----
        var hero = new Border
        {
            Style = (Style)FindResource("StaticCard"),
            CornerRadius = new CornerRadius(14),
            Padding = new Thickness(0),
            Margin = new Thickness(0, 0, 0, 16),
            ClipToBounds = true
        };
        var heroStack = new StackPanel();
        var banner = new Border
        {
            Height = 200,
            CornerRadius = new CornerRadius(13, 13, 0, 0),
            Background = BannerGradient()
        };
        ApplyModImage(banner, mod.Image);
        heroStack.Children.Add(banner);

        var body = new StackPanel { Margin = new Thickness(22, 18, 22, 20) };
        body.Children.Add(new TextBlock
        {
            Text = mod.Name,
            FontSize = 32,
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap
        });

        var pills = new WrapPanel { Margin = new Thickness(0, 10, 0, 0) };
        pills.Children.Add(Pill(Nice(mod.Category)));
        if (mod.Stars > 0) pills.Children.Add(Pill("\u2605 " + mod.Stars));
        if (mod.Licence.Length > 0) pills.Children.Add(Pill(mod.Licence));
        if (mod.ReleaseTag.Length > 0) pills.Children.Add(Pill(mod.ReleaseTag));
        body.Children.Add(pills);

        var lead = mod.Lead.Length > 0 ? mod.Lead : mod.Blurb;
        if (lead.Length > 0)
            body.Children.Add(new TextBlock
            {
                Text = lead,
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap,
                FontSize = 14,
                LineHeight = 21,
                Margin = new Thickness(0, 14, 0, 0)
            });
        heroStack.Children.Add(body);
        hero.Child = heroStack;
        ModDetail.Children.Add(hero);

        if (!mod.IsInstallable)
        {
            var note = new Border
            {
                Style = (Style)FindResource("StaticCard"),
                Padding = new Thickness(18, 14, 18, 14)
            };
            note.Child = new TextBlock
            {
                Text = "This is a launcher or tool, not a mod that drops into a port, so it is opened "
                       + "from its repository.",
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap
            };
            ModDetail.Children.Add(note);
            return;
        }

        var rule = ModRules.For(mod.Id);
        if (rule is not null && rule.Blocked)
        {
            var note = new Border
            {
                Style = (Style)FindResource("StaticCard"),
                Padding = new Thickness(18, 14, 18, 14)
            };
            note.Child = new TextBlock
            {
                Text = ModRules.BlockedReason(rule) + " Use Open on GitHub for its own instructions.",
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap
            };
            ModDetail.Children.Add(note);
            return;
        }

        // ---- two columns: what it is and where it was tested, then the install card ----
        var columns = new Grid();
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        columns.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(352) });

        var left = new StackPanel { Margin = new Thickness(0, 0, 16, 0) };
        var right = new StackPanel();
        Grid.SetColumn(right, 1);
        columns.Children.Add(left);
        columns.Children.Add(right);
        ModDetail.Children.Add(columns);

        // About
        var about = new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(18, 16, 18, 18),
            Margin = new Thickness(0, 0, 0, 12)
        };
        var aboutBody = new StackPanel();
        aboutBody.Children.Add(new TextBlock
        {
            Text = "ABOUT",
            Style = (Style)FindResource("ColHead")
        });
        var summary = mod.Summary.Length > 0 && mod.Summary != mod.Lead ? mod.Summary : "";
        aboutBody.Children.Add(new TextBlock
        {
            Text = summary.Length > 0 ? summary : (mod.Blurb.Length > 0 ? mod.Blurb : "No description in the catalogue."),
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            FontSize = 13,
            LineHeight = 20,
            Margin = new Thickness(0, 9, 0, 0)
        });
        about.Child = aboutBody;
        left.Children.Add(about);

        // Compatibility: compact rows, best first, never a wall of grey text.
        var compat = new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(18, 16, 18, 16)
        };
        var compatBody = new StackPanel();
        var compatHead = new DockPanel { Margin = new Thickness(0, 0, 0, 10) };
        compatHead.Children.Add(new TextBlock
        {
            Text = "COMPATIBILITY",
            Style = (Style)FindResource("ColHead")
        });
        var legend = new TextBlock
        {
            Text = "on your installed ports",
            Style = (Style)FindResource("Meta"),
            HorizontalAlignment = HorizontalAlignment.Right
        };
        DockPanel.SetDock(legend, Dock.Right);
        compatHead.Children.Add(legend);
        compatBody.Children.Add(compatHead);

        if (ports.Count == 0)
        {
            compatBody.Children.Add(new TextBlock
            {
                Text = "No port is installed yet. Install one, then come back.",
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap
            });
        }
        else
        {
            var ranked = ports
                .OrderBy(p => Rank(AnswerFor(mod, p)))
                .ThenBy(p => p.Name, StringComparer.OrdinalIgnoreCase)
                .ToList();
            var grid = new UniformGrid { Columns = 2 };
            foreach (var port in ranked)
            {
                var answer = AnswerFor(mod, port);
                var row = new DockPanel { Margin = new Thickness(0, 0, 12, 7) };
                var dot = new System.Windows.Shapes.Ellipse
                {
                    Width = 7,
                    Height = 7,
                    Fill = CompatBrush(answer),
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(0, 1, 7, 0)
                };
                row.Children.Add(dot);
                row.Children.Add(new TextBlock
                {
                    Text = port.Name,
                    Style = (Style)FindResource("Mono"),
                    FontSize = 12,
                    VerticalAlignment = VerticalAlignment.Center
                });
                row.Children.Add(new TextBlock
                {
                    Text = CompatText(answer),
                    Style = (Style)FindResource("Meta"),
                    Foreground = CompatBrush(answer),
                    VerticalAlignment = VerticalAlignment.Center,
                    HorizontalAlignment = HorizontalAlignment.Right,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                    ToolTip = CompatText(answer)
                });
                grid.Children.Add(row);
            }
            compatBody.Children.Add(grid);
        }
        compat.Child = compatBody;
        left.Children.Add(compat);

        // ---- install card ----
        var installCard = new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(18, 16, 18, 18),
            Margin = new Thickness(0, 0, 0, 12)
        };
        var installBody = new StackPanel();
        installBody.Children.Add(new TextBlock
        {
            Text = "INSTALL",
            Style = (Style)FindResource("ColHead")
        });
        installBody.Children.Add(new TextBlock
        {
            Text = ports.Count == 0
                ? "Install a port first; the mod goes into that port's own mods folder."
                : "Pick the port this mod should go into.",
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 7, 0, 0)
        });

        var picker = new ComboBox
        {
            Margin = new Thickness(0, 12, 0, 0),
            Height = 34,
            VerticalContentAlignment = VerticalAlignment.Center
        };
        var rankedPorts = ports
            .OrderBy(p => Rank(AnswerFor(mod, p)))
            .ThenBy(p => p.Name, StringComparer.OrdinalIgnoreCase)
            .ToList();
        foreach (var port in rankedPorts)
            picker.Items.Add(new ComboBoxItem { Content = port.Name, Tag = port.Id });
        picker.IsEnabled = rankedPorts.Count > 0;
        if (picker.Items.Count > 0) picker.SelectedIndex = 0;
        installBody.Children.Add(picker);

        var portNote = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 8, 0, 0)
        };
        installBody.Children.Add(portNote);

        var install = new Button
        {
            Content = "Download and add",
            Height = 38,
            Margin = new Thickness(0, 14, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            FontWeight = FontWeights.SemiBold,
            Background = Brush("SuccessBrush"),
            Foreground = Brush("SuccessTextBrush"),
            BorderBrush = Brush("SuccessBrush"),
            Style = (Style)FindResource("Secondary")
        };
        var remove = new Button
        {
            Style = (Style)FindResource("Danger"),
            Content = "Remove from this port",
            Margin = new Thickness(0, 6, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            IsEnabled = false
        };
        installBody.Children.Add(install);
        installBody.Children.Add(remove);

        var modBar = new ProgressBar
        {
            Style = (Style)FindResource("Bar"),
            Height = 5,
            Minimum = 0,
            Maximum = 100,
            Margin = new Thickness(0, 10, 0, 0),
            Visibility = Visibility.Collapsed
        };
        installBody.Children.Add(modBar);

        var status = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 10, 0, 0)
        };
        installBody.Children.Add(status);
        if (!string.IsNullOrWhiteSpace(rule?.Note))
            installBody.Children.Add(new TextBlock
            {
                Text = rule!.Note!,
                Style = (Style)FindResource("Meta"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 8, 0, 0)
            });
        installCard.Child = installBody;
        right.Children.Add(installCard);

        // ---- details card ----
        var details = new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(18, 16, 18, 16)
        };
        var detailsBody = new StackPanel();
        detailsBody.Children.Add(new TextBlock
        {
            Text = "DETAILS",
            Style = (Style)FindResource("ColHead"),
            Margin = new Thickness(0, 0, 0, 8)
        });
        void Fact(string label, string value)
        {
            if (value.Length == 0) return;
            var row = new DockPanel { Margin = new Thickness(0, 3, 0, 3) };
            row.Children.Add(new TextBlock
            {
                Text = label,
                Style = (Style)FindResource("Meta"),
                Width = 92
            });
            row.Children.Add(new TextBlock
            {
                Text = value,
                FontSize = 12,
                TextWrapping = TextWrapping.Wrap,
                TextTrimming = TextTrimming.CharacterEllipsis,
                ToolTip = value
            });
            detailsBody.Children.Add(row);
        }
        Fact("Category", Nice(mod.Category));
        Fact("Stars", mod.Stars.ToString());
        Fact("Licence", mod.Licence);
        Fact("Repository", mod.Repo);
        Fact("Release", mod.ReleaseTag);
        details.Child = detailsBody;
        right.Children.Add(details);

        Effort? SelectedPort() =>
            rankedPorts.FirstOrDefault(p =>
                string.Equals(p.Id, (picker.SelectedItem as ComboBoxItem)?.Tag as string,
                              StringComparison.OrdinalIgnoreCase));

        var working = false;
        void SyncButtons(bool writeStatus = true)
        {
            var port = SelectedPort();
            var entry = port is null ? null : ModInstaller.Installed().FirstOrDefault(m =>
                m.PortId.Equals(port.Id, StringComparison.OrdinalIgnoreCase)
                && m.ModId.Equals(mod.Id, StringComparison.OrdinalIgnoreCase));
            var update = entry is not null && mod.ReleaseTag.Length > 0
                         && !entry.Version.Equals(mod.ReleaseTag, StringComparison.OrdinalIgnoreCase);
            var check = entry is not null && port is not null
                ? ModInstaller.Verify(_settings, port.Id, entry)
                : new ModInstaller.VerifyResult(true, "");
            var broken = entry is not null && !check.Ok;

            string? block = null;
            if (port is not null)
            {
                var layout = ModLayout.For(_settings, port.Id);
                if (rule is not null && !ModRules.FamilyAllowed(rule, layout.Family))
                {
                    var names = string.Join(", ", (rule.Families ?? new List<string>()).Select(ModRules.FamilyLabel));
                    block = $"Built for {names} only. {port.Name} is {ModRules.FamilyLabel(layout.Family)}.";
                }
                else if (rule?.Requires == "kerosene" && !layout.HasKerosene)
                {
                    block = "Requires Kerosene: install Kerosene on this port first, then add this.";
                }
            }
            install.Content = working ? "Working…" : broken ? "Repair" : update ? "Update" : entry is not null ? "Reinstall" : "Download and add";
            install.IsEnabled = !working && port is not null && block is null;
            remove.IsEnabled = !working && entry is not null;
            picker.IsEnabled = !working && rankedPorts.Count > 0;

            if (port is null)
            {
                portNote.Text = "";
                if (writeStatus) status.Text = "";
                return;
            }

            var answer = AnswerFor(mod, port);
            portNote.Text = CompatText(answer);
            portNote.Foreground = CompatBrush(answer);
            if (!writeStatus) return;
            if (block is not null)
            {
                status.Foreground = Brush("WarnBrush");
                status.Text = block;
                return;
            }
            status.Foreground = Brush("MutedBrush");
            status.Text = entry is null
                ? rule?.Requires switch
                {
                    "vise" => "VISE will be installed on this port automatically if it is missing.",
                    "vicehook" => "ViceHook will be installed on this port automatically if it is missing.",
                    _ => ""
                }
                : broken
                    ? $"Incomplete install: {check.Detail}. Click Repair to reinstall."
                    : $"Installed ({entry.Version})" + (update ? $" \u00b7 {mod.ReleaseTag} available" : "");
            if (broken) status.Foreground = Brush("WarnBrush");
        }

        picker.SelectionChanged += (_, _) =>
        {
            if (!working)
            {
                modBar.Visibility = Visibility.Collapsed;
                SyncButtons();
            }
        };
        SyncButtons();

        install.Click += async (_, _) =>
        {
            var port = SelectedPort();
            if (port is null || working) return;

            var answer = AnswerFor(mod, port);
            if (answer?.Works != true)
            {
                var why = answer is null
                    ? $"No PortWatch tester has confirmed this mod on {port.Name}."
                    : answer.Broken
                        ? $"PortWatch testers report this mod broken on {port.Name} ({answer.Yes} of {answer.N})."
                        : $"Only {answer.Yes} of {answer.N} testers got this mod working on {port.Name}.";
                // The launcher's own dialog, owned by this window: a native message box can open
                // behind a custom-chrome window and leave the button looking dead.
                if (!Dialog.YesNo(this, "Install on an unconfirmed port?",
                        why, "It may crash the game or do nothing. Add it anyway?",
                        "Add anyway", "Cancel"))
                    return;
            }

            working = true;
            SyncButtons(writeStatus: false);
            install.IsEnabled = false;
            install.Content = "Downloading\u2026";
            modBar.Visibility = Visibility.Visible;
            modBar.IsIndeterminate = true;
            modBar.Value = 0;
            status.Foreground = Brush("MutedBrush");
            status.Text = "Preparing…";
            var act = ActivityCenter.Shared.Start($"Installing mod {mod.Name} into {port.Name}", "Preparing…");
            var progress = new Progress<ModProgress>(p =>
            {
                modBar.Visibility = Visibility.Visible;
                if (p.Percent is null)
                {
                    modBar.IsIndeterminate = true;
                    modBar.Value = 0;
                }
                else
                {
                    modBar.IsIndeterminate = false;
                    modBar.Value = Math.Clamp(p.Percent.Value, 0, 100);
                }
                status.Foreground = Brush("MutedBrush");
                status.Text = p.Detail;
                ActivityCenter.Shared.Update(act, p.Percent, p.Detail);
            });
            try
            {
                var result = await ModInstaller.InstallAsync(_settings, mod, port.Id,
                    CancellationToken.None, progress);
                ActivityCenter.Shared.Complete(act, $"Installed {mod.Name} — {Count(result.Files, "file")}");
                modBar.IsIndeterminate = false;
                modBar.Value = 100;
                working = false;
                SyncButtons();
                UpdateActions();
                RenderModCards();
                status.Foreground = Brush("MutedBrush");
                status.Text = $"{Count(result.Files, "file")} added to {result.Folder} ({result.Version})."
                              + (result.Skipped > 0 ? $" {Count(result.Skipped, "file")} already belonged to another mod." : "")
                              + (result.Note.Length > 0 ? " " + result.Note : "");
            }
            catch (Exception ex)
            {
                ActivityCenter.Shared.Fail(act, ex.Message);
                modBar.Visibility = Visibility.Collapsed;
                status.Foreground = Brush("DangerBrush");
                status.Text = "Could not install: " + ex.Message;
                DebugLog.Write("mods", $"install {mod.Id} on {port.Id} failed: {ex.Message}");
            }
            finally
            {
                working = false;
                // Put the button back without clearing the result line that was just set.
                SyncButtons(writeStatus: false);
            }
        };

        remove.Click += async (_, _) =>
        {
            var port = SelectedPort();
            if (port is null || working) return;
            if (!Dialog.YesNo(this, $"Remove {mod.Name}?",
                    $"Its files are deleted from {port.Name}'s mods folder.", "",
                    "Remove", "Cancel"))
                return;
            working = true;
            SyncButtons(writeStatus: false);
            install.IsEnabled = false;
            remove.IsEnabled = false;
            modBar.Visibility = Visibility.Visible;
            modBar.IsIndeterminate = true;
            modBar.Value = 0;
            status.Foreground = Brush("MutedBrush");
            status.Text = "Finding the mod's files…";
            var act = ActivityCenter.Shared.Start($"Removing mod {mod.Name} from {port.Name}",
                "Finding the mod's files…");
            var progress = new Progress<ModProgress>(p =>
            {
                modBar.Visibility = Visibility.Visible;
                if (p.Percent is null)
                {
                    modBar.IsIndeterminate = true;
                    modBar.Value = 0;
                }
                else
                {
                    modBar.IsIndeterminate = false;
                    modBar.Value = Math.Clamp(p.Percent.Value, 0, 100);
                }
                status.Foreground = Brush("MutedBrush");
                status.Text = p.Detail;
                ActivityCenter.Shared.Update(act, p.Percent, p.Detail);
            });
            try
            {
                var removed = await ModInstaller.RemoveAsync(_settings, port.Id, mod.Id, progress);
                ActivityCenter.Shared.Complete(act, $"Removed {mod.Name} — {removed} file(s)");
                modBar.Visibility = Visibility.Collapsed;
                working = false;
                status.Foreground = Brush("MutedBrush");
                status.Text = $"Removed {Count(removed, "file")}.";
                SyncButtons(writeStatus: false);
                UpdateActions();
                RenderModCards();
            }
            catch (Exception ex)
            {
                ActivityCenter.Shared.Fail(act, ex.Message);
                modBar.Visibility = Visibility.Collapsed;
                status.Foreground = Brush("DangerBrush");
                status.Text = "Could not remove: " + ex.Message;
                DebugLog.Write("mods", $"remove {mod.Id} on {port.Id} failed: {ex.Message}");
            }
            finally
            {
                working = false;
                SyncButtons(writeStatus: false);
            }
        };
    }

    /// <summary>Order the compatibility list by how useful a port is for this mod.</summary>
    /// <summary>Development: press install on an unconfirmed port and report the warning.</summary>
    public async Task<string> ModWarningTest()
    {
        SelectTab("mods");
        for (var i = 0; i < 60 && (_modsLoading || _mods is null); i++) await Task.Delay(250);
        if (_mods is null) return "no catalogue";
        var ports = InstalledPorts();
        var mod = _mods.Mods.FirstOrDefault(m => m.IsInstallable
            && ports.Any(p => AnswerFor(m, p)?.Works != true));
        var port = mod is null ? null : ports.First(p => AnswerFor(mod, p)?.Works != true);
        if (mod is null || port is null) return "no unconfirmed port to try";

        OpenModDetail(mod);
        await Task.Delay(300);

        var combo = FindVisual<ComboBox>(ModDetail);
        var item = combo?.Items.OfType<ComboBoxItem>()
            .FirstOrDefault(i => string.Equals(i.Tag as string, port.Id, StringComparison.OrdinalIgnoreCase));
        if (combo is null || item is null) return "no picker";
        combo.SelectedItem = item;
        await Task.Delay(200);

        var install = FindVisual<Button>(ModDetail,
            b => (b.Content as string)?.StartsWith("Download", StringComparison.OrdinalIgnoreCase) == true);
        if (install is null) return "no install button";

        // The handler opens a modal window, so close it from the dispatcher while it runs.
        var shown = false;
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(800) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            var open = Application.Current.Windows.OfType<Window>()
                .FirstOrDefault(w => w.Title.Contains("unconfirmed", StringComparison.OrdinalIgnoreCase));
            shown = open is not null;
            open?.Close();
        };
        timer.Start();
        install.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        timer.Stop();
        await Task.Delay(150);
        return shown
            ? $"warning shown for {mod.Name} on {port.Name}"
            : "NO WARNING";
    }

    private static T? FindVisual<T>(DependencyObject root, Func<T, bool>? match = null)
        where T : DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is T hit && (match is null || match(hit))) return hit;
            var deeper = FindVisual(child, match);
            if (deeper is not null) return deeper;
        }
        return null;
    }

    private static int Rank(ModAnswer? answer) =>
        answer is null ? 2 : answer.Works ? 0 : answer.Broken ? 3 : 1;

    private static string CompatText(ModAnswer? answer) => answer is null
        ? "Not tested"
        : answer.Works
            ? $"Works \u00b7 {answer.Yes}/{answer.N}" + (answer.Confirmed ? "" : " early")
            : answer.Broken
                ? $"Reported broken \u00b7 {answer.Yes}/{answer.N}"
                : $"Testing \u00b7 {answer.Yes}/{answer.N}";

    private Brush CompatBrush(ModAnswer? answer) => answer is null
        ? Brush("MutedBrush")
        : answer.Works ? Brush("SuccessBrush")
        : answer.Broken ? Brush("DangerBrush")
        : Brush("WarnBrush");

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

    private async void AddCustomMod_Click(object sender, RoutedEventArgs e)
    {
        var ports = InstalledPorts();
        if (ports.Count == 0)
        {
            Dialog.Info(this, "ViceLauncher", "Install a port first, then add a mod to it.");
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
        var portName = ports.FirstOrDefault(p => string.Equals(p.Id, id, StringComparison.OrdinalIgnoreCase))?.Name ?? id;
        var fileName = System.IO.Path.GetFileName(dialog.FileName);
        var act = ActivityCenter.Shared.Start($"Adding mod file {fileName} to {portName}", "Preparing the mod file…");
        var progress = new Progress<ModProgress>(p =>
        {
            StatusText.Text = p.Detail;
            ActivityCenter.Shared.Update(act, p.Percent, p.Detail);
        });
        try
        {
            var result = await ModInstaller.InstallCustomAsync(_settings, id, dialog.FileName,
                System.IO.Path.GetFileNameWithoutExtension(dialog.FileName), progress);
            ActivityCenter.Shared.Complete(act, $"Added {Count(result.Files, "file")} to {portName}");
            StatusText.Text = $"{Count(result.Files, "file")} added to {result.Folder}.";
            Dialog.Info(this, "ViceLauncher",
                $"{Count(result.Files, "file")} added to {result.Folder}."
                + (result.Skipped > 0 ? $" {Count(result.Skipped, "file")} already belonged to another mod." : ""));
            UpdateActions();
            RenderModCards();
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            StatusText.Text = "Could not add that file: " + ex.Message;
            Dialog.Info(this, "Could not add that file", "Could not add that file: " + ex.Message);
        }
    }
}
