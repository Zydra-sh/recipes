//! A recipe's listing (recipes/SCHEMA.md): the features it shows off, the
//! crowds it speaks to, its popularity, and the facts its own fields say,
//! which every surface shows. The same rules and facts as
//! frontend/src/components/launch/listing.mjs; the build step writes the
//! facts into the catalog and [`Recipe::validate`] refuses ones that differ.

use serde::{Deserialize, Serialize};

use crate::{Credential, Gpu, Open, Package, Plan, Publish, Recipe};

/// A Zydra feature a recipe shows off, in the order chips list them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Feature {
    Gpu,
    Hosting,
    GameServer,
    Agents,
    LocalAi,
    AlwaysOn,
    DesktopApp,
    SelfHosted,
    Timeline,
}

impl Feature {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gpu => "gpu",
            Self::Hosting => "hosting",
            Self::GameServer => "game-server",
            Self::Agents => "agents",
            Self::LocalAi => "local-ai",
            Self::AlwaysOn => "always-on",
            Self::DesktopApp => "desktop-app",
            Self::SelfHosted => "self-hosted",
            Self::Timeline => "timeline",
        }
    }
}

/// How much a recipe speaks to each crowd, 0 to 100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audience {
    pub gamers: u8,
    pub developers: u8,
    pub creatives: u8,
}

/// Who can run a recipe: the free demo, the plan without a GPU, the plan
/// with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanFact {
    Demo,
    Cpu,
    Gpu,
}

/// What a launch may do beyond running its own commands, in the order the
/// approval lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// A port published as web or game.
    Internet,
    Gpu,
    /// An awake service keeps the desktop awake.
    Awake,
    /// One of the person's accounts, through the host, which holds the key.
    Accounts,
    /// A secret kept in a file inside the desktop.
    SecretInDesktop,
    /// Hash-checked downloads.
    Downloads,
    /// Software that is not free, with its licence line.
    Unfree,
}

/// What a recipe's fields say, as the catalog carries it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub plans: Vec<PlanFact>,
    pub permissions: Vec<Permission>,
}

impl Recipe {
    fn uses_gpu(&self) -> bool {
        self.needs.plan == Plan::Gpu || self.needs.gpu.is_some_and(|gpu| gpu != Gpu::None) || self.services.iter().any(|service| service.gpu)
    }

    fn publishes(&self, kind: Publish) -> bool {
        self.ports.iter().any(|port| port.publish == kind)
    }

    /// The facts its fields say: which plans run it, what it may do. The
    /// demo runs only what fits it (`Needs::fits_demo`), and the GPU plan
    /// alone runs what needs a GPU.
    pub fn derived_facts(&self) -> Facts {
        let plans = if self.needs.gpu_plan() {
            vec![PlanFact::Gpu]
        } else if self.needs.fits_demo() {
            vec![PlanFact::Demo, PlanFact::Cpu, PlanFact::Gpu]
        } else {
            vec![PlanFact::Cpu, PlanFact::Gpu]
        };
        let has = [
            (Permission::Internet, self.publishes(Publish::Web) || self.publishes(Publish::Game)),
            (Permission::Gpu, self.uses_gpu()),
            (Permission::Awake, self.services.iter().any(|service| service.awake)),
            (Permission::Accounts, self.credentials.iter().any(|credential| !matches!(credential, Credential::InDesktop(_)))),
            (Permission::SecretInDesktop, self.credentials.iter().any(|credential| matches!(credential, Credential::InDesktop(_)))),
            (Permission::Downloads, !self.downloads.is_empty()),
            (Permission::Unfree, self.packages.iter().any(|package| matches!(package, Package::Unfree(_)))),
        ];
        Facts { plans, permissions: has.into_iter().filter_map(|(permission, held)| held.then_some(permission)).collect() }
    }

    /// Why the recipe may not claim `feature`, or None: a feature its
    /// fields cannot back.
    pub(crate) fn feature_problem(&self, feature: Feature) -> Option<&'static str> {
        let services = !self.services.is_empty();
        let ok = match feature {
            Feature::Gpu => self.uses_gpu(),
            Feature::Hosting => services && (self.publishes(Publish::Web) || self.open.iter().any(|open| matches!(open, Open::Website(_)))),
            Feature::GameServer => self.publishes(Publish::Game) || (services && self.tags.iter().any(|tag| tag == "game-server")),
            Feature::AlwaysOn => self.services.iter().any(|service| service.awake),
            Feature::DesktopApp => self.open.iter().any(|open| matches!(open, Open::App(_))),
            Feature::SelfHosted => services,
            Feature::Agents | Feature::LocalAi | Feature::Timeline => true,
        };
        if ok {
            return None;
        }
        Some(match feature {
            Feature::Gpu => "needs needs.gpu, plan: gpu or a gpu service",
            Feature::Hosting => "needs a service with a web page (a port published as web or a website to open)",
            Feature::GameServer => "needs a port published as game, or a service and the game-server tag",
            Feature::AlwaysOn => "needs a service with awake: true",
            Feature::DesktopApp => "needs an app window in open",
            _ => "needs a service",
        })
    }
}

/// Why a listing's Markdown line is not one recipes may use, or None: only
/// inline marks, and links only to https addresses.
pub(crate) fn markdown_problem(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let Some(end) = after.find(')') else { break };
        let target = &after[..end];
        let https = target.strip_prefix("https://").is_some_and(|tail| !tail.is_empty() && !tail.chars().any(|c| c.is_whitespace() || "()<>\"".contains(c)));
        if !https {
            return Some(format!("links to {target}, which is not an https address"));
        }
        rest = after;
    }
    let start = text.trim_start();
    let numbered = start.find(". ").is_some_and(|dot| dot > 0 && start[..dot].bytes().all(|byte| byte.is_ascii_digit()));
    if start.starts_with('#') || start.starts_with("- ") || start.starts_with("* ") || start.starts_with("> ") || numbered {
        return Some("starts a block (heading, list or quote); listings take inline marks only".to_owned());
    }
    None
}
