use crate::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

/// One port's installer/launch recipe. Unknown fields are retained in `extra`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recipe {
    pub id: String,
    pub repo: String,
    pub branch: String,
    pub source: SourceSpec,
    pub prep: PrepSpec,
    pub run: RunSpec,
    pub flags: Vec<FlagSpec>,
    pub files: Vec<FileSpec>,
    pub writable: Vec<String>,
    pub saves: String,
    pub saves_linux: String,
    pub notes: String,
    pub linux_badge: Value,
    pub linux_fit: Option<f64>,
    pub display: String,
    pub homepage: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SourceSpec {
    #[serde(rename = "type")]
    pub kind: String,
    pub asset: String,
    pub dest: String,
    pub url: String,
    pub sha256: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrepSpec {
    #[serde(rename = "type")]
    pub kind: String,
    pub args: String,
    pub dxc: bool,
    pub files: Vec<PrepFile>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrepFile {
    pub path: String,
    pub url: String,
    pub sha256: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunSpec {
    pub exe: String,
    pub args: String,
    pub working_dir: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FlagSpec {
    pub key: String,
    pub label: String,
    pub desc: String,
    pub kind: String,
    pub default: Value,
    pub value: Value,
    pub off_value: Value,
    pub section: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileSpec {
    pub path: String,
    pub text: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn from_json<T: serde::de::DeserializeOwned>(
    raw: &str,
    context: &str,
) -> Result<T, CoreError> {
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|err| CoreError::Json {
        context: context.to_owned(),
        message: err.to_string(),
    })
}

pub fn parse_recipe(raw: &str) -> Result<Recipe, CoreError> {
    from_json(raw, "recipe")
}

/// Loads every `.json` file in `dir`, sorted by path, rejecting duplicate non-empty ids.
pub fn load_recipe_files(dir: &Path) -> Result<Vec<Recipe>, CoreError> {
    let entries = fs::read_dir(dir).map_err(|err| {
        CoreError::Invalid(format!("recipes folder {}: {err}", dir.display()))
    })?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();

    let mut recipes = Vec::with_capacity(files.len());
    let mut seen = HashSet::new();
    for path in files {
        let raw = fs::read_to_string(&path)
            .map_err(|err| CoreError::Invalid(format!("{}: {err}", path.display())))?;
        let recipe = parse_recipe(&raw).map_err(|err| CoreError::Json {
            context: path.display().to_string(),
            message: err.to_string(),
        })?;
        if !recipe.id.is_empty() && !seen.insert(recipe.id.clone()) {
            return Err(CoreError::Invalid(format!(
                "{}: duplicate recipe id '{}'",
                path.display(),
                recipe.id
            )));
        }
        recipes.push(recipe);
    }
    Ok(recipes)
}
