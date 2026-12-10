using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using ViceLauncher.Services;

namespace ViceLauncher.Controls;

/// <summary>
/// Makes every dialog answerable with a controller: A presses the focused button (or the primary
/// one), B/Escape presses Cancel, and the ring starts on the primary answer. The main window and
/// the game console keep their own navigation.
///
/// The keys are caught before routing, not in a window handler: WPF's own window class handles
/// Escape first and closes the dialog, so a normal handler never got to press Cancel.
/// </summary>
public static class PadDialogs
{
    private static readonly HashSet<Window> Installed = new();
    private static bool _hooked;

    public static void Install(Window window)
    {
        if (window is MainWindow or ConsoleWindow || !Installed.Add(window)) return;
        window.Closed += (_, _) => Installed.Remove(window);
        Hook();

        // The first answer has to have the ring, or the first A lands nowhere.
        window.Dispatcher.BeginInvoke(new Action(() =>
        {
            if (Keyboard.FocusedElement is ButtonBase) return;
            var primary = Buttons(window).FirstOrDefault(b => b.IsDefault)
                          ?? Buttons(window).FirstOrDefault(IsPrimary)
                          ?? Buttons(window).FirstOrDefault();
            primary?.Focus();
        }), DispatcherPriority.Loaded);
    }

    private static void Hook()
    {
        if (_hooked) return;
        _hooked = true;
        InputManager.Current.PreProcessInput += (_, e) =>
        {
            if (e.StagingItem.Input is not KeyEventArgs key || key.RoutedEvent != Keyboard.PreviewKeyDownEvent)
                return;
            var window = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive);
            if (window is null || !Installed.Contains(window)) return;

            var pressed = key.Key == Key.System ? key.SystemKey : key.Key;
            var focus = Keyboard.FocusedElement;

            if (pressed == Key.Escape)
            {
                // An open dropdown owns Escape; closing the whole dialog would lose the pick.
                if (focus is ComboBox { IsDropDownOpen: true }) return;
                var cancel = Buttons(window).FirstOrDefault(b => b.IsCancel)
                             ?? Buttons(window).FirstOrDefault(IsCancelLabel)
                             ?? Buttons(window).FirstOrDefault(IsCloseLabel);
                if (cancel is not null)
                {
                    PadInput.Press(cancel);
                    key.Handled = true;
                }
                else if (Buttons(window).Count == 1)
                {
                    PadInput.Press(Buttons(window)[0]);
                    key.Handled = true;
                }
                return;
            }

            if (pressed is not (Key.Enter or Key.Return)) return;
            if (focus is ComboBox { IsDropDownOpen: true }) return;
            if (focus is TextBoxBase) return;
            if (focus is ButtonBase button && button.IsEnabled)
            {
                PadInput.Press(button);
                key.Handled = true;
                return;
            }
            if (focus is ComboBox or Slider) return;
            var primary = Buttons(window).FirstOrDefault(b => b.IsDefault)
                          ?? Buttons(window).FirstOrDefault(IsPrimary);
            if (primary is not null)
            {
                PadInput.Press(primary);
                key.Handled = true;
            }
        };
    }

    private static List<Button> Buttons(DependencyObject root)
    {
        var found = new List<Button>();
        Collect(root, found);
        return found.Where(b => b.IsVisible && b.IsEnabled).ToList();
    }

    private static void Collect(DependencyObject root, List<Button> found)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is Button button) found.Add(button);
            Collect(child, found);
        }
    }

    private static bool IsPrimary(Button button) =>
        button.Style is { } style && ReferenceEquals(style, button.TryFindResource("Primary"));

    private static bool IsCancelLabel(Button button) =>
        Label(button) is "Cancel" or "Close" or "Back" or "Not now" or "Later" or "No";

    private static bool IsCloseLabel(Button button) =>
        Label(button) is "Done" or "OK" or "I understand";

    private static string Label(Button button) => (button.Content as string ?? "").Trim();
}
