//! What the host and the guest share: vsock ports, the panel's view of a
//! credential (never the secret), and the rules for names, hosts and slots.
use serde::{Deserialize, Serialize};

/// The keeper's credentials port on one host, asked in order: 7020 is the
/// production keeper's, 7021 the scratch keeper's (the devstats ports
/// 7010/7011 work the same way); `services.zydra.credsVsockPort` sets it.
/// Both keepers share the host kernel's CID space but keep separate CID
/// lease tables, so a guest's connection reaches either keeper. Each one
/// answers only a CID whose VM it runs now, with that VM's processes
/// alive (`VmManager::account_of_live_cid`), and closes any other
/// connection without a byte, so the guest asks the next port.
pub const HOST_PORTS: [u32; 2] = [7020, 7021];
/// The host name of the metadata API, sent in plain HTTP over the vsock
/// stream. Never resolvable: only the guest's own client uses it.
pub const META_HOST: &str = "zydra-creds";
/// The guest address configured credential hosts resolve to; the guest's
/// forwarder listens on port 443 there.
pub const GUEST_ADDRESS: [u8; 4] = [127, 0, 77, 1];
pub const MAX_NAME: usize = 40;
pub const MAX_HOSTS: usize = 8;
pub const MAX_SECRET: usize = 4096;
/// Real API keys and tokens are longer. The response scrub looks for a
/// secret's base64 forms, whose stable part is about 4/3 of this minus two
/// characters: shorter secrets would match ordinary text.
pub const MIN_SECRET: usize = 16;
/// Placeholders start with this after the secret's own prefix, so a log
/// line or a leaked file shows at once that it is not a real key.
pub const PLACEHOLDER_MARK: &str = "zydra-placeholder-";

/// Where the proxy puts a credential: a request header (`x-api-key`,
/// `authorization`, ...) or a query parameter. The guest sends the
/// placeholder there and the proxy swaps it for the secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Header(String),
    Query(String),
}

impl Slot {
    /// A header name is an RFC 9110 token in lower case; a query parameter
    /// is letters, digits, `-`, `_` and `.`.
    pub fn valid(&self) -> bool {
        let (name, extra): (&str, &[u8]) = match self {
            Self::Header(name) => (name, b"!#$%&'*+-.^_`|~"),
            Self::Query(name) => (name, b"-_."),
        };
        !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || extra.contains(&byte))
    }

    /// How the panel writes it: `x-api-key` or `?key`.
    pub fn label(&self) -> String {
        match self {
            Self::Header(name) => name.clone(),
            Self::Query(name) => format!("?{name}"),
        }
    }
}

/// One credential as the guest sees it. The secret never leaves the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialView {
    pub id: i64,
    pub name: String,
    /// The host names it is sent to, over HTTPS port 443 only.
    pub hosts: Vec<String>,
    pub slot: Slot,
    /// What tools in the guest are configured with, for example
    /// `ANTHROPIC_API_KEY`. Worthless anywhere but this account's desktop.
    /// For an OAuth sign-in: the access token's placeholder, which the
    /// token endpoint's answer carries to the guest.
    pub placeholder: String,
    /// Set for an OAuth sign-in kept on the host (see [`OAuth`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuth>,
}

impl CredentialView {
    /// Every name the guest must send to the proxy: the hosts and, for an
    /// OAuth sign-in, its token host.
    pub fn all_hosts(&self) -> impl Iterator<Item = &String> {
        self.hosts.iter().chain(self.oauth.as_ref().map(|oauth| &oauth.token_host))
    }
}

