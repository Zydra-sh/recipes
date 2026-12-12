//! Zydra launch recipes: the catalog's and the user's.
//!
//! Catalog recipes come from `recipes/<id>/zydra-recipe.yaml`, checked
//! against `recipes/schema/zydra-recipe-1.schema.json` or `-2` by
//! `frontend/scripts/recipes-catalog.mjs`, which writes one `recipes.json`
//! (`nix/zydra-recipes.nix`). Rust reads that JSON: these types mirror the
//! schemas field for field and refuse unknown fields, and
//! [`Recipe::validate`] repeats every check the build step makes, so a
//! catalog that did not come from the build is refused the same way.
//!
//! User recipes (`~/.local/share/zydra/recipes/<id>/zydra-recipe.yaml`) are
//! read from their YAML text by [`Recipe::from_yaml`], with the same checks.
//! A version 1 file loads unchanged: every field version 2 added has a
//! default and is left out of the JSON when at it, so a version 1 catalog
//! round-trips byte for byte.
//!
//! Where the catalog is: the guest image links it at `/etc/zydra/recipes.json`;
//! the front door's wrapper sets `ZYDRA_RECIPES` to the same store file
//! (flake.nix `mkZydraCrosvm`). [`Catalog::load_default`] reads either.

mod approval;
mod form;
mod inputs;
mod listing;
mod reference;
pub mod search;
mod secrets;
mod templates;
mod validate;
mod yaml;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use approval::{Approval, ApprovalSection, BriefRow, IN_DESKTOP_WARNING, Origin, brief, launch_digest, model_line, sha256_hex};
pub use form::RecipeForm;
pub use inputs::{Inputs, substitute};
pub use listing::{Audience, Facts, Feature, Permission, PlanFact};
pub use reference::RecipeRef;
pub use secrets::{control_problem, icon_problem, is_invisible, secret_problem};
pub use templates::{Template, templates};
pub use validate::Invalid;
pub use yaml::MAX_RECIPE_TEXT;

/// The environment variable naming the catalog file.
pub const PATH_ENV: &str = "ZYDRA_RECIPES";
/// Where the guest image keeps the catalog.
pub const GUEST_PATH: &str = "/etc/zydra/recipes.json";
/// The catalog file's version.
pub const CATALOG_VERSION: u32 = 1;
/// The newest recipe format (`zydra-recipe: 2`). Version 1 files stay valid.
pub const LATEST_FORMAT: u32 = 2;
/// The free ports a recipe's named port moves to when its own is taken.
pub const PORT_POOL: std::ops::RangeInclusive<u16> = 20000..=29999;

/// `recipes.json`: every catalog recipe, sorted by id, and `ranked`, every
/// id in the order #all lists them (recipes/SCHEMA.md; the build step's
/// `rank`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    pub recipes: Vec<Recipe>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranked: Vec<String>,
}

