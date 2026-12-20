using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using ViceLauncher.Model;

namespace ViceLauncher;

/// <summary>Subtle seasonal ornament layer: string lights and sparse snowflakes. The logo's Santa hat
/// is part of the hatted logo asset, not drawn here.</summary>
public sealed class FestiveOverlay : FrameworkElement
{
    private static readonly (double X, double Y, double R)[] Flakes =
    {
        (0.035, 0.13, 7.0), (0.075, 0.46, 8.5), (0.032, 0.79, 7.0),
        (0.145, 0.28, 6.0), (0.18, 0.72, 7.0), (0.265, 0.09, 6.0),
        (0.34, 0.91, 7.0), (0.48, 0.06, 6.0), (0.56, 0.94, 7.5),
        (0.65, 0.12, 6.5), (0.78, 0.085, 6.0), (0.86, 0.24, 7.0),
        (0.955, 0.37, 8.0), (0.93, 0.69, 6.5), (0.82, 0.92, 7.5),
        (0.71, 0.55, 5.0)
    };

    private sealed class Flake
    {
        public double X, Y, R, Vy, Sway, Phase, SwaySpeed, Angle, Spin, Alpha;
    }

    private readonly List<Flake> _flakes = new();
    private readonly Random _rng = new(20261220);
    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(33) };
    private bool _active;
    private bool _reduced;
    private DateTime _last;

    public FestiveOverlay()
    {
        _timer.Tick += (_, _) => Tick();
        Loaded += (_, _) => UpdateTimer();
        Unloaded += (_, _) => _timer.Stop();
        IsVisibleChanged += (_, _) => UpdateTimer();
    }

    public bool Active
    {
        get => _active;
        set
        {
            if (_active == value) return;
            _active = value;
            UpdateTimer();
            InvalidateVisual();
        }
    }

    public bool Dark { get; set; } = true;

    public bool ReduceMotion
    {
        get => _reduced;
        set
        {
            if (_reduced == value) return;
            _reduced = value;
            UpdateTimer();
            InvalidateVisual();
        }
    }

    private void UpdateTimer()
    {
        if (_active && !_reduced && IsLoaded && IsVisible)
        {
            if (!_timer.IsEnabled)
            {
                _last = DateTime.UtcNow;
                _timer.Start();
            }
        }
        else _timer.Stop();
    }

    private void EnsureFlakes(double h)
    {
        if (_flakes.Count > 0 || h < 20) return;
        for (var i = 0; i < 22; i++)
        {
            _flakes.Add(new Flake
            {
                X = _rng.NextDouble(), Y = -h * 0.25 + _rng.NextDouble() * h * 1.15,
                R = 3.0 + _rng.NextDouble() * 4.0, Vy = 24.0 + _rng.NextDouble() * 31.0,
                Sway = 8.0 + _rng.NextDouble() * 18.0, Phase = _rng.NextDouble() * Math.PI * 2.0,
                SwaySpeed = 0.8 + _rng.NextDouble() * 1.0, Angle = _rng.NextDouble() * Math.PI * 2.0,
                Spin = -1.2 + _rng.NextDouble() * 2.4, Alpha = 0.75 + _rng.NextDouble() * 0.4
            });
        }
    }

    private void Tick()
    {
        if (!_active || _reduced)
        {
            _timer.Stop();
            return;
        }
        double w = ActualWidth, h = ActualHeight;
        if (w < 140 || h < 120) return;
        var now = DateTime.UtcNow;
        var dt = Math.Min(0.08, Math.Max(0.0, (now - _last).TotalSeconds));
        _last = now;
        EnsureFlakes(h);
        foreach (var flake in _flakes)
        {
            flake.Y += flake.Vy * dt;
            flake.Phase += flake.SwaySpeed * dt;
            flake.Angle += flake.Spin * dt;
            if (flake.Y > h + flake.R + 8.0)
            {
                flake.Y = -flake.R - 2.0 - _rng.NextDouble() * 26.0;
                flake.X = _rng.NextDouble();
                flake.Phase = _rng.NextDouble() * Math.PI * 2.0;
                flake.Sway = 8.0 + _rng.NextDouble() * 18.0;
                flake.SwaySpeed = 0.8 + _rng.NextDouble() * 1.0;
                flake.Spin = -1.2 + _rng.NextDouble() * 2.4;
            }
        }
        InvalidateVisual();
    }

    public static bool SeasonActive(DateTime day) =>
        (day.Month == 11 && day.Day >= 15) || day.Month == 12 || (day.Month == 1 && day.Day == 1);

    public static bool IsActive(Settings settings) => settings.ChristmasDecorations && SeasonActive(DateTime.Now);

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);
        if (!Active) return;
        double w = ActualWidth, h = ActualHeight;
        if (w < 140 || h < 120) return;

        DrawSnow(dc, w, h);
        DrawLights(dc, w);
    }

    private void DrawSnow(DrawingContext dc, double w, double h)
    {
        EnsureFlakes(h);
        var baseColor = Dark ? Color.FromRgb(232, 241, 255) : Color.FromRgb(94, 120, 150);
        var baseAlpha = Dark ? 56.0 : 43.0;
        double scale = Math.Max(0.82, Math.Min(1.22, w / 1320.0));
        foreach (var flake in _flakes)
        {
            double cx = w * flake.X + Math.Sin(flake.Phase) * flake.Sway * scale;
            double cy = flake.Y;
            if (cy < -12.0 || cy > h + 12.0) continue;
            double rad = flake.R * scale;
            byte alpha = (byte)Math.Clamp((int)Math.Round(baseAlpha * flake.Alpha), 0, 255);
            var pen = new Pen(new SolidColorBrush(Color.FromArgb(alpha, baseColor.R, baseColor.G, baseColor.B)), 1.05)
            {
                StartLineCap = PenLineCap.Round,
                EndLineCap = PenLineCap.Round
            };
            pen.Freeze();
            dc.PushTransform(new RotateTransform(flake.Angle * 180.0 / Math.PI, cx, cy));
            for (int arm = 0; arm < 3; arm++)
            {
                double ang = Math.PI * arm / 3.0;
                double dx = Math.Cos(ang) * rad, dy = Math.Sin(ang) * rad;
                dc.DrawLine(pen, new Point(cx - dx, cy - dy), new Point(cx + dx, cy + dy));
                foreach (double sign in new[] { -1.0, 1.0 })
                {
                    double bx = cx + sign * dx * 0.56, by = cy + sign * dy * 0.56;
                    foreach (double branch in new[] { -1.0, 1.0 })
                    {
                        double ba = ang + branch * 0.72;
                        dc.DrawLine(pen, new Point(bx, by),
                            new Point(bx + sign * Math.Cos(ba) * rad * 0.28,
                                      by + sign * Math.Sin(ba) * rad * 0.28));
                    }
                }
            }
            dc.Pop();
        }
    }

    private static double CordY(double x) => 4.4 + 1.25 * Math.Sin(x / 46.0 + 0.35);

    private void DrawLights(DrawingContext dc, double w)
    {
        var cordColor = Dark ? Color.FromArgb(105, 154, 162, 173) : Color.FromArgb(88, 95, 102, 114);
        var cordPen = new Pen(new SolidColorBrush(cordColor), 1.0);
        cordPen.Freeze();
        var cord = new StreamGeometry();
        using (var ctx = cord.Open())
        {
            ctx.BeginFigure(new Point(0, CordY(0)), false, false);
            for (double x = 4; x <= w + 4; x += 4) ctx.LineTo(new Point(x, CordY(x)), true, false);
        }
        cord.Freeze();
        dc.DrawGeometry(null, cordPen, cord);

        Color[] bulbs =
        {
            Color.FromRgb(0xE1, 0x5A, 0x64),
            Color.FromRgb(0xF2, 0xC4, 0x6A),
            Color.FromRgb(0x62, 0xB5, 0x80)
        };
        int i = 0;
        for (double x = 22; x < w - 10; x += 42, i++)
        {
            double y = CordY(x) + 4.1;
            var brush = new SolidColorBrush(bulbs[i % bulbs.Length]);
            brush.Freeze();
            dc.DrawEllipse(brush, null, new Point(x, y), 2.25, 2.65);
            var shine = new SolidColorBrush(Color.FromArgb(90, 255, 255, 255));
            shine.Freeze();
            dc.DrawEllipse(shine, null, new Point(x - 0.65, y - 0.75), 0.65, 0.65);
        }
    }
}
