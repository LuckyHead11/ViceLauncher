//! Replaces a copy of ViceLauncher that lives in a plain folder (the portable zip) with a newer one.
//!
//! The package is unpacked and tried out inside that folder first. Then every file changes places
//! with its new version, and all of them go back when one cannot. Nothing the package does not
//! carry is touched, so `data`, `portable.txt` and files a person added stay.

use crate::store;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zip::ZipArchive;

/// Inside the launcher's folder, so that a rename is enough to put a file in its place.
const WORK: &str = ".vicelauncher-update";
const PROGRAM: &str = if cfg!(target_os = "windows") {
    "ViceLauncher.exe"
} else {
    "vicelauncher"
};

/// The folder that `exe` can replace: a complete unpacked package that this user may write to.
pub(crate) fn replaceable_folder(exe: &Path) -> Option<PathBuf> {
    let folder = exe.parent()?;
    // A checkout is updated with git, and a build folder has no recipes.
    let unpacked = folder.join("runners.json").is_file()
        && folder.join("Recipes").is_dir()
        && !folder.join(".git").exists();
    (unpacked && writable(folder)).then(|| folder.to_path_buf())
}

/// A deb or rpm package lives in a folder that belongs to the system.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".vicelauncher-write-{}", std::process::id()));
    let written = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(&probe);
    written
}

/// Unpacks the package and starts its program once, to see that it is `version` and runs here.
/// Returns the folder that [`swap`] puts in place.
pub(crate) fn stage(package: &Path, folder: &Path, version: &str) -> Result<PathBuf, String> {
    clean_up(folder);
    let work = folder.join(WORK);
    let staged = unpack(package, &work.join("new")).and_then(|root| {
        check_program(&root.join(PROGRAM), version)?;
        Ok(root)
    });
    if staged.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    staged
}

fn unpack(package: &Path, dest: &Path) -> Result<PathBuf, String> {
    let failed = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let file = fs::File::open(package).map_err(|error| failed(package, error))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("{}: {error}", package.display()))?;
    fs::create_dir_all(dest).map_err(|error| failed(dest, error))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("{}: {error}", package.display()))?;
        let Some(relative) = store::safe_zip_path(entry.name()) else {
            return Err("That archive has a file outside its folders.".to_owned());
        };
        let out = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|error| failed(&out, error))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|error| failed(parent, error))?;
        }
        let mut target = fs::File::create(&out).map_err(|error| failed(&out, error))?;
        io::copy(&mut entry, &mut target).map_err(|error| failed(&out, error))?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(mode & 0o777))
                .map_err(|error| failed(&out, error))?;
        }
    }
    // The Windows zip has the program at its top, the Linux one in a folder.
    if dest.join(PROGRAM).is_file() {
        return Ok(dest.to_path_buf());
    }
    fs::read_dir(dest)
        .map_err(|error| failed(dest, error))?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join(PROGRAM).is_file())
        .ok_or_else(|| "the package has no ViceLauncher in it".to_owned())
}

/// A package for another kind of processor, or a damaged one, does not get past this.
fn check_program(program: &Path, version: &str) -> Result<(), String> {
    let output = vl_platform::command(program)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("the new version does not run on this PC: {error}"))?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let wanted = format!("ViceLauncher {}", version.trim().trim_start_matches('v'));
    if output.status.success() && said == wanted {
        Ok(())
    } else {
        Err("the new version does not run on this PC".to_owned())
    }
}

/// Puts the staged files in the folder of `exe`. A running program can be renamed on Windows too,
/// so this needs no helper; `exe` keeps its name when a person changed it.
pub(crate) fn swap(staged: &Path, exe: &Path) -> Result<(), String> {
    let folder = exe
        .parent()
        .ok_or_else(|| "the program has no folder".to_owned())?;
    let old = folder.join(WORK).join("old");
    let mut files = Vec::new();
    list_files(staged, Path::new(""), &mut files)
        .map_err(|error| format!("{}: {error}", staged.display()))?;
    // The program goes last: until then the folder still starts the version it had.
    files.sort_by_key(|file| file == Path::new(PROGRAM));

    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for file in &files {
        let target = if file == Path::new(PROGRAM) {
            exe.to_path_buf()
        } else {
            folder.join(file)
        };
        if let Err(error) = replace(&staged.join(file), &target, &old.join(file), &mut done) {
            for (target, kept) in done.iter().rev() {
                let _ = match kept {
                    Some(kept) => rename(kept, target),
                    None => fs::remove_file(target),
                };
            }
            return Err(format!("{}: {error}", target.display()));
        }
    }
    Ok(())
}

