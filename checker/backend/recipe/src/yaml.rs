//! A user's recipe file, read from its YAML text.

use crate::{Invalid, Recipe};

/// The longest recipe file, in bytes.
pub const MAX_RECIPE_TEXT: usize = 64 * 1024;

impl Recipe {
    /// Reads and checks a recipe file (`zydra-recipe.yaml`). `source` is the
    /// text itself; the file may not set `source`, `icon`, `facts` or
    /// `maintainer`, and `facts` is what its fields say, as the catalog has
    /// it. Tool names are checked for form only: the desktop checks them
    /// against what it ships.
    pub fn from_yaml(text: &str) -> Result<Self, Invalid> {
        let refuse = |problem: String| Invalid(vec![problem]);
        if text.len() > MAX_RECIPE_TEXT {
            return Err(refuse(format!("the file must be at most {MAX_RECIPE_TEXT} bytes")));
        }
        // The YAML value refuses a key written twice; the JSON value reads
        // enums written as maps (`- terminal: ...`) as the catalog does.
        let value: serde_norway::Value = serde_norway::from_str(text).map_err(|error| refuse(format!("YAML: {error}")))?;
        if !value.is_mapping() {
            return Err(refuse("the file must be a mapping of fields, like zydra-recipe: 2".to_owned()));
        }
        let serde_json::Value::Object(mut map) = serde_json::to_value(&value).map_err(|error| refuse(format!("YAML: {error}")))? else {
            return Err(refuse("the file must be a mapping of fields, like zydra-recipe: 2".to_owned()));
        };
        for field in ["source", "icon", "facts", "maintainer"] {
            if map.contains_key(field) {
                return Err(refuse(format!("/{field} is not a field a recipe file sets")));
            }
        }
        map.insert("source".to_owned(), text.into());
        let mut recipe: Recipe = serde_json::from_value(serde_json::Value::Object(map)).map_err(|error| refuse(format!("{error}")))?;
        recipe.facts = Some(recipe.derived_facts());
        recipe.validate(None)?;
        Ok(recipe)
    }
}
