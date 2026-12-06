using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Windows;
using System.Windows.Controls;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>Adds or edits a runner that is not on the tracker.</summary>
public partial class RunnerWindow : Window
{
    private readonly Action _saved;
    private string _originalId = "";
    private readonly Settings? _settings;
    private readonly List<string> _taken;
    private bool _filling;

    public RunnerWindow(Action saved, RunnerEntry? existing = null,
                        IEnumerable<string>? takenIds = null, Settings? settings = null)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        _saved = saved;
        _settings = settings;
        _taken = takenIds?.ToList() ?? new List<string>();
        RemoveButton.Visibility = Visibility.Collapsed;

        _filling = true;
        try
        {
            RunnerBox.Items.Add(new ComboBoxItem { Content = "New runner", Tag = "" });
            foreach (var entry in RunnerCatalog.All().Where(e => RunnerCatalog.IsUserEntry(e.Id))
                                                   .OrderBy(e => e.Name, StringComparer.OrdinalIgnoreCase))
                RunnerBox.Items.Add(new ComboBoxItem { Content = entry.Name, Tag = entry.Id });

            var index = 0;
            if (existing is not null)
            {
                for (var i = 1; i < RunnerBox.Items.Count; i++)
                    if (RunnerBox.Items[i] is ComboBoxItem { Tag: string id }
                        && id.Equals(existing.Id, StringComparison.OrdinalIgnoreCase)) { index = i; break; }
            }
            RunnerBox.SelectedIndex = index;
            Fill(index == 0 ? null : existing);
        }
        finally
        {
            _filling = false;
        }
        UpdateHint();
        UpdateSourceState();
    }

    private void Runner_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (_filling) return;
        var id = (RunnerBox.SelectedItem as ComboBoxItem)?.Tag as string ?? "";
        Fill(id.Length == 0 ? null : RunnerCatalog.Find(id));
        UpdateHint();
        UpdateSourceState();
    }

    private void New_Click(object sender, RoutedEventArgs e)
    {
        _filling = true;
        RunnerBox.SelectedIndex = 0;
        _filling = false;
        Fill(null);
        UpdateHint();
        UpdateSourceState();
        NameBox.Focus();
    }

    /// <summary>Puts one runner into the form, or clears it for a new one.</summary>
    private void Fill(RunnerEntry? existing)
    {
        _originalId = existing?.Id ?? "";
        Title = existing is null ? "Runners" : "Edit runner";
        HeadingText.Text = existing is null ? "Add a runner" : "Edit runner";
        RemoveButton.Visibility = existing is null ? Visibility.Collapsed : Visibility.Visible;

        NameBox.Text = existing?.Name ?? "";
        RepoBox.Text = existing is null
            ? ""
            : (existing.Recipe.Repo.Length > 0 ? existing.Recipe.Repo : existing.Repo);
        BranchBox.Text = existing?.Recipe.Branch is { Length: > 0 } branch ? branch : "main";
        ExeBox.Text = existing?.Recipe.Run.Exe ?? "";
        ArgsBox.Text = existing?.Recipe.Run.Args ?? "";
        WorkBox.Text = existing?.Recipe.Run.WorkingDir ?? "";
        NotesBox.Text = existing?.Notes ?? "";
        GpuBox.Text = existing is null ? "" : string.Join(", ", existing.Gpu);
        AssetBox.Text = existing?.Recipe.Source.Asset is { Length: > 0 } asset ? asset : "*.zip";

        SourceBox.SelectedIndex = existing?.Recipe.Prep.Type == "setup-cmd"
            ? 2
            : existing?.Recipe.Source.Type switch
            {
                "release" => 1,
                _ => 0
            };

        DestBox.SelectedIndex = existing is not null
            && string.Equals(existing.Recipe.Source.Dest, "game", StringComparison.OrdinalIgnoreCase) ? 1 : 0;
    }

    private void Name_Changed(object sender, TextChangedEventArgs e)
    {
        UpdateHint();
        UpdateSourceState();
    }

    private void Source_Changed(object sender, SelectionChangedEventArgs e) => UpdateSourceState();

    private void UpdateSourceState()
    {
        if (AssetBox is null) return;

        var release = SourceBox.SelectedIndex == 1;
        AssetBox.IsEnabled = release;
        DestBox.IsEnabled = SourceBox.SelectedIndex != 0;
    }

    private void UpdateHint()
    {
        if (HintText is null) return;

        var id = Slug(NameBox.Text);
        HintText.Text = id.Length == 0
            ? "The name becomes the runner's id."
            : "Saved as “" + id + "”. It joins the table with the other ports.";
    }


    private RunnerEntry BuildEntry(string id)
    {
        return new RunnerEntry
        {
            Id = id,
            Name = NameBox.Text.Trim(),
            Repo = RepoBox.Text.Trim(),
            Branch = string.IsNullOrWhiteSpace(BranchBox.Text) ? "main" : BranchBox.Text.Trim(),
            Approach = "Custom runner",
            Gpu = GpuBox.Text.Split(new[] { ',', '/' }, StringSplitOptions.RemoveEmptyEntries)
                .Select(g => g.Trim().ToUpperInvariant()).ToArray(),
            Notes = NotesBox.Text.Trim(),
            Recipe = new Recipe
            {
                Id = id,
                Repo = RepoBox.Text.Trim(),
                Branch = string.IsNullOrWhiteSpace(BranchBox.Text) ? "main" : BranchBox.Text.Trim(),
                Source = new SourceSpec
                {
                    Type = SourceBox.SelectedIndex switch
                    {
                        1 => "release",
                        2 => "git",
                        _ => "git"
                    },
                    Asset = string.IsNullOrWhiteSpace(AssetBox.Text) ? "*.zip" : AssetBox.Text.Trim(),
                    Dest = DestBox.SelectedIndex == 1 ? "game" : "app"
                },
                Prep = new PrepSpec
                {
                    Type = SourceBox.SelectedIndex == 2 ? "setup-cmd" : "none"
                },
                Run = new RunSpec
                {
                    Exe = ExeBox.Text.Trim(),
                    Args = ArgsBox.Text.Trim(),
                    WorkingDir = WorkBox.Text.Trim()
                },
                Notes = NotesBox.Text.Trim()
            }
        };

    }

    private void Import_Click(object sender, RoutedEventArgs e)
    {
        var dialog = new Microsoft.Win32.OpenFileDialog
        {
            Title = "Import a runner",
            Filter = "Runner JSON (*.json)|*.json|All files (*.*)|*.*"
        };
        if (dialog.ShowDialog() != true) return;

        try
        {
            var options = new JsonSerializerOptions
            {
                PropertyNameCaseInsensitive = true,
                Converters = { new JsonStringEnumConverter() }
            };
            var entry = JsonSerializer.Deserialize<RunnerEntry>(File.ReadAllText(dialog.FileName), options);
            if (entry is null || string.IsNullOrWhiteSpace(entry.Name))
            {
                StatusText.Text = "That file is not a runner.";
                return;
            }

            NameBox.Text = entry.Name;
            RepoBox.Text = entry.Recipe.Repo.Length > 0 ? entry.Recipe.Repo : entry.Repo;
            BranchBox.Text = string.IsNullOrWhiteSpace(entry.Recipe.Branch) ? "main" : entry.Recipe.Branch;
            ExeBox.Text = entry.Recipe.Run.Exe;
            ArgsBox.Text = entry.Recipe.Run.Args;
            WorkBox.Text = entry.Recipe.Run.WorkingDir;
            NotesBox.Text = entry.Notes;
            GpuBox.Text = string.Join(", ", entry.Gpu);
            AssetBox.Text = entry.Recipe.Source.Asset;
            SourceBox.SelectedIndex = entry.Recipe.Prep.Type == "setup-cmd"
                ? 2
                : entry.Recipe.Source.Type == "release" ? 1 : 0;
            DestBox.SelectedIndex = string.Equals(entry.Recipe.Source.Dest, "game",
                StringComparison.OrdinalIgnoreCase) ? 1 : 0;
            StatusText.Text = "Imported. Check the fields, then save.";
            UpdateHint();
            UpdateSourceState();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not read that file: " + ex.Message;
        }
    }

    private void Export_Click(object sender, RoutedEventArgs e)
    {
        if (string.IsNullOrWhiteSpace(NameBox.Text) || string.IsNullOrWhiteSpace(RepoBox.Text)
            || string.IsNullOrWhiteSpace(ExeBox.Text))
        {
            StatusText.Text = "A name, a repository and an executable are needed first.";
            return;
        }

        var id = _originalId.Length > 0 ? _originalId : Slug(NameBox.Text);
        var dialog = new Microsoft.Win32.SaveFileDialog
        {
            Title = "Export this runner",
            Filter = "Runner JSON (*.json)|*.json",
            FileName = (id.Length > 0 ? id : "runner") + ".json"
        };
        if (dialog.ShowDialog() != true) return;

        try
        {
            var options = new JsonSerializerOptions
            {
                WriteIndented = true,
                PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
                Converters = { new JsonStringEnumConverter() }
            };
            File.WriteAllText(dialog.FileName, JsonSerializer.Serialize(BuildEntry(id), options));
            StatusText.Text = "Exported. Share the file; others can import it.";
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not export: " + ex.Message;
        }
    }

    private void Save_Click(object sender, RoutedEventArgs e)
    {
        var name = NameBox.Text.Trim();
        var repo = RepoBox.Text.Trim();
        var exe = ExeBox.Text.Trim();

        if (name.Length == 0 || repo.Length == 0 || exe.Length == 0)
        {
            StatusText.Text = "A name, a repository and an executable are required.";
            return;
        }

        var id = _originalId.Length > 0 ? _originalId : Slug(name);
        if (id.Length == 0)
        {
            StatusText.Text = "That name has no letters or digits to make an id from.";
            return;
        }

        var collides = RecipeStore.ShippedExists(id) && !RunnerCatalog.IsUserEntry(id);
        var duplicate = _taken.Any(t => t.Equals(id, StringComparison.OrdinalIgnoreCase)) &&
                        !id.Equals(_originalId, StringComparison.OrdinalIgnoreCase);

        if (collides || duplicate)
        {
            StatusText.Text = "That id is already used by a port in the list; pick a different name.";
            return;
        }

        var entry = BuildEntry(id);

        try
        {
            RunnerCatalog.SaveUserEntry(entry);
            _saved();
            Close();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not save: " + ex.Message;
        }
    }

    private void Remove_Click(object sender, RoutedEventArgs e)
    {
        var id = _originalId.Length > 0 ? _originalId : Slug(NameBox.Text);

        if (!RunnerCatalog.IsUserEntry(id))
        {
            StatusText.Text = "Nothing to remove: that runner was not added here.";
            return;
        }

        var answer = MessageBox.Show(this,
            "Remove “" + id + "” from the list? Its install folder stays on disk.",
            "ViceLauncher", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (answer != MessageBoxResult.OK) return;

        RunnerCatalog.RemoveUserEntry(id);

        if (_settings is not null && PortStore.PortExists(_settings, id))
        {
            var dir = PathService.PortDir(_settings, id);
            var delete = MessageBox.Show(this,
                "Also delete the port's folder?\n\n" + dir +
                "\n\nThis removes its files, links and downloads. Your GTA VI folder is not touched.",
                "ViceLauncher", MessageBoxButton.YesNo, MessageBoxImage.Question);

            if (delete == MessageBoxResult.Yes)
            {
                try { FsUtil.DeleteTree(dir); }
                catch (Exception ex) { StatusText.Text = "The folder could not be removed: " + ex.Message; }
            }
        }

        _saved();
        Close();
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();

    private static string Slug(string name)
    {
        var chars = name.Trim().ToLowerInvariant()
            .Select(c => char.IsLetterOrDigit(c) ? c : '-')
            .ToArray();

        var slug = new string(chars);
        while (slug.Contains("--")) slug = slug.Replace("--", "-");
        return slug.Trim('-');
    }
}
