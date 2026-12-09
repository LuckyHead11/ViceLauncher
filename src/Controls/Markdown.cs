using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace ViceLauncher.Controls;

public enum MdKind { Paragraph, Heading1, Heading2, Heading3, Bullet, Numbered, Quote, Code, Rule, Table }

public sealed record MdBlock(MdKind Kind, string Text, int Number = 0);

/// <summary>
/// The subset of markdown the release notes use: headings, bullets, numbers, quotes, fenced code,
/// tables, bold, italics, inline code and links. Anything else stays as its own text.
/// </summary>
public static class Markdown
{
    private static readonly Regex Heading = new(@"^(#{1,6})\s+(.*)$", RegexOptions.Compiled);
    private static readonly Regex Bullet = new(@"^\s*[-*+]\s+(.*)$", RegexOptions.Compiled);
    private static readonly Regex Numbered = new(@"^\s*(\d+)[.)]\s+(.*)$", RegexOptions.Compiled);
    private static readonly Regex Quote = new(@"^>\s?(.*)$", RegexOptions.Compiled);
    private static readonly Regex TableRule = new(@"^[\s|:-]+$", RegexOptions.Compiled);

    public static List<MdBlock> Parse(string? markdown)
    {
        var blocks = new List<MdBlock>();
        if (string.IsNullOrWhiteSpace(markdown)) return blocks;

        var lines = markdown.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n');
        var code = new StringBuilder();
        var inCode = false;
        var last = -1;
        var blank = true;

        void FlushCode()
        {
            if (code.Length == 0) return;
            blocks.Add(new MdBlock(MdKind.Code, code.ToString().TrimEnd('\n')));
            code.Clear();
        }

        foreach (var raw in lines)
        {
            var line = raw.TrimEnd();
            var trimmed = line.TrimStart();

            if (trimmed.StartsWith("```", StringComparison.Ordinal))
            {
                if (inCode) { FlushCode(); inCode = false; }
                else { inCode = true; code.Clear(); }
                blank = false;
                continue;
            }
            if (inCode) { code.AppendLine(line); continue; }
            if (trimmed.Length == 0) { blank = true; continue; }

            // The release notes open with a small HTML header (logo, links); draw its text, not tags.
            if (Regex.IsMatch(trimmed, "<[a-zA-Z/][^>]*>"))
            {
                var cleaned = CleanHtml(trimmed);
                if (cleaned.Length == 0) { blank = true; continue; }
                line = cleaned;
                trimmed = cleaned;
            }

            if (trimmed.Length >= 3 && trimmed.TrimStart('-', '*', '_').Length == 0)
            {
                blocks.Add(new MdBlock(MdKind.Rule, ""));
                last = -1;
                blank = false;
                continue;
            }

            var heading = Heading.Match(trimmed);
            if (heading.Success)
            {
                var level = Math.Min(heading.Groups[1].Length, 3);
                blocks.Add(new MdBlock(level == 1 ? MdKind.Heading1 : level == 2 ? MdKind.Heading2 : MdKind.Heading3,
                                       heading.Groups[2].Value.Trim()));
                last = blocks.Count - 1;
                blank = false;
                continue;
            }

            var bullet = Bullet.Match(line);
            if (bullet.Success)
            {
                blocks.Add(new MdBlock(MdKind.Bullet, bullet.Groups[1].Value.Trim()));
                last = blocks.Count - 1;
                blank = false;
                continue;
            }

            var numbered = Numbered.Match(line);
            if (numbered.Success)
            {
                blocks.Add(new MdBlock(MdKind.Numbered, numbered.Groups[2].Value.Trim(),
                                       int.TryParse(numbered.Groups[1].Value, out var n) ? n : 0));
                last = blocks.Count - 1;
                blank = false;
                continue;
            }

            var quote = Quote.Match(trimmed);
            if (quote.Success)
            {
                blocks.Add(new MdBlock(MdKind.Quote, quote.Groups[1].Value.Trim()));
                last = blocks.Count - 1;
                blank = false;
                continue;
            }

            if (trimmed.StartsWith("|", StringComparison.Ordinal) && trimmed.EndsWith("|", StringComparison.Ordinal))
            {
                if (TableRule.IsMatch(trimmed)) { blank = false; continue; }
                var row = string.Join("\t", trimmed.Trim('|').Split('|').Select(cell => cell.Trim()));
                if (last >= 0 && blocks[last].Kind == MdKind.Table)
                    blocks[last] = blocks[last] with { Text = blocks[last].Text + "\n" + row };
                else
                {
                    blocks.Add(new MdBlock(MdKind.Table, row));
                    last = blocks.Count - 1;
                }
                blank = false;
                continue;
            }

            // A wrapped line belongs to the block above it; only a blank line starts a new one.
            if (!blank && last >= 0 && blocks[last].Kind is MdKind.Paragraph or MdKind.Bullet
                or MdKind.Numbered or MdKind.Quote)
            {
                var block = blocks[last];
                blocks[last] = block with { Text = block.Text + " " + trimmed.Trim() };
                continue;
            }

            blocks.Add(new MdBlock(MdKind.Paragraph, trimmed.Trim()));
            last = blocks.Count - 1;
            blank = false;
        }

        if (inCode) FlushCode();
        return blocks;
    }