/// An OAuth sign-in whose tokens stay on the host. The guest's tool signs
/// in as usual; on `token_host` + `token_path` only, the proxy puts the
/// real refresh token in place of `refresh_placeholder` in a refresh
/// request, seals the tokens of a successful answer into the vault and
/// hands the tool placeholders instead. Later calls to the credential's
/// hosts carry the access placeholder, which the slot swap replaces.
/// Set only from host-side surfaces, sealed with the tokens, so the guest
/// cannot point the capture or the tokens anywhere else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuth {
    pub token_host: String,
    /// The exact request path, `/v1/oauth/token`; no query.
    pub token_path: String,
    /// When set, only exchanges that name this client are captured; any
    /// other client's exchange on the same endpoint passes untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    pub refresh_placeholder: String,
    /// The only request paths on the credential's hosts where the access
    /// token is put in: an entry ending in `/` is a prefix, any other an
    /// exact path, and a `*` segment stands for any one segment (an
    /// organization's id). Elsewhere the placeholder goes on as it is (and
    /// fails), so the token cannot reach an endpoint that mints a
    /// long-lived key or manages the account.
    pub api_paths: Vec<String>,
}

/// Most allowlist entries one sign-in may hold.
pub const MAX_API_PATHS: usize = 32;

/// A path of plain segments: it starts with `/`, has no empty, `.` or `..`
/// segment inside, and only unreserved characters and `/`, so no percent
/// escape, `;` or backslash can make the upstream read another path than
/// the allowlist matched.
pub fn plain_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else { return false };
    let segments: Vec<&str> = rest.split('/').collect();
    path.len() <= 256
        && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte))
        && !segments.iter().any(|segment| matches!(*segment, "." | ".."))
        // Only the last segment may be empty (a trailing `/`).
        && !segments[..segments.len() - 1].iter().any(|segment| segment.is_empty())
}

/// An allowlist entry: a plain path some of whose segments may be `*`,
/// though not the first, so an entry cannot open every API at once.
fn valid_entry(entry: &str) -> bool {
    let first_is_wildcard = entry.split('/').nth(1) == Some("*");
    let concrete: Vec<&str> = entry.split('/').map(|segment| if segment == "*" { "x" } else { segment }).collect();
    entry != "/" && !first_is_wildcard && plain_path(&concrete.join("/"))
}

/// Whether plain `path` matches allowlist `entry` segment by segment: `*`
/// matches one non-empty segment; an entry ending in `/` also matches
/// anything after it.
fn entry_matches(entry: &str, path: &str) -> bool {
    let (stem, prefix) = match entry.strip_suffix('/') {
        Some(stem) => (stem, true),
        None => (entry, false),
    };
    let mut have = path.split('/');
    for want in stem.split('/') {
        match have.next() {
            Some(segment) if segment == want || (want == "*" && !segment.is_empty()) => {}
            _ => return false,
        }
    }
    have.next().is_some() == prefix
}

impl OAuth {
    pub fn valid(&self) -> bool {
        let client_ok = self.client_id.as_ref().is_none_or(|id| !id.is_empty() && id.len() <= 128 && id.bytes().all(|byte| byte.is_ascii_graphic()));
        valid_host(&self.token_host)
            && plain_path(&self.token_path)
            && client_ok
            && self.refresh_placeholder.contains(PLACEHOLDER_MARK)
            && self.refresh_placeholder.len() <= 64
            && self.refresh_placeholder.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            && (1..=MAX_API_PATHS).contains(&self.api_paths.len())
            && self.api_paths.iter().all(|entry| valid_entry(entry))
    }

    /// Whether the access token may go with a request for `path` (the raw
    /// path, before any decoding). A path that is not plain never matches.
    pub fn allows(&self, path: &str) -> bool {
        plain_path(path) && self.api_paths.iter().any(|entry| entry_matches(entry, path))
    }

    /// This sign-in as the proxy uses it: one made from the Claude preset
    /// (its token endpoint and client) takes the preset's allowlist of
    /// this build, so a sign-in made before a Claude Code release called
    /// new endpoints works without signing in again, and a path taken out
    /// of the preset is taken out of every sign-in. The stored allowlist
    /// stays as it was sealed. Any other sign-in keeps its own.
    pub fn current(mut self) -> Self {
        let claude = OAuthSetup::claude();
        if (&self.token_host, &self.token_path, &self.client_id) == (&claude.token_host, &claude.token_path, &claude.client_id) {
            self.api_paths = claude.api_paths;
        }
        self
    }
}

