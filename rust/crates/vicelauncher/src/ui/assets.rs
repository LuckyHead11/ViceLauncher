use gpui::{AssetSource, SharedString};
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

/// Locates a shipped asset in a repo checkout or a packaged data folder.
pub fn resolve_asset_file(base: &Path, path: &str) -> Option<PathBuf> {
    for folder in [base.join("src"), base.join("Data"), base.to_path_buf()] {
        let candidate = folder.join(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// GPUI asset source backed by the discovered canonical asset folder.
#[derive(Debug, Clone)]
pub struct AppAssets {
    base: PathBuf,
}

impl AppAssets {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self { base: base.into() }
    }
}

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = super::glow_assets::glow_bytes(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = super::icons::icon_bytes(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        let Some(file) = resolve_asset_file(&self.base, path) else {
            return Ok(None);
        };
        fs::read(&file)
            .map(|bytes| Some(Cow::Owned(bytes)))
            .map_err(|error| anyhow::anyhow!("{}: {error}", file.display()))
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("vl-assets-{tag}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn assets_prefer_checkout_then_data_then_root() {
        let root = temp_root("precedence");
        let src = write_file(&root, "src/logo.png", b"src");
        let data = write_file(&root, "Data/logo.png", b"data");
        let plain = write_file(&root, "logo.png", b"root");

        assert_eq!(resolve_asset_file(&root, "logo.png"), Some(src.clone()));
        fs::remove_file(&src).unwrap();
        assert_eq!(resolve_asset_file(&root, "logo.png"), Some(data.clone()));
        fs::remove_file(&data).unwrap();
        assert_eq!(resolve_asset_file(&root, "logo.png"), Some(plain.clone()));
        fs::remove_file(&plain).unwrap();
        assert_eq!(resolve_asset_file(&root, "logo.png"), None);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn asset_source_loads_bytes_and_reports_missing() {
        let root = temp_root("load");
        write_file(&root, "github.svg", b"<svg/>");
        write_file(&root, "Data/logo.png", b"PNG");

        let assets = AppAssets::new(&root);
        assert_eq!(
            assets.load("logo.png").unwrap().as_deref(),
            Some(&b"PNG"[..])
        );
        assert_eq!(
            assets.load("github.svg").unwrap().as_deref(),
            Some(&b"<svg/>"[..])
        );
        assert!(assets.load("missing.png").unwrap().is_none());
        assert!(assets.list("").unwrap().is_empty());

        let _ = fs::remove_dir_all(root);
    }
}
