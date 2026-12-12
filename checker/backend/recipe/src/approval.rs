//! The launch approval: one model for the SSH dialog, the web relay's
//! HostConfirm and `zydra recipe test`, and the only copy of its wording.
//! The host builds it from a recipe text it read and checked itself, then
//! sends the guest [`launch_digest`] of that text and its inputs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zydra_creds::wire::API_KEY_PRESETS;

use crate::{Credential, Gpu, Inputs, InputKind, ModelSignIn, Open, Package, Preset, Publish, Recipe, Unpack, substitute};

/// Shown beside any credential kept inside the desktop.
pub const IN_DESKTOP_WARNING: &str =
    "Secrets marked \"lives inside the desktop\" are kept in a private file in your desktop. Any program there can read them, unlike your other credentials.";

/// The section of the ports a launch publishes, and its last lines: a web
/// port is published privately at once, a game port only after the owner's
/// yes on the host (`guest::recipe_ports`, PortsDefaults 2026-12-08).
const PUBLIC_TITLE: &str = "Opens to the internet";
const WEB_PRIVATE: &str = "After the launch works, a web page is published privately: only your own signed-in browsers open it, and Ports can make it public.";
const GAME_ASKS: &str = "After the launch works, Zydra asks you on the host before a game port goes public.";
/// The same section in a demo ([`Approval::in_demo`]).
const PUBLIC_DEMO_TITLE: &str = "Opens to the internet with a plan";
const DEMO_PUBLISHES_NOTHING: &str = "A demo cannot publish ports, so they stay inside this desktop. Publishing them needs a plan.";

/// Where a recipe came from, for the Source section and the data keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "kebab-case")]
pub enum Origin {
    Catalog,
    Mine,
    /// Installed from the registry. `reviewed` only when the text's SHA-256
    /// matches the registry's listed copy.
    Community { handle: String, slug: String, version: String, reviewed: bool },
}

impl Origin {
    /// What the recipe's state, data and ports are kept under.
    pub fn key(&self, id: &str) -> String {
        match self {
            Self::Catalog => id.to_owned(),
            Self::Mine | Self::Community { .. } => format!("mine-{id}"),
        }
    }
}

/// One titled part of the approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalSection {
    pub title: String,
    pub lines: Vec<String>,
}

/// What a launch installs, runs, opens and asks for, in short lines, by
/// section in this order: Source, Needs, Installs, Settings, Opens to the
/// internet, Ports in the desktop, Keeps data in, Runs once, Keeps running,
/// Checks, Opens, Credentials. Empty sections are left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub sections: Vec<ApprovalSection>,
}

/// `2 GB` for whole gigabytes, else `500 MB`.
fn size(megabytes: u32) -> String {
    if megabytes >= 1024 && megabytes.is_multiple_of(1024) { format!("{} GB", megabytes / 1024) } else { format!("{megabytes} MB") }
}

