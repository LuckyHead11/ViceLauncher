use crate::ServiceError;
use crate::assets::AssetLayout;
use std::fs;
use vl_core::recipe::{Recipe, load_recipe_files};
use vl_core::runner::{Runner, parse_runners};

/// The static port and runner catalogues loaded from canonical repo files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub recipes: Vec<Recipe>,
    pub runners: Vec<Runner>,
}

/// Loads the shipped catalogue plus any user runners saved under `<local_root>/runners`.
pub fn load_catalog_with_local(
    layout: &AssetLayout,
    local_root: &std::path::Path,
) -> Result<Catalog, ServiceError> {
    let mut catalog = load_catalog(layout)?;
    for runner in user_runners(local_root) {
        if let Some(existing) = catalog
            .runners
            .iter_mut()
            .find(|known| known.id.eq_ignore_ascii_case(&runner.id))
        {
            *existing = runner;
        } else {
            catalog.runners.push(runner);
        }
    }
    Ok(catalog)
}

/// The runners the player added.
pub fn user_runners(local_root: &std::path::Path) -> Vec<Runner> {
    let Ok(entries) = fs::read_dir(local_root.join("runners")) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut loaded: Vec<Runner> = Vec::new();
    for path in paths {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let trimmed = raw.trim_start_matches('\u{feff}');
        let is_index = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("index.json"));
        if is_index {
            if let Ok(list) = serde_json::from_str::<Vec<Runner>>(trimmed) {
                loaded.extend(list);
            } else if let Ok(one) = serde_json::from_str::<Runner>(trimmed) {
                loaded.push(one);
            }
        } else if let Ok(one) = serde_json::from_str::<Runner>(trimmed) {
            loaded.push(one);
        }
    }
    loaded.retain(|runner| !runner.id.trim().is_empty());
    for runner in &mut loaded {
        if runner.recipe.id.trim().is_empty() {
            runner.recipe.id = runner.id.clone();
        }
        if cfg!(target_os = "linux") {
            runner.recipe.apply_linux_variant();
        }
    }
    loaded
}

pub fn load_catalog(layout: &AssetLayout) -> Result<Catalog, ServiceError> {
    let mut recipes = load_recipe_files(&layout.recipes_dir())?;

    let runners_path = layout.runners_file();
    let raw = fs::read_to_string(&runners_path).map_err(|source| ServiceError::Io {
        path: runners_path.clone(),
        source,
    })?;
    let mut runners = parse_runners(&raw)
        .map_err(|error| ServiceError::Invalid(format!("{}: {error}", runners_path.display())))?;
    // A Mac also lists the ports for Windows and Linux, after its own.
    if crate::mac::ON_MAC
        && let Ok(raw) = fs::read_to_string(runners_path.with_file_name("runners.json"))
        && let Ok(others) = parse_runners(&raw)
    {
        runners.extend(others);
    }

    if cfg!(target_os = "linux") {
        for recipe in &mut recipes {
            recipe.apply_linux_variant();
        }
        for runner in &mut runners {
            runner.recipe.apply_linux_variant();
        }
    }

    Ok(Catalog { recipes, runners })
}
