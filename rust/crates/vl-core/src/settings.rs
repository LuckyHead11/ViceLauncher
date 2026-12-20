use crate::CoreError;
use serde_json::{Map, Value};

/// A settings document that keeps every key it read, including ones this build does not know.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    map: Map<String, Value>,
}

impl Settings {
    /// Parses a settings object. Unknown keys, nested objects and nulls are retained.
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let value: Value =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|err| {
                CoreError::Json {
                    context: "settings".to_owned(),
                    message: err.to_string(),
                }
            })?;
        let Value::Object(map) = value else {
            return Err(CoreError::Json {
                context: "settings".to_owned(),
                message: "expected a JSON object".to_owned(),
            });
        };
        Ok(Self { map })
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(&Value::Object(self.map.clone()))
            .unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn raw(&self, key: &str) -> Option<&Value> {
        self.map.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.map.insert(key.to_owned(), value);
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        self.map.get(key).and_then(Value::as_str)
    }

    pub fn boolean(&self, key: &str, default: bool) -> bool {
        self.map
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn integer(&self, key: &str, default: i64) -> i64 {
        self.map.get(key).and_then(Value::as_i64).unwrap_or(default)
    }

    pub fn float(&self, key: &str, default: f64) -> f64 {
        self.map.get(key).and_then(Value::as_f64).unwrap_or(default)
    }

    fn non_blank(&self, key: &str) -> Option<&str> {
        self.string(key).filter(|text| !text.trim().is_empty())
    }

    pub fn game_folder(&self) -> Option<&str> {
        self.non_blank("gameFolder")
    }

    pub fn workspace_root(&self) -> Option<&str> {
        self.non_blank("workspaceRoot")
    }

    pub fn theme(&self) -> &str {
        self.string("theme").unwrap_or("dark")
    }

    pub fn set_theme(&mut self, pref: &str) {
        self.set(
            "theme",
            Value::String(crate::theme::normalize_theme(pref).to_owned()),
        );
    }

    pub fn reduce_motion(&self) -> bool {
        self.boolean("reduceMotion", false)
    }

    pub fn christmas_decorations(&self) -> bool {
        self.boolean("christmasDecorations", true)
    }

    fn blank_string(&self, key: &str) -> Option<&str> {
        self.string(key)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    pub fn selected_port(&self) -> Option<&str> {
        self.blank_string("selectedPort")
    }

    pub fn favorite_port(&self) -> Option<&str> {
        self.blank_string("favoritePort")
    }

    pub fn recent_ports(&self) -> Vec<&str> {
        self.raw("recentPorts")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn last_tab(&self) -> Option<&str> {
        self.blank_string("lastTab")
    }
}
