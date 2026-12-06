using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Serialization;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>One named save in the library: a zip of a port's save folder, and when it was taken.</summary>
public sealed class SaveSlot
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Note { get; set; } = "";
    public DateTimeOffset Created { get; set; }
    public string Archive { get; set; } = "";
    public long Bytes { get; set; }

    [JsonIgnore] public string CreatedText => Created.LocalDateTime.ToString("d MMM yyyy, HH:mm");
    [JsonIgnore] public string SizeText => SaveManager.SizeText(Bytes);
    [JsonIgnore] public string Detail =>
        CreatedText + " · " + SizeText + (string.IsNullOrWhiteSpace(Note) ? "" : " · " + Note);
}

/// <summary>A save that ships with the port, ready to add to the library.</summary>
public sealed class PremadeSave
{
    public string Name { get; set; } = "";
    public string Path { get; set; } = "";
    public long Bytes { get; set; }
    public DateTimeOffset Made { get; set; }

    [JsonIgnore] public string Detail => "Made " + Made.LocalDateTime.ToString("d MMM yyyy") + " · " + SaveManager.SizeText(Bytes);
}

/// <summary>An automatic backup: the port's save folder as it was before or after a play.</summary>
public sealed class AutoBackup
{
    public string Id { get; set; } = "";
    public DateTimeOffset Created { get; set; }
    public string Archive { get; set; } = "";
    public long Bytes { get; set; }
    public string Reason { get; set; } = "";

    [JsonIgnore] public string CreatedText => Created.LocalDateTime.ToString("d MMM yyyy, HH:mm");
    [JsonIgnore] public string SizeText => SaveManager.SizeText(Bytes);
    [JsonIgnore] public string Detail =>
        CreatedText + " · " + SizeText + (string.IsNullOrWhiteSpace(Reason) ? "" : " · " + Reason);
}

/// <summary>A save another port keeps, offered for import into the port on screen.</summary>
public sealed record OtherSlot(string PortId, string PortName, SaveSlot Slot);