/// One recipe: the YAML file's fields, plus the inlined icon and the file's
/// own text, which the launch screen and the recipe page show.
///
/// The field order is the catalog's JSON order, which
/// `recipes-catalog.mjs` `normalize` writes too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(rename = "zydra-recipe")]
    pub format: u32,
    pub id: String,
    pub name: String,
    pub summary: String,
    /// The recipe's own version (2), like `1` or `1.2.3`. YAML may write a
    /// whole number without quotes.
    #[serde(default, deserialize_with = "version::deserialize", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub category: Category,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The listing (recipes/SCHEMA.md), in both formats: what it is, in one
    /// line of inline Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Short inline Markdown lines the fields cannot say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The project's help pages, https.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<String>,
    /// The Zydra features it shows off, each backed by its fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<Feature>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<Audience>,
    /// The ranking's weight, 0 to 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popularity: Option<u8>,
    pub needs: Needs,
    /// Tools the desktop ships. Version 1 needs at least one.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Nixpkgs attribute paths from the desktop's pinned nixpkgs (2), or
    /// unfree packages with their licence line ([`Package`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<Package>,
    /// Hash-checked https downloads (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downloads: Vec<Download>,
    #[serde(default)]
    pub credentials: Vec<Credential>,
    /// The model sign-ins an agent can run on (2): the launch screen offers
    /// each with a check where it is already there, and needs one of them.
    #[serde(rename = "model-signin", default, skip_serializing_if = "Vec::is_empty")]
    pub model_signin: Vec<ModelSignIn>,
    /// The catalog agents this recipe is a companion of (2): their ids, as
    /// the Hermes Agent tooltip's "Hermes and:" list reads them
    /// (recipes/SCHEMA.md). Each must name another catalog recipe.
    #[serde(rename = "companion-of", default, skip_serializing_if = "Vec::is_empty")]
    pub companion_of: Vec<String>,
    /// Settings the user fills in, never secrets (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<Input>,
    #[serde(default)]
    pub setup: Vec<String>,
    /// A sign-in the launch makes for the app ([`Login`]), so its first
    /// page is a login, never a setup wizard or a first-admin form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Login>,
    /// Directories kept across upgrade and remove (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<String>,
    /// Config files written under `ZYDRA_DATA` before the services start (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<File>,
    /// Named ports (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub services: Vec<Service>,
    /// Commands run when an installed recipe's version changes (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upgrade: Vec<String>,
    /// Commands `remove` runs before its files go (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleanup: Vec<String>,
    #[serde(default)]
    pub open: Vec<Open>,
    /// What to do first, once it runs: up to 4 plain lines the launch's
    /// result card shows under its ports (who makes the account, where a
    /// key goes), in both formats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ready: Vec<String>,
    /// Required in version 1; in version 2 only when a service has no
    /// health check of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<Health>,
    /// Lines of its setup output or its services' logs that say how far a
    /// long step got (2), shown as a bar in the Launch panel while it runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub progress: Vec<ProgressLine>,
    /// What its fields say ([`Recipe::derived_facts`]), as the build step writes it
    /// into the catalog; never in a recipe file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// `recipes/<id>/icon.svg`, checked to load and run nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A community recipe's maintainer, `@` and a GitHub login, as the build
    /// step writes it from the recipe's README in the recipes repository
    /// (recipes/SCHEMA.md "Categories and maintainers"). `None` for a recipe
    /// Zydra maintains; never in a recipe file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintainer: Option<String>,
    /// The recipe file's text, comments included.
    pub source: String,
}

impl Recipe {
    /// The recipe's version, `1` when it names none.
    pub fn version(&self) -> &str {
        self.version.as_deref().unwrap_or("1")
    }
}

/// One line a recipe's output prints as a long step goes on (2): `label`
/// names what is counted ("mods", "world"), `match` is the line with
/// `{done}` and `{total}`, or `{percent}`, where its numbers stand (no
/// regular expression: the text between placeholders must appear as is).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressLine {
    pub label: String,
    #[serde(rename = "match")]
    pub pattern: String,
}

/// The app's own sign-in, made by the launch that runs setup (owner,
/// 2026-12-08: an app should open "proper instant", not on its setup
/// page). The runner generates a password, keeps it with `user` in
/// `~/.config/zydra/recipes/<id>/credentials` (0600), gives both to setup
/// and `create` as `ZYDRA_LOGIN_USER` and `ZYDRA_LOGIN_PASSWORD`, and the
/// result card shows the password once with a copy button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    /// The name the app signs in with: 1 to 64 of `A-Za-z0-9._@-`.
    pub user: String,
    /// Commands run once the services passed their health check and before
    /// the windows open, on the launch that made the login: for an app that
    /// makes its first account only through its running API.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub create: Vec<String>,
}

impl ProgressLine {
    /// The numbers `line` holds where `match` has its placeholders, as
    /// (done, total): `{percent}` gives (percent, 100). None when the line
    /// is not this one or a number is missing, or done is past total.
    pub fn read(&self, line: &str) -> Option<(u64, u64)> {
        let mut done = None;
        let mut total = None;
        let mut rest = self.pattern.as_str();
        // Literal text and placeholders in turn; the first literal may
        // stand anywhere in the line, the others must follow at once.
        let mut at = 0;
        let mut first = true;
        while !rest.is_empty() {
            let (literal, after) = match rest.find('{') {
                Some(open) => rest.split_at(open),
                None => (rest, ""),
            };
            if !literal.is_empty() {
                let found = if first { line[at..].find(literal)? } else if line[at..].starts_with(literal) { 0 } else { return None };
                at += found + literal.len();
            }
            first = false;
            if after.is_empty() {
                break;
            }
            let close = after.find('}')?;
            let name = &after[1..close];
            rest = &after[close + 1..];
            let digits = line[at..].bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 12 {
                return None;
            }
            let number: u64 = line[at..at + digits].parse().ok()?;
            at += digits;
            match name {
                "done" => done = Some(number),
                "total" => total = Some(number),
                "percent" => (done, total) = (Some(number), Some(100)),
                _ => return None,
            }
        }
        let (done, total) = (done?, total?);
        (total > 0 && done <= total).then_some((done, total))
    }
}