/// What a host-side surface asks for to make an OAuth sign-in credential.
/// The placeholders are made from it; no token is needed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthSetup {
    pub name: String,
    pub token_host: String,
    pub token_path: String,
    pub client_id: Option<String>,
    /// Where the access token goes, and in which header (`authorization`
    /// for `Bearer`).
    pub hosts: Vec<String>,
    pub header: String,
    /// Known prefixes ([`placeholder_for`]) the placeholders keep, so the
    /// tool's format checks pass; empty for none.
    pub access_prefix: String,
    pub refresh_prefix: String,
    /// [`OAuth::api_paths`].
    pub api_paths: Vec<String>,
}

impl OAuthSetup {
    /// Claude Code's `/login` (2.1.325): tokens from
    /// `https://platform.claude.com/v1/oauth/token` for its public client,
    /// `Authorization: Bearer` on `api.anthropic.com`. The tool checks only
    /// that the access token starts with `sk-ant-oat`. The paths are what
    /// the binary calls for chat, models, the account's profile, usage and
    /// roles, Claude Code's settings, the Artifact tool (`/api/frame/`:
    /// types, publishing, reading, comments, sharing), the organization's
    /// skills list and the model list; never
    /// `/api/oauth/claude_cli/create_api_key`, other `/api/oauth/*` or
    /// organization endpoints (billing, credits, plugins, admin requests),
    /// files, vaults or batches.
    pub fn claude() -> Self {
        let api_paths = [
            "/v1/messages",
            "/v1/messages/count_tokens",
            "/v1/models",
            "/v1/models/",
            "/api/hello",
            "/api/oauth/profile",
            "/api/oauth/usage",
            "/api/oauth/claude_cli/roles",
            "/api/oauth/account/settings",
            "/api/claude_code/policy_limits",
            "/api/claude_code/settings",
            "/api/claude_code/organizations/metrics_enabled",
            "/api/frame/",
            "/api/oauth/organizations/*/skills/",
            "/api/organizations/*/model_selector/",
            "/api/model_selector/",
        ];
        Self {
            name: "Claude login".into(),
            token_host: "platform.claude.com".into(),
            token_path: "/v1/oauth/token".into(),
            client_id: Some("9d1c250a-e61b-44d9-88ed-5944d1962f5e".into()),
            hosts: vec!["api.anthropic.com".into()],
            header: "authorization".into(),
            access_prefix: "sk-ant-oat01-".into(),
            refresh_prefix: "sk-ant-ort01-".into(),
            api_paths: api_paths.iter().map(|path| (*path).to_owned()).collect(),
        }
    }

    /// The setup's placeholders, the access one first, from 32 random
    /// bytes.
    pub fn placeholders(&self, random: [u8; 32]) -> (String, String) {
        let (access, refresh) = random.split_at(16);
        (placeholder_for(&self.access_prefix, access.try_into().expect("16 bytes")), placeholder_for(&self.refresh_prefix, refresh.try_into().expect("16 bytes")))
    }

    /// The sign-in this setup makes, with its refresh placeholder.
    pub fn oauth(&self, refresh_placeholder: String) -> OAuth {
        OAuth {
            token_host: self.token_host.clone(),
            token_path: self.token_path.clone(),
            client_id: self.client_id.clone(),
            refresh_placeholder,
            api_paths: self.api_paths.clone(),
        }
    }
}

/// A known tool's API key, as the owner's host dialog offers it: the
/// credential's name, hosts and slot, and the environment variables the
/// guest sets to its placeholder so the tool picks it up unasked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiKeyPreset {
    /// The dialog's row and the credential's name.
    pub name: &'static str,
    pub hosts: &'static [&'static str],
    pub header: &'static str,
    pub env: &'static [&'static str],
}

