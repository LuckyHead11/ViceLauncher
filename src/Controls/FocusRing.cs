using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using ViceLauncher.Services;

namespace ViceLauncher.Controls;

/// <summary>
/// A 2px accent ring around whatever has the keyboard focus. The launcher's templates draw no
/// focus visual of their own, so without this a pad gives no sign of which row or button it is on.
/// Installed on every window; it only draws while a controller is connected.
/// </summary>
public static class FocusRing
{
    private sealed class State
    {
        public FocusRingAdorner? Ring;
        public ScrollViewer? Scroller;
        public ScrollChangedEventHandler? Scrolled;
    }

    private static readonly Dictionary<Window, State> Attached = new();
    private static bool _hooked;

    public static void Install(Window window)
    {
        Hook();
        if (Attached.ContainsKey(window)) return;
        Attached[window] = new State();

        window.AddHandler(Keyboard.GotKeyboardFocusEvent,
            new KeyboardFocusChangedEventHandler((_, e) => Show(window, e.NewFocus as UIElement)), true);
        window.AddHandler(Keyboard.LostKeyboardFocusEvent,
            new KeyboardFocusChangedEventHandler((_, e) => { if (e.NewFocus is null) Hide(window); }), true);
        window.Closed += (_, _) =>
        {
            Hide(window);
            Attached.Remove(window);
        };
    }

    /// <summary>Redraws the ring for the current focus, e.g. right after a controller connects.</summary>
    public static void Refresh(Window window) => Show(window, Keyboard.FocusedElement as UIElement);

    /// <summary>Removes the ring, e.g. when the controller goes away.</summary>
    public static void Clear(Window window) => Hide(window);

    /// <summary>
    /// One subscription for every window: a keyboard or mouse hides the ring wherever it is, and a
    /// pad press brings it back on the active window. Without this a dialog kept its ring after the
    /// mouse took over, because only the main window listened for the change.
    /// </summary>
    private static void Hook()
    {
        if (_hooked) return;
        _hooked = true;
        GamePad.InUseChanged += inUse =>
        {
            var active = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive);
            foreach (var window in Attached.Keys.ToList())
            {
                if (inUse && ReferenceEquals(window, active))
                    Show(window, Keyboard.FocusedElement as UIElement);
                else
                    Hide(window);
            }
        };
        GamePad.ConnectionChanged += connected =>
        {
            var active = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive);
            foreach (var window in Attached.Keys.ToList())
            {
                if (connected && GamePad.InUse && ReferenceEquals(window, active))
                    Show(window, Keyboard.FocusedElement as UIElement);
                else
                    Hide(window);
            }
        };
    }

    private static void Show(Window window, UIElement? target)
    {
        Hide(window);
        if (!GamePad.Connected || !GamePad.InUse) return;
        if (target is null || target == window) return;
        if (target is not FrameworkElement element || element.ActualWidth < 8 || element.ActualHeight < 8) return;

        var layer = AdornerLayer.GetAdornerLayer(target);
        if (layer is null) return;

        var ring = new FocusRingAdorner(target);
        layer.Add(ring);

        var state = Attached[window];
        state.Ring = ring;
        // An adorner does not move on its own when the row scrolls, so redraw as it goes.
        state.Scroller = FindScroller(target);
        if (state.Scroller is not null)
        {
            state.Scrolled = (_, _) => ring.InvalidateVisual();
            state.Scroller.ScrollChanged += state.Scrolled;
        }
    }

    private static void Hide(Window window)
    {
        if (!Attached.TryGetValue(window, out var state)) return;
        if (state.Scroller is not null && state.Scrolled is not null)
            state.Scroller.ScrollChanged -= state.Scrolled;
        if (state.Ring is not null)
            AdornerLayer.GetAdornerLayer(state.Ring.AdornedElement)?.Remove(state.Ring);
        state.Ring = null;
        state.Scroller = null;
        state.Scrolled = null;
    }

    private static ScrollViewer? FindScroller(DependencyObject? node)
    {
        while (node is not null)
        {
            if (node is ScrollViewer viewer) return viewer;
            node = node is Visual ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node);
        }
        return null;
    }
}

/// <summary>The ring itself: drawn just inside the target so a row's own border stays visible.</summary>
public sealed class FocusRingAdorner : Adorner
{
    public FocusRingAdorner(UIElement target) : base(target)
    {
        IsHitTestVisible = false;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var brush = Application.Current?.TryFindResource("AccentBrush") as Brush ?? Brushes.DeepSkyBlue;
        var pen = new Pen(brush, 2) { LineJoin = PenLineJoin.Round };
        var width = AdornedElement.RenderSize.Width;
        var height = AdornedElement.RenderSize.Height;
        if (width < 6 || height < 6) return;
        var rect = new Rect(1, 1, width - 2, height - 2);
        drawing.DrawRoundedRectangle(null, pen, rect, 9, 9);
    }
}