/// A Nixpkgs package (2): its attribute path, or `{attr, unfree: true,
/// licence}` for one that is not free software. Only an unfree entry is
/// built with `NIXPKGS_ALLOW_UNFREE`, for that attribute alone, and its
/// licence line shows in the approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Package {
    Free(String),
    Unfree(UnfreePackage),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnfreePackage {
    pub attr: String,
    /// Must be true: the recipe says it knows the package is unfree.
    pub unfree: bool,
    /// Its licence in one short line, like `Mojang EULA, fetched from Mojang`.
    pub licence: String,
}

impl Package {
    /// The attribute path, like `jdk21_headless`.
    pub fn attr(&self) -> &str {
        match self {
            Self::Free(attr) => attr,
            Self::Unfree(package) => &package.attr,
        }
    }

    /// The licence line of an unfree package; None for a free one.
    pub fn licence(&self) -> Option<&str> {
        match self {
            Self::Free(_) => None,
            Self::Unfree(package) => Some(&package.licence),
        }
    }
}

impl From<&str> for Package {
    fn from(attr: &str) -> Self {
        Self::Free(attr.to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Agents,
    ChatBots,
    Coding,
    Automation,
    SelfHosted,
    // Version 2 only.
    Games,
    Media,
    Network,
    Ai,
    Creative,
}

impl Category {
    pub const ALL: [Self; 10] = [
        Self::Agents,
        Self::ChatBots,
        Self::Coding,
        Self::Automation,
        Self::SelfHosted,
        Self::Games,
        Self::Media,
        Self::Network,
        Self::Ai,
        Self::Creative,
    ];

    /// The name the file writes, like `self-hosted`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::ChatBots => "chat-bots",
            Self::Coding => "coding",
            Self::Automation => "automation",
            Self::SelfHosted => "self-hosted",
            Self::Games => "games",
            Self::Media => "media",
            Self::Network => "network",
            Self::Ai => "ai",
            Self::Creative => "creative",
        }
    }

    /// Whether version 1 already had it.
    pub fn in_format_1(self) -> bool {
        matches!(self, Self::Agents | Self::ChatBots | Self::Coding | Self::Automation | Self::SelfHosted)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Needs {
    pub plan: Plan,
    /// Default none; `plan: gpu` means required (2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<Gpu>,
    /// Advisory, shown on the approval (2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
    /// Advisory, shown on the approval (2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_mb: Option<u32>,
}

impl Needs {
    /// What the recipe needs of a GPU, `plan: gpu` included.
    pub fn gpu(&self) -> Gpu {
        match (self.plan, self.gpu) {
            (Plan::Gpu, _) => Gpu::Required,
            (Plan::Any, gpu) => gpu.unwrap_or(Gpu::None),
        }
    }

    /// Only the plan with a GPU can launch it.
    pub fn gpu_plan(&self) -> bool {
        self.gpu() == Gpu::Required
    }

    /// Whether a demo has room for it: at most [`DEMO_MEMORY_MB`] of
    /// memory and [`DEMO_DISK_MB`] of disk asked for, an unstated size
    /// counting as fitting. The host refuses a demo's launch of anything
    /// else, and the approval says so.
    pub fn fits_demo(&self) -> bool {
        self.memory_mb.is_none_or(|memory| memory <= DEMO_MEMORY_MB) && self.disk_mb.is_none_or(|disk| disk <= DEMO_DISK_MB)
    }
}

/// The most memory a recipe may ask for in a demo: a demo desktop has 1728
/// MiB, and its own programs need the rest. minecraft-paper's `auto` heap
/// asks 1536 and fits.
pub const DEMO_MEMORY_MB: u32 = 1536;
/// The most disk a recipe may ask for in a demo: under the 4 GiB a demo
/// session may write before the keeper ends it, with room for the
/// desktop's own.
pub const DEMO_DISK_MB: u32 = 3072;

/// `gpu`: only the plan with a GPU can launch it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Plan {
    #[default]
    Any,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gpu {
    None,
    Optional,
    Required,
}

/// A file fetched by the runner into
/// `~/.local/share/zydra/recipe-files/<key>/<name>` and refused unless its
/// SHA-256 matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Download {
    pub name: String,
    /// https only.
    pub url: String,
    /// 64 lowercase hex.
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Unpack::is_none")]
    pub unpack: Unpack,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
}

/// `tar` or `zip`: unpacked into a directory of the download's name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unpack {
    #[default]
    None,
    Tar,
    Zip,
}

