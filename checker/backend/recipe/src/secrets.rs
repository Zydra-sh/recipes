//! Values that look like a secret, invisible or control characters, and
//! icons outside the small SVG subset recipes may use. The same rules as
//! `frontend/scripts/recipes-catalog.mjs` (`secretReason`, `controlReason`,
//! `iconReason`).

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

const MAX_ICON_BYTES: usize = 32 * 1024;
const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// The elements an icon may use: shapes, groups, gradients, clips, masks,
/// and a title or description that is never drawn.
const ICON_ELEMENTS: &[&str] = &[
    "svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "defs", "linearGradient", "radialGradient", "stop", "clipPath",
    "mask", "title", "desc",
];
/// The attributes an icon may use: geometry and presentation only.
const ICON_ATTRIBUTES: &[&str] = &[
    "xmlns", "version", "viewBox", "preserveAspectRatio", "width", "height", "x", "y", "d", "cx", "cy", "r", "rx", "ry", "x1", "x2", "y1", "y2",
    "fx", "fy", "points", "offset", "fill", "fill-rule", "fill-opacity", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin",
    "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "stroke-opacity", "clip-rule", "clip-path", "clipPathUnits", "mask",
    "maskUnits", "maskContentUnits", "opacity", "transform", "stop-color", "stop-opacity", "gradientUnits", "gradientTransform",
    "spreadMethod", "id", "role", "aria-hidden",
];
/// The CSS functions an attribute value may call: colours, transforms, and
/// `url` only as `url(#id)`.
const ICON_FUNCTIONS: &[&str] = &["url", "rgb", "rgba", "hsl", "hsla", "translate", "scale", "rotate", "matrix", "skewx", "skewy"];

static CONTROL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}]").expect("a valid pattern"));
static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^&(amp|lt|gt|quot|apos|#[0-9]{1,7}|#x[0-9A-Fa-f]{1,6});").expect("a valid pattern"));
static LOCAL_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(#[A-Za-z0-9_.:-]+\)").expect("a valid pattern"));

static SECRET_PATTERNS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("an Anthropic key", r"sk-ant-[A-Za-z0-9_-]{8,}"),
        ("an OpenAI-style key", r"\bsk-(proj-)?[A-Za-z0-9_-]{20,}"),
        ("a GitHub token", r"\b(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}"),
        ("a GitHub token", r"\bgithub_pat_[A-Za-z0-9_]{20,}"),
        ("a GitLab token", r"\bglpat-[A-Za-z0-9_-]{20,}"),
        ("a Slack token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}"),
        ("an AWS access key", r"\bAKIA[0-9A-Z]{16}\b"),
        ("a Google API key", r"\bAIza[0-9A-Za-z_-]{35}"),
        ("a Telegram bot token", r"\b[0-9]{8,10}:[A-Za-z0-9_-]{35}\b"),
        ("a private key", r"-----BEGIN [A-Z ]*PRIVATE KEY"),
        ("a JSON web token", r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\."),
    ]
    .into_iter()
    .map(|(what, pattern)| (what, Regex::new(pattern).expect("a valid secret pattern")))
    .collect()
});
/// Only in values and comments: `secret: in-desktop` is a key, not a secret.
static ASSIGNMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(api[_-]?key|token|secret|password|passwd)["']?\s*[=:]\s*["']?[^\s"'$]{8,}"#).expect("a valid pattern"));
static BEARER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)bearer\s+[A-Za-z0-9._~+/-]{16,}").expect("a valid pattern"));

