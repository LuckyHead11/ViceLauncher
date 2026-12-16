using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Media;

namespace ViceLauncher.Controls;

/// <summary>
/// A line chart in two modes: the last N live readings (the console) and one session plotted over
/// time (the reports). Strokes only — the page writes the labels — so the two clients read alike
/// and this control stays small enough to reuse anywhere.
/// </summary>
public sealed class ChartSurface : FrameworkElement
{
    private readonly Queue<double> _live = new();
    private readonly List<(double At, double Value)> _points = new();
    private double _span = 1;
    private double _median;
    private double _average;
    private double _low;

    public int Capacity { get; set; } = 90;
    public double Max { get; set; } = 100;
    public Color Stroke { get; set; } = Color.FromRgb(123, 92, 255);
    public Color Grid { get; set; } = Color.FromRgb(42, 47, 54);

    /// <summary>Median: solid and strong, the line a report is read against. Transparent hides it.</summary>
    public Color Reference { get; set; } = Colors.Transparent;
    /// <summary>Average: a fine dash, so it sits behind the median without competing.</summary>
    public Color Average { get; set; } = Colors.Transparent;
    /// <summary>1% low: a wide dash, the floor of the session.</summary>
    public Color Low { get; set; } = Colors.Transparent;

    /// <summary>Where screenshots were taken, in seconds into the session.</summary>
    public IReadOnlyList<double> Marks { get; set; } = Array.Empty<double>();

    /// <summary>A live reading: the console's last-N line.</summary>
    public void Add(double value)
    {
        _points.Clear();
        _live.Enqueue(Math.Clamp(double.IsFinite(value) ? value : 0, 0, Max));
        while (_live.Count > Capacity) _live.Dequeue();
        InvalidateVisual();
    }

    public void Clear()
    {
        _live.Clear();
        _points.Clear();
        InvalidateVisual();
    }

    /// <summary>One session: readings in seconds, how long the session ran, and its reference levels.</summary>
    public void Plot(IEnumerable<(double At, double Value)> points, double span,
        double? median = null, double? average = null, double? low = null)
    {
        _points.Clear();
        _live.Clear();
        foreach (var (at, value) in points)
            if (double.IsFinite(at) && double.IsFinite(value)) _points.Add((at, Math.Max(0, value)));
        _points.Sort((a, b) => a.At.CompareTo(b.At));
        _span = Math.Max(1, span);
        _median = median is > 0 ? median.Value : 0;
        _average = average is > 0 ? average.Value : 0;
        _low = low is > 0 ? low.Value : 0;
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        var width = ActualWidth;
        var height = ActualHeight;
        if (width <= 1 || height <= 1) return;

        var gridPen = MakePen(Grid, 1);
        dc.DrawLine(gridPen, new Point(0, height - 0.5), new Point(width, height - 0.5));

        if (_points.Count >= 2)
        {
            dc.DrawLine(gridPen, new Point(0, 0.5), new Point(width, 0.5));
            DrawSession(dc, width, height);
            return;
        }

        // Live cards get quarter lines so the scale is readable without axis text on the stroke.
        for (var i = 1; i <= 3; i++)
        {
            var y = Math.Floor(height * i / 4) + 0.5;
            dc.DrawLine(gridPen, new Point(0, y), new Point(width, y));
        }
        DrawLive(dc, width, height);
    }

    private void DrawSession(DrawingContext dc, double width, double height)
    {
        var max = Max > 0 ? Max : 1;
        var points = new List<Point>(_points.Count);
        foreach (var (at, value) in _points)
            points.Add(new Point(Math.Clamp(at / _span, 0, 1) * width,
                height - 1 - Math.Clamp(value / max, 0, 1) * (height - 2)));

        Fill(dc, points, height);

        // Screenshots: a tick on the floor, so where a shot was taken is readable at a glance.
        if (Marks.Count > 0)
        {
            var markPen = MakePen(Grid, 1);
            foreach (var mark in Marks)
            {
                var x = Math.Clamp(mark / _span, 0, 1) * width;
                dc.DrawLine(markPen, new Point(x, height - 1), new Point(x, height - 7));
            }
        }

        DashboardLine(dc, Reference, _median, max, width, height, new double[] { 5, 3 }, 1.2);
        // A reference that sits on another is not worth a second line.
        var apart = max * 0.005;
        if (Math.Abs(_average - _median) > apart)
            DashboardLine(dc, Average, _average, max, width, height, new double[] { 2, 4 }, 1);
        if (Math.Abs(_low - _median) > apart && Math.Abs(_low - _average) > apart)
            DashboardLine(dc, Low, _low, max, width, height, new double[] { 6, 4 }, 1);

        DrawLine(dc, points);
    }

    private static void DashboardLine(DrawingContext dc, Color color, double value, double max,
        double width, double height, double[] dashes, double thickness)
    {
        if (value <= 0 || color.A == 0) return;
        var pen = new Pen(new SolidColorBrush(color), thickness)
        {
            DashStyle = new DashStyle(dashes, 0)
        };
        pen.Freeze();
        var y = height - 1 - Math.Clamp(value / max, 0, 1) * (height - 2);
        dc.DrawLine(pen, new Point(0, y), new Point(width, y));
    }

    private void DrawLive(DrawingContext dc, double width, double height)
    {
        if (_live.Count < 2) return;
        // Fill the card while the history is still short, then compress to the last Capacity readings.
        var slots = Math.Max(1, Math.Min(Capacity, _live.Count));
        var step = width / Math.Max(1, slots - 1);
        var points = new List<Point>(_live.Count);
        var index = 0;
        foreach (var value in _live)
        {
            points.Add(new Point(index * step,
                height - Math.Clamp(value / (Max > 0 ? Max : 1), 0, 1) * height));
            index++;
        }
        Fill(dc, points, height);
        DrawLine(dc, points);
        if (points.Count > 0)
        {
            var dot = new SolidColorBrush(Stroke);
            dot.Freeze();
            dc.DrawEllipse(dot, null, points[^1], 2.5, 2.5);
        }
    }

    private void Fill(DrawingContext dc, List<Point> points, double height)
    {
        if (points.Count < 2) return;
        var area = new StreamGeometry();
        using (var ctx = area.Open())
        {
            ctx.BeginFigure(new Point(points[0].X, height), true, true);
            foreach (var point in points) ctx.LineTo(point, true, false);
            ctx.LineTo(new Point(points[^1].X, height), true, false);
        }
        area.Freeze();

        var fill = new SolidColorBrush(Color.FromArgb(34, Stroke.R, Stroke.G, Stroke.B));
        fill.Freeze();
        dc.DrawGeometry(fill, null, area);
    }

    private void DrawLine(DrawingContext dc, List<Point> points)
    {
        if (points.Count < 2) return;
        var line = new StreamGeometry();
        using (var ctx = line.Open())
        {
            ctx.BeginFigure(points[0], false, false);
            for (var i = 1; i < points.Count; i++) ctx.LineTo(points[i], true, false);
        }
        line.Freeze();
        dc.DrawGeometry(null, MakePen(Stroke, 1.6), line);
    }

    private static Pen MakePen(Color color, double thickness)
    {
        var pen = new Pen(new SolidColorBrush(color), thickness);
        pen.Freeze();
        return pen;
    }
}