impl Unpack {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// A setting the user fills in. Never a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub id: String,
    pub label: String,
    pub kind: InputKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<InputValue>,
    /// `choice` only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// `number` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    /// The environment variable setup, files, health and services get it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// A short line shown under the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputKind {
    Text,
    /// A whole number.
    Number,
    Choice,
    Toggle,
}

/// An input's default as the file writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InputValue {
    Toggle(bool),
    Number(i64),
    Text(String),
}

/// A config file under `ZYDRA_DATA`. `${NAME}` takes an input's env, a
/// port's env or a `ZYDRA_*` variable ([`substitute`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    /// Relative to `ZYDRA_DATA`, without `..`.
    pub path: String,
    pub text: String,
    /// false: written only when missing, so the user's edits stay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replace: bool,
}

/// A named port. The runner gives it `port` when free, else the next free
/// port in [`PORT_POOL`], unless `fixed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub name: String,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Protocol::is_tcp")]
    pub protocol: Protocol,
    #[serde(default, skip_serializing_if = "Publish::is_none")]
    pub publish: Publish,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// Default `PORT_<NAME>` ([`Port::env_name`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
}

impl Port {
    /// The environment variable that carries the port the recipe got.
    pub fn env_name(&self) -> String {
        self.env.clone().unwrap_or_else(|| format!("PORT_{}", self.name.to_ascii_uppercase().replace('-', "_")))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    #[default]
    Tcp,
    Udp,
}

impl Protocol {
    pub fn is_tcp(&self) -> bool {
        *self == Self::Tcp
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

/// `web`: an HTTPS published port. `game`: a game port (TCP only today).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Publish {
    #[default]
    None,
    Web,
    Game,
}

impl Publish {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Web => "web",
            Self::Game => "game",
        }
    }
}

/// A credential the recipe asks for. Exactly one of the four shapes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Credential {
    Preset(PresetCredential),
    Header(HeaderCredential),
    Query(QueryCredential),
    InDesktop(InDesktopCredential),
}

impl Credential {
    pub fn help(&self) -> Option<&str> {
        match self {
            Self::Preset(credential) => credential.help.as_deref(),
            Self::Header(credential) => credential.help.as_deref(),
            Self::Query(credential) => credential.help.as_deref(),
            Self::InDesktop(credential) => credential.help.as_deref(),
        }
    }
}

/// One the credentials panel already offers, injected at the network edge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetCredential {
    pub preset: Preset,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Anthropic,
    Openai,
    Github,
    ClaudeSignin,
}

/// A way an agent reaches a model, which a recipe's `model-signin` lists
/// (2). The plans sign in inside the desktop, with the vendor's own tool:
/// Zydra never copies, keeps or carries those logins. The keys go into the
/// account's credentials and the proxy adds them at the network edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelSignIn {
    /// A Claude Pro or Max plan: Claude Code's own `claude auth login` in
    /// the desktop; the agent runs that logged-in `claude`.
    ClaudePlan,
    /// A ChatGPT plan: Codex's own `codex login` in the desktop.
    CodexPlan,
    /// An API key for Anthropic's API or another that speaks it.
    AnthropicCompatible,
    /// An API key for OpenAI's API or another that speaks it, at a base URL.
    OpenaiCompatible,
}

impl ModelSignIn {
    pub const ALL: [Self; 4] = [Self::ClaudePlan, Self::CodexPlan, Self::AnthropicCompatible, Self::OpenaiCompatible];

