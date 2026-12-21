use crate::assets::AssetLayout;
use crate::catalog::Catalog;
use std::fs;
use std::path::{Path, PathBuf};
use vl_core::settings::Settings;

/// Read-only state loaded once when the desktop window starts.
#[derive(Debug, Clone)]
pub struct StartupSnapshot {
    pub local_root: PathBuf,
    pub assets: Option<AssetLayout>,
    pub settings: Settings,
    pub catalog: Catalog,
    pub settings_error: Option<String>,
    pub catalog_error: Option<String>,
}

/// Reads settings and canonical catalogue data. Never creates or writes files.
pub fn load_startup(local_root: &Path, asset_start: &Path) -> StartupSnapshot {
    let settings_path = local_root.join("settings.json");
    let (settings, settings_error) = match fs::read_to_string(&settings_path) {
        Ok(raw) => match Settings::parse(&raw) {
            Ok(settings) => (settings, None),
            Err(error) => (
                Settings::empty(),
                Some(format!("{}: {error}", settings_path.display())),
            ),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Settings::empty(), None),
        Err(error) => (
            Settings::empty(),
            Some(format!("{}: {error}", settings_path.display())),
        ),
    };

    let assets = AssetLayout::discover(asset_start);
    let (catalog, catalog_error) = match &assets {
        Some(layout) => match crate::catalog::load_catalog_with_local(layout, local_root) {
            Ok(catalog) => (catalog, None),
            Err(error) => (
                Catalog::default(),
                Some(format!("{}: {error}", layout.root().display())),
            ),
        },
        None => (
            Catalog::default(),
            Some(format!(
                "no Recipes folder and runners.json found near {}",
                asset_start.display()
            )),
        ),
    };

    StartupSnapshot {
        local_root: local_root.to_path_buf(),
        assets,
        settings,
        catalog,
        settings_error,
        catalog_error,
    }
}
