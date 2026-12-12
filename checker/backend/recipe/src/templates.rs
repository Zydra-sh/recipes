//! The recipe templates `zydra recipe new --template` starts from:
//! backend/recipe/templates/<name>/zydra-recipe.yaml and icon.svg. They
//! live in this crate, not under recipes/, because the backend's Nix source
//! is backend/ alone. frontend/scripts/recipes-catalog.mjs checks them too.

/// One template. Its file's id is its name; [`Template::text_for`] gives
/// the file with the id the user picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: &'static str,
    pub title: &'static str,
    pub yaml: &'static str,
    pub icon: &'static str,
}

macro_rules! template {
    ($name:literal, $title:literal) => {
        Template {
            name: $name,
            title: $title,
            yaml: include_str!(concat!("../templates/", $name, "/zydra-recipe.yaml")),
            icon: include_str!(concat!("../templates/", $name, "/icon.svg")),
        }
    };
}

static TEMPLATES: [Template; 5] = [
    template!("web", "Web page"),
    template!("game", "Game server"),
    template!("bot", "Chat bot"),
    template!("gpu", "GPU app"),
    template!("blank", "Blank"),
];

/// Every template, in the order the New dialog lists them.
pub fn templates() -> &'static [Template] {
    &TEMPLATES
}

impl Template {
    pub fn get(name: &str) -> Option<&'static Template> {
        TEMPLATES.iter().find(|template| template.name == name)
    }

    /// The template's file with `id: <id>` in place of its own id line.
    pub fn text_for(&self, id: &str) -> String {
        let own = format!("id: {}", self.name);
        let mut out = String::with_capacity(self.yaml.len() + id.len());
        for line in self.yaml.split_inclusive('\n') {
            if line.trim_end_matches('\n') == own {
                out.push_str("id: ");
                out.push_str(id);
                out.push('\n');
            } else {
                out.push_str(line);
            }
        }
        out
    }
}