    /// <summary>HTML the notes carry (a centred header, links, a logo) turned into markdown text.</summary>
    private static string CleanHtml(string line)
    {
        var text = Regex.Replace(line, "<a\\s+[^>]*href=\"([^\"]+)\"[^>]*>(.*?)</a>", "[$2]($1)",
                                 RegexOptions.IgnoreCase);
        text = Regex.Replace(text, "<strong>(.*?)</strong>", "**$1**", RegexOptions.IgnoreCase);
        text = Regex.Replace(text, "<img[^>]*>", "", RegexOptions.IgnoreCase);
        text = Regex.Replace(text, "<br\\s*/?>", " ", RegexOptions.IgnoreCase);
        text = Regex.Replace(text, "</?p[^>]*>", "", RegexOptions.IgnoreCase);
        text = Regex.Replace(text, "<[^>]+>", "", RegexOptions.IgnoreCase);
        return text.Trim();
    }

    public static UIElement View(string? markdown, double maxWidth = 760)
    {
        var stack = new StackPanel { MaxWidth = maxWidth, HorizontalAlignment = HorizontalAlignment.Left };
        var first = true;
        foreach (var block in Parse(markdown))
        {
            var element = Render(block, first);
            if (element is not null) stack.Children.Add(element);
            first = false;
        }
        return stack;
    }

    private static UIElement? Render(MdBlock block, bool first)
    {
        switch (block.Kind)
        {
            case MdKind.Rule:
                return new Border
                {
                    Height = 1,
                    Background = Brush("LineBrush", "#2A2F36"),
                    Margin = new Thickness(0, 14, 0, 14)
                };

            case MdKind.Heading1:
                return Text(block.Text, 20, FontWeights.SemiBold, new Thickness(0, first ? 0 : 20, 0, 8));
            case MdKind.Heading2:
                return Text(block.Text, 15, FontWeights.SemiBold, new Thickness(0, first ? 0 : 22, 0, 6));
            case MdKind.Heading3:
                return Text(block.Text, 13, FontWeights.SemiBold, new Thickness(0, first ? 0 : 18, 0, 5));

            case MdKind.Quote:
            {
                var body = Text(block.Text, 12.5, FontWeights.Normal, new Thickness(0), Brush("MutedBrush", "#9AA2AD"));
                body.FontStyle = FontStyles.Italic;
                return new Border
                {
                    BorderBrush = Brush("AccentBrush", "#7B5CFF"),
                    BorderThickness = new Thickness(2, 0, 0, 0),
                    Padding = new Thickness(12, 0, 0, 0),
                    Margin = new Thickness(0, 0, 0, 10),
                    Child = body
                };
            }

            case MdKind.Code:
            {
                var code = new TextBlock
                {
                    Text = block.Text,
                    FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                    FontSize = 11.5,
                    TextWrapping = TextWrapping.Wrap,
                    Foreground = Brush("TextBrush", "#E6E8EA")
                };
                return new Border
                {
                    Background = Brush("PanelBrush", "#171A1E"),
                    BorderBrush = Brush("LineBrush", "#2A2F36"),
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(4),
                    Padding = new Thickness(10),
                    Margin = new Thickness(0, 0, 0, 12),
                    Child = code
                };
            }

            case MdKind.Table:
                return TableView(block.Text);

            case MdKind.Bullet:
            case MdKind.Numbered:
                return ListRow(block);

            default:
                return Text(block.Text, 12.5, FontWeights.Normal, new Thickness(0, 0, 0, 10));
        }
    }

