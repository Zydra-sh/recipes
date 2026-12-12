//! A recipe's inputs: the settings the user fills in
//! (`~/.config/zydra/recipes/<key>/inputs.json`), and the `${NAME}`
//! substitution files and websites use.

use std::collections::BTreeMap;

use crate::secrets::{control_problem, secret_problem};
use crate::{Input, InputKind, InputValue, Recipe};

/// Input values by input id, as text. Sorted, so the launch digest is the
/// same for the same values.
pub type Inputs = BTreeMap<String, String>;

/// The longest text a text input takes.
const MAX_TEXT: usize = 200;

impl Recipe {
    /// Every input's value: the given one, else its default, checked
    /// against its kind and written the one way it is stored (numbers
    /// without leading zeros, toggles as `true` or `false`). Refuses a value
    /// for an input the recipe does not have.
    pub fn resolve_inputs(&self, given: &Inputs) -> Result<Inputs, String> {
        if let Some(key) = given.keys().find(|key| !self.inputs.iter().any(|input| &input.id == *key)) {
            return Err(format!("{key} is not a setting of this recipe"));
        }
        let mut resolved = Inputs::new();
        for input in &self.inputs {
            let value = given.get(&input.id).cloned().unwrap_or_else(|| input.default_text());
            let value = input.check(&value).map_err(|problem| format!("{} {problem}", input.label))?;
            resolved.insert(input.id.clone(), value);
        }
        Ok(resolved)
    }

    /// The environment the inputs give setup, files, health and services:
    /// each input with an `env`, from resolved `inputs`.
    pub fn input_env(&self, inputs: &Inputs) -> BTreeMap<String, String> {
        self.inputs
            .iter()
            .filter_map(|input| Some((input.env.clone()?, inputs.get(&input.id).cloned().unwrap_or_else(|| input.default_text()))))
            .collect()
    }
}

impl Input {
    /// The default as text: the file's, else empty text, the lowest number
    /// allowed (0 when it may be 0), the first choice, or false.
    pub fn default_text(&self) -> String {
        match (&self.default, self.kind) {
            (Some(InputValue::Text(text)), _) => text.clone(),
            (Some(InputValue::Number(number)), _) => number.to_string(),
            (Some(InputValue::Toggle(on)), _) => on.to_string(),
            (None, InputKind::Text) => String::new(),
            (None, InputKind::Number) => 0.clamp(self.min.unwrap_or(i64::MIN), self.max.unwrap_or(i64::MAX).max(self.min.unwrap_or(i64::MIN))).to_string(),
            (None, InputKind::Choice) => self.choices.first().cloned().unwrap_or_default(),
            (None, InputKind::Toggle) => "false".to_owned(),
        }
    }

    /// `value` checked against the kind, written the way it is stored.
    pub fn check(&self, value: &str) -> Result<String, String> {
        match self.kind {
            InputKind::Text => {
                if value.chars().count() > MAX_TEXT || value.contains(['\n', '\r']) {
                    return Err(format!("must be one line of at most {MAX_TEXT} characters"));
                }
                if let Some(problem) = control_problem(value, &[]) {
                    return Err(problem);
                }
                if let Some(problem) = secret_problem(value, true) {
                    return Err(format!("{problem}; settings are not secrets, a recipe asks for those as credentials"));
                }
                Ok(value.to_owned())
            }
            InputKind::Number => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                let number = (!digits.is_empty() && digits.len() <= 10 && digits.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| value.parse::<i64>().ok())
                    .flatten()
                    .ok_or_else(|| "must be a whole number".to_owned())?;
                let min = self.min.unwrap_or(-1_000_000_000);
                let max = self.max.unwrap_or(1_000_000_000);
                if !(min..=max).contains(&number) {
                    return Err(format!("must be {min} to {max}"));
                }
                Ok(number.to_string())
            }
            InputKind::Choice => {
                if self.choices.iter().any(|choice| choice == value) {
                    Ok(value.to_owned())
                } else {
                    Err(format!("must be one of {}", self.choices.join(", ")))
                }
            }
            InputKind::Toggle => match value {
                "true" | "on" | "yes" => Ok("true".to_owned()),
                "false" | "off" | "no" => Ok("false".to_owned()),
                _ => Err("must be on or off".to_owned()),
            },
        }
    }
}

enum Piece<'a> {
    Text(&'a str),
    Name(&'a str),
}

/// `text` cut at each `${NAME}`. `$${` is a plain `${`.
fn pieces(text: &str) -> Result<Vec<Piece<'_>>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        let after = &rest[at..];
        if after.starts_with("$${") {
            out.push(Piece::Text(&rest[..at]));
            out.push(Piece::Text("${"));
            rest = &rest[at + 3..];
        } else if let Some(inner) = after.strip_prefix("${") {
            let end = inner.find('}').ok_or_else(|| "has a ${ without its }".to_owned())?;
            out.push(Piece::Text(&rest[..at]));
            out.push(Piece::Name(&inner[..end]));
            rest = &inner[end + 1..];
        } else {
            out.push(Piece::Text(&rest[..=at]));
            rest = &rest[at + 1..];
        }
    }
    out.push(Piece::Text(rest));
    Ok(out)
}

/// The names `text` refers to with `${NAME}`, each an environment variable
/// name.
pub(crate) fn variables(text: &str) -> Result<Vec<&str>, String> {
    let mut names = Vec::new();
    for piece in pieces(text)? {
        if let Piece::Name(name) = piece {
            if !crate::validate::ENV.is_match(name) {
                return Err(format!("has ${{{name}}}, which is not an environment variable name"));
            }
            names.push(name);
        }
    }
    Ok(names)
}

/// `text` with each `${NAME}` replaced by `env`'s value and each `$${` by
/// `${`. A name `env` lacks stays as written; [`Recipe::validate`] refuses
/// files and websites that name anything but inputs, ports and `ZYDRA_*`.
pub fn substitute(text: &str, env: &BTreeMap<String, String>) -> String {
    let Ok(pieces) = pieces(text) else { return text.to_owned() };
    let mut out = String::with_capacity(text.len());
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Name(name) => match env.get(name) {
                Some(value) => out.push_str(value),
                None => {
                    out.push_str("${");
                    out.push_str(name);
                    out.push('}');
                }
            },
        }
    }
    out
}
