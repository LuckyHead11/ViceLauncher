use crate::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

/// One port's installer/launch recipe. Unknown fields are retained in `extra`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// A settings.ini the launcher and the port's own menu both write (recipe `settingsIni`).
    pub settings_ini: String,
    pub settings_ini_linux: String,
    pub notes: String,
    #[serde(skip_serializing_if = "is_false")]
    pub linux_badge: bool,
    #[serde(skip_serializing_if = "is_zero_i64")]
    pub linux_fit: i64,
    pub display: String,
    pub homepage: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            id: String::new(),
            repo: String::new(),
            branch: "main".to_owned(),
            source: SourceSpec::default(),
            prep: PrepSpec::default(),
            run: RunSpec::default(),
            flags: Vec::new(),
            files: Vec::new(),
            writable: Vec::new(),
            saves: String::new(),
            saves_linux: String::new(),
            settings_ini: String::new(),
            settings_ini_linux: String::new(),
            notes: String::new(),
            linux_badge: false,
            linux_fit: 0,
            display: String::new(),
            homepage: String::new(),
            extra: Map::new(),
        }
    }
}

impl Recipe {
    /// Uses the recipe's Linux package, launch command and save path when it declares them.
    pub fn apply_linux_variant(&mut self) {
        if let Some(value) = self.extra.get("sourceLinux").cloned()
            && let Ok(source) = serde_json::from_value::<SourceSpec>(value)
        {
            self.source = source;
        }
        if let Some(value) = self.extra.get("runLinux").cloned()
            && let Ok(run) = serde_json::from_value::<RunSpec>(value)
        {
            self.run = run;
        }
        if !self.saves_linux.trim().is_empty() {
            self.saves = self.saves_linux.trim().to_owned();
        }
        if !self.settings_ini_linux.trim().is_empty() {
            self.settings_ini = self.settings_ini_linux.trim().to_owned();
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

impl Default for SourceSpec {
    fn default() -> Self {
        Self {
            kind: "git".to_owned(),
            asset: "*".to_owned(),
            dest: "app".to_owned(),
            url: String::new(),
            sha256: String::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

impl Default for PrepSpec {
    fn default() -> Self {
        Self {
            kind: "none".to_owned(),
            args: String::new(),
            dxc: false,
            files: Vec::new(),
            extra: Map::new(),
        }
    }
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

impl Default for FlagSpec {
    fn default() -> Self {
        Self {
            key: String::new(),
            label: String::new(),
            desc: String::new(),
            kind: "Switch".to_owned(),
            default: Value::Null,
            value: Value::Null,
            off_value: Value::Null,
            section: "Options".to_owned(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileSpec {
    pub path: String,
    pub text: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn from_json<T: serde::de::DeserializeOwned>(raw: &str, context: &str) -> Result<T, CoreError> {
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
    let entries = fs::read_dir(dir)
        .map_err(|err| CoreError::Invalid(format!("recipes folder {}: {err}", dir.display())))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_variant_swaps_package_command_and_saves() {
        let raw = r##"{
            "id": "cnf",
            "repo": "larpcity/larp",
            "source": {"type": "release", "asset": "larp-*-windows-FULL.zip", "dest": "app"},
            "sourceLinux": {"type": "release", "tag": "*", "asset": "larp-*-linux-FULL.zip", "dest": "app"},
            "run": {"exe": "app\\run.cmd", "args": "", "workingDir": "app"},
            "runLinux": {"exe": "app/linux/run.sh", "args": "--setup \"{gameExe}\"", "workingDir": "app"},
            "saves": "app/data/saves",
            "savesLinux": "~/.local/share/larp/saves",
            "linuxBadge": true,
            "linuxFit": 97
        }"##;
        let mut recipe = parse_recipe(raw).expect("recipe parses");
        recipe.apply_linux_variant();
        assert_eq!(recipe.source.asset, "larp-*-linux-FULL.zip");
        assert_eq!(
            recipe.source.extra.get("tag").and_then(Value::as_str),
            Some("*")
        );
        assert_eq!(recipe.run.exe, "app/linux/run.sh");
        assert_eq!(recipe.run.working_dir, "app");
        assert_eq!(recipe.saves, "~/.local/share/larp/saves");
    }
}
