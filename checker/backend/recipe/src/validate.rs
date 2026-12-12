//! Every rule of recipes/schema/zydra-recipe-1.schema.json and -2 that the
//! types do not already hold, and the build step's further rules
//! (frontend/scripts/recipes-catalog.mjs `checkRecipe`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use zydra_creds::wire::{API_KEY_PRESETS, MAX_HOSTS, Slot, valid_host, valid_name};

use crate::inputs::variables;
use crate::listing::markdown_problem;
use crate::secrets::{control_problem, icon_problem, secret_problem};
use crate::yaml::MAX_RECIPE_TEXT;
use crate::{CATALOG_VERSION, Catalog, Credential, Gpu, InputKind, InputValue, Open, Package, Plan, Protocol, Publish, Recipe, ServiceHealth};

const MAX_HEALTH: Duration = Duration::from_secs(600);
/// A file's text, in bytes.
const MAX_FILE_TEXT: usize = 16 * 1024;
/// The largest number an input may hold, either sign, so JavaScript keeps it
/// exact.
const MAX_NUMBER: i64 = 1_000_000_000;
/// Environment variables the desktop sets for every program.
const RESERVED_ENVS: &[&str] = &["PATH", "HOME", "USER", "LOGNAME", "SHELL", "PWD", "TERM", "LANG", "TMPDIR", "DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];

/// What is wrong with a recipe or a catalog: one line per problem, each
/// starting with the JSON path it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid(pub Vec<String>);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join("; "))
    }
}

impl std::error::Error for Invalid {}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a valid recipe pattern")
}

pub(crate) static ID: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-z0-9-]{2,40}$"));
static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-z0-9-]{1,30}$"));
static TOOL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-z0-9][a-z0-9-]{0,39}$"));
/// Services, ports, data directories and inputs.
pub(crate) static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-z0-9][a-z0-9-]{0,29}$"));
static CREDENTIAL_NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9._-]([A-Za-z0-9 ._-]*[A-Za-z0-9._-])?$"));
pub(crate) static ENV: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Z_][A-Z0-9_]{0,63}$"));
static APP: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$"));
/// A login's user name: plain names and email-shaped ones (Komga).
static LOGIN_USER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9._@-]{1,64}$"));
static TIMEOUT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[1-9][0-9]{0,2}(s|m)$"));
static VERSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9]{1,6}(\.[0-9]{1,6}){0,2}$"));
pub(crate) static PACKAGE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9_][A-Za-z0-9_.+-]{0,79}$"));
static DOWNLOAD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-z0-9][a-z0-9._-]{0,63}$"));
static SHA256: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9a-f]{64}$"));
static FILE_PART: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9._-]{1,64}$"));
static HTTP_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r"^/[\x21-\x7e]{0,199}$"));
/// A community recipe's maintainer: `@` and a GitHub login (1 to 39 of
/// letters, digits and single hyphens, not at either end).
static MAINTAINER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^@[A-Za-z0-9](?:-?[A-Za-z0-9]){0,38}$"));

struct Problems(Vec<String>);

impl Problems {
    fn push(&mut self, path: &str, message: impl std::fmt::Display) {
        self.0.push(format!("{path} {message}"));
    }

    fn check(&mut self, ok: bool, path: &str, message: &str) {
        if !ok {
            self.push(path, message);
        }
    }

    fn limit<T>(&mut self, items: &[T], range: std::ops::RangeInclusive<usize>, path: &str) {
        if !range.contains(&items.len()) {
            self.push(path, format_args!("must have {} to {} items", range.start(), range.end()));
        }
    }

    fn unique<'a>(&mut self, path: &str, values: impl IntoIterator<Item = &'a str>) {
        let mut seen = HashSet::new();
        for value in values {
            if !seen.insert(value) {
                self.push(path, format_args!("{value} appears twice"));
            }
        }
    }

    /// A one-line name or summary: no space at either end.
    fn line(&mut self, value: &str, max: usize, path: &str) {
        let count = value.chars().count();
        let ok = (1..=max).contains(&count)
            && !value.starts_with(char::is_whitespace)
            && !value.ends_with(char::is_whitespace)
            && !value.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
        self.check(ok, path, &format!("must be one line of 1 to {max} characters without spaces at the ends"));
    }

    /// A shell command: one line, 1 to 500 characters, no leading space.
    fn command(&mut self, value: &str, path: &str) {
        let ok = (1..=500).contains(&value.chars().count()) && !value.starts_with(char::is_whitespace) && !value.contains(['\n', '\r']);
        self.check(ok, path, "must be a one-line command of 1 to 500 characters");
    }

    fn commands(&mut self, values: &[String], max: usize, path: &str) {
        self.limit(values, 0..=max, path);
        for (index, command) in values.iter().enumerate() {
            self.command(command, &format!("{path}/{index}"));
        }
    }

    fn url(&mut self, value: &str, schemes: &[&str], path: &str) {
        let ok = value.chars().count() <= 300
            && !value.contains(char::is_whitespace)
            && url::Url::parse(value).is_ok_and(|url| schemes.contains(&url.scheme()) && url.has_host())
            && schemes.iter().any(|scheme| value.starts_with(&format!("{scheme}://")));
        self.check(ok, path, &format!("must be a {} address of at most 300 characters", schemes.join(" or ")));
    }

    fn timeout(&mut self, timeout: &str, parsed: Option<Duration>, path: &str) {
        let ok = TIMEOUT.is_match(timeout) && parsed.is_some_and(|timeout| timeout <= MAX_HEALTH);
        self.check(ok, path, "must be like 30s or 2m, at most 10m");
    }
}