fn replace(
    new: &Path,
    target: &Path,
    kept: &Path,
    done: &mut Vec<(PathBuf, Option<PathBuf>)>,
) -> io::Result<()> {
    for path in [target, kept] {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
    }
    let had = target.exists();
    if had {
        rename(target, kept)?;
        done.push((target.to_path_buf(), Some(kept.to_path_buf())));
    }
    rename(new, target)?;
    if !had {
        done.push((target.to_path_buf(), None));
    }
    Ok(())
}

/// A virus scanner holds on to a fresh file for a moment.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(target_os = "windows")
                    && error.kind() == io::ErrorKind::PermissionDenied
                    && tries < 5 =>
            {
                tries += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

fn list_files(root: &Path, below: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(below))? {
        let entry = entry?;
        let path = below.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            list_files(root, &path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Removes what an update left behind. The old program can only go once it has closed.
pub(crate) fn clean_up(folder: &Path) {
    let work = folder.join(WORK);
    if work.is_dir() {
        let _ = fs::remove_dir_all(work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vl-replace-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// A launcher folder with its own program name, and a newer version staged in it.
    fn folder_with_update(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let app = root(name);
        let exe = app.join("My launcher.exe");
        write(&exe, "old program");
        write(&app.join("runners.json"), "old runners");
        write(&app.join("Recipes/a.json"), "old a");
        write(&app.join("Recipes/mine.json"), "mine");
        write(&app.join("portable.txt"), "");
        write(&app.join("data/settings.json"), "settings");
        let new = app.join(WORK).join("new");
        write(&new.join(PROGRAM), "new program");
        write(&new.join("runners.json"), "new runners");
        write(&new.join("Recipes/a.json"), "new a");
        write(&new.join("Recipes/b.json"), "new b");
        (app, exe, new)
    }

    #[test]
    fn a_swap_replaces_the_package_and_keeps_everything_else() {
        let (app, exe, new) = folder_with_update("swap");
        swap(&new, &exe).unwrap();
        clean_up(&app);
        assert_eq!(read(&exe), "new program");
        assert!(!app.join(PROGRAM).exists());
        assert_eq!(read(&app.join("runners.json")), "new runners");
        assert_eq!(read(&app.join("Recipes/a.json")), "new a");
        assert_eq!(read(&app.join("Recipes/b.json")), "new b");
        assert_eq!(read(&app.join("Recipes/mine.json")), "mine");
        assert_eq!(read(&app.join("data/settings.json")), "settings");
        assert!(app.join("portable.txt").is_file());
        assert!(!app.join(WORK).exists());
        let _ = fs::remove_dir_all(app);
    }

    #[test]
    fn a_swap_that_fails_halfway_puts_everything_back() {
        let (app, exe, new) = folder_with_update("back");
        // The program cannot be kept here, and it is the last one to change places.
        write(&app.join(WORK).join("old").join(PROGRAM).join("x"), "");
        assert!(swap(&new, &exe).is_err());
        assert_eq!(read(&exe), "old program");
        assert_eq!(read(&app.join("runners.json")), "old runners");
        assert_eq!(read(&app.join("Recipes/a.json")), "old a");
        assert!(!app.join("Recipes/b.json").exists());
        let _ = fs::remove_dir_all(app);
    }

    #[test]
    fn a_package_that_does_not_run_is_not_staged() {
        let app = root("stage");
        let package = app.join("package.zip");
        let zipped = |name: &str| {
            let mut zip = zip::ZipWriter::new(fs::File::create(&package).unwrap());
            zip.start_file(name, zip::write::FileOptions::default())
                .unwrap();
            zip.write_all(b"not a program").unwrap();
            zip.finish().unwrap();
        };
        for name in [
            PROGRAM.to_owned(),
            format!("ViceLauncher-9/{PROGRAM}"),
            "notes.txt".to_owned(),
            "../outside.txt".to_owned(),
        ] {
            zipped(&name);
            assert!(stage(&package, &app, "v9.0.0").is_err(), "{name}");
            assert!(!app.join(WORK).exists(), "{name}");
        }
        assert!(!app.parent().unwrap().join("outside.txt").exists());
        let _ = fs::remove_dir_all(app);
    }

    #[test]
    fn only_an_unpacked_package_is_replaced() {
        let app = root("kind");
        let exe = app.join(PROGRAM);
        write(&exe, "");
        assert_eq!(replaceable_folder(&exe), None, "a build folder");
        write(&app.join("runners.json"), "");
        write(&app.join("Recipes/a.json"), "");
        assert_eq!(replaceable_folder(&exe), Some(app.clone()));
        fs::create_dir_all(app.join(".git")).unwrap();
        assert_eq!(replaceable_folder(&exe), None, "a checkout");
        let _ = fs::remove_dir_all(app);
    }
}