/// <summary>
/// The save library: every named save a port has, plus the pre-made ones that ship with the port.
/// A slot is a zip of the port's save folder, so restoring is the same operation as importing.
/// </summary>
public static class SaveManager
{
    private sealed class Library
    {
        public List<SaveSlot> Slots { get; set; } = new();
    }

    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = true
    };

    /// <summary>The library lives with the launcher, not in the port folder, so uninstalling keeps it.</summary>
    public static string Root(Settings s, string id) => Path.Combine(PathService.LocalRoot, "saves", id);

    public static string SaveFolder(Settings s, string id, Recipe recipe) => PortTools.SaveDir(s, id, recipe);

    public static string SizeText(long bytes) => bytes switch
    {
        >= 1L << 30 => $"{bytes / (double)(1L << 30):0.0} GB",
        >= 1L << 20 => $"{bytes / (double)(1L << 20):0.0} MB",
        >= 1 << 10 => $"{bytes / 1024} KB",
        _ => $"{bytes} B"
    };

    public static List<SaveSlot> Slots(Settings s, string id)
    {
        var dir = Root(s, id);
        var library = Read(dir);

        // A slot whose archive was deleted elsewhere must not stay on the list.
        var lost = library.Slots.RemoveAll(slot => !File.Exists(Path.Combine(dir, slot.Archive))) > 0;

        // Slots imported before the credit was dropped carry its note; keep the note, drop the name.
        var renamed = false;
        foreach (var slot in library.Slots)
        {
            if (!slot.Note.Contains("AmericasLauncher", StringComparison.OrdinalIgnoreCase)) continue;
            slot.Note = slot.Note.Replace("Pre-made save by AmericasLauncher.", "Pre-made save.",
                StringComparison.OrdinalIgnoreCase);
            renamed = true;
        }
        if (lost || renamed) Write(dir, library);

        return library.Slots.OrderByDescending(slot => slot.Created).ToList();
    }

    public static SaveSlot Capture(Settings s, string id, Recipe recipe, string name, string note)
    {
        var folder = SaveFolder(s, id, recipe);
        if (!Directory.Exists(folder) || !Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories).Any())
            throw new InvalidOperationException("This port has no saves to keep yet.");

        var slot = New(s, id, name, note);
        var target = Path.Combine(Root(s, id), slot.Archive);
        ZipFile.CreateFromDirectory(folder, target, CompressionLevel.Optimal, false);
        slot.Bytes = new FileInfo(target).Length;
        Add(s, id, slot);
        return slot;
    }

    /// <summary>Adds a zip or a folder to the library. A zip's one "saves" folder is dropped.</summary>
    public static SaveSlot Import(Settings s, string id, string source, string name, string note)
    {
        var slot = New(s, id, name, note);
        var target = Path.Combine(Root(s, id), slot.Archive);

        if (Directory.Exists(source))
        {
            ZipFile.CreateFromDirectory(SaveBase(source), target, CompressionLevel.Optimal, false);
        }
        else if (File.Exists(source))
        {
            if (!ZipFile.OpenRead(source).Entries.Any())
                throw new InvalidOperationException("That archive is empty.");
            WriteNormalized(source, target);
        }
        else
        {
            throw new InvalidOperationException("That file or folder is not there.");
        }

        slot.Bytes = new FileInfo(target).Length;
        Add(s, id, slot);
        return slot;
    }

    /// <summary>Replaces the port's saves with a slot, keeping the previous ones as an export.</summary>
    public static string Apply(Settings s, string id, Recipe recipe, SaveSlot slot, Action<string> log)
    {
        var archive = Path.Combine(Root(s, id), slot.Archive);
        if (!File.Exists(archive))
            throw new InvalidOperationException("That save's archive is missing from the library.");
        return PortTools.ImportSaves(s, id, recipe, archive, log);
    }

    public static void Export(Settings s, string id, SaveSlot slot, string target)
    {
        var archive = Path.Combine(Root(s, id), slot.Archive);
        if (!File.Exists(archive))
            throw new InvalidOperationException("That save's archive is missing from the library.");
        File.Copy(archive, target, true);
    }

    public static void Rename(Settings s, string id, SaveSlot slot, string name, string note)
    {
        var dir = Root(s, id);
        var library = Read(dir);
        var found = library.Slots.FirstOrDefault(x => x.Id == slot.Id);
        if (found is null) return;
        found.Name = string.IsNullOrWhiteSpace(name) ? found.Name : name.Trim();
        found.Note = (note ?? "").Trim();
        Write(dir, library);
        slot.Name = found.Name;
        slot.Note = found.Note;
    }

    public static void Delete(Settings s, string id, SaveSlot slot)
    {
        var dir = Root(s, id);
        var library = Read(dir);
        library.Slots.RemoveAll(x => x.Id == slot.Id);
        Write(dir, library);
        try { File.Delete(Path.Combine(dir, slot.Archive)); } catch { }
    }

    public static string PremadeDir(string id) => Path.Combine(AppContext.BaseDirectory, "Saves", id);

    /// <summary>Saves the other ports keep, newest first, so one can be copied into the open port.</summary>
    public static List<OtherSlot> OtherSlots(Settings s, string targetId)
    {
        var root = Path.Combine(PathService.LocalRoot, "saves");
        if (!Directory.Exists(root)) return new List<OtherSlot>();

        var list = new List<OtherSlot>();
        foreach (var dir in Directory.GetDirectories(root))
        {
            var id = Path.GetFileName(dir);
            if (string.Equals(id, targetId, StringComparison.OrdinalIgnoreCase)) continue;
            foreach (var slot in Slots(s, id))
                list.Add(new OtherSlot(id, PortName(id), slot));
        }
        return list.OrderByDescending(entry => entry.Slot.Created).ToList();
    }

    /// <summary>The port's name as the launcher shows it, for a save that came from there.</summary>
    public static string PortName(string id)
    {
        var name = RunnerCatalog.Find(id)?.Name;
        if (!string.IsNullOrWhiteSpace(name)) return name;
        try
        {
            if (RecipeStore.HasRecipe(id))
            {
                name = RecipeStore.Load(id).BuildWatch;
                if (!string.IsNullOrWhiteSpace(name)) return name;
            }
        }
        catch { }
        var words = id.Split(new[] { '-', '_' }, StringSplitOptions.RemoveEmptyEntries);
        return string.Join(" ", words.Select(w => w.Length == 0 ? w : char.ToUpperInvariant(w[0]) + w[1..]));
    }

    /// <summary>Copies another port's save into this port's library, keeping its name and note.</summary>
    public static SaveSlot AddFromOther(Settings s, string targetId, OtherSlot other)
    {
        var source = Path.Combine(Root(s, other.PortId), other.Slot.Archive);
        if (!File.Exists(source))
            throw new InvalidOperationException("That save's archive is missing from the other port.");

        var slot = New(s, targetId, other.Slot.Name, other.Slot.Note);
        var target = Path.Combine(Root(s, targetId), slot.Archive);
        File.Copy(source, target);
        slot.Bytes = new FileInfo(target).Length;
        Add(s, targetId, slot);
        return slot;
    }

    /// <summary>Saves that work with every port; the port's own folder adds to these.</summary>
    public static string CommonPremadeDir => Path.Combine(AppContext.BaseDirectory, "Saves", "common");

    public static List<PremadeSave> Premades(string id)
    {
        var saves = new List<PremadeSave>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        foreach (var dir in new[] { PremadeDir(id), CommonPremadeDir })
        {
            if (!Directory.Exists(dir)) continue;
            foreach (var file in Directory.GetFiles(dir, "*.zip"))
            {
                var name = Path.GetFileNameWithoutExtension(file);
                if (!seen.Add(name)) continue;
                saves.Add(new PremadeSave
                {
                    Name = name,
                    Path = file,
                    Bytes = new FileInfo(file).Length,
                    Made = NewestEntry(file)
                });
            }
        }

        return saves.OrderBy(save => save.Name, StringComparer.OrdinalIgnoreCase).ToList();
    }

    // ---------------------------------------------------------------- automatic backups

    private sealed class AutoLibrary
    {
        public List<AutoBackup> Backups { get; set; } = new();
    }

    private static string AutoDir(Settings s, string id) => Path.Combine(Root(s, id), "auto");

    /// <summary>The automatic backups this port keeps, newest first.</summary>
    public static List<AutoBackup> AutoBackups(Settings s, string id)
    {
        var dir = AutoDir(s, id);
        var library = ReadAuto(dir);
        var lost = library.Backups.RemoveAll(backup => !File.Exists(Path.Combine(dir, backup.Archive))) > 0;
        if (lost) WriteAuto(dir, library);
        return library.Backups.OrderByDescending(backup => backup.Created).ToList();
    }

    /// <summary>Zips the current save folder into the automatic set, keeping the newest keep entries.</summary>
    public static AutoBackup? Backup(Settings s, string id, Recipe recipe, string reason, int keep)
    {
        var folder = SaveFolder(s, id, recipe);
        if (!Directory.Exists(folder) || !Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories).Any())
            return null;

        var dir = AutoDir(s, id);
        Directory.CreateDirectory(dir);
        var now = DateTimeOffset.Now;
        var stamp = now.ToString("yyyyMMdd-HHmmss");
        var archive = stamp + ".zip";
        for (var n = 2; File.Exists(Path.Combine(dir, archive)); n++) archive = $"{stamp}-{n}.zip";
        var target = Path.Combine(dir, archive);
        ZipFile.CreateFromDirectory(folder, target, CompressionLevel.Optimal, false);

        var library = ReadAuto(dir);
        var backup = new AutoBackup
        {
            Id = Path.GetFileNameWithoutExtension(archive),
            Created = now,
            Archive = archive,
            Bytes = new FileInfo(target).Length,
            Reason = reason
        };
        library.Backups.Add(backup);
        WriteAuto(dir, library);

        foreach (var old in library.Backups.OrderByDescending(b => b.Created).Skip(Math.Max(1, keep)).ToList())
        {
            library.Backups.RemoveAll(b => b.Id == old.Id);
            try { File.Delete(Path.Combine(dir, old.Archive)); } catch { }
        }
        WriteAuto(dir, library);
        return backup;
    }

    /// <summary>Replaces the port's saves with an automatic backup, keeping the current ones as an export.</summary>
    public static string ApplyAuto(Settings s, string id, Recipe recipe, AutoBackup backup, Action<string> log)
    {
        var archive = Path.Combine(AutoDir(s, id), backup.Archive);
        if (!File.Exists(archive))
            throw new InvalidOperationException("That backup is missing from the library.");
        return PortTools.ImportSaves(s, id, recipe, archive, log);
    }

    public static void ExportAuto(Settings s, string id, AutoBackup backup, string target)
    {
        var archive = Path.Combine(AutoDir(s, id), backup.Archive);
        if (!File.Exists(archive))
            throw new InvalidOperationException("That backup is missing from the library.");
        File.Copy(archive, target, true);
    }

    public static void DeleteAuto(Settings s, string id, AutoBackup backup)
    {
        var dir = AutoDir(s, id);
        var library = ReadAuto(dir);
        library.Backups.RemoveAll(b => b.Id == backup.Id);
        WriteAuto(dir, library);
        try { File.Delete(Path.Combine(dir, backup.Archive)); } catch { }
    }

    private static AutoLibrary ReadAuto(string dir)
    {
        var path = Path.Combine(dir, "backups.json");
        try { return JsonSerializer.Deserialize<AutoLibrary>(File.ReadAllText(path), Json) ?? new AutoLibrary(); }
        catch { return new AutoLibrary(); }
    }

    private static void WriteAuto(string dir, AutoLibrary library)
    {
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "backups.json"), JsonSerializer.Serialize(library, Json));
    }

    // ------------------------------------------------------------------ helpers

    private static SaveSlot New(Settings s, string id, string name, string note)
    {
        var now = DateTimeOffset.Now;
        var stamp = now.ToString("yyyyMMdd-HHmmss");
        var dir = Root(s, id);
        Directory.CreateDirectory(dir);

        var archive = stamp + ".zip";
        for (var n = 2; File.Exists(Path.Combine(dir, archive)); n++)
            archive = $"{stamp}-{n}.zip";

        return new SaveSlot
        {
            Id = Path.GetFileNameWithoutExtension(archive),
            Name = string.IsNullOrWhiteSpace(name) ? "Save " + now.ToString("d MMM HH:mm") : name.Trim(),
            Note = (note ?? "").Trim(),
            Created = now,
            Archive = archive
        };
    }

    private static Library Read(string dir)
    {
        var path = Path.Combine(dir, "slots.json");
        try { return JsonSerializer.Deserialize<Library>(File.ReadAllText(path), Json) ?? new Library(); }
        catch { return new Library(); }
    }

    private static void Write(string dir, Library library)
    {
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "slots.json"), JsonSerializer.Serialize(library, Json));
    }

    private static void Add(Settings s, string id, SaveSlot slot)
    {
        var dir = Root(s, id);
        var library = Read(dir);
        library.Slots.Add(slot);
        Write(dir, library);
    }

    /// <summary>The folder to zip: the folder itself, or its single "saves" child.</summary>
    private static string SaveBase(string folder)
    {
        var name = new DirectoryInfo(folder).Name;
        if (name.Equals("saves", StringComparison.OrdinalIgnoreCase)) return folder;

        var entries = Directory.GetFileSystemEntries(folder);
        if (entries.Length == 1 && Directory.Exists(entries[0])
            && Path.GetFileName(entries[0]).Equals("saves", StringComparison.OrdinalIgnoreCase))
            return entries[0];
        return folder;
    }

    /// <summary>Rewrites an archive with its one "saves" folder removed, and no traversal paths.</summary>
    private static void WriteNormalized(string source, string target)
    {
        using var input = ZipFile.OpenRead(source);
        var files = input.Entries.Where(entry => !string.IsNullOrEmpty(entry.Name)).ToList();

        var names = files.Select(entry => entry.FullName.Replace('\\', '/')).ToList();
        var prefix = names.All(n => n.StartsWith("saves/", StringComparison.OrdinalIgnoreCase)) ? "saves/" : "";

        using var output = ZipFile.Open(target, ZipArchiveMode.Create);
        foreach (var entry in files)
        {
            var name = entry.FullName.Replace('\\', '/');
            if (prefix.Length > 0) name = name[prefix.Length..];
            name = name.TrimStart('/');
            if (name.Length == 0 || !Safe(name)) continue;

            var created = output.CreateEntry(name, CompressionLevel.Optimal);
            using var from = entry.Open();
            using var to = created.Open();
            from.CopyTo(to);
        }
    }

    private static bool Safe(string name) =>
        !name.StartsWith("/") && !(name.Length > 1 && name[1] == ':')
        && !name.Split('/').Any(part => part == "..");

    private static DateTimeOffset NewestEntry(string archive)
    {
        try
        {
            using var zip = ZipFile.OpenRead(archive);
            if (zip.Entries.Count > 0)
                return zip.Entries.Max(entry => entry.LastWriteTime);
        }
        catch { }
        return new DateTimeOffset(File.GetLastWriteTime(archive));
    }
}