    /// The word in a recipe file and on the guest command line.
    pub fn word(self) -> &'static str {
        match self {
            Self::ClaudePlan => "claude-plan",
            Self::CodexPlan => "codex-plan",
            Self::AnthropicCompatible => "anthropic-compatible",
            Self::OpenaiCompatible => "openai-compatible",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// Its name on the launch screen.
    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudePlan => "Claude plan",
            Self::CodexPlan => "ChatGPT or Codex plan",
            Self::AnthropicCompatible => "Anthropic-compatible key",
            Self::OpenaiCompatible => "OpenAI-compatible key",
        }
    }

    /// A plan signs in inside the desktop; a key goes into the credentials.
    pub fn is_plan(self) -> bool {
        matches!(self, Self::ClaudePlan | Self::CodexPlan)
    }
}

/// One model key a launch hands a recipe with `model-signin`, in its
/// request (`models`) and in `~/.config/zydra/models.json`: the account's
/// credential as the desktop knows it. `key` is the credential's
/// placeholder, which the proxy swaps for the real key only on the way to
/// `host`; the key itself never enters the desktop. `base_url` is the
/// address typed when the key was added; `None` keeps the desktop's last
/// one for that host, else [`ModelKey::default_base_url`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelKey {
    pub kind: ModelSignIn,
    pub name: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    pub key: String,
}

impl ModelKey {
    /// Anthropic's SDKs add `/v1/messages`; OpenAI's take the `/v1` root.
    pub fn default_base_url(kind: ModelSignIn, host: &str) -> String {
        match kind {
            ModelSignIn::OpenaiCompatible => format!("https://{host}/v1"),
            _ => format!("https://{host}"),
        }
    }
}

/// Why `url` is not a model's base URL: https, a public host name (the
/// proxy carries keys only to those), no user, port, query or fragment.
/// Ok gives the host and the URL without a trailing slash.
pub fn model_base_url(url: &str) -> Result<(String, String), &'static str> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| "That is not a web address. Type it like https://api.example.com/v1")?;
    if parsed.scheme() != "https" {
        return Err("The address must start with https://");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.port().is_some() || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("The address takes no name, port, ? or #.");
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !zydra_creds::wire::valid_host(&host) {
        return Err("The address needs a public host name, like api.example.com");
    }
    let text = parsed.as_str().trim_end_matches('/').to_owned();
    if text.len() > 200 {
        return Err("The address is too long.");
    }
    Ok((host, text))
}

/// A custom credential the proxy puts in a request header to `hosts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderCredential {
    pub name: String,
    pub hosts: Vec<String>,
    pub slot: HeaderSlot,
    pub header: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeaderSlot {
    #[serde(rename = "header")]
    Header,
}

/// A custom credential the proxy puts in a query parameter to `hosts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryCredential {
    pub name: String,
    pub hosts: Vec<String>,
    pub slot: QuerySlot,
    pub param: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuerySlot {
    #[serde(rename = "query")]
    Query,
}

/// A secret the proxy cannot carry (a Telegram bot token travels in the URL
/// path). It lives in a private file inside the desktop and reaches the
/// services as `env`; the launch screen says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InDesktopCredential {
    pub name: String,
    pub secret: InDesktop,
    pub env: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InDesktop {
    #[serde(rename = "in-desktop")]
    InDesktop,
}

/// A user service that restarts on failure. `awake`: it holds an
/// `agent:<recipe key>` lease, so the desktop stays awake while it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub name: String,
    pub run: String,
    pub awake: bool,
    /// `data` or `data/<name>`: its working directory under `ZYDRA_DATA` (2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// It gets the render node; needs `needs.gpu` other than none (2).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gpu: bool,
    /// Services started before it (2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// Its own check, part of the launch's health (2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<ServiceHealth>,
    /// Its stdin comes from a console window the launch opens: the window
    /// shows its log and sends each typed line to it (2).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub console: bool,
}

/// One of `tcp` (a port name: it accepts connections), `http` (a port name
/// and a path: it answers 2xx or 3xx) or `run` (a command exiting 0), within
/// `timeout`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceHealth {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tcp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// `30s` or `2m`, at most `10m`.
    pub timeout: String,
}