impl Approval {
    /// `inputs`: the stored values; missing ones show their defaults.
    /// `assigned_ports`: the port each named port got, when the runner has
    /// given them; else the ports the recipe asks for.
    pub fn new(recipe: &Recipe, inputs: &Inputs, origin: &Origin, assigned_ports: Option<&[(String, u16)]>) -> Self {
        let key = origin.key(&recipe.id);
        let port_of = |name: &str, asked: u16| {
            assigned_ports.and_then(|ports| ports.iter().find(|(port, _)| port == name).map(|(_, number)| *number)).unwrap_or(asked)
        };
        let mut sections = Vec::new();
        let mut section = |title: &str, lines: Vec<String>| {
            if !lines.is_empty() {
                sections.push(ApprovalSection { title: title.to_owned(), lines });
            }
        };

        let version = recipe.version.as_ref().map(|version| format!(", version {version}")).unwrap_or_default();
        section(
            "Source",
            vec![match origin {
                // A community recipe in the catalog (its `maintainer`): its
                // author keeps it working, and Zydra reviewed it before it
                // went in (recipes/SCHEMA.md "Categories and maintainers").
                Origin::Catalog => match &recipe.maintainer {
                    Some(maintainer) => format!("Community recipe by {maintainer} in the Zydra catalog, reviewed by Zydra{version}."),
                    None => format!("From the Zydra catalog{version}."),
                },
                Origin::Mine => format!("Your recipe{version}."),
                Origin::Community { handle, version, reviewed, .. } => {
                    format!("Community recipe by @{handle}, version {version}, {}.", if *reviewed { "reviewed" } else { "not reviewed" })
                }
            }],
        );

        let mut needs = vec![if recipe.needs.gpu_plan() { "The plan with a GPU.".to_owned() } else { "Any plan.".to_owned() }];
        if recipe.needs.gpu() == Gpu::Optional {
            needs.push("Uses the GPU when the plan has one.".to_owned());
        }
        if let Some(memory) = recipe.needs.memory_mb {
            needs.push(format!("About {} of memory.", size(memory)));
        }
        if let Some(disk) = recipe.needs.disk_mb {
            needs.push(format!("About {} of disk.", size(disk)));
        }
        section("Needs", needs);

        let mut installs = Vec::new();
        if !recipe.tools.is_empty() {
            installs.push(format!("Tools (already in your desktop): {}", recipe.tools.join(", ")));
        }
        let free: Vec<&str> = recipe.packages.iter().filter(|package| package.licence().is_none()).map(Package::attr).collect();
        if !free.is_empty() {
            installs.push(format!("Installs from Nixpkgs (pinned in this desktop): {}", free.join(", ")));
        }
        for package in &recipe.packages {
            if let Some(licence) = package.licence() {
                installs.push(format!("Installs {} from Nixpkgs, not free software: {licence}", package.attr()));
            }
        }
        for download in &recipe.downloads {
            let host = url::Url::parse(&download.url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
            let then = match (download.unpack, download.executable) {
                (Unpack::Tar | Unpack::Zip, _) => ", then unpacks it",
                (Unpack::None, true) => ", as a program",
                (Unpack::None, false) => "",
            };
            installs.push(format!("Downloads {} from {host}, SHA-256 {}{then}", download.name, &download.sha256[..download.sha256.len().min(12)]));
        }
        section("Installs", installs);

        let values = recipe.resolve_inputs(inputs).unwrap_or_else(|_| {
            recipe.inputs.iter().map(|input| (input.id.clone(), inputs.get(&input.id).cloned().unwrap_or_else(|| input.default_text()))).collect()
        });
        let settings = recipe
            .inputs
            .iter()
            .map(|input| {
                let value = values.get(&input.id).map(String::as_str).unwrap_or_default();
                let shown = match (input.kind, value) {
                    (InputKind::Toggle, "true") => "on",
                    (InputKind::Toggle, _) => "off",
                    (_, "") => "not set",
                    (_, value) => value,
                };
                format!("{}: {shown}", input.label)
            })
            .collect();
        section("Settings", settings);

        let mut public = Vec::new();
        for port in recipe.ports.iter().filter(|port| !port.publish.is_none()) {
            let number = port_of(&port.name, port.port);
            public.push(match port.publish {
                Publish::Web => format!("{}: port {number}, as a private web page with its own https address", port.name),
                _ => format!("{}: port {number}, as a game server anyone with the address can join", port.name),
            });
        }
        if recipe.ports.iter().any(|port| port.publish == Publish::Web) {
            public.push(WEB_PRIVATE.to_owned());
        }
        if recipe.ports.iter().any(|port| port.publish == Publish::Game) {
            public.push(GAME_ASKS.to_owned());
        }
        section(PUBLIC_TITLE, public);

        let mut ports = Vec::new();
        for port in &recipe.ports {
            let number = port_of(&port.name, port.port);
            let mut line = format!("{}: port {number} {}", port.name, port.protocol.as_str().to_uppercase());
            if number != port.port {
                line.push_str(&format!(", asked for {}", port.port));
            }
            if port.fixed {
                line.push_str(", fixed");
            }
            ports.push(line);
        }
        if assigned_ports.is_none() && recipe.ports.iter().any(|port| !port.fixed) {
            ports.push("A port another recipe holds moves to a free one.".to_owned());
        }
        section("Ports in the desktop", ports);

        let mut data: Vec<String> = recipe.data.iter().map(|name| format!("~/recipe-data/{key}/{name}")).collect();
        if !data.is_empty() {
            data.push("Kept when you remove the recipe, unless you choose to delete it.".to_owned());
        }
        for file in &recipe.files {
            let when = if file.replace { "at each launch" } else { "only when missing" };
            data.push(format!("Writes ~/recipe-data/{key}/{}, {when}", file.path));
        }
        section("Keeps data in", data);

        let mut once: Vec<String> = recipe.setup.iter().map(|command| format!("$ {command}")).collect();
        if let Some(login) = &recipe.login {
            once.push(format!("Makes your {} login with a new password, kept in ~/.config/zydra/recipes/{key}/credentials", login.user));
            once.extend(login.create.iter().map(|command| format!("Once running: $ {command}")));
        }
        once.extend(recipe.upgrade.iter().map(|command| format!("On upgrade: $ {command}")));
        once.extend(recipe.cleanup.iter().map(|command| format!("On remove: $ {command}")));
        section("Runs once", once);

        let running = recipe
            .services
            .iter()
            .map(|service| {
                let mut notes = Vec::new();
                if service.awake {
                    notes.push("keeps the desktop awake".to_owned());
                }
                if service.gpu {
                    notes.push("uses the GPU".to_owned());
                }
                if !service.after.is_empty() {
                    notes.push(format!("starts after {}", service.after.join(", ")));
                }
                let notes = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) };
                format!("{}: {}{notes}", service.name, service.run)
            })
            .collect();
        section("Keeps running", running);