/// Why `text` looks like it holds a secret, or `None`. `assignments`: also
/// `token=...`-style text, for values and comments but not a whole file.
pub fn secret_problem(text: &str, assignments: bool) -> Option<String> {
    if let Some((what, _)) = SECRET_PATTERNS.iter().find(|(_, pattern)| pattern.is_match(text)) {
        return Some(format!("looks like {what}"));
    }
    if assignments && (ASSIGNMENT.is_match(text) || BEARER.is_match(text)) {
        return Some("looks like a secret assigned in place".to_owned());
    }
    // A URL's path segments are separate tokens: CDN paths (Modrinth's
    // `data/<id>/versions/<id>/file.jar`) run long with '/' inside, but
    // no one segment looks random. Elsewhere '/' stays inside a token, as
    // base64 secrets carry it.
    let random = text.split_whitespace().any(|word| {
        let url = word.trim_start_matches(['"', '\'', '(']).starts_with("https://") || word.trim_start_matches(['"', '\'', '(']).starts_with("http://");
        let token_char = |c: char| c.is_ascii_alphanumeric() || "+=_-".contains(c) || (c == '/' && !url);
        word.split(|c: char| !token_char(c)).any(|token| {
            token.len() >= 32
                && token.bytes().any(|byte| byte.is_ascii_lowercase())
                && token.bytes().any(|byte| byte.is_ascii_uppercase())
                && token.bytes().any(|byte| byte.is_ascii_digit())
                && entropy(token) >= 4.0
        })
    });
    random.then(|| "has a long random-looking string".to_owned())
}

fn entropy(token: &str) -> f64 {
    let mut counts: HashMap<u8, usize> = HashMap::new();
    for byte in token.bytes() {
        *counts.entry(byte).or_default() += 1;
    }
    let length = token.len() as f64;
    counts.values().map(|&count| count as f64 / length).map(|p| -p * p.log2()).sum()
}

/// Why `text` has an invisible or control character (Unicode Cc or Cf, such
/// as ESC, U+202E or U+200B) other than those in `allowed`, or `None`. Such
/// characters make text shown for approval read differently from what runs.
pub fn control_problem(text: &str, allowed: &[char]) -> Option<String> {
    let found = CONTROL.find_iter(text).filter_map(|found| found.as_str().chars().next()).find(|c| !allowed.contains(c))?;
    Some(format!("has the invisible or control character U+{:04X}", u32::from(found)))
}