/// Fields version 1 does not have, by the path a problem names.
fn format_2_fields(recipe: &Recipe) -> Vec<String> {
    let mut found = Vec::new();
    let mut note = |present: bool, path: &str| {
        if present {
            found.push(path.to_owned());
        }
    };
    note(recipe.version.is_some(), "/version");
    note(!recipe.category.in_format_1(), "/category");
    note(recipe.needs.gpu.is_some(), "/needs/gpu");
    note(recipe.needs.memory_mb.is_some(), "/needs/memory-mb");
    note(recipe.needs.disk_mb.is_some(), "/needs/disk-mb");
    note(!recipe.packages.is_empty(), "/packages");
    note(!recipe.downloads.is_empty(), "/downloads");
    note(!recipe.inputs.is_empty(), "/inputs");
    note(!recipe.data.is_empty(), "/data");
    note(!recipe.files.is_empty(), "/files");
    note(!recipe.ports.is_empty(), "/ports");
    note(!recipe.upgrade.is_empty(), "/upgrade");
    note(!recipe.cleanup.is_empty(), "/cleanup");
    note(!recipe.model_signin.is_empty(), "/model-signin");
    note(!recipe.companion_of.is_empty(), "/companion-of");
    for (index, service) in recipe.services.iter().enumerate() {
        note(service.dir.is_some(), &format!("/services/{index}/dir"));
        note(service.gpu, &format!("/services/{index}/gpu"));
        note(!service.after.is_empty(), &format!("/services/{index}/after"));
        note(service.health.is_some(), &format!("/services/{index}/health"));
        note(service.console, &format!("/services/{index}/console"));
    }
    found
}