/// The API keys the owner's host dialog adds. Each tool sends the key in
/// `header` (`authorization` carries `Bearer <key>` or `token <key>`; the
/// proxy swaps the placeholder inside the value). GitHub's covers the REST
/// and upload APIs that `gh` uses; `git push` over HTTPS sends Basic auth,
/// which the proxy cannot swap.
pub const API_KEY_PRESETS: [ApiKeyPreset; 3] = [
    ApiKeyPreset { name: "Anthropic API key", hosts: &["api.anthropic.com"], header: "x-api-key", env: &["ANTHROPIC_API_KEY"] },
    ApiKeyPreset { name: "OpenAI API key", hosts: &["api.openai.com"], header: "authorization", env: &["OPENAI_API_KEY"] },
    ApiKeyPreset { name: "GitHub token", hosts: &["api.github.com", "uploads.github.com"], header: "authorization", env: &["GH_TOKEN", "GITHUB_TOKEN"] },
];

impl ApiKeyPreset {
    pub fn hosts(&self) -> Vec<String> {
        self.hosts.iter().map(|host| (*host).to_owned()).collect()
    }

    pub fn slot(&self) -> Slot {
        Slot::Header(self.header.to_owned())
    }

    /// The preset a credential was made from: same hosts and header, and
    /// an API key rather than a sign-in.
    pub fn of(view: &CredentialView) -> Option<&'static ApiKeyPreset> {
        if view.oauth.is_some() {
            return None;
        }
        API_KEY_PRESETS.iter().find(|preset| view.slot == preset.slot() && view.hosts.iter().map(String::as_str).eq(preset.hosts.iter().copied()))
    }
}

/// `GET /v1/credentials` on the metadata API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialList {
    pub credentials: Vec<CredentialView>,
    /// The account's CA certificate, PEM. Its private key stays on the host.
    pub ca_pem: String,
}

pub fn valid_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed == name && name.chars().count() <= MAX_NAME && name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c))
}

