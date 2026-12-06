using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using ViceLauncher.Model;
using ViceLauncher.Services;
using Forms = System.Windows.Forms;

namespace ViceLauncher;

/// <summary>
/// The save manager: named saves per port, captured from the port's own save folder, imported from a
/// zip or folder, restored, renamed and exported. The pre-made saves that ship with a port are listed
/// below the user's own.
/// </summary>
public partial class SaveManagerWindow : Window
{
    private readonly Settings _settings;
    private readonly Effort _effort;
    private readonly Recipe _recipe;

    public SaveManagerWindow(Settings settings, Effort effort, Recipe recipe)
    {
        InitializeComponent();
        _settings = settings;
        _effort = effort;
        _recipe = recipe;

        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        PortLine.Text = $"{effort.Name} · {effort.Repo}";
        FolderLine.Text = "Saves folder: " + SaveManager.SaveFolder(settings, effort.Id, recipe);
        UpdateFolderLineForChosen();
        BuildActions();
        Reload();
    }

    private bool HasChosenFolder =>
        _settings.SaveOverrides is not null && _settings.SaveOverrides.ContainsKey(_effort.Id);

    private void UpdateFolderLine() =>
        FolderLine.Text = "Saves folder: " + SaveManager.SaveFolder(_settings, _effort.Id, _recipe);

    private void UpdateFolderLineForChosen()
    {
        UpdateFolderLine();
        if (HasChosenFolder) FolderLine.Text += "  (chosen by you)";
    }

    /// <summary>Lets the user point a port's saves at the folder it really writes to.</summary>
    private void ChangeFolder()
    {
        using var dialog = new Forms.FolderBrowserDialog
        {
            Description = "Choose the folder this port keeps its saves in",
            UseDescriptionForTitle = true,
            ShowNewFolderButton = true
        };
        var current = SaveManager.SaveFolder(_settings, _effort.Id, _recipe);
        if (Directory.Exists(current)) dialog.SelectedPath = current;
        if (dialog.ShowDialog() != Forms.DialogResult.OK) return;
        _settings.SaveOverrides[_effort.Id] = dialog.SelectedPath;
        PortStore.SaveSettings(_settings);
        UpdateFolderLineForChosen();
        SetStatus("Saves for this port now come from " + dialog.SelectedPath);
    }

    private void UseRecipeFolder()
    {
        if (!HasChosenFolder) return;
        _settings.SaveOverrides.Remove(_effort.Id);
        PortStore.SaveSettings(_settings);
        UpdateFolderLineForChosen();
        SetStatus("Back to the folder the port's recipe names.");
    }

