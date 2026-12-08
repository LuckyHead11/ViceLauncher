using System.Windows;
using System.Windows.Controls.Primitives;

namespace ViceLauncher.Controls;

/// <summary>A controller's A and a click are the same thing for the control it lands on.</summary>
public static class PadInput
{
    public static void Press(ButtonBase button)
    {
        if (button is ToggleButton toggle) toggle.IsChecked = !(toggle.IsChecked ?? false);
        else button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent, button));
    }
}
