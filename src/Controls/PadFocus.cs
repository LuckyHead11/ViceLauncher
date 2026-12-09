using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;

namespace ViceLauncher.Controls;

/// <summary>
/// Directional focus for dialogs, the same way the main window moves it: the nearest control in
/// the pressed direction, never a text box or a control that uses the arrows itself. The main
/// window has its own version with the tab strip and the port list; every other window gets this.
/// </summary>
public static class PadFocus
{
    public static bool Move(Window window, Key key)
    {
        var current = Keyboard.FocusedElement as UIElement;
        if (current is null || !current.IsVisible || current == window) return First(window);
        // These controls own their arrow keys: a text caret, a slider, an open list. A closed
        // ComboBox is a normal focus target; A opens it, and the arrows then choose.
        if (current is TextBoxBase or Slider) return false;
        if (current is ComboBox open && open.IsDropDownOpen) return false;

        var from = Bounds(window, current);
        if (from.IsEmpty) return First(window);
        var cx = from.Left + from.Width / 2;
        var cy = from.Top + from.Height / 2;
        var vertical = key is Key.Up or Key.Down;

        UIElement? best = null;
        var bestCost = double.MaxValue;
        foreach (var candidate in FocusableControls(window))
        {
            if (ReferenceEquals(candidate, current)) continue;
            var box = Bounds(window, candidate);
            if (box.IsEmpty || box.Width < 6 || box.Height < 6) continue;
            var dx = box.Left + box.Width / 2 - cx;
            var dy = box.Top + box.Height / 2 - cy;
            var forward = key switch
            {
                Key.Up => dy < -4,
                Key.Down => dy > 4,
                Key.Left => dx < -4,
                Key.Right => dx > 4,
                _ => false
            };
            if (!forward) continue;
            var primary = vertical ? Math.Abs(dy) : Math.Abs(dx);
            var secondary = vertical ? Math.Abs(dx) : Math.Abs(dy);
            var cost = primary + secondary * 0.6;
            if (cost < bestCost)
            {
                best = candidate;
                bestCost = cost;
            }
        }
        return best?.Focus() ?? false;
    }

    public static bool First(Window window)
    {
        var first = FocusableControls(window)
            .Where(element => Bounds(window, element) is { IsEmpty: false } box && box.Width >= 6 && box.Height >= 6)
            .OrderBy(element => Bounds(window, element).Top)
            .ThenBy(element => Bounds(window, element).Left)
            .FirstOrDefault();
        return first?.Focus() ?? false;
    }

    private static Rect Bounds(Window window, UIElement element)
    {
        try
        {
            return element.TransformToAncestor(window).TransformBounds(new Rect(element.RenderSize));
        }
        catch
        {
            return Rect.Empty;
        }
    }

    private static IEnumerable<UIElement> FocusableControls(DependencyObject root)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is UIElement element && element.Focusable && element.IsVisible && element.IsEnabled
                && element is not ScrollBar)
                yield return element;
            foreach (var nested in FocusableControls(child)) yield return nested;
        }
    }
}