    private void OpenSaveFolder()
    {
        try
        {
            var folder = SaveManager.SaveFolder(_settings, _effort.Id, _recipe);
            Directory.CreateDirectory(folder);
            Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true });
        }
        catch (Exception ex) { SetStatus("Could not open the folder: " + ex.Message); }
    }

    private void BuildActions()
    {
        var capture = new Button
        {
            Style = (Style)FindResource("Primary"),
            Content = "Save current",
            MinWidth = 128,
            ToolTip = "Keep the port's save folder as a named save"
        };
        capture.Click += (_, _) => Capture();
        Actions.Children.Add(capture);

        var zip = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Import zip…",
            Margin = new Thickness(8, 0, 0, 0)
        };
        zip.Click += (_, _) => ImportZip();
        Actions.Children.Add(zip);

        var folder = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Import folder…",
            Margin = new Thickness(8, 0, 0, 0)
        };
        folder.Click += (_, _) => ImportFolder();
        Actions.Children.Add(folder);

        var open = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Open my saves folder",
            Margin = new Thickness(8, 0, 0, 0)
        };
        open.Click += (_, _) =>
        {
            try
            {
                var folder = SaveManager.Root(_settings, _effort.Id);
                Directory.CreateDirectory(folder);
                Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true });
            }
            catch (Exception ex) { SetStatus("Could not open the folder: " + ex.Message); }
        };
        Actions.Children.Add(open);

        var change = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Change folder…",
            Margin = new Thickness(8, 0, 0, 0),
            ToolTip = "Point this port's saves at the folder it really writes to"
        };
        change.Click += (_, _) => ChangeFolder();
        Actions.Children.Add(change);

        if (HasChosenFolder)
        {
            var reset = new Button
            {
                Style = (Style)FindResource("Ghost"),
                Content = "Use recipe folder",
                Margin = new Thickness(8, 0, 0, 0)
            };
            reset.Click += (_, _) => UseRecipeFolder();
            Actions.Children.Add(reset);
        }

        var openSaves = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Open save folder",
            Margin = new Thickness(8, 0, 0, 0)
        };
        openSaves.Click += (_, _) => OpenSaveFolder();
        Actions.Children.Add(openSaves);
    }

    private void Reload()
    {
        var slots = SaveManager.Slots(_settings, _effort.Id);
        SlotsHead.Text = slots.Count == 0 ? "YOUR SAVES" : $"YOUR SAVES · {slots.Count}";
        SlotList.Children.Clear();
        if (slots.Count == 0)
            SlotList.Children.Add(Muted("Nothing kept yet. “Save current” keeps this port's save folder as one."));
        foreach (var slot in slots) SlotList.Children.Add(SlotRow(slot));

        // The automatic backups made before or after a play, newest first.
        var autos = SaveManager.AutoBackups(_settings, _effort.Id);
        AutoHead.Visibility = autos.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutoHead.Text = autos.Count == 1 ? "AUTOMATIC BACKUPS · 1" : $"AUTOMATIC BACKUPS · {autos.Count}";
        AutoList.Children.Clear();
        foreach (var backup in autos) AutoList.Children.Add(AutoRow(backup));

        var premades = SaveManager.Premades(_effort.Id);
        PremadeHead.Visibility = Visibility.Visible;
        PremadeList.Children.Clear();
        if (premades.Count == 0)
            PremadeList.Children.Add(Muted("No pre-made saves ship with this port."));
        else
            foreach (var premade in premades) PremadeList.Children.Add(PremadeRow(premade));

        // Saves kept by every other port, with the name they were saved under.
        var others = SaveManager.OtherSlots(_settings, _effort.Id);
        OtherHead.Visibility = others.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        OtherHead.Text = others.Count == 1 ? "SAVES IN OTHER PORTS · 1" : $"SAVES IN OTHER PORTS · {others.Count}";
        OtherList.Children.Clear();
        foreach (var other in others) OtherList.Children.Add(OtherSlotRow(other));
    }

    /// <summary>One save from another port: its own name, where it came from, and one button to copy it.</summary>
    private UIElement OtherSlotRow(OtherSlot other)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        text.Children.Add(new TextBlock
        {
            Text = other.Slot.Name,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(new TextBlock
        {
            Text = other.PortName + " · " + other.Slot.Detail,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 3, 0, 0),
            TextWrapping = TextWrapping.Wrap
        });
        grid.Children.Add(text);

        var add = RowButton("Add to my saves", "Secondary", () => AddOther(other));
        add.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(add, 1);
        grid.Children.Add(add);

        return new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 10, 10, 10),
            Margin = new Thickness(0, 0, 0, 8),
            Child = grid
        };
    }

    private void AddOther(OtherSlot other)
    {
        try
        {
            var slot = SaveManager.AddFromOther(_settings, _effort.Id, other);
            SetStatus($"Added “{slot.Name}” from {other.PortName}. Press Restore on it to use it.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not add the save: " + ex.Message); }
    }

    private UIElement SlotRow(SaveSlot slot)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        text.Children.Add(new TextBlock
        {
            Text = slot.Name,
            FontSize = 13,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(new TextBlock
        {
            Text = slot.Detail,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 3, 0, 0),
            TextWrapping = TextWrapping.Wrap
        });
        grid.Children.Add(text);

        var buttons = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(12, 0, 0, 0)
        };
        buttons.Children.Add(RowButton("Restore", "Secondary", () => Restore(slot)));
        buttons.Children.Add(RowButton("Export…", "Ghost", () => Export(slot)));
        buttons.Children.Add(RowButton("Rename…", "Ghost", () => Rename(slot)));
        buttons.Children.Add(RowButton("Delete", "Ghost", () => Delete(slot)));
        Grid.SetColumn(buttons, 1);
        grid.Children.Add(buttons);

        return new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 10, 10, 10),
            Margin = new Thickness(0, 0, 0, 8),
            Child = grid
        };
    }

    private UIElement PremadeRow(PremadeSave premade)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        text.Children.Add(new TextBlock
        {
            Text = premade.Name,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(new TextBlock
        {
            Text = premade.Detail,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 3, 0, 0)
        });
        grid.Children.Add(text);

        var add = RowButton("Add to my saves", "Secondary", () => AddPremade(premade));
        add.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(add, 1);
        grid.Children.Add(add);

        return new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 10, 10, 10),
            Margin = new Thickness(0, 0, 0, 8),
            Child = grid
        };
    }

    /// <summary>One automatic backup, with the three things worth doing to it.</summary>
    private UIElement AutoRow(AutoBackup backup)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        text.Children.Add(new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(backup.Reason)
                ? "Automatic backup"
                : char.ToUpperInvariant(backup.Reason[0]) + backup.Reason[1..],
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(new TextBlock
        {
            Text = backup.Detail,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 3, 0, 0),
            TextWrapping = TextWrapping.Wrap
        });
        grid.Children.Add(text);

        var buttons = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(12, 0, 0, 0)
        };
        buttons.Children.Add(RowButton("Restore", "Secondary", () => RestoreAuto(backup)));
        buttons.Children.Add(RowButton("Export…", "Ghost", () => ExportAuto(backup)));
        buttons.Children.Add(RowButton("Delete", "Ghost", () => DeleteAuto(backup)));
        Grid.SetColumn(buttons, 1);
        grid.Children.Add(buttons);

        return new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 10, 10, 10),
            Margin = new Thickness(0, 0, 0, 8),
            Child = grid
        };
    }

    private void RestoreAuto(AutoBackup backup)
    {
        var answer = MessageBox.Show(this,
            $"Replace this port's saves with the backup from {backup.CreatedText}?\n\n" +
            "The saves in place now are kept as an export first, and the port can be closed while this runs.",
            "Save manager", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (answer != MessageBoxResult.OK) return;

        try
        {
            var previous = SaveManager.ApplyAuto(_settings, _effort.Id, _recipe, backup, _ => { });
            SetStatus(previous.Length > 0
                ? $"Restored the backup. The previous saves are at {Path.GetFileName(previous)}."
                : "Restored the backup.");
        }
        catch (Exception ex) { SetStatus("Could not restore the backup: " + ex.Message); }
    }

    private void ExportAuto(AutoBackup backup)
    {
        using var dialog = new Forms.SaveFileDialog
        {
            Title = "Export this backup",
            FileName = "backup-" + backup.Created.LocalDateTime.ToString("yyyyMMdd-HHmm") + ".zip",
            Filter = "Zip archive (*.zip)|*.zip"
        };
        if (dialog.ShowDialog() != Forms.DialogResult.OK) return;

        try
        {
            SaveManager.ExportAuto(_settings, _effort.Id, backup, dialog.FileName);
            SetStatus("Exported to " + dialog.FileName);
        }
        catch (Exception ex) { SetStatus("Could not export: " + ex.Message); }
    }

    private void DeleteAuto(AutoBackup backup)
    {
        var answer = MessageBox.Show(this,
            $"Delete the automatic backup from {backup.CreatedText}?\n\nThe port's own save folder is not touched.",
            "Save manager", MessageBoxButton.OKCancel, MessageBoxImage.Warning);
        if (answer != MessageBoxResult.OK) return;

        try
        {
            SaveManager.DeleteAuto(_settings, _effort.Id, backup);
            SetStatus("Backup deleted.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not delete the backup: " + ex.Message); }
    }

    private Button RowButton(string text, string style, Action onClick)
    {
        var button = new Button
        {
            Style = (Style)FindResource(style),
            Content = text,
            Margin = new Thickness(6, 0, 0, 0)
        };
        button.Click += (_, _) => onClick();
        return button;
    }

    private TextBlock Muted(string text) => new()
    {
        Text = text,
        Style = (Style)FindResource("Meta"),
        TextWrapping = TextWrapping.Wrap,
        Margin = new Thickness(0, 2, 0, 4)
    };

    private void Capture()
    {
        var asked = SaveNameWindow.Ask(this, "Keep the current saves",
            "My save " + DateTime.Now.ToString("d MMM HH:mm"), "");
        if (asked is null) return;

        try
        {
            var slot = SaveManager.Capture(_settings, _effort.Id, _recipe, asked.Value.Name, asked.Value.Note);
            SetStatus($"Kept “{slot.Name}” ({slot.SizeText}).");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not keep the saves: " + ex.Message); }
    }

    private void ImportZip()
    {
        using var dialog = new Forms.OpenFileDialog
        {
            Title = "Choose a save archive",
            Filter = "Zip archive (*.zip)|*.zip|All files (*.*)|*.*"
        };
        if (dialog.ShowDialog() != Forms.DialogResult.OK) return;

        var asked = SaveNameWindow.Ask(this, "Add this save",
            Path.GetFileNameWithoutExtension(dialog.FileName), "");
        if (asked is null) return;

        try
        {
            var slot = SaveManager.Import(_settings, _effort.Id, dialog.FileName, asked.Value.Name, asked.Value.Note);
            SetStatus($"Added “{slot.Name}” to your saves.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not import: " + ex.Message); }
    }

    private void ImportFolder()
    {
        using var dialog = new Forms.FolderBrowserDialog { Description = "Choose the folder holding the saves" };
        if (dialog.ShowDialog() != Forms.DialogResult.OK) return;

        var asked = SaveNameWindow.Ask(this, "Add this save",
            new DirectoryInfo(dialog.SelectedPath).Name, "");
        if (asked is null) return;

        try
        {
            var slot = SaveManager.Import(_settings, _effort.Id, dialog.SelectedPath, asked.Value.Name, asked.Value.Note);
            SetStatus($"Added “{slot.Name}” to your saves.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not import: " + ex.Message); }
    }

    private void AddPremade(PremadeSave premade)
    {
        try
        {
            var note = "Pre-made save.";
            var slot = SaveManager.Import(_settings, _effort.Id, premade.Path, premade.Name, note);
            SetStatus($"Added “{slot.Name}” to your saves. Press Restore on it to use it.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not add the pre-made save: " + ex.Message); }
    }

    private void Restore(SaveSlot slot)
    {
        var answer = MessageBox.Show(this,
            $"Replace this port's saves with “{slot.Name}”?\n\n" +
            "The saves in place now are kept as an export first, and the port can be closed while this runs.",
            "Save manager", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (answer != MessageBoxResult.OK) return;

        try
        {
            var backup = SaveManager.Apply(_settings, _effort.Id, _recipe, slot, _ => { });
            SetStatus(backup.Length > 0
                ? $"Restored “{slot.Name}”. The previous saves are at {Path.GetFileName(backup)}."
                : $"Restored “{slot.Name}”.");
        }
        catch (Exception ex) { SetStatus("Could not restore: " + ex.Message); }
    }

    private void Export(SaveSlot slot)
    {
        using var dialog = new Forms.SaveFileDialog
        {
            Title = "Export this save",
            FileName = slot.Name + ".zip",
            Filter = "Zip archive (*.zip)|*.zip"
        };
        if (dialog.ShowDialog() != Forms.DialogResult.OK) return;

        try
        {
            SaveManager.Export(_settings, _effort.Id, slot, dialog.FileName);
            SetStatus("Exported to " + dialog.FileName);
        }
        catch (Exception ex) { SetStatus("Could not export: " + ex.Message); }
    }

    private void Rename(SaveSlot slot)
    {
        var asked = SaveNameWindow.Ask(this, "Rename this save", slot.Name, slot.Note);
        if (asked is null) return;

        try
        {
            SaveManager.Rename(_settings, _effort.Id, slot, asked.Value.Name, asked.Value.Note);
            SetStatus("Renamed.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not rename: " + ex.Message); }
    }

    private void Delete(SaveSlot slot)
    {
        var answer = MessageBox.Show(this,
            $"Delete “{slot.Name}” from your saves?\n\nThe port's own save folder is not touched.",
            "Save manager", MessageBoxButton.OKCancel, MessageBoxImage.Warning);
        if (answer != MessageBoxResult.OK) return;

        try
        {
            SaveManager.Delete(_settings, _effort.Id, slot);
            SetStatus($"Deleted “{slot.Name}”.");
            Reload();
        }
        catch (Exception ex) { SetStatus("Could not delete: " + ex.Message); }
    }

    private void SetStatus(string text) => Status.Text = text;

    private void Close_Click(object sender, RoutedEventArgs e) => Close();
}