impl Recipe {
    /// Checks the recipe as the build step does. `shipped_tools`: the
    /// desktop's tools (recipes/shipped-tools.json); `None` checks tool names
    /// for form only.
    pub fn validate(&self, shipped_tools: Option<&[String]>) -> Result<(), Invalid> {
        let mut problems = Problems(Vec::new());
        let p = &mut problems;
        let v2 = self.format == 2;
        p.check(self.format == 1 || v2, "/zydra-recipe", "must be 1 or 2");
        p.check(ID.is_match(&self.id), "/id", "must be 2 to 40 of a-z, 0-9 and -");
        p.line(&self.name, 40, "/name");
        p.line(&self.summary, 120, "/summary");
        p.limit(&self.tags, 0..=8, "/tags");
        p.unique("/tags", self.tags.iter().map(String::as_str));
        for (index, tag) in self.tags.iter().enumerate() {
            p.check(TAG.is_match(tag), &format!("/tags/{index}"), "must be 1 to 30 of a-z, 0-9 and -");
        }
        p.limit(&self.tools, if v2 { 0..=16 } else { 1..=16 }, "/tools");
        p.unique("/tools", self.tools.iter().map(String::as_str));
        for (index, tool) in self.tools.iter().enumerate() {
            let path = format!("/tools/{index}");
            p.check(TOOL.is_match(tool), &path, "must be a tool name");
            if let Some(shipped) = shipped_tools {
                p.check(shipped.contains(tool), &path, &format!("{tool} is not a tool the desktop ships"));
            }
        }
        self.check_credentials(p);
        p.limit(&self.model_signin, 0..=4, "/model-signin");
        p.unique("/model-signin", self.model_signin.iter().map(|kind| kind.word()));
        p.limit(&self.companion_of, 0..=4, "/companion-of");
        p.unique("/companion-of", self.companion_of.iter().map(String::as_str));
        for (index, agent) in self.companion_of.iter().enumerate() {
            p.check(ID.is_match(agent) && *agent != self.id, &format!("/companion-of/{index}"), "must be another recipe's id");
        }
        p.commands(&self.setup, 20, "/setup");
        if let Some(login) = &self.login {
            p.check(LOGIN_USER.is_match(&login.user), "/login/user", "must be 1 to 64 of A-Z, a-z, 0-9, ., _, @ and -");
            p.commands(&login.create, 8, "/login/create");
            p.check(!self.services.is_empty(), "/login", "needs a service: the login belongs to an app the recipe runs");
        }
        p.limit(&self.services, if v2 { 0..=16 } else { 0..=8 }, "/services");
        p.unique("/services name", self.services.iter().map(|service| service.name.as_str()));
        for (index, service) in self.services.iter().enumerate() {
            p.check(NAME.is_match(&service.name), &format!("/services/{index}/name"), "must be 1 to 30 of a-z, 0-9 and -");
            p.command(&service.run, &format!("/services/{index}/run"));
        }
        p.limit(&self.open, 0..=8, "/open");
        // A console service opens a window of its own.
        let consoles = self.services.iter().filter(|service| service.console).count();
        if consoles > 0 {
            p.check(self.open.len() + consoles <= 8, "/open", "must have at most 8 windows, each console service's counted");
        }
        let port_envs: Vec<String> = self.ports.iter().map(|port| port.env_name()).collect();
        for (index, open) in self.open.iter().enumerate() {
            match open {
                Open::Terminal(command) => p.command(command, &format!("/open/{index}/terminal")),
                Open::Website(address) => self.check_website(address, &port_envs, &format!("/open/{index}/website"), p),
                Open::App(id) => p.check(APP.is_match(id), &format!("/open/{index}/app"), "must be a desktop entry id"),
            }
        }
        p.limit(&self.ready, 0..=4, "/ready");
        for (index, line) in self.ready.iter().enumerate() {
            p.line(line, 200, &format!("/ready/{index}"));
        }
        p.limit(&self.progress, 0..=4, "/progress");
        p.check(self.progress.is_empty() || v2, "/progress", "needs zydra-recipe: 2");
        for (index, line) in self.progress.iter().enumerate() {
            let path = format!("/progress/{index}");
            p.check(
                (1..=20).contains(&line.label.len()) && line.label.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b' '),
                &format!("{path}/label"),
                "must be 1 to 20 of a-z and spaces",
            );
            p.check(!BUILT_IN_STAGES.contains(&line.label.as_str()), &format!("{path}/label"), "must not be a launch stage of its own: packages, download, setup, service, health or ready");
            p.check(progress_pattern_ok(&line.pattern), &format!("{path}/match"), "must start with text, be at most 120 characters, and hold {done} and {total}, or {percent}, and no other braces");
        }
        if let Some(health) = &self.health {
            p.command(&health.run, "/health/run");
            p.timeout(&health.timeout, health.timeout(), "/health/timeout");
        }
        if v2 {
            self.check_format_2(p);
        } else {
            for path in format_2_fields(self) {
                p.push(&path, "needs zydra-recipe: 2");
            }
            p.check(self.health.is_some(), "/health", "is required");
        }
        self.check_listing(p);
        if let Some(icon) = &self.icon
            && let Some(problem) = icon_problem(icon)
        {
            p.push("/icon", problem);
        }
        if let Some(maintainer) = &self.maintainer {
            p.check(MAINTAINER.is_match(maintainer), "/maintainer", "must be @ and a GitHub login");
        }
        p.check(self.source.len() <= MAX_RECIPE_TEXT, "/source", &format!("must be at most {MAX_RECIPE_TEXT} bytes"));
        let value = serde_json::to_value(self).expect("a recipe always serializes");
        let mut strings = Vec::new();
        collect_strings(&value, String::new(), &mut strings);
        check_characters(&strings, p);
        self.check_secrets(&strings, p);
        if problems.0.is_empty() { Ok(()) } else { Err(Invalid(problems.0)) }
    }

    /// A website to open. In version 2 it may name a port's env for its
    /// port; the check reads it with a port number in its place.
    fn check_website(&self, address: &str, port_envs: &[String], path: &str, p: &mut Problems) {
        if self.format != 2 {
            p.url(address, &["http", "https"], path);
            return;
        }
        match variables(address) {
            Err(problem) => p.push(path, problem),
            Ok(names) => {
                for name in &names {
                    p.check(port_envs.iter().any(|env| env == name), path, &format!("names ${{{name}}}, which is not a port's env"));
                }
                let env = port_envs.iter().map(|env| (env.clone(), "20000".to_owned())).collect();
                p.url(&crate::substitute(address, &env), &["http", "https"], path);
            }
        }
    }

    /// The listing (recipes/SCHEMA.md), in both formats. The build step
    /// also requires features, audience and popularity of a catalog recipe;
    /// the types leave them optional for your own recipes.
    fn check_listing(&self, p: &mut Problems) {
        if let Some(description) = &self.description {
            p.line(description, 400, "/description");
        }
        p.limit(&self.notes, 0..=6, "/notes");
        for (index, note) in self.notes.iter().enumerate() {
            p.line(note, 200, &format!("/notes/{index}"));
        }
        let lines = self.description.iter().map(|text| ("/description".to_owned(), text)).chain(self.notes.iter().enumerate().map(|(index, text)| (format!("/notes/{index}"), text)));
        for (path, text) in lines {
            if let Some(problem) = markdown_problem(text) {
                p.push(&path, problem);
            }
        }
        if let Some(docs) = &self.docs {
            p.url(docs, &["https"], "/docs");
        }
        p.limit(&self.features, 0..=4, "/features");
        p.unique("/features", self.features.iter().map(|feature| feature.as_str()));
        for feature in &self.features {
            if let Some(problem) = self.feature_problem(*feature) {
                p.push("/features", format!("{} {problem}", feature.as_str()));
            }
        }
        if let Some(audience) = &self.audience {
            for (axis, value) in [("gamers", audience.gamers), ("developers", audience.developers), ("creatives", audience.creatives)] {
                p.check(value <= 100, &format!("/audience/{axis}"), "must be 0 to 100");
            }
            p.check(audience.gamers > 0 || audience.developers > 0 || audience.creatives > 0, "/audience", "must be above 0 for at least one crowd");
        }
        if let Some(popularity) = self.popularity {
            p.check(popularity <= 100, "/popularity", "must be 0 to 100");
        }
        if let Some(facts) = &self.facts {
            p.check(*facts == self.derived_facts(), "/facts", "must be what the recipe's fields say (Recipe::derived_facts)");
        }
    }

    fn check_format_2(&self, p: &mut Problems) {
        if let Some(version) = &self.version {
            p.check(VERSION.is_match(version), "/version", "must be like 1, 1.2 or 1.2.3");
        }
        if self.needs.plan == Plan::Gpu && self.needs.gpu.is_some_and(|gpu| gpu != Gpu::Required) {
            p.push("/needs/gpu", "must be required when the plan is gpu");
        }
        if let Some(memory) = self.needs.memory_mb {
            p.check((1..=65536).contains(&memory), "/needs/memory-mb", "must be 1 to 65536");
        }
        if let Some(disk) = self.needs.disk_mb {
            p.check((1..=81920).contains(&disk), "/needs/disk-mb", "must be 1 to 81920");
        }
        p.limit(&self.packages, 0..=32, "/packages");
        p.unique("/packages", self.packages.iter().map(Package::attr));
        for (index, package) in self.packages.iter().enumerate() {
            let attr = package.attr();
            let path = match package {
                Package::Free(_) => format!("/packages/{index}"),
                Package::Unfree(_) => format!("/packages/{index}/attr"),
            };
            let ok = PACKAGE.is_match(attr) && attr.split('.').all(|part| !part.is_empty());
            p.check(ok, &path, "must be a Nixpkgs attribute path like jdk21_headless or python312Packages.flask");
            if let Package::Unfree(unfree) = package {
                p.check(unfree.unfree, &format!("/packages/{index}/unfree"), "must be true; write a free package as its attribute path alone");
                p.line(&unfree.licence, 120, &format!("/packages/{index}/licence"));
            }
        }
        self.check_downloads(p);
        self.check_inputs(p);
        p.limit(&self.data, 0..=16, "/data");
        p.unique("/data", self.data.iter().map(String::as_str));
        for (index, name) in self.data.iter().enumerate() {
            p.check(NAME.is_match(name), &format!("/data/{index}"), "must be 1 to 30 of a-z, 0-9 and -");
        }
        self.check_ports(p);
        self.check_envs(p);
        self.check_files(p);
        self.check_services(p);
        p.commands(&self.upgrade, 20, "/upgrade");
        p.commands(&self.cleanup, 20, "/cleanup");
        if self.health.is_none() && !self.services.iter().all(|service| service.health.is_some()) {
            p.push("/health", "is required unless every service has its own");
        }
    }

    fn check_downloads(&self, p: &mut Problems) {
        p.limit(&self.downloads, 0..=16, "/downloads");
        p.unique("/downloads name", self.downloads.iter().map(|download| download.name.as_str()));
        for (index, download) in self.downloads.iter().enumerate() {
            let path = format!("/downloads/{index}");
            p.check(DOWNLOAD.is_match(&download.name), &format!("{path}/name"), "must be 1 to 64 of a-z, 0-9, ., _ and -, starting with a letter or digit");
            p.url(&download.url, &["https"], &format!("{path}/url"));
            if let Ok(url) = url::Url::parse(&download.url)
                && let Some(host) = url.host_str()
            {
                p.check(valid_host(host), &format!("{path}/url"), &format!("{host} is not a public host name"));
            }
            p.check(SHA256.is_match(&download.sha256), &format!("{path}/sha256"), "must be 64 lowercase hex digits");
            p.check(!(download.executable && !download.unpack.is_none()), &format!("{path}/executable"), "only applies when unpack is none");
        }
    }

    fn check_inputs(&self, p: &mut Problems) {
        p.limit(&self.inputs, 0..=16, "/inputs");
        p.unique("/inputs id", self.inputs.iter().map(|input| input.id.as_str()));
        for (index, input) in self.inputs.iter().enumerate() {
            let path = format!("/inputs/{index}");
            p.check(NAME.is_match(&input.id), &format!("{path}/id"), "must be 1 to 30 of a-z, 0-9 and -");
            p.line(&input.label, 40, &format!("{path}/label"));
            if let Some(help) = &input.help {
                p.line(help, 200, &format!("{path}/help"));
            }
            let choice = input.kind == InputKind::Choice;
            let number = input.kind == InputKind::Number;
            if choice {
                p.limit(&input.choices, 1..=32, &format!("{path}/choices"));
                p.unique(&format!("{path}/choices"), input.choices.iter().map(String::as_str));
                for (choice_index, value) in input.choices.iter().enumerate() {
                    p.line(value, 60, &format!("{path}/choices/{choice_index}"));
                }
            } else {
                p.check(input.choices.is_empty(), &format!("{path}/choices"), "is only for kind choice");
            }
            for (bound, name) in [(input.min, "min"), (input.max, "max")] {
                let Some(bound) = bound else { continue };
                p.check(number, &format!("{path}/{name}"), "is only for kind number");
                p.check(bound.abs() <= MAX_NUMBER, &format!("{path}/{name}"), &format!("must be between -{MAX_NUMBER} and {MAX_NUMBER}"));
            }
            if let (Some(min), Some(max)) = (input.min, input.max) {
                p.check(min <= max, &format!("{path}/max"), "must not be less than min");
            }
            let kind_matches = matches!(
                (&input.default, input.kind),
                (None, _)
                    | (Some(InputValue::Text(_)), InputKind::Text | InputKind::Choice)
                    | (Some(InputValue::Number(_)), InputKind::Number)
                    | (Some(InputValue::Toggle(_)), InputKind::Toggle)
            );
            if !kind_matches {
                p.push(&format!("{path}/default"), "does not match the kind");
            } else if let Err(problem) = input.check(&input.default_text()) {
                p.push(&format!("{path}/default"), problem);
            }
            if let Some(env) = &input.env {
                p.check(ENV.is_match(env), &format!("{path}/env"), "must be an environment variable name");
            }
        }
    }

    fn check_ports(&self, p: &mut Problems) {
        p.limit(&self.ports, 0..=16, "/ports");
        p.unique("/ports name", self.ports.iter().map(|port| port.name.as_str()));
        let numbers: Vec<String> = self.ports.iter().map(|port| format!("{}/{}", port.port, port.protocol.as_str())).collect();
        p.unique("/ports port", numbers.iter().map(String::as_str));
        for (index, port) in self.ports.iter().enumerate() {
            let path = format!("/ports/{index}");
            p.check(NAME.is_match(&port.name), &format!("{path}/name"), "must be 1 to 30 of a-z, 0-9 and -");
            p.check(port.port >= 1024, &format!("{path}/port"), "must be 1024 to 65535");
            match (port.publish, port.protocol) {
                (Publish::Game, Protocol::Udp) => p.push(&format!("{path}/publish"), "game is TCP only for now; a UDP port stays inside the desktop"),
                (Publish::Web, Protocol::Udp) => p.push(&format!("{path}/publish"), "web needs a TCP port"),
                _ => {}
            }
            if let Some(env) = &port.env {
                p.check(ENV.is_match(env), &format!("{path}/env"), "must be an environment variable name");
            }
        }
    }

    /// The env names a recipe sets: in-desktop secrets, inputs and ports.
    /// Each once; inputs and ports leave `ZYDRA_*` and the desktop's own
    /// names alone.
    fn check_envs(&self, p: &mut Problems) {
        let mut envs = Vec::new();
        for credential in &self.credentials {
            if let Credential::InDesktop(secret) = credential {
                envs.push(secret.env.clone());
            }
        }
        let mut own = Vec::new();
        for (index, input) in self.inputs.iter().enumerate() {
            if let Some(env) = &input.env {
                own.push((format!("/inputs/{index}/env"), env.clone()));
            }
        }
        for (index, port) in self.ports.iter().enumerate() {
            own.push((format!("/ports/{index}/env"), port.env_name()));
        }
        for (path, env) in &own {
            if env.starts_with("ZYDRA_") {
                p.push(path, format_args!("{env} must not start with ZYDRA_"));
            } else if RESERVED_ENVS.contains(&env.as_str()) || env.starts_with("LD_") || API_KEY_PRESETS.iter().any(|preset| preset.env.contains(&env.as_str())) {
                p.push(path, format_args!("{env} is a name the desktop sets"));
            }
            envs.push(env.clone());
        }
        p.unique("/credentials, /inputs and /ports env", envs.iter().map(String::as_str));
    }

    fn check_files(&self, p: &mut Problems) {
        p.limit(&self.files, 0..=16, "/files");
        p.unique("/files path", self.files.iter().map(|file| file.path.as_str()));
        let known: HashSet<String> = self.inputs.iter().filter_map(|input| input.env.clone()).chain(self.ports.iter().map(|port| port.env_name())).collect();
        for (index, file) in self.files.iter().enumerate() {
            let path = format!("/files/{index}");
            let ok = file.path.len() <= 200 && file.path.split('/').all(|part| FILE_PART.is_match(part) && part != "." && part != "..");
            p.check(ok, &format!("{path}/path"), "must be a relative path of at most 200 characters, without . or .. parts");
            p.check(file.text.len() <= MAX_FILE_TEXT, &format!("{path}/text"), &format!("must be at most {MAX_FILE_TEXT} bytes"));
            match variables(&file.text) {
                Err(problem) => p.push(&format!("{path}/text"), problem),
                Ok(names) => {
                    for name in names {
                        let ok = known.contains(name) || (name.starts_with("ZYDRA_") && ENV.is_match(name));
                        p.check(ok, &format!("{path}/text"), &format!("names ${{{name}}}, which is not an input's env, a port's env or ZYDRA_*; write $${{ for a plain ${{"));
                    }
                }
            }
        }
    }

    fn check_services(&self, p: &mut Problems) {
        let names: HashMap<&str, usize> = self.services.iter().enumerate().map(|(index, service)| (service.name.as_str(), index)).collect();
        for (index, service) in self.services.iter().enumerate() {
            let path = format!("/services/{index}");
            if let Some(dir) = &service.dir {
                let ok = match dir.strip_prefix("data") {
                    Some("") => !self.data.is_empty(),
                    Some(rest) => rest.strip_prefix('/').is_some_and(|name| self.data.iter().any(|data| data == name)),
                    None => false,
                };
                p.check(ok, &format!("{path}/dir"), "must be data or data/<name> of a name under data");
            }
            if service.gpu {
                p.check(self.needs.gpu() != Gpu::None, &format!("{path}/gpu"), "needs needs.gpu optional or required");
            }
            p.limit(&service.after, 0..=16, &format!("{path}/after"));
            p.unique(&format!("{path}/after"), service.after.iter().map(String::as_str));
            for (after_index, after) in service.after.iter().enumerate() {
                let ok = after != &service.name && names.contains_key(after.as_str());
                p.check(ok, &format!("{path}/after/{after_index}"), &format!("{after} is not another service"));
            }
            if let Some(health) = &service.health {
                self.check_service_health(health, &format!("{path}/health"), p);
            }
        }
        if let Some(name) = self.after_cycle(&names) {
            p.push("/services after", format_args!("{name} waits for itself through other services"));
        }
    }

    /// A service whose `after` leads back to it, if any.
    fn after_cycle(&self, names: &HashMap<&str, usize>) -> Option<&str> {
        // 0 unvisited, 1 on the path, 2 done.
        fn visit(index: usize, recipe: &Recipe, names: &HashMap<&str, usize>, state: &mut [u8]) -> bool {
            match state[index] {
                1 => return true,
                2 => return false,
                _ => {}
            }
            state[index] = 1;
            for after in &recipe.services[index].after {
                if let Some(&next) = names.get(after.as_str())
                    && next != index
                    && visit(next, recipe, names, state)
                {
                    return true;
                }
            }
            state[index] = 2;
            false
        }
        let mut state = vec![0; self.services.len()];
        (0..self.services.len()).find(|&index| visit(index, self, names, &mut state)).map(|index| self.services[index].name.as_str())
    }

    fn check_service_health(&self, health: &ServiceHealth, path: &str, p: &mut Problems) {
        let count = usize::from(health.tcp.is_some()) + usize::from(health.http.is_some()) + usize::from(health.run.is_some());
        p.check(count == 1, path, "must have exactly one of tcp, http and run");
        let tcp_port = |name: &str| self.ports.iter().any(|port| port.name == name && port.protocol == Protocol::Tcp);
        if let Some(name) = &health.tcp {
            p.check(tcp_port(name), &format!("{path}/tcp"), &format!("{name} is not a TCP port under ports"));
        }
        if let Some(http) = &health.http {
            p.check(tcp_port(&http.port), &format!("{path}/http/port"), &format!("{} is not a TCP port under ports", http.port));
            p.check(HTTP_PATH.is_match(&http.path), &format!("{path}/http/path"), "must start with / and have no spaces, at most 200 characters");
        }
        if let Some(run) = &health.run {
            p.command(run, &format!("{path}/run"));
        }
        p.timeout(&health.timeout, health.timeout(), &format!("{path}/timeout"));
    }

    fn check_credentials(&self, p: &mut Problems) {
        p.limit(&self.credentials, 0..=8, "/credentials");
        let mut presets = Vec::new();
        let mut names = Vec::new();
        let mut envs = Vec::new();
        for (index, credential) in self.credentials.iter().enumerate() {
            let path = format!("/credentials/{index}");
            if let Some(help) = credential.help() {
                p.url(help, &["https"], &format!("{path}/help"));
            }
            let (name, hosts, slot) = match credential {
                Credential::Preset(preset) => {
                    presets.push(preset.preset);
                    continue;
                }
                Credential::InDesktop(secret) => {
                    p.check(ENV.is_match(&secret.env), &format!("{path}/env"), "must be an environment variable name");
                    envs.push(secret.env.as_str());
                    (&secret.name, None, None)
                }
                Credential::Header(custom) => (&custom.name, Some(&custom.hosts), Some(Slot::Header(custom.header.clone()))),
                Credential::Query(custom) => (&custom.name, Some(&custom.hosts), Some(Slot::Query(custom.param.clone()))),
            };
            names.push(name.as_str());
            p.check(
                CREDENTIAL_NAME.is_match(name) && valid_name(name),
                &format!("{path}/name"),
                "must be 1 to 40 letters, digits, spaces, -, _ or .",
            );
            if let Some(hosts) = hosts {
                p.limit(hosts, 1..=MAX_HOSTS, &format!("{path}/hosts"));
                p.unique(&format!("{path}/hosts"), hosts.iter().map(String::as_str));
                for (host_index, host) in hosts.iter().enumerate() {
                    p.check(valid_host(host), &format!("{path}/hosts/{host_index}"), &format!("{host} is not a public host name"));
                }
            }
            if let Some(slot) = slot {
                p.check(slot.valid(), &format!("{path}/{}", if matches!(slot, Slot::Header(_)) { "header" } else { "param" }), "is not a valid name");
            }
        }
        let mut seen = HashSet::new();
        for preset in presets {
            if !seen.insert(preset) {
                p.push("/credentials preset", format_args!("{preset:?} appears twice"));
            }
        }
        p.unique("/credentials name", names);
        p.unique("/credentials env", envs);
    }

    /// Recipes ask for credentials; they never carry one. `strings`: every
    /// string in the recipe with its JSON path.
    fn check_secrets(&self, strings: &[(String, &str)], p: &mut Problems) {
        for (path, text) in strings {
            if path == "/source" || path == "/icon" {
                continue;
            }
            if let Some(problem) = secret_problem(text, true) {
                p.push(path, format_args!("{problem}; recipes ask for credentials, never carry them"));
            }
        }
        if let Some(problem) = secret_problem(&self.source, false) {
            p.push("/source", format_args!("{problem}; recipes ask for credentials, never carry them"));
        }
        for line in self.source.lines().map(str::trim_start).filter(|line| line.starts_with('#')) {
            if let Some(problem) = secret_problem(line, true) {
                p.push("/source", format_args!("a comment {problem}"));
            }
        }
    }
}

