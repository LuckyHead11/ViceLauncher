using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Media;

namespace ViceLauncher.Controls;

/// <summary>A small live line chart: the last N samples, a soft area under the line, two hairlines.</summary>
public sealed class ChartSurface : FrameworkElement
{
    private readonly Queue<double> _values = new();

    public int Capacity { get; set; } = 90;
    public double Max { get; set; } = 100;
    public Color Stroke { get; set; } = Color.FromRgb(123, 92, 255);
    public Color Grid { get; set; } = Color.FromRgb(42, 47, 54);

    public void Add(double value)
    {
        _values.Enqueue(Math.Clamp(double.IsFinite(value) ? value : 0, 0, Max));
        while (_values.Count > Capacity) _values.Dequeue();
        InvalidateVisual();
    }

    public void Clear()
    {
        _values.Clear();
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        var width = ActualWidth;
        var height = ActualHeight;
        if (width <= 1 || height <= 1) return;

        var gridPen = new Pen(new SolidColorBrush(Grid), 1);
        gridPen.Freeze();
        dc.DrawLine(gridPen, new Point(0, height * 0.5), new Point(width, height * 0.5));
        dc.DrawLine(gridPen, new Point(0, height - 0.5), new Point(width, height - 0.5));

        if (_values.Count < 2) return;

        var step = width / Math.Max(1, Capacity - 1);
        var offset = width - (_values.Count - 1) * step;

        var points = new List<Point>(_values.Count);
        var i = 0;
        foreach (var value in _values)
        {
            points.Add(new Point(offset + i * step, height - value / Max * height));
            i++;
        }

        var area = new StreamGeometry();
        using (var ctx = area.Open())
        {
            ctx.BeginFigure(new Point(points[0].X, height), true, true);
            foreach (var point in points) ctx.LineTo(point, true, false);
            ctx.LineTo(new Point(points[^1].X, height), true, false);
        }
        area.Freeze();

        var fill = new SolidColorBrush(Color.FromArgb(38, Stroke.R, Stroke.G, Stroke.B));
        fill.Freeze();
        dc.DrawGeometry(fill, null, area);

        var line = new StreamGeometry();
        using (var ctx = line.Open())
        {
            ctx.BeginFigure(points[0], false, false);
            for (var p = 1; p < points.Count; p++) ctx.LineTo(points[p], true, false);
        }
        line.Freeze();

        var stroke = new Pen(new SolidColorBrush(Stroke), 1.6);
        stroke.Freeze();
        dc.DrawGeometry(null, stroke, line);
    }
}
