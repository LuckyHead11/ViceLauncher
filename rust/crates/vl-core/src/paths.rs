use std::fmt;
use std::path::{Path, PathBuf};

/// Why a proposed ports workspace or port folder is unsafe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceError {
    VolumeRoot,
    SameAsGame,
    ContainsGame,
    InvalidPortId,
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VolumeRoot => f.write_str("Pick a folder for ports, not a whole drive."),
            Self::SameAsGame => f.write_str("The ports folder cannot be the game folder."),
            Self::ContainsGame => f.write_str("The ports folder cannot contain the game folder."),
            Self::InvalidPortId => f.write_str("That port id is not a safe folder name."),
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// Checks already-normalised lexical paths. The caller resolves symlinks and `..` first.
pub fn validate_workspace(
    workspace: &Path,
    game_folder: Option<&Path>,
    volume_root: &Path,
) -> Result<(), WorkspaceError> {
    if workspace == volume_root {
        return Err(WorkspaceError::VolumeRoot);
    }
    if let Some(game) = game_folder {
        if workspace == game {
            return Err(WorkspaceError::SameAsGame);
        }
        if game.starts_with(workspace) {
            return Err(WorkspaceError::ContainsGame);
        }
    }
    Ok(())
}

/// A port ID must stay a single ordinary folder name on Windows and Linux.
pub fn is_valid_port_id(id: &str) -> bool {
    if id.is_empty() || id == "." || id == ".." || id.trim() != id {
        return false;
    }
    !id.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    })
}

pub fn port_dir(workspace: &Path, id: &str) -> Option<PathBuf> {
    is_valid_port_id(id).then(|| workspace.join(id))
}

pub fn port_subdir(workspace: &Path, id: &str, leaf: &str) -> Option<PathBuf> {
    port_dir(workspace, id).map(|dir| dir.join(leaf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn rejects_workspace_equal_to_volume_root() {
        assert_eq!(
            validate_workspace(Path::new("volume"), None, Path::new("volume")),
            Err(WorkspaceError::VolumeRoot)
        );
    }

    #[test]
    fn rejects_workspace_equal_to_game_folder() {
        assert_eq!(
            validate_workspace(
                Path::new("ports"),
                Some(Path::new("ports")),
                Path::new("volume")
            ),
            Err(WorkspaceError::SameAsGame)
        );
    }

    #[test]
    fn rejects_workspace_that_contains_the_game_folder() {
        assert_eq!(
            validate_workspace(
                Path::new("ports"),
                Some(Path::new("ports/game")),
                Path::new("volume")
            ),
            Err(WorkspaceError::ContainsGame)
        );
    }

    #[test]
    fn accepts_sibling_workspace_and_missing_game_folder() {
        assert_eq!(
            validate_workspace(
                Path::new("ports"),
                Some(Path::new("games")),
                Path::new("volume")
            ),
            Ok(())
        );
        assert_eq!(
            validate_workspace(Path::new("ports"), None, Path::new("volume")),
            Ok(())
        );
    }

    #[test]
    fn rejects_traversal_and_separator_port_ids() {
        for bad in [
            "", ".", "..", "../evil", "a/b", "a\\b", "C:evil", " padded", "padded ", "tab\tid",
            "nul\0id",
        ] {
            assert!(!is_valid_port_id(bad), "accepted {bad:?}");
        }
    }

    #[test]
    fn accepts_normal_port_ids() {
        for good in ["larp-more-better", "larp-more-better_2", "a.b"] {
            assert!(is_valid_port_id(good), "rejected {good:?}");
        }
    }

    #[test]
    fn port_paths_join_under_workspace_only_for_valid_ids() {
        let workspace = Path::new("ports");
        assert_eq!(
            port_dir(workspace, "larp-more-better"),
            Some(workspace.join("larp-more-better"))
        );
        assert_eq!(port_dir(workspace, "../evil"), None);
        assert_eq!(
            port_subdir(workspace, "larp-more-better", "app"),
            Some(workspace.join("larp-more-better").join("app"))
        );
        assert_eq!(port_subdir(workspace, "a/b", "game"), None);
    }
}
