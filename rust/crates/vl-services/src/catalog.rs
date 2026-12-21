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
    let dir = local_root.join("runners");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(catalog);
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    paths.sort();
    for path in paths {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut runner) = serde_json::from_str::<Runner>(raw.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if runner.id.trim().is_empty() {
            continue;
        }
        if runner.recipe.id.trim().is_empty() {
            runner.recipe.id = runner.id.clone();
        }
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

pub fn load_catalog(layout: &AssetLayout) -> Result<Catalog, ServiceError> {
    let recipes = load_recipe_files(&layout.recipes_dir())?;

    let runners_path = layout.runners_file();
    let raw = fs::read_to_string(&runners_path).map_err(|source| ServiceError::Io {
        path: runners_path.clone(),
        source,
    })?;
    let runners = parse_runners(&raw)
        .map_err(|error| ServiceError::Invalid(format!("{}: {error}", runners_path.display())))?;

    Ok(Catalog { recipes, runners })
}