    private static UIElement TableView(string text)
    {
        var rows = text.Split('\n')
            .Select(line => line.Split('\t'))
            .Where(cells => cells.Length > 0)
            .ToList();
        var columns = rows.Count == 0 ? 0 : rows.Max(cells => cells.Length);
        var grid = new Grid();
        for (var c = 0; c < columns; c++)
            grid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = c == columns - 1 && columns > 1
                    ? new GridLength(1, GridUnitType.Star)
                    : GridLength.Auto
            });

        for (var r = 0; r < rows.Count; r++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            for (var c = 0; c < rows[r].Length; c++)
            {
                var cell = new TextBlock
                {
                    TextWrapping = TextWrapping.Wrap,
                    FontSize = r == 0 ? 10.5 : 11.5,
                    FontWeight = r == 0 ? FontWeights.SemiBold : FontWeights.Normal,
                    Foreground = r == 0 ? Brush("MutedBrush", "#9AA2AD") : Brush("TextBrush", "#E6E8EA"),
                    Margin = new Thickness(0)
                };
                AddInlines(cell.Inlines, rows[r][c]);
                var border = new Border
                {
                    Background = r == 0 ? Brush("PanelBrush", "#171A1E") : Brushes.Transparent,
                    BorderBrush = Brush("LineBrush", "#2A2F36"),
                    BorderThickness = new Thickness(0, 0, 0, r == rows.Count - 1 ? 0 : 1),
                    Padding = new Thickness(10, 6, 10, 6),
                    Child = cell
                };
                Grid.SetRow(border, r);
                Grid.SetColumn(border, c);
                grid.Children.Add(border);
            }
        }

        return new Border
        {
            BorderBrush = Brush("LineBrush", "#2A2F36"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4),
            Margin = new Thickness(0, 0, 0, 14),
            Child = grid
        };
    }

    private static UIElement ListRow(MdBlock block)
    {
        var grid = new Grid { Margin = new Thickness(0, 0, 0, 6) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(20) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var marker = new TextBlock
        {
            Text = block.Kind == MdKind.Bullet ? "\u2022" : block.Number + ".",
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = Brush("AccentBrush", "#7B5CFF"),
            Margin = new Thickness(2, 0, 0, 0)
        };
        if (block.Kind == MdKind.Numbered)
        {
            marker.FontFamily = new FontFamily("Cascadia Mono, Consolas");
            marker.FontSize = 11.5;
            marker.Foreground = Brush("MutedBrush", "#9AA2AD");
        }
        grid.Children.Add(marker);

        var body = Text(block.Text, 12.5, FontWeights.Normal, new Thickness(0));
        Grid.SetColumn(body, 1);
        grid.Children.Add(body);
        return grid;
    }

    private static TextBlock Text(string text, double size, FontWeight weight, Thickness margin,
                                  Brush? foreground = null)
    {
        var block = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            FontSize = size,
            FontWeight = weight,
            LineHeight = Math.Round(size * 1.55, 1),
            Margin = margin,
            Foreground = foreground ?? Brush("TextBrush", "#E6E8EA")
        };
        AddInlines(block.Inlines, text);
        return block;
    }

    /// <summary>Bold, italics, inline code and links, leaving anything else as plain text.</summary>
    public static void AddInlines(InlineCollection target, string text)
    {
        var buffer = new StringBuilder();
        var i = 0;

        void Flush()
        {
            if (buffer.Length == 0) return;
            target.Add(new Run(buffer.ToString()));
            buffer.Clear();
        }

        while (i < text.Length)
        {
            if (text[i] == '*' && i + 1 < text.Length && text[i + 1] == '*')
            {
                var end = text.IndexOf("**", i + 2, StringComparison.Ordinal);
                if (end > i + 2)
                {
                    Flush();
                    target.Add(new Bold(new Run(text[(i + 2)..end])));
                    i = end + 2;
                    continue;
                }
            }

            if (text[i] == '`')
            {
                var end = text.IndexOf('`', i + 1);
                if (end > i + 1)
                {
                    Flush();
                    var run = new Run(text[(i + 1)..end])
                    {
                        FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                        FontSize = 11.5,
                        Background = Brush("PanelBrush", "#171A1E")
                    };
                    target.Add(run);
                    i = end + 1;
                    continue;
                }
            }

            if (text[i] == '[')
            {
                var close = text.IndexOf(']', i + 1);
                if (close > i && close + 1 < text.Length && text[close + 1] == '(')
                {
                    var paren = text.IndexOf(')', close + 2);
                    if (paren > close + 1)
                    {
                        Flush();
                        var url = text[(close + 2)..paren].Trim();
                        var link = new Hyperlink(new Run(text[(i + 1)..close]))
                        {
                            Foreground = Brush("AccentBrush", "#7B5CFF"),
                            TextDecorations = null
                        };
                        link.Click += (_, _) => Open(url);
                        target.Add(link);
                        i = paren + 1;
                        continue;
                    }
                }
            }

            if (text[i] is '*' or '_')
            {
                var marker = text[i];
                var end = text.IndexOf(marker, i + 1);
                if (end > i + 1 && (end + 1 >= text.Length || text[end + 1] != marker))
                {
                    Flush();
                    target.Add(new Italic(new Run(text[(i + 1)..end])));
                    i = end + 1;
                    continue;
                }
            }

            buffer.Append(text[i]);
            i++;
        }

        Flush();
    }

    private static void Open(string url)
    {
        if (string.IsNullOrWhiteSpace(url)) return;
        try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); } catch { }
    }

    private static Brush Brush(string key, string fallback)
    {
        if (Application.Current?.TryFindResource(key) is Brush found) return found;
        try
        {
            return (Brush)new BrushConverter().ConvertFromString(fallback)!;
        }
        catch
        {
            return Brushes.Gray;
        }
    }
}
