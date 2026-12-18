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
        PortLine.Text = effort.Name;
        UpdateFolderLineForChosen();
        Reload();
    }

    private bool HasChosenFolder =>
        _settings.SaveOverrides is not null && _settings.SaveOverrides.ContainsKey(_effort.Id);

    private void UpdateFolderLine() =>
        FolderLine.Text = SaveManager.SaveFolder(_settings, _effort.Id, _recipe);

    private void UpdateFolderLineForChosen()
    {
        UpdateFolderLine();
        if (HasChosenFolder) FolderLine.Text += "  (chosen by you)";
        UseRecipeButton.Visibility = HasChosenFolder ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Lets the user point a port's saves at the folder it really writes to.</summary>
    private void ChangeFolder()
    {
        var current = SaveManager.SaveFolder(_settings, _effort.Id, _recipe);
        var picked = ModernPicker.PickFolder(this, "Choose the folder this port keeps its saves in", current);
        if (string.IsNullOrWhiteSpace(picked)) return;
        _settings.SaveOverrides[_effort.Id] = picked;
        PortStore.SaveSettings(_settings);
        UpdateFolderLineForChosen();
        SetStatus("Saves for this port now come from " + picked);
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

    private void Capture_Click(object sender, RoutedEventArgs e) => Capture();
    private void ImportZip_Click(object sender, RoutedEventArgs e) => ImportZip();
    private void ImportFolder_Click(object sender, RoutedEventArgs e) => ImportFolder();
    private void ChangeFolder_Click(object sender, RoutedEventArgs e) => ChangeFolder();
    private void UseRecipe_Click(object sender, RoutedEventArgs e) => UseRecipeFolder();
    private void OpenSaveFolder_Click(object sender, RoutedEventArgs e) => OpenSaveFolder();

    private void OpenMine_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var folder = SaveManager.Root(_settings, _effort.Id);
            Directory.CreateDirectory(folder);
            Process.Start(new ProcessStartInfo(folder) { UseShellExecute = true });
        }
        catch (Exception ex) { SetStatus("Could not open the folder: " + ex.Message); }
    }

    private void Reload()
    {
        var slots = SaveManager.Slots(_settings, _effort.Id);
        SlotsCount.Text = slots.Count == 1 ? "1 kept" : $"{slots.Count} kept";
        SlotList.Children.Clear();
        if (slots.Count == 0)
            SlotList.Children.Add(Muted("Nothing kept yet. “Save current” keeps this port's save folder as one."));
        foreach (var slot in slots) SlotList.Children.Add(SlotRow(slot));

        // The automatic backups made before or after a play, newest first.
        var autos = SaveManager.AutoBackups(_settings, _effort.Id);
        AutoHead.Visibility = autos.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutoCount.Text = autos.Count == 1 ? "1 backup" : $"{autos.Count} backups";
        AutoList.Children.Clear();
        foreach (var backup in autos) AutoList.Children.Add(AutoRow(backup));

        var premades = SaveManager.Premades(_effort.Id);
        PremadeHead.Visibility = Visibility.Visible;
        PremadeCount.Text = premades.Count == 1 ? "1 ready" : $"{premades.Count} ready";
        PremadeList.Children.Clear();
        if (premades.Count == 0)
            PremadeList.Children.Add(Muted("No pre-made saves ship with this port."));
        else
            foreach (var premade in premades) PremadeList.Children.Add(PremadeRow(premade));

        // Saves kept by every other port, with the name they were saved under.
        var others = SaveManager.OtherSlots(_settings, _effort.Id);
        OtherHead.Visibility = others.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        OtherCount.Text = others.Count == 1 ? "1 to copy" : $"{others.Count} to copy";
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
        var titleLine = new StackPanel { Orientation = Orientation.Horizontal };
        titleLine.Children.Add(Badge(other.PortName));
        titleLine.Children.Add(new TextBlock
        {
            Text = other.Slot.Name,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(titleLine);
        text.Children.Add(new TextBlock
        {
            Text = other.Slot.Detail,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 3, 0, 0),
            TextWrapping = TextWrapping.Wrap
        });
        grid.Children.Add(text);

        var add = RowButton("Add to my saves", "Secondary", () => AddOther(other));
        add.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(add, 1);
        grid.Children.Add(add);

        return RowBorder(grid);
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
        buttons.Children.Add(RowButton("Delete", "Danger", () => Delete(slot)));
        Grid.SetColumn(buttons, 1);
        grid.Children.Add(buttons);

        return RowBorder(grid);
    }

    private UIElement PremadeRow(PremadeSave premade)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        var titleLine = new StackPanel { Orientation = Orientation.Horizontal };
        titleLine.Children.Add(Badge("READY"));
        titleLine.Children.Add(new TextBlock
        {
            Text = premade.Name,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(titleLine);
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

        return RowBorder(grid);
    }

    /// <summary>One automatic backup, with the three things worth doing to it.</summary>
    private UIElement AutoRow(AutoBackup backup)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var text = new StackPanel();
        var titleLine = new StackPanel { Orientation = Orientation.Horizontal };
        titleLine.Children.Add(Badge("AUTO"));
        titleLine.Children.Add(new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(backup.Reason)
                ? "Automatic backup"
                : char.ToUpperInvariant(backup.Reason[0]) + backup.Reason[1..],
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        text.Children.Add(titleLine);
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
        buttons.Children.Add(RowButton("Delete", "Danger", () => DeleteAuto(backup)));
        Grid.SetColumn(buttons, 1);
        grid.Children.Add(buttons);

        return RowBorder(grid);
    }

    private void RestoreAuto(AutoBackup backup)
    {
        var shared = PortTools.SaveRootOwners(_settings, _effort.Id, _recipe);
        var sharedNote = shared.Count > 0
            ? "\n\nThis save folder is also used by: " + string.Join(", ", shared.Take(8))
              + (shared.Count > 8 ? $" and {shared.Count - 8} more" : "")
              + ". Restoring here replaces their saves too."
            : "";
        var answer = Dialog.Confirm(this, "Restore the backup?",
            $"Replace this port's saves with the backup from {backup.CreatedText}?\n\n" +
            "The saves in place now are kept as an export first, and the port can be closed while this runs." + sharedNote,
            "Restore", destructive: true);
        if (!answer) return;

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
        var dialog = new Microsoft.Win32.SaveFileDialog
        {
            Title = "Export this backup",
            FileName = "backup-" + backup.Created.LocalDateTime.ToString("yyyyMMdd-HHmm") + ".zip",
            Filter = "Zip archive (*.zip)|*.zip"
        };
        if (dialog.ShowDialog(this) != true) return;

        try
        {
            SaveManager.ExportAuto(_settings, _effort.Id, backup, dialog.FileName);
            SetStatus("Exported to " + dialog.FileName);
        }
        catch (Exception ex) { SetStatus("Could not export: " + ex.Message); }
    }

    private void DeleteAuto(AutoBackup backup)
    {
        var answer = Dialog.Confirm(this, "Delete the automatic backup?",
            $"Delete the automatic backup from {backup.CreatedText}?\n\nThe port's own save folder is not touched.",
            "Delete", destructive: true);
        if (!answer) return;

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
            FontSize = 11.5,
            Padding = new Thickness(9, 4, 9, 4),
            Margin = new Thickness(5, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center
        };
        button.Click += (_, _) => onClick();
        return button;
    }

    /// <summary>One row of the library, with the same hover as the rest of the app.</summary>
    private Border RowBorder(UIElement content)
    {
        var border = new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(14, 11, 12, 11),
            Margin = new Thickness(0, 0, 0, 7),
            Child = content
        };
        border.MouseEnter += (_, _) => border.BorderBrush = (Brush)FindResource("AccentBrush");
        border.MouseLeave += (_, _) => border.BorderBrush = (Brush)FindResource("LineBrush");
        return border;
    }

    /// <summary>A small label that says where a save came from.</summary>
    private UIElement Badge(string text)
    {
        return new Border
        {
            Background = (Brush)FindResource("Panel2Brush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(5),
            Padding = new Thickness(6, 1, 6, 1),
            Margin = new Thickness(0, 0, 8, 0),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new TextBlock
            {
                Text = text,
                FontSize = 11,
                FontWeight = FontWeights.SemiBold,
                Foreground = (Brush)FindResource("AccentBrush")
            }
        };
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
        var dialog = new Microsoft.Win32.OpenFileDialog
        {
            Title = "Choose a save archive",
            Filter = "Zip archive (*.zip)|*.zip|All files (*.*)|*.*"
        };
        if (dialog.ShowDialog(this) != true) return;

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
        var folder = ModernPicker.PickFolder(this, "Choose the folder holding the saves");
        if (string.IsNullOrWhiteSpace(folder)) return;

        var asked = SaveNameWindow.Ask(this, "Add this save",
            new DirectoryInfo(folder).Name, "");
        if (asked is null) return;

        try
        {
            var slot = SaveManager.Import(_settings, _effort.Id, folder, asked.Value.Name, asked.Value.Note);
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
        var shared = PortTools.SaveRootOwners(_settings, _effort.Id, _recipe);
        var sharedNote = shared.Count > 0
            ? "\n\nThis save folder is also used by: " + string.Join(", ", shared.Take(8))
              + (shared.Count > 8 ? $" and {shared.Count - 8} more" : "")
              + ". Restoring here replaces their saves too."
            : "";
        var answer = Dialog.Confirm(this, "Restore this save?",
            $"Replace this port's saves with \u201c{slot.Name}\u201d?\n\n" +
            "The saves in place now are kept as an export first, and the port can be closed while this runs." + sharedNote,
            "Restore", destructive: true);
        if (!answer) return;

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
        var dialog = new Microsoft.Win32.SaveFileDialog
        {
            Title = "Export this save",
            FileName = slot.Name + ".zip",
            Filter = "Zip archive (*.zip)|*.zip"
        };
        if (dialog.ShowDialog(this) != true) return;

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
        var answer = Dialog.Confirm(this, "Delete this save?",
            $"Delete “{slot.Name}” from your saves?\n\nThe port's own save folder is not touched.",
            "Delete", destructive: true);
        if (!answer) return;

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
