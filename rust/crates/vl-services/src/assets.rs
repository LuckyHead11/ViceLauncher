use std::path::{Path, PathBuf};

/// Where this build's recipes, runners and fallback data live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetLayout {
    root: PathBuf,
}

impl AssetLayout {
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Walks `start` and its ancestors, returning the first folder with recipes and runners.
    pub fn discover(start: &Path) -> Option<Self> {
        // A Mac app keeps its data in Contents/Resources, beside the program's own folder.
        #[cfg(target_os = "macos")]
        if let Some(contents) = start.parent() {
            let layout = Self::from_root(contents.join("Resources"));
            if layout.recipes_dir().is_dir() && layout.runners_file().is_file() {
                return Some(layout);
            }
        }
        for ancestor in start.ancestors() {
            let layout = Self::from_root(ancestor);
            if layout.recipes_dir().is_dir() && layout.runners_file().is_file() {
                return Some(layout);
            }
        }
        None
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn recipes_dir(&self) -> PathBuf {
        let direct = self.root.join("Recipes");
        if direct.is_dir() {
            direct
        } else {
            self.root.join("Data").join("Recipes")
        }
    }

    /// The Mac ports are in a file of their own: older launchers read `runners.json` too, and
    /// would offer them on Windows and Linux.
    pub fn runners_file(&self) -> PathBuf {
        let name = if crate::mac::ON_MAC {
            "runners-macos.json"
        } else {
            "runners.json"
        };
        let direct = self.root.join(name);
        if direct.is_file() {
            direct
        } else {
            self.root.join("Data").join(name)
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("Data")
    }
}
