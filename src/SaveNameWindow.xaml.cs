using System.Windows;

namespace ViceLauncher;

/// <summary>Asks for a save's name and note, for keeping the current saves or renaming one.</summary>
public partial class SaveNameWindow : Window
{
    private SaveNameWindow(string title, string name, string note)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        Title = title;
        Head.Text = title;
        NameBox.Text = name;
        NoteBox.Text = note;
        Loaded += (_, _) => { NameBox.Focus(); NameBox.SelectAll(); };
    }

    public string EnteredName => NameBox.Text.Trim();
    public string EnteredNote => NoteBox.Text.Trim();

    public static (string Name, string Note)? Ask(Window owner, string title, string name, string note)
    {
        var window = new SaveNameWindow(title, name, note) { Owner = owner };
        return window.ShowDialog() == true ? (window.EnteredName, window.EnteredNote) : null;
    }

    private void Save_Click(object sender, RoutedEventArgs e)
    {
        if (string.IsNullOrWhiteSpace(NameBox.Text))
        {
            Message.Text = "Give the save a name, so you can find it again.";
            Message.Visibility = Visibility.Visible;
            return;
        }
        DialogResult = true;
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();
}
