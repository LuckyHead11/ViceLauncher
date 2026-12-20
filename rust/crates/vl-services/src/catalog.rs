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