/// A public DNS name: at least two labels of letters, digits and inner
/// hyphens, no IP literal (the last label has a letter), and no name that
/// only means something on a private network.
pub fn valid_host(host: &str) -> bool {
    const PRIVATE_SUFFIXES: [&str; 6] = [".local", ".localhost", ".internal", ".lan", ".home.arpa", ".zydra"];
    if host.len() > 253 || host != host.to_ascii_lowercase() || host == "localhost" {
        return false;
    }
    if PRIVATE_SUFFIXES.iter().any(|suffix| host.ends_with(suffix)) || host == META_HOST {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
        && labels.last().is_some_and(|tld| tld.bytes().any(|byte| byte.is_ascii_lowercase()))
}

/// A secret the proxy can put in a header: 16 to 4096 visible ASCII
/// characters, no spaces.
pub fn valid_secret(secret: &str) -> bool {
    (MIN_SECRET..=MAX_SECRET).contains(&secret.len()) && secret.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Secret prefixes a placeholder keeps, longest first. Only these: a
/// prefix cut from an unknown secret could carry some of its characters.
const KNOWN_PREFIXES: [&str; 12] = [
    "sk-ant-api03-", "sk-ant-oat01-", "sk-ant-ort01-", "github_pat_", "sk-proj-", "glpat-", "xoxb-", "ghp_", "gho_", "ghu_", "ghs_", "sk-",
];

/// A fresh placeholder for `secret`: its known prefix (`sk-ant-api03-`,
/// `ghp_`), the mark and 32 random hex digits. Tools that check a key's
/// prefix accept it.
pub fn placeholder_for(secret: &str, random: [u8; 16]) -> String {
    let prefix = KNOWN_PREFIXES.iter().find(|prefix| secret.starts_with(**prefix)).copied().unwrap_or("");
    let hex: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{prefix}{PLACEHOLDER_MARK}{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_claude_setup_makes_placeholders_its_format_check_accepts() {
        let setup = OAuthSetup::claude();
        let (access, refresh) = setup.placeholders([7; 32]);
        assert!(access.starts_with("sk-ant-oat01-zydra-placeholder-"), "{access}");
        assert!(refresh.starts_with("sk-ant-ort01-zydra-placeholder-"), "{refresh}");
        let oauth = setup.oauth(refresh);
        assert!(oauth.valid());
        assert!(!OAuth { token_path: "/token?x=1".into(), ..oauth.clone() }.valid());
        assert!(!OAuth { token_host: "localhost".into(), ..oauth.clone() }.valid());
        assert!(!OAuth { refresh_placeholder: "sk-ant-ort01-REAL".into(), ..oauth.clone() }.valid());
        assert!(!OAuth { api_paths: Vec::new(), ..oauth.clone() }.valid(), "an allowlist is required");
        assert!(!OAuth { api_paths: vec!["/".into()], ..oauth.clone() }.valid(), "not every path");
        // Chat, models and the profile take the token; minting a key, other
        // account endpoints and paths that could decode elsewhere do not.
        for allowed in ["/v1/messages", "/v1/messages/count_tokens", "/v1/models", "/v1/models/claude-opus-4-1", "/api/oauth/profile"] {
            assert!(oauth.allows(allowed), "{allowed}");
        }
        for refused in [
            "/api/oauth/claude_cli/create_api_key",
            "/api/oauth/organizations/x/overage_credit_grant",
            "/v1/organizations/api_keys",
            "/v1/messages/batches",
            "/v1/messages/../../api/oauth/claude_cli/create_api_key",
            "/v1/models/../../api/oauth/claude_cli/create_api_key",
            "/v1/models/%2e%2e/%2e%2e/api/oauth/claude_cli/create_api_key",
            "/v1/models//api",
            "/v1/models/x;y",
            "/V1/messages",
            "/v1/messages/",
        ] {
            assert!(!oauth.allows(refused), "{refused}");
        }
    }

    /// Claude Code 2.1.325's Artifact tool, its skills list and its model
    /// list send the sign-in's `Authorization: Bearer` to these paths
    /// (2026-12-08: HTTP 401 for the owner, the placeholder went on). The
    /// organization's id is one segment; a neighbouring organization
    /// endpoint, an extra segment or an empty one does not match.
    #[test]
    fn the_claude_allowlist_takes_artifacts_skills_and_the_model_list() {
        let oauth = OAuthSetup::claude().oauth("sk-ant-ort01-zydra-placeholder-00".into());
        assert!(oauth.valid());
        let org = "5b1f0c2e-9a7d-4e3b-8c61-0d2f4a6b8e10";
        for allowed in [
            "/api/frame/types".to_owned(),
            "/api/frame/types/slide-deck".to_owned(),
            "/api/frame/types/slide-deck/files/src/index.html".to_owned(),
            "/api/frame/types/slide-deck/create".to_owned(),
            "/api/frame/deploy/prepare".to_owned(),
            "/api/frame/frames".to_owned(),
            format!("/api/oauth/organizations/{org}/skills/list-skills"),
            format!("/api/oauth/organizations/{org}/skills/my-skill/download"),
            format!("/api/organizations/{org}/model_selector/cc"),
            "/api/model_selector/cc".to_owned(),
        ] {
            assert!(oauth.allows(&allowed), "{allowed}");
        }
        for refused in [
            "/api/frame".to_owned(),
            format!("/api/oauth/organizations/{org}/overage_credit_grant"),
            format!("/api/oauth/organizations/{org}/payment_method"),
            format!("/api/oauth/organizations/{org}/plugins/list-plugins"),
            format!("/api/oauth/organizations/{org}/skills"),
            format!("/api/organizations/{org}/reset_rate_limits"),
            format!("/api/organizations/{org}/model_selector_state/cc"),
            "/api/oauth/organizations//skills/list-skills".to_owned(),
            format!("/api/oauth/organizations/{org}/x/skills/list-skills"),
            "/api/oauth/organizations/../skills/list-skills".to_owned(),
            "/api/oauth/organizations/%2e%2e/skills/list-skills".to_owned(),
            "/api/frame/../oauth/claude_cli/create_api_key".to_owned(),
        ] {
            assert!(!oauth.allows(&refused), "{refused}");
        }
    }

    /// `*` stands for one non-empty segment, never the first, and only as a
    /// whole segment.
    #[test]
    fn a_wildcard_is_one_whole_segment() {
        let oauth = |entry: &str| OAuth {
            token_host: "platform.claude.com".into(),
            token_path: "/v1/oauth/token".into(),
            client_id: None,
            refresh_placeholder: "sk-ant-ort01-zydra-placeholder-00".into(),
            api_paths: vec![entry.into()],
        };
        for good in ["/a/*/b", "/a/*/b/", "/a/*", "/a/*/*/b"] {
            assert!(oauth(good).valid(), "{good}");
        }
        for bad in ["/*", "/*/a", "/a/b*/c", "/a/**/c", "/a/*x", "//*"] {
            assert!(!oauth(bad).valid(), "{bad}");
        }
        let exact = oauth("/a/*/b");
        assert!(exact.allows("/a/x/b"));
        for refused in ["/a/b", "/a//b", "/a/x/b/", "/a/x/y/b", "/a/x/bb", "/a/*/b"] {
            assert!(!exact.allows(refused), "{refused}");
        }
        let prefix = oauth("/a/*/b/");
        assert!(prefix.allows("/a/x/b/") && prefix.allows("/a/x/b/c/d"));
        assert!(!prefix.allows("/a/x/b") && !prefix.allows("/a/x/bc/d"));
    }

    /// A sign-in made before the allowlist grew follows the preset it was
    /// made from; one at the same endpoint for another client keeps its own.
    #[test]
    fn an_older_claude_sign_in_follows_the_preset_allowlist() {
        let claude = OAuthSetup::claude();
        let older = OAuth { api_paths: vec!["/v1/messages".into()], ..claude.oauth("sk-ant-ort01-zydra-placeholder-00".into()) };
        assert!(!older.allows("/api/frame/types"));
        let current = older.clone().current();
        assert_eq!(current.api_paths, claude.api_paths);
        assert!(current.allows("/api/frame/types"));
        assert_eq!(OAuth { api_paths: older.api_paths.clone(), ..current.clone() }, older, "only the allowlist changes");
        let other_client = OAuth { client_id: Some("another-app".into()), ..older.clone() };
        assert_eq!(other_client.clone().current(), other_client);
    }

    #[test]
    fn only_public_dns_names_are_hosts() {
        for good in ["api.anthropic.com", "api.github.com", "x-1.example.co.uk"] {
            assert!(valid_host(good), "{good}");
        }
        for bad in [
            "localhost", "127.0.0.1", "10.0.2.2", "[::1]", "api", "API.anthropic.com", "printer.local", "metadata.google.internal",
            "zydra-creds", "a..b", "-a.com", "a-.com", "evil.com:8443", "evil.com/path", "1.2.3.4", "foo.123",
        ] {
            assert!(!valid_host(bad), "{bad}");
        }
    }

    #[test]
    fn placeholders_keep_the_prefix_tools_check_and_say_what_they_are() {
        let random = [0xab; 16];
        let anthropic = placeholder_for("sk-ant-api03-REALSECRETVALUE", random);
        assert!(anthropic.starts_with("sk-ant-api03-zydra-placeholder-abab"), "{anthropic}");
        assert!(!anthropic.contains("REAL"));
        let github = placeholder_for("ghp_REALSECRET", random);
        assert!(github.starts_with("ghp_zydra-placeholder-"), "{github}");
        let bare = placeholder_for("REALSECRETVALUEXX", random);
        assert!(bare.starts_with(PLACEHOLDER_MARK) && !bare.contains("REAL"), "{bare}");
    }

    #[test]
    fn slots_and_secrets_that_could_split_a_header_are_refused() {
        assert!(Slot::Header("x-api-key".into()).valid());
        assert!(!Slot::Header("X-Api-Key".into()).valid());
        assert!(!Slot::Header("x-api-key\r\nevil".into()).valid());
        assert!(Slot::Query("key".into()).valid());
        assert!(!Slot::Query("k=v&x".into()).valid());
        assert!(valid_secret("sk-ant-api03-abc_DEF"));
        assert!(!valid_secret("abc\r\nx-evil: 1"));
        assert!(!valid_secret("has space"));
    }
}
