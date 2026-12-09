using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace ViceLauncher.Controls;

/// <summary>A controller's A and a click are the same thing for the control it lands on.</summary>
public static class PadInput
{
    public static void Press(ButtonBase button)
    {
        // A radio is chosen, never turned off: A on the active tab or filter must keep it active.
        if (button is RadioButton radio) radio.IsChecked = true;
        else if (button is ToggleButton toggle) toggle.IsChecked = !(toggle.IsChecked ?? false);
        else button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent, button));
    }
}