/// No invisible or control characters (Unicode Cc or Cf) in any string, so
/// the launch screen shows what runs. `source` and a file's text may have
/// newlines but not tabs or carriage returns; the icon has its own rule
/// (`icon_problem`).
fn check_characters(strings: &[(String, &str)], p: &mut Problems) {
    for (path, text) in strings {
        let allowed: &[char] = match path.as_str() {
            "/icon" => continue,
            "/source" => &['\n'],
            path if path.starts_with("/files/") && path.ends_with("/text") => &['\n'],
            _ => &[],
        };
        if let Some(problem) = control_problem(text, allowed) {
            p.push(path, problem);
        }
    }
}

fn collect_strings<'a>(value: &'a serde_json::Value, path: String, out: &mut Vec<(String, &'a str)>) {
    match value {
        serde_json::Value::String(text) => out.push((path, text)),
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_strings(item, format!("{path}/{index}"), out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                collect_strings(item, format!("{path}/{key}"), out);
            }
        }
        _ => {}
    }
}

impl Catalog {
    /// Checks the catalog: version 1, ids sorted and unique, every recipe
    /// valid.
    pub fn validate(&self, shipped_tools: Option<&[String]>) -> Result<(), Invalid> {
        let mut problems = Vec::new();
        if self.version != CATALOG_VERSION {
            problems.push(format!("/version must be {CATALOG_VERSION}"));
        }
        for pair in self.recipes.windows(2) {
            if pair[0].id >= pair[1].id {
                problems.push(format!("/recipes {} and {} are not sorted by id, or repeat one", pair[0].id, pair[1].id));
            }
        }
        for (index, recipe) in self.recipes.iter().enumerate() {
            // A user recipe's state, data and ports are keyed `mine-<id>`.
            if recipe.id.starts_with("mine-") {
                problems.push(format!("/recipes/{index} ({})/id must not start with mine-, which names your own recipes", recipe.id));
            }
            if let Err(Invalid(lines)) = recipe.validate(shipped_tools) {
                problems.extend(lines.into_iter().map(|line| format!("/recipes/{index} ({}){line}", recipe.id)));
            }
            for (at, agent) in recipe.companion_of.iter().enumerate() {
                if self.get(agent).is_none() {
                    problems.push(format!("/recipes/{index} ({})/companion-of/{at} names {agent}, which is not in the catalog", recipe.id));
                }
            }
        }
        if !self.ranked.is_empty() {
            let mut ranked: Vec<&str> = self.ranked.iter().map(String::as_str).collect();
            ranked.sort_unstable();
            let ids: Vec<&str> = self.recipes.iter().map(|recipe| recipe.id.as_str()).collect();
            if ranked != ids {
                problems.push("/ranked must name every recipe exactly once".to_owned());
            }
        }
        if problems.is_empty() { Ok(()) } else { Err(Invalid(problems)) }
    }
}