        let mut checks = Vec::new();
        if let Some(health) = &recipe.health {
            checks.push(format!("$ {}", health.run));
        }
        for service in &recipe.services {
            let Some(health) = &service.health else { continue };
            if let Some(run) = &health.run {
                checks.push(format!("{}: $ {run}", service.name));
            }
            if let Some(name) = &health.tcp {
                let number = recipe.ports.iter().find(|port| &port.name == name).map_or(0, |port| port_of(&port.name, port.port));
                checks.push(format!("{}: answers on port {number}", service.name));
            }
            if let Some(http) = &health.http {
                let number = recipe.ports.iter().find(|port| port.name == http.port).map_or(0, |port| port_of(&port.name, port.port));
                checks.push(format!("{}: answers http://127.0.0.1:{number}{}", service.name, http.path));
            }
        }
        section("Checks", checks);

        let port_env: BTreeMap<String, String> = recipe.ports.iter().map(|port| (port.env_name(), port_of(&port.name, port.port).to_string())).collect();
        let mut windows: Vec<String> = recipe
            .services
            .iter()
            .filter(|service| service.console)
            .map(|service| format!("console of {}: its output, and what you type goes to it", service.name))
            .collect();
        windows.extend(recipe.open.iter().map(|open| match open {
            Open::Terminal(command) => format!("terminal: {command}"),
            Open::Website(address) => format!("website: {}", substitute(address, &port_env)),
            Open::App(app) => format!("app: {app}"),
        }));
        section("Opens", windows);

        let mut credentials: Vec<String> = recipe.credentials.iter().map(credential_line).collect();
        if recipe.credentials.iter().any(|credential| matches!(credential, Credential::InDesktop(_))) {
            credentials.push(IN_DESKTOP_WARNING.to_owned());
        }
        section("Credentials", credentials);
        section("Model", recipe.model_signin.iter().map(|kind| model_line(*kind)).collect());