/// Whether `c` is an invisible or control character (Unicode Cc or Cf):
/// ESC, bidi overrides, zero-width characters. Text from a desktop shown in
/// host chrome drops or replaces them.
pub fn is_invisible(c: char) -> bool {
    CONTROL.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Why an icon is not one recipes may use, or `None`. An icon is a small
/// SVG subset: the elements in `ICON_ELEMENTS`, the attributes in
/// `ICON_ATTRIBUTES`, comments, character references in text, and CSS
/// functions only from `ICON_FUNCTIONS`, `url` only as `url(#id)`. Nothing
/// in such an icon runs or loads anything, even inlined. The site and the
/// web app still show icons only as an `<img>`.
pub fn icon_problem(svg: &str) -> Option<String> {
    if svg.len() > MAX_ICON_BYTES {
        return Some(format!("is larger than {MAX_ICON_BYTES} bytes"));
    }
    if !svg.strip_prefix("<svg").is_some_and(|rest| rest.starts_with([' ', '\t', '\n', '\r', '/', '>'])) {
        return Some("must start with <svg".to_owned());
    }
    control_problem(svg, &['\t', '\n', '\r']).or_else(|| markup_problem(svg).err())
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// The XML name at the start of `text`, in ASCII, or "".
fn name_at(text: &str) -> &str {
    let start = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte == b':';
    let bytes = text.as_bytes();
    if !bytes.first().is_some_and(|&byte| start(byte)) {
        return "";
    }
    let length = bytes.iter().position(|&byte| !(start(byte) || byte.is_ascii_digit() || byte == b'.' || byte == b'-')).unwrap_or(bytes.len());
    &text[..length]
}

/// Reads the icon as XML and checks each tag, attribute and comment. Any
/// DOCTYPE, CDATA section or processing instruction is refused, so there
/// are no entities but the five XML ones.
fn markup_problem(svg: &str) -> Result<(), String> {
    let bytes = svg.as_bytes();
    let skip_spaces = |at: &mut usize| {
        let start = *at;
        while *at < bytes.len() && is_space(bytes[*at]) {
            *at += 1;
        }
        *at > start
    };
    let mut open: Vec<&str> = Vec::new();
    let mut at = 0;
    let mut done = false;
    while at < bytes.len() {
        let rest = &svg[at..];
        if done {
            if !is_space(bytes[at]) {
                return Err("has something after its closing </svg>".into());
            }
            at += 1;
            continue;
        }
        if bytes[at] != b'<' {
            let end = rest.find('<').map_or(bytes.len(), |index| at + index);
            if svg[at..end].match_indices('&').any(|(index, _)| !REFERENCE.is_match(&svg[at + index..])) {
                return Err("has an & that is not a character reference".into());
            }
            at = end;
            continue;
        }
        if let Some(body) = rest.strip_prefix("<!--") {
            let end = body.find("-->").ok_or("has a comment that does not end")?;
            let comment = &body[..end];
            // XML's rules, which also keep HTML from ending it elsewhere.
            if comment.contains("--") || comment.ends_with('-') || comment.starts_with('>') || comment.starts_with("->") {
                return Err("has a comment that is not plain XML".into());
            }
            at += 4 + end + 3;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            return Err("has a DOCTYPE, CDATA section or processing instruction".into());
        }
        if let Some(body) = rest.strip_prefix("</") {
            let name = name_at(body);
            at += 2 + name.len();
            skip_spaces(&mut at);
            if bytes.get(at) != Some(&b'>') {
                return Err(format!("has a broken closing tag </{name}"));
            }
            at += 1;
            if open.pop() != Some(name) {
                return Err(format!("closes <{name}> where it is not open"));
            }
            done = open.is_empty();
            continue;
        }
        let name = name_at(&rest[1..]);
        if name.is_empty() {
            return Err("has a < that does not start a tag".into());
        }
        if !ICON_ELEMENTS.contains(&name) {
            return Err(format!("has a <{name}> element, which icons may not use"));
        }
        at += 1 + name.len();
        let mut seen: Vec<&str> = Vec::new();
        loop {
            let spaced = skip_spaces(&mut at);
            match bytes.get(at) {
                None => return Err(format!("does not end its <{name}> tag")),
                Some(b'>') => {
                    at += 1;
                    open.push(name);
                    break;
                }
                Some(b'/') => {
                    if bytes.get(at + 1) != Some(&b'>') {
                        return Err(format!("has a / inside its <{name}> tag"));
                    }
                    at += 2;
                    done = open.is_empty();
                    break;
                }
                Some(_) => {}
            }
            let attribute = name_at(&svg[at..]);
            if !spaced || attribute.is_empty() {
                return Err(format!("has a stray character in its <{name}> tag"));
            }
            if !ICON_ATTRIBUTES.contains(&attribute) {
                return Err(format!("has the attribute {attribute} on <{name}>, which icons may not use"));
            }
            if seen.contains(&attribute) {
                return Err(format!("repeats the attribute {attribute} on <{name}>"));
            }
            seen.push(attribute);
            at += attribute.len();
            skip_spaces(&mut at);
            if bytes.get(at) != Some(&b'=') {
                return Err(format!("has the attribute {attribute} on <{name}> without a value"));
            }
            at += 1;
            skip_spaces(&mut at);
            let quote = match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => char::from(quote),
                _ => return Err(format!("has an unquoted value for {attribute} on <{name}>")),
            };
            let start = at + 1;
            let end = svg[start..].find(quote).map(|index| start + index).ok_or_else(|| format!("does not end the value of {attribute} on <{name}>"))?;
            value_problem(attribute, &svg[start..end]).map_err(|problem| format!("{problem} ({attribute} on <{name}>)"))?;
            at = end + 1;
        }
    }
    match open.last() {
        Some(name) => Err(format!("does not close <{name}>")),
        None => Ok(()),
    }
}

/// Checks one attribute value: no characters that could end or escape it,
/// and CSS functions only from `ICON_FUNCTIONS`.
fn value_problem(attribute: &str, value: &str) -> Result<(), String> {
    if value.contains(['<', '&', '"', '\'', '\\']) {
        return Err("has <, &, a quote or \\ in a value".into());
    }
    if attribute == "xmlns" && value != SVG_NS {
        return Err("has an xmlns other than SVG's".into());
    }
    for (paren, _) in value.match_indices('(') {
        let before = &value[..paren];
        let function = before[before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '-').len()..].to_ascii_lowercase();
        if !ICON_FUNCTIONS.contains(&function.as_str()) {
            return Err(format!("calls {function}() but icons may call only url(#id), colours and transforms"));
        }
        if function == "url" && !LOCAL_URL.is_match(&value[paren..]) {
            return Err("has a url() other than url(#id)".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_found_and_plain_text_is_not() {
        let anthropic = format!("sk-ant-api03-{}", "abcdEFGH1234".repeat(4));
        assert_eq!(secret_problem(&format!("export K={anthropic}"), true).as_deref(), Some("looks like an Anthropic key"));
        assert_eq!(secret_problem("123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw0", true).as_deref(), Some("looks like a Telegram bot token"));
        assert_eq!(secret_problem("bot --password=hunter2hunter2", true).as_deref(), Some("looks like a secret assigned in place"));
        assert_eq!(secret_problem("bot --password=hunter2hunter2", false), None);
        assert_eq!(secret_problem("Q3xT9mZpL2vR8nW4kY7bH1cF6dJ0sA5gUe", true).as_deref(), Some("has a long random-looking string"));
        // A random-looking string in a URL path segment is still found.
        assert_eq!(secret_problem("https://x.example/Q3xT9mZpL2vR8nW4kY7bH1cF6dJ0sA5gUe/f.jar", true).as_deref(), Some("has a long random-looking string"));
        for plain in [
            "hermes config set model.default claude-sonnet-5",
            "hermes gateway status | grep -q 'Gateway is running'",
            "git checkout 9fa147c9532c7b175335f6453a4dd7ad7e6473b2",
            "https://core.telegram.org/bots#how-do-i-create-a-bot",
            // Modrinth's CDN: long with '/' inside, no random segment (RecipeCatalogB).
            "https://cdn.modrinth.com/data/P7dR8mSH/versions/Wp6WkGEL/fabric-api-0.141.1%2B1.21.11.jar",
            "export TELEGRAM_BOT_TOKEN=$TELEGRAM_BOT_TOKEN",
            "secret: in-desktop",
        ] {
            assert_eq!(secret_problem(plain, plain != "secret: in-desktop"), None, "{plain}");
        }
    }

    #[test]
    fn invisible_and_control_characters_are_found() {
        for (text, code) in [("a\u{202e}b", "U+202E"), ("a\u{1b}[2Jb", "U+001B"), ("a\u{200b}b", "U+200B"), ("a\u{e0001}b", "U+E0001")] {
            assert_eq!(control_problem(text, &[]), Some(format!("has the invisible or control character {code}")), "{text:?}");
        }
        assert_eq!(control_problem("one\ntwo", &['\n']), None);
        assert!(control_problem("one\ttwo", &['\n']).is_some());
        assert_eq!(control_problem("Café bot ✓", &[]), None);
    }

    #[test]
    fn the_repository_icons_pass() {
        let recipes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../recipes");
        let mut count = 0;
        for entry in std::fs::read_dir(&recipes).unwrap() {
            let path = entry.unwrap().path().join("icon.svg");
            if let Ok(icon) = std::fs::read_to_string(&path) {
                assert_eq!(icon_problem(&icon), None, "{}", path.display());
                count += 1;
            }
        }
        assert!(count >= 2, "found {count} icons under {}", recipes.display());
    }

    #[test]
    fn icons_in_the_allowed_subset_pass() {
        let icon = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 8 8\">\n<!-- Source and licence. -->\n<title>A &amp; B</title>\
            <defs><linearGradient id=\"g\" x1=\"0\" y1=\"1\"><stop offset=\"0\" stop-color=\"rgb(1, 2, 3)\"/></linearGradient></defs>\
            <g transform=\"translate(0,8) scale(0.1,-0.1)\"><rect width='8' height='8' fill=\"url(#g)\" stroke-width=\"2\"/></g></svg>\n";
        assert_eq!(icon_problem(icon), None);
    }

    #[test]
    fn icons_outside_the_subset_are_refused() {
        for (bad, problem) in [
            // The review's three: script through <set>, a handler after a /, and a stylesheet import.
            (
                r#"<svg viewBox="0 0 8 8"><a><set attributeName="href" to="javascript:alert(1)"/><rect width="8" height="8"/></a></svg>"#,
                "has a <a> element",
            ),
            (r#"<svg viewBox="0 0 8 8"><animate/onbegin=alert(1) attributeName=x dur=1s></svg>"#, "has a <animate> element"),
            (r#"<svg viewBox="0 0 8 8"><style>@import "https://x.example/a.css"</style></svg>"#, "has a <style> element"),
            (r#"<svg><rect/onclick="alert(1)"/></svg>"#, "has a / inside its <rect> tag"),
            (r#"<svg><rect style="fill:red"/></svg>"#, "has the attribute style"),
            (r#"<svg><rect onload="alert(1)"/></svg>"#, "has the attribute onload"),
            (r##"<svg><use href="#a"/></svg>"##, "has a <use> element"),
            (r##"<svg><rect xlink:href="#a"/></svg>"##, "has the attribute xlink:href"),
            ("<svg><script>alert(1)</script></svg>", "has a <script> element"),
            ("<svg><foreignObject/></svg>", "has a <foreignObject> element"),
            (r#"<svg><rect fill="url(https://evil.example/a)"/></svg>"#, "has a url() other than url(#id)"),
            (r#"<svg><rect fill="url( #g)"/></svg>"#, "has a url() other than url(#id)"),
            (r#"<svg><rect mask="image(x)"/></svg>"#, "calls image()"),
            (r#"<svg><rect fill="ur\l(x)"/></svg>"#, "a quote or \\"),
            (r#"<svg><rect fill="&#117;rl(x)"/></svg>"#, "a quote or \\"),
            (r#"<svg xmlns="http://www.w3.org/1999/xhtml"/>"#, "xmlns other than SVG's"),
            (r#"<svg><rect width="1" width="2"/></svg>"#, "repeats the attribute width"),
            (r#"<svg><rect width=1/></svg>"#, "unquoted value"),
            ("<svg><!DOCTYPE x><rect/></svg>", "DOCTYPE"),
            ("<svg><![CDATA[x]]></svg>", "CDATA"),
            (r#"<?xml version="1.0"?><svg/>"#, "must start with <svg"),
            ("<svg>&x;</svg>", "not a character reference"),
            ("<svg><!-- a -- b --></svg>", "comment that is not plain XML"),
            ("<svg><!--> --></svg>", "comment that is not plain XML"),
            ("<svg><!-- open", "comment that does not end"),
            ("<svg><g></svg>", "closes <svg> where it is not open"),
            ("<svg><g>", "does not close <g>"),
            ("<svg/><rect/>", "after its closing </svg>"),
            ("<svg>\u{202e}</svg>", "U+202E"),
            ("<svgx/>", "must start with <svg"),
        ] {
            let found = icon_problem(bad);
            assert!(found.as_deref().is_some_and(|found| found.contains(problem)), "{bad}: {found:?}");
        }
    }
}
