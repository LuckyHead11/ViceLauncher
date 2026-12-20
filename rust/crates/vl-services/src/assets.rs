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

    pub fn runners_file(&self) -> PathBuf {
        let direct = self.root.join("runners.json");
        if direct.is_file() {
            direct
        } else {
            self.root.join("Data").join("runners.json")
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("Data")
    }
}
