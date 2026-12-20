use crate::CoreError;
use crate::recipe::Recipe;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A runner entry from `runners.json`, including its embedded recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Runner {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub branch: String,
    pub approach: String,
    pub gpu: Vec<String>,
    pub fps: f64,
    pub render: f64,
    pub story: f64,
    pub stability: f64,
    pub percent: f64,
    pub verified: bool,
    pub notes: String,
    pub recipe: Recipe,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            repo: String::new(),
            branch: "main".to_owned(),
            approach: "Custom runner".to_owned(),
            gpu: Vec::new(),
            fps: 0.0,
            render: 0.0,
            story: 0.0,
            stability: 0.0,
            percent: 0.0,
            verified: false,
            notes: String::new(),
            recipe: Recipe::default(),
            extra: Map::new(),
        }
    }
}

pub fn parse_runners(raw: &str) -> Result<Vec<Runner>, CoreError> {
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|err| CoreError::Json {
        context: "runners".to_owned(),
        message: err.to_string(),
    })
}
