using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace ViceLauncher;

/// <summary>One answer a themed question offers. The primary is what A presses, Cancel is B.</summary>
public sealed record DialogChoice(string Label, string Value, bool Primary = false, bool Cancel = false);

/// <summary>
/// A question in the launcher's own look. Every answer is a real button, so the pad's A reaches
/// the focused one and B presses the cancel one; no native message box is involved.
/// </summary>
public partial class QuestionWindow : Window
{
    public string? Result { get; private set; }

    public QuestionWindow(string title, string message, string detail, IReadOnlyList<DialogChoice> choices)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        Title = title;
        Head.Text = message;
        Body.Text = detail;
        Body.Visibility = string.IsNullOrWhiteSpace(detail) ? Visibility.Collapsed : Visibility.Visible;

        Button? primary = null;
        Button? cancel = null;
        foreach (var choice in choices)
        {
            var button = new Button
            {
                Content = new TextBlock
                {
                    Text = choice.Label,
                    TextWrapping = TextWrapping.Wrap,
                    TextAlignment = TextAlignment.Center
                },
                Style = (Style)FindResource(choice.Primary ? "Primary" : "Secondary"),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 0, 0, 8),
                Padding = new Thickness(14, 9, 14, 9)
            };
            if (choice.Primary) button.IsDefault = true;
            if (choice.Cancel) button.IsCancel = true;
            var value = choice.Value;
            button.Click += (_, _) =>
            {
                Result = value;
                Close();
            };
            if (choice.Primary) primary ??= button;
            if (choice.Cancel) cancel = button;
            ButtonRow.Children.Add(button);
        }

        _cancelValue = choices.FirstOrDefault(c => c.Cancel)?.Value;

        Loaded += (_, _) =>
        {
            // A confirms, B cancels. A destructive question still starts on Cancel, and its
            // primary answer says what it does ("Remove", not "Continue").
            (primary ?? cancel)?.Focus();
        };
    }

    private readonly string? _cancelValue;

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key != Key.Escape) return;
        // B/Escape answers with the cancel choice, whatever closed the window.
        Result ??= _cancelValue;
        e.Handled = true;
        Close();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        Result ??= _cancelValue;
        base.OnClosing(e);
    }
}

/// <summary>The launcher's questions, replacing the native message boxes the pad cannot reach.</summary>
public static class Dialog
{
    public static void Info(Window owner, string title, string message, string detail = "",
                            string ok = "OK")
    {
        Show(owner, title, message, detail, new DialogChoice(ok, "ok", Primary: true));
    }

    public static bool Confirm(Window owner, string title, string message, string detail = "",
                               string ok = "Continue", bool destructive = false)
    {
        var result = Show(owner, title, message, detail,
            new DialogChoice("Cancel", "cancel", Cancel: true),
            new DialogChoice(ok, "ok", Primary: !destructive));
        return result == "ok";
    }

    /// <summary>Yes/No, where closing the window (or B) counts as No, like the old message box.</summary>
    public static bool YesNo(Window owner, string title, string message, string detail = "",
                             string yes = "Yes", string no = "No")
    {
        var result = Show(owner, title, message, detail,
            new DialogChoice(no, "no", Cancel: true),
            new DialogChoice(yes, "yes", Primary: true));
        return result == "yes";
    }

    /// <summary>Yes/No/Cancel. Returns "yes", "no", "cancel", or null when closed.</summary>
    public static string? YesNoCancel(Window owner, string title, string message, string detail = "",
                                      string yes = "Yes", string no = "No", string cancel = "Cancel")
    {
        return Show(owner, title, message, detail,
            new DialogChoice(cancel, "cancel", Cancel: true),
            new DialogChoice(no, "no"),
            new DialogChoice(yes, "yes", Primary: true));
    }

    public static string? Show(Window owner, string title, string message, string detail,
                               params DialogChoice[] choices)
    {
        var window = new QuestionWindow(title, message, detail ?? "", choices);
        if (owner is { IsLoaded: true }) window.Owner = owner;
        else window.WindowStartupLocation = WindowStartupLocation.CenterScreen;
        window.ShowDialog();
        return window.Result;
    }
}
