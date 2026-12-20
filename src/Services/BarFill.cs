using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;

namespace ViceLauncher.Services;

/// <summary>Runs a bar up from zero to its value the first time it appears, instead of snapping there.</summary>
public static class BarFill
{
    /// <summary>When on, progress bars jump straight to their value instead of revealing from zero.</summary>
    public static bool ReducedMotion { get; set; }
    private static readonly DependencyProperty RevealedProperty =
        DependencyProperty.RegisterAttached("Revealed", typeof(bool), typeof(BarFill),
            new PropertyMetadata(false));

    public static void Reveal(ProgressBar bar, TimeSpan? duration = null)
    {
        var value = bar.Value;
        if (value <= 0 || (bool)bar.GetValue(RevealedProperty)) return;
        bar.SetValue(RevealedProperty, true);
        if (ReducedMotion) return;

        // From only, so the bar animates to whatever value it actually carries. The base value is
        // set before this runs, and the animation stops rather than holding, so later updates win.
        var run = new DoubleAnimation(0, value,
            new Duration(duration ?? TimeSpan.FromMilliseconds(450)))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
            FillBehavior = FillBehavior.Stop
        };
        bar.BeginAnimation(ProgressBar.ValueProperty, run);
    }
}
