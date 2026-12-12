//! The New recipe form: a few fields that write a whole recipe file.

use serde::{Deserialize, Serialize};

use crate::{Category, Protocol, Publish, Recipe};

/// What the form asks: name, summary, category, packages, one command, an
/// optional port and an optional data directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeForm {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: Category,
    #[serde(default)]
    pub packages: Vec<String>,
    /// Kept running as the service `main`; empty for none.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub protocol: Protocol,
    #[serde(default)]
    pub publish: Publish,
    /// A data directory the command runs in.
    #[serde(default)]
    pub data: Option<String>,
}

/// A YAML string: a JSON string is a valid YAML double-quoted scalar.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string always serializes")
}

/// A plain YAML scalar when `text` cannot read as anything but a string,
/// else quoted.
fn scalar(text: &str) -> String {
    let plain = !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.+-/".contains(&byte))
        && text.bytes().next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && !matches!(text, "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n" | "True" | "False" | "Null" | "TRUE" | "FALSE" | "NULL");
    if plain { text.to_owned() } else { quoted(text) }
}

impl Recipe {
    /// The recipe file the form writes. Check it with [`Recipe::from_yaml`]
    /// before saving; a form with bad values writes a file that says why.
    pub fn from_form(form: &RecipeForm) -> String {
        let mut out = String::new();
        let mut line = |text: &str| {
            out.push_str(text);
            out.push('\n');
        };
        line("# Made with the New recipe form. Change anything here, then Test it.");
        line("# Nothing runs until you approve its launch.");
        line("zydra-recipe: 2");
        line(&format!("id: {}", scalar(&form.id)));
        line(&format!("name: {}", quoted(&form.name)));
        line(&format!("summary: {}", quoted(&form.summary)));
        line("version: \"1\"");
        line(&format!("category: {}", form.category.as_str()));
        line("needs:");
        line("  plan: any");
        if !form.packages.is_empty() {
            line(&format!("packages: [{}]", form.packages.iter().map(|package| scalar(package)).collect::<Vec<_>>().join(", ")));
        }
        if let Some(data) = &form.data {
            line(&format!("data: [{}]", scalar(data)));
        }
        let tcp = form.protocol == Protocol::Tcp;
        if let Some(port) = form.port {
            line("ports:");
            line("  - name: main");
            line(&format!("    port: {port}"));
            if !tcp {
                line("    protocol: udp");
            }
            if !form.publish.is_none() {
                line(&format!("    publish: {}", form.publish.as_str()));
            }
        }
        let command = form.command.trim();
        if !command.is_empty() {
            line("services:");
            line("  - name: main");
            line(&format!("    run: {}", quoted(command)));
            line("    awake: false");
            if let Some(data) = &form.data {
                line(&format!("    dir: {}", scalar(&format!("data/{data}"))));
            }
            match form.port {
                Some(_) if tcp => {
                    line("    health:");
                    line("      tcp: main");
                    line("      timeout: 1m");
                }
                Some(_) => {
                    line("    health:");
                    line(&format!("      run: {}", quoted("ss -Hlun \"sport = :$PORT_MAIN\" | grep -q .")));
                    line("      timeout: 1m");
                }
                None => {
                    line("    health:");
                    line("      # Change this to a command that works only once yours does.");
                    line("      run: \"true\"");
                    line("      timeout: 30s");
                }
            }
        }
        if form.port.is_some() && tcp && form.publish != Publish::Game {
            line("open:");
            line("  - website: http://127.0.0.1:${PORT_MAIN}/");
        }
        out
    }
}