        Self { sections }
    }

    /// The approval a demo sees: a demo publishes nothing, so the ports a
    /// recipe would publish are named with what it takes (a plan), not with
    /// a promise to publish them after the launch.
    pub fn in_demo(mut self) -> Self {
        for section in self.sections.iter_mut().filter(|section| section.title == PUBLIC_TITLE) {
            section.title = PUBLIC_DEMO_TITLE.to_owned();
            section.lines.retain(|line| line != WEB_PRIVATE && line != GAME_ASKS);
            section.lines.push(DEMO_PUBLISHES_NOTHING.to_owned());
        }
        self
    }

    /// Every line, each section's title first, for a plain text view.
    pub fn lines(&self) -> Vec<String> {
        self.sections.iter().flat_map(|section| std::iter::once(format!("{}:", section.title)).chain(section.lines.iter().map(|line| format!("  {line}")))).collect()
    }
}

/// One labelled row of the short approval ([`brief`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BriefRow {
    pub label: &'static str,
    pub value: String,
}

/// The short approval every launch screen shows first (owner, 2026-12-06:
/// "shorter, more structured"): what runs, the plan it needs, the ports it
/// opens, what it uses, a licence that is not free and, for a recipe not
/// from the catalog, where it came from. [`Approval`] holds every detail.
pub fn brief(recipe: &Recipe, origin: &Origin, demo: bool) -> Vec<BriefRow> {
    let mut rows = Vec::new();
    let mut row = |label: &'static str, value: String| rows.push(BriefRow { label, value });
    if !matches!(origin, Origin::Catalog) {
        let version = recipe.version.as_ref().map(|version| format!(", version {version}")).unwrap_or_default();
        row(
            "Source",
            match origin {
                Origin::Catalog => String::new(),
                Origin::Mine => format!("Your recipe{version}"),
                Origin::Community { handle, version, reviewed, .. } => format!("@{handle}, version {version}, {}", if *reviewed { "reviewed" } else { "not reviewed" }),
            },
        );
    }

    let mut runs = Vec::new();
    let packages: Vec<&str> = recipe.packages.iter().map(Package::attr).collect();
    if !packages.is_empty() {
        runs.push(format!("installs {}", packages.join(", ")));
    }
    for download in &recipe.downloads {
        let host = url::Url::parse(&download.url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
        runs.push(format!("downloads {} from {host}", download.name));
    }
    match recipe.setup.len() {
        0 => {}
        1 => runs.push("runs 1 setup command once".to_owned()),
        count => runs.push(format!("runs {count} setup commands once")),
    }
    if let Some(login) = &recipe.login {
        runs.push(format!("makes your {} login", login.user));
    }
    let services: Vec<&str> = recipe.services.iter().map(|service| service.name.as_str()).collect();
    if !services.is_empty() {
        runs.push(format!("keeps {} running", services.join(", ")));
    }
    let mut opens: Vec<String> = recipe.services.iter().filter(|service| service.console).map(|service| format!("the {} console", service.name)).collect();
    opens.extend(recipe.open.iter().map(|open| match open {
        Open::Terminal(_) => "a terminal".to_owned(),
        Open::Website(_) => "a web page".to_owned(),
        Open::App(app) => app.clone(),
    }));
    if !opens.is_empty() {
        runs.push(format!("opens {}", opens.join(", ")));
    }
    if runs.is_empty() && !recipe.tools.is_empty() {
        runs.push(format!("{}, already in your desktop", recipe.tools.join(", ")));
    }
    if let Some(first) = runs.first_mut() {
        if let Some(letter) = first.get(..1) {
            *first = format!("{}{}", letter.to_uppercase(), &first[1..]);
        }
    }
    row("Runs", runs.join("; "));

    // A demo reads the same limits as the host's refusal
    // (`Needs::fits_demo`), so the row never offers what the screen refuses.
    let mut plan = match (recipe.needs.gpu_plan(), demo) {
        (true, false) => "The plan with a GPU",
        (true, true) => "The plan with a GPU (not in a demo)",
        (false, true) if !recipe.needs.fits_demo() => "A plan (too big for a demo)",
        (false, _) => "Any plan",
    }
    .to_owned();
    let mut room = Vec::new();
    if let Some(memory) = recipe.needs.memory_mb {
        room.push(format!("about {} of memory", size(memory)));
    }
    if let Some(disk) = recipe.needs.disk_mb {
        room.push(format!("{} of disk", size(disk)));
    }
    if !room.is_empty() {
        plan.push_str(&format!(", {}", room.join(" and ")));
    }
    if recipe.needs.gpu() == Gpu::Optional {
        plan.push_str("; uses the GPU when the plan has one");
    }
    row("Plan", plan);

    let ports: Vec<String> = recipe
        .ports
        .iter()
        .map(|port| match (port.publish, demo) {
            (Publish::None, _) => format!("{} inside the desktop", port.port),
            (Publish::Web, false) => format!("{} as a private web page, only your signed-in browsers open it", port.port),
            (_, false) => format!("{} as a public game server, after you say yes", port.port),
            (_, true) => format!("{} inside the desktop (publishing needs a plan)", port.port),
        })
        .collect();
    row("Ports", if ports.is_empty() { "None".to_owned() } else { ports.join("; ") });

    let mut uses: Vec<String> = recipe.credentials.iter().map(credential_line).collect();
    if !recipe.model_signin.is_empty() {
        uses.push("one model sign-in".to_owned());
    }
    if recipe.services.iter().any(|service| service.gpu) {
        uses.push("the GPU".to_owned());
    }
    if recipe.services.iter().any(|service| service.awake) {
        uses.push("keeps the desktop awake".to_owned());
    }
    row("Uses", if uses.is_empty() { "No credentials".to_owned() } else { uses.join("; ") });

    let unfree: Vec<String> = recipe.packages.iter().filter_map(|package| package.licence().map(|licence| format!("{}: {licence}, not free software", package.attr()))).collect();
    if !unfree.is_empty() {
        row("Licence", unfree.join("; "));
    }
    rows
}

/// What one model sign-in is, for the approval's Model section.
pub fn model_line(kind: ModelSignIn) -> String {
    match kind {
        // Not "Zydra never sees it": an account holding the older Claude
        // login credential has the proxy seal its token exchange (review R19).
        ModelSignIn::ClaudePlan => "Claude plan: Claude Code's own login in your desktop; the recipe runs your claude.",
        ModelSignIn::CodexPlan => "ChatGPT or Codex plan: its own login in your desktop. Zydra never sees or keeps it.",
        ModelSignIn::AnthropicCompatible => "Anthropic-compatible key: kept by Zydra, added at the network edge.",
        ModelSignIn::OpenaiCompatible => "OpenAI-compatible key and base URL: kept by Zydra, added at the network edge.",
    }
    .to_owned()
}

fn credential_line(credential: &Credential) -> String {
    match credential {
        Credential::Preset(preset) => {
            let index = match preset.preset {
                Preset::Anthropic => 0,
                Preset::Openai => 1,
                Preset::Github => 2,
                Preset::ClaudeSignin => return "Claude sign-in, tokens stay on Zydra's servers".to_owned(),
            };
            let known = &API_KEY_PRESETS[index];
            format!("{}, sent only to {}", known.name, known.hosts.join(", "))
        }
        Credential::Header(custom) => format!("{}, sent only to {} as {}", custom.name, custom.hosts.join(", "), custom.header),
        Credential::Query(custom) => format!("{}, sent only to {} as ?{}", custom.name, custom.hosts.join(", "), custom.param),
        Credential::InDesktop(secret) => format!("{}, lives inside the desktop as ${}", secret.name, secret.env),
    }
}

/// What the host sends the guest to launch a user recipe: lowercase hex
/// SHA-256 of the recipe text, a 0 byte, then the inputs as compact JSON
/// with sorted keys.
pub fn launch_digest(text: &str, inputs: &Inputs) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.update([0]);
    hasher.update(serde_json::to_string(inputs).expect("inputs always serialize").as_bytes());
    hex(&hasher.finalize())
}

/// Lowercase hex SHA-256 of `bytes`: the digest the host, the registry and
/// the guest compare (a catalog file, a recipe text, a secrets file).
pub fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    hex(&Sha256::digest(bytes.as_ref()))
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