impl ServiceHealth {
    /// The timeout, or `None` when it is not `<1-999>s` or `<1-999>m`.
    pub fn timeout(&self) -> Option<Duration> {
        parse_timeout(&self.timeout)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpCheck {
    pub port: String,
    /// Starts with `/`.
    pub path: String,
}

/// A window opened after launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Open {
    /// A terminal running this command. In version 2 its shell has the
    /// recipe's `ZYDRA_*`, port and input variables (never its secrets).
    Terminal(String),
    /// A browser window at this address. In version 2 it may name a port's
    /// env, like `http://127.0.0.1:${PORT_WEB}/` ([`substitute`]).
    Website(String),
    /// A desktop entry id, without `.desktop`: one of the recipe's packages'
    /// or unpacked downloads' (2), or else one the desktop's launcher lists.
    App(String),
}

/// A shell command whose exit status 0 within `timeout` means running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    pub run: String,
    /// `30s` or `2m`, at most `10m`.
    pub timeout: String,
}

impl Health {
    /// The timeout, or `None` when it is not `<1-999>s` or `<1-999>m`.
    pub fn timeout(&self) -> Option<Duration> {
        parse_timeout(&self.timeout)
    }
}

fn parse_timeout(timeout: &str) -> Option<Duration> {
    let (number, multiplier) = match (timeout.strip_suffix('s'), timeout.strip_suffix('m')) {
        (Some(number), _) => (number, 1),
        (_, Some(number)) => (number, 60),
        _ => return None,
    };
    let valid = (1..=3).contains(&number.len()) && !number.starts_with('0') && number.bytes().all(|byte| byte.is_ascii_digit());
    if !valid {
        return None;
    }
    Some(Duration::from_secs(number.parse::<u64>().ok()? * multiplier))
}

/// `version` as a string, or a whole number YAML wrote without quotes.
mod version {
    use serde::{Deserializer, de};

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Option<String>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a version like 1 or \"1.2\"")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(Some(value.to_owned()))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(Some(value.to_string()))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(Some(value.to_string()))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(E::custom("version must be in quotes when it has a dot, like \"1.2\""))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// Why a catalog could not be loaded.
#[derive(Debug)]
pub enum LoadError {
    Read(PathBuf, std::io::Error),
    Parse(serde_json::Error),
    Invalid(Invalid),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(path, error) => write!(f, "reading the recipe catalog {}: {error}", path.display()),
            Self::Parse(error) => write!(f, "the recipe catalog is not valid: {error}"),
            Self::Invalid(invalid) => write!(f, "the recipe catalog is not valid: {invalid}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl Catalog {
    /// Parses and checks a catalog: version 1, ids sorted and unique, every
    /// recipe valid. Tool names are checked for form only; the build step
    /// and the guest image check them against the shipped tools.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        let catalog: Self = serde_json::from_str(text).map_err(LoadError::Parse)?;
        catalog.validate(None).map_err(LoadError::Invalid)?;
        Ok(catalog)
    }

    pub fn load(path: &Path) -> Result<Self, LoadError> {
        let text = std::fs::read_to_string(path).map_err(|error| LoadError::Read(path.to_owned(), error))?;
        Self::from_json(&text)
    }

    /// The file `ZYDRA_RECIPES` names, else [`GUEST_PATH`].
    pub fn default_path() -> PathBuf {
        std::env::var_os(PATH_ENV).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(GUEST_PATH))
    }

    pub fn load_default() -> Result<Self, LoadError> {
        Self::load(&Self::default_path())
    }

    pub fn get(&self, id: &str) -> Option<&Recipe> {
        self.recipes.binary_search_by(|recipe| recipe.id.as_str().cmp(id)).ok().map(|index| &self.recipes[index])
    }

    /// Every recipe in the listing's order (`ranked`, recipes/SCHEMA.md);
    /// in id order when the catalog has no ranking (a test catalog).
    pub fn ranked_recipes(&self) -> Vec<&Recipe> {
        if self.ranked.is_empty() {
            return self.recipes.iter().collect();
        }
        self.ranked.iter().filter_map(|id| self.get(id)).collect()
    }

    /// The catalog as the build step writes it: two-space JSON and a final
    /// newline.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a catalog always serializes");
        text.push('\n');
        text
    }
}
