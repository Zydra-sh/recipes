//! Which recipe: one string, also a CLI argument.

use std::sync::LazyLock;

use regex::Regex;

use crate::validate::ID;

/// A published recipe's slug in the registry.
static SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,78}[a-z0-9])?$").expect("a valid slug pattern"));

/// `paper-mc`: the desktop's catalog. `mine/paper-mc`: the user's store
/// (`~/.local/share/zydra/recipes/<id>/`). `community/<slug>`: a recipe
/// published in the registry, installed into the store before it runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecipeRef {
    Catalog(String),
    Mine(String),
    Community(String),
}

impl RecipeRef {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (reference, name) = match text.split_once('/') {
            None => (Self::Catalog(text.to_owned()), text),
            Some(("mine", id)) => (Self::Mine(id.to_owned()), id),
            Some(("community", slug)) => {
                return if SLUG.is_match(slug) {
                    Ok(Self::Community(slug.to_owned()))
                } else {
                    Err(format!("{slug} is not a community recipe name"))
                };
            }
            Some(_) => return Err(format!("{text} is not a recipe: write ID, mine/ID or community/NAME")),
        };
        if ID.is_match(name) { Ok(reference) } else { Err(format!("{name} is not a recipe id: 2 to 40 of a-z, 0-9 and -")) }
    }

    /// The id or slug, without its source.
    pub fn name(&self) -> &str {
        match self {
            Self::Catalog(name) | Self::Mine(name) | Self::Community(name) => name,
        }
    }

    /// What state, data and ports are kept under: `<id>` for the catalog,
    /// `mine-<id>` for the user's own. A community recipe has none until it
    /// is installed.
    pub fn key(&self) -> Option<String> {
        match self {
            Self::Catalog(id) => Some(id.clone()),
            Self::Mine(id) => Some(format!("mine-{id}")),
            Self::Community(_) => None,
        }
    }
}

impl std::fmt::Display for RecipeRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Catalog(id) => f.write_str(id),
            Self::Mine(id) => write!(f, "mine/{id}"),
            Self::Community(slug) => write!(f, "community/{slug}"),
        }
    }
}

impl std::str::FromStr for RecipeRef {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Self::parse(text)
    }
}