/// The launch board's own stages (`ssh::launch_progress`): a progress label
/// of one of these would merge into that stage's row, or close every stage
/// before it (R171Review P3-5).
const BUILT_IN_STAGES: [&str; 6] = ["packages", "download", "setup", "service", "health", "ready"];

/// A progress `match`: text first, at most 120 characters, `{done}` and
/// `{total}` once each or `{percent}` once, and no other braces.
fn progress_pattern_ok(pattern: &str) -> bool {
    let count = |name: &str| pattern.matches(name).count();
    let (done, total, percent) = (count("{done}"), count("{total}"), count("{percent}"));
    let placeholders = done + total + percent;
    let shape = (done == 1 && total == 1 && percent == 0) || (done == 0 && total == 0 && percent == 1);
    shape
        && !pattern.starts_with('{')
        && pattern.len() <= 120
        && pattern.matches('{').count() == placeholders
        && pattern.matches('}').count() == placeholders
        && !pattern.chars().any(char::is_control)
}

#[cfg(test)]
mod progress_tests {
    use crate::ProgressLine;

    #[test]
    fn progress_lines_read_their_numbers_and_refuse_odd_patterns() {
        let line = |pattern: &str| ProgressLine { label: "mods".into(), pattern: pattern.into() };
        let mods = line("Downloading {done}/{total}");
        assert_eq!(mods.read("[12:00] Downloading 37/123 files"), Some((37, 123)));
        assert_eq!(mods.read("Downloading 124/123"), None, "done past total");
        assert_eq!(mods.read("Downloading x/123"), None);
        assert_eq!(mods.read("Uploading 3/4"), None);
        let world = line("Preparing spawn area: {percent}%");
        assert_eq!(world.read("[Server thread/INFO]: Preparing spawn area: 42%"), Some((42, 100)));
        assert_eq!(world.read("Preparing spawn area: 42"), None, "the text after the number must follow");
        for good in ["Downloading {done}/{total}", "Preparing spawn area: {percent}%"] {
            assert!(super::progress_pattern_ok(good), "{good}");
        }
        for bad in ["{done}/{total}", "x {done}", "x {done} {done} {total}", "x {percent} {done}/{total}", "x {other}", "x {percent} }", &format!("x {{percent}} {}", "y".repeat(120))] {
            assert!(!super::progress_pattern_ok(bad), "{bad}");
        }
    }

    /// A label may not name one of the launch board's own stages
    /// (R171Review P3-5); any other label passes.
    #[test]
    fn a_progress_label_may_not_name_a_built_in_stage() {
        let recipe = |label: &str| {
            crate::Recipe::from_yaml(&format!(
                "zydra-recipe: 2\nid: label-test\nname: Label test\nsummary: A test.\ncategory: coding\nneeds:\n  plan: any\nopen:\n  - terminal: echo hi\nprogress:\n  - label: {label}\n    match: \"Downloading {{done}}/{{total}}\"\n"
            ))
        };
        for label in super::BUILT_IN_STAGES {
            let Err(invalid) = recipe(label) else { panic!("{label} passed") };
            assert!(invalid.0.iter().any(|problem| problem.starts_with("/progress/0/label must not be a launch stage")), "{label}: {invalid}");
        }
        for label in ["mods", "world", "ready check"] {
            recipe(label).unwrap_or_else(|invalid| panic!("{label}: {invalid}"));
        }
    }
}
