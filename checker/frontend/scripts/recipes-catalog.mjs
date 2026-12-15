// The launch recipe catalog. Reads every recipes/<id>/zydra-recipe.yaml
// (and its optional icon.svg), checks each against
// recipes/schema/zydra-recipe-1.schema.json or -2 (by its zydra-recipe
// field) and the rules a schema cannot say, and writes one recipes.json:
// {version: 1, recipes: [...]} sorted by id. backend/recipe (Rust) reads
// that file and repeats every check. It also checks the templates
// `zydra recipe new` starts from (backend/recipe/templates).
//
//   node scripts/recipes-catalog.mjs
//       From ../recipes: writes src/generated/recipes.json (the site and the
//       web app import it) and public/recipes.json (served at /recipes.json),
//       and each recipe's icon as public/launch/icon/<id>.svg, which the
//       pages load as a file the browser keeps (components/launch/icons.ts)
//       instead of carrying every icon in every page. `npm run build` and
//       `npm run dev` run it first.
//   node scripts/recipes-catalog.mjs --recipes DIR --out FILE [--templates DIR]
//       Writes only FILE (nix/zydra-recipes.nix builds the catalog so).
//   node scripts/recipes-catalog.mjs --layout categories --recipes DIR --out FILE [--tools FILE] [--templates DIR]
//       The recipes repository's layout (recipes/SCHEMA.md "Categories and
//       maintainers"): DIR/<category>/category.yaml and
//       DIR/<category>/<id>/{zydra-recipe.yaml,icon.svg,README.md}. Its CI
//       and the host's rolling sync run it; then zydra-recipe-check.
//   --tools FILE
//       The shipped tools to check against, in place of DIR/shipped-tools.json
//       (the host passes its own release's list).
//   ZYDRA_RECIPES_CATALOG=FILE node scripts/recipes-catalog.mjs
//       Installs that prebuilt catalog (and its icons) in place of building
//       one: the site's Nix build, so the site, the guest image and the
//       front door carry the same store file.
//
// A recipe may name in `tools` only names from recipes/shipped-tools.json.
// That file is generated from the guest image (nix/guest-tools.nix
// shippedTools), and the image refuses to build while it names a tool the
// image does not ship.
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import Ajv from "ajv";
import { parseDocument } from "yaml";
import { AUDIENCES, facts, featureReason, markdownReason, rank } from "../src/components/launch/listing.mjs";

const here = import.meta.dirname;
const MAX_ICON_BYTES = 32 * 1024;
const SVG_NS = "http://www.w3.org/2000/svg";
const MAX_HEALTH_SECONDS = 600;
// backend/recipe MAX_RECIPE_TEXT.
const MAX_RECIPE_TEXT = 64 * 1024;
const RECIPE_FILE = "zydra-recipe.yaml";
const ICON_FILE = "icon.svg";
const PRIVATE_SUFFIXES = [".local", ".localhost", ".internal", ".lan", ".home.arpa", ".zydra"];

// Values that look like a secret. Recipes ask for credentials; they never
// carry one. The same list is in backend/recipe/src/secrets.rs.
const SECRET_PATTERNS = [
  ["an Anthropic key", /sk-ant-[A-Za-z0-9_-]{8,}/],
  ["an OpenAI-style key", /\bsk-(proj-)?[A-Za-z0-9_-]{20,}/],
  ["a GitHub token", /\b(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}/],
  ["a GitHub token", /\bgithub_pat_[A-Za-z0-9_]{20,}/],
  ["a GitLab token", /\bglpat-[A-Za-z0-9_-]{20,}/],
  ["a Slack token", /\bxox[abposr]-[A-Za-z0-9-]{10,}/],
  ["an AWS access key", /\bAKIA[0-9A-Z]{16}\b/],
  ["a Google API key", /\bAIza[0-9A-Za-z_-]{35}/],
  ["a Telegram bot token", /\b[0-9]{8,10}:[A-Za-z0-9_-]{35}\b/],
  ["a private key", /-----BEGIN [A-Z ]*PRIVATE KEY/],
  ["a JSON web token", /\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\./],
];
// Only in values and comments: `secret: in-desktop` is a key, not a secret.
const ASSIGNMENT_PATTERN = /(api[_-]?key|token|secret|password|passwd)["']?\s*[=:]\s*["']?[^\s"'$]{8,}/i;
const BEARER_PATTERN = /bearer\s+[A-Za-z0-9._~+/-]{16,}/i;
// Invisible or control characters: Unicode Cc and Cf (ESC, U+202E, U+200B).
// The schema's patterns refuse those in the BMP; this also covers the rest.
const CONTROL_PATTERN = /[\p{Cc}\p{Cf}]/gu;

// The icon subset, as in backend/recipe/src/secrets.rs. Elements: shapes,
// groups, gradients, clips, masks, and a title or description that is never
// drawn. Attributes: geometry and presentation only. CSS functions:
// colours, transforms, and `url` only as `url(#id)`.
const ICON_ELEMENTS = new Set([
  "svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "defs", "linearGradient", "radialGradient", "stop", "clipPath",
  "mask", "title", "desc",
]);
const ICON_ATTRIBUTES = new Set([
  "xmlns", "version", "viewBox", "preserveAspectRatio", "width", "height", "x", "y", "d", "cx", "cy", "r", "rx", "ry", "x1", "x2", "y1", "y2",
  "fx", "fy", "points", "offset", "fill", "fill-rule", "fill-opacity", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin",
  "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "stroke-opacity", "clip-rule", "clip-path", "clipPathUnits", "mask",
  "maskUnits", "maskContentUnits", "opacity", "transform", "stop-color", "stop-opacity", "gradientUnits", "gradientTransform",
  "spreadMethod", "id", "role", "aria-hidden",
]);
const ICON_FUNCTIONS = new Set(["url", "rgb", "rgba", "hsl", "hsla", "translate", "scale", "rotate", "matrix", "skewx", "skewy"]);
const XML_NAME = /[A-Za-z_:][A-Za-z0-9_:.-]*/y;
const REFERENCE = /&(amp|lt|gt|quot|apos|#[0-9]{1,7}|#x[0-9A-Fa-f]{1,6});/y;
const LOCAL_URL = /\(#[A-Za-z0-9_.:-]+\)/y;

/** Why `text` looks like it holds a secret, or null. */
export function secretReason(text, { assignments = true } = {}) {
  for (const [what, pattern] of SECRET_PATTERNS) {
    if (pattern.test(text)) return `looks like ${what}`;
  }
  if (assignments && (ASSIGNMENT_PATTERN.test(text) || BEARER_PATTERN.test(text))) {
    return "looks like a secret assigned in place";
  }
  // A URL's path segments are separate tokens (zydra_recipe::secrets does the same).
  for (const word of text.split(/\s+/)) {
    const url = /^["'(]*https?:\/\//.test(word);
    for (const token of word.split(url ? /[^A-Za-z0-9+=_-]+/ : /[^A-Za-z0-9+/=_-]+/)) {
      if (token.length >= 32 && /[a-z]/.test(token) && /[A-Z]/.test(token) && /[0-9]/.test(token) && entropy(token) >= 4) {
        return "has a long random-looking string";
      }
    }
  }
  return null;
}

function entropy(text) {
  const counts = new Map();
  for (const char of text) counts.set(char, (counts.get(char) ?? 0) + 1);
  let bits = 0;
  for (const count of counts.values()) {
    const p = count / text.length;
    bits -= p * Math.log2(p);
  }
  return bits;
}

/**
 * Why `text` has an invisible or control character (Unicode Cc or Cf)
 * other than those in `allowed`, or null. Such characters make text shown
 * for approval read differently from what runs.
 */
export function controlReason(text, allowed = "") {
  for (const [char] of text.matchAll(CONTROL_PATTERN)) {
    if (!allowed.includes(char)) {
      return `has the invisible or control character U+${char.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")}`;
    }
  }
  return null;
}

/**
 * Why an icon is not one recipes may use, or null. An icon is a small SVG
 * subset: the elements in ICON_ELEMENTS, the attributes in ICON_ATTRIBUTES,
 * comments, character references in text, and CSS functions only from
 * ICON_FUNCTIONS, `url` only as `url(#id)`. Nothing in such an icon runs or
 * loads anything, even inlined. The site and the web app still show icons
 * only as an <img>.
 */
export function iconReason(svg) {
  if (Buffer.byteLength(svg) > MAX_ICON_BYTES) return `is larger than ${MAX_ICON_BYTES} bytes`;
  if (!/^<svg[ \t\n\r/>]/.test(svg)) return "must start with <svg";
  return controlReason(svg, "\t\n\r") ?? markupReason(svg);
}

const isSpace = (char) => char === " " || char === "\t" || char === "\n" || char === "\r";

/** The XML name at `index` of `text`, in ASCII, or "". */
function nameAt(text, index) {
  XML_NAME.lastIndex = index;
  return XML_NAME.exec(text)?.[0] ?? "";
}

// Reads the icon as XML and checks each tag, attribute and comment. Any
// DOCTYPE, CDATA section or processing instruction is refused, so there are
// no entities but the five XML ones.
function markupReason(svg) {
  const open = [];
  let at = 0;
  let done = false;
  const skipSpaces = () => {
    const start = at;
    while (at < svg.length && isSpace(svg[at])) at++;
    return at > start;
  };
  while (at < svg.length) {
    if (done) {
      if (!isSpace(svg[at])) return "has something after its closing </svg>";
      at++;
      continue;
    }
    if (svg[at] !== "<") {
      let end = svg.indexOf("<", at);
      if (end < 0) end = svg.length;
      for (let amp = svg.indexOf("&", at); amp >= 0 && amp < end; amp = svg.indexOf("&", amp + 1)) {
        REFERENCE.lastIndex = amp;
        if (!REFERENCE.test(svg)) return "has an & that is not a character reference";
      }
      at = end;
      continue;
    }
    if (svg.startsWith("<!--", at)) {
      const end = svg.indexOf("-->", at + 4);
      if (end < 0) return "has a comment that does not end";
      const comment = svg.slice(at + 4, end);
      // XML's rules, which also keep HTML from ending it elsewhere.
      if (comment.includes("--") || comment.endsWith("-") || comment.startsWith(">") || comment.startsWith("->")) {
        return "has a comment that is not plain XML";
      }
      at = end + 3;
      continue;
    }
    if (svg.startsWith("<!", at) || svg.startsWith("<?", at)) return "has a DOCTYPE, CDATA section or processing instruction";
    if (svg.startsWith("</", at)) {
      const name = nameAt(svg, at + 2);
      at += 2 + name.length;
      skipSpaces();
      if (svg[at] !== ">") return `has a broken closing tag </${name}`;
      at++;
      if (open.pop() !== name) return `closes <${name}> where it is not open`;
      done = open.length === 0;
      continue;
    }
    const name = nameAt(svg, at + 1);
    if (!name) return "has a < that does not start a tag";
    if (!ICON_ELEMENTS.has(name)) return `has a <${name}> element, which icons may not use`;
    at += 1 + name.length;
    const seen = new Set();
    for (;;) {
      const spaced = skipSpaces();
      if (at >= svg.length) return `does not end its <${name}> tag`;
      if (svg[at] === ">") {
        at++;
        open.push(name);
        break;
      }
      if (svg[at] === "/") {
        if (svg[at + 1] !== ">") return `has a / inside its <${name}> tag`;
        at += 2;
        done = open.length === 0;
        break;
      }
      const attribute = nameAt(svg, at);
      if (!spaced || !attribute) return `has a stray character in its <${name}> tag`;
      if (!ICON_ATTRIBUTES.has(attribute)) return `has the attribute ${attribute} on <${name}>, which icons may not use`;
      if (seen.has(attribute)) return `repeats the attribute ${attribute} on <${name}>`;
      seen.add(attribute);
      at += attribute.length;
      skipSpaces();
      if (svg[at] !== "=") return `has the attribute ${attribute} on <${name}> without a value`;
      at++;
      skipSpaces();
      const quote = svg[at];
      if (quote !== '"' && quote !== "'") return `has an unquoted value for ${attribute} on <${name}>`;
      const end = svg.indexOf(quote, at + 1);
      if (end < 0) return `does not end the value of ${attribute} on <${name}>`;
      const reason = valueReason(attribute, svg.slice(at + 1, end));
      if (reason) return `${reason} (${attribute} on <${name}>)`;
      at = end + 1;
    }
  }
  return open.length ? `does not close <${open.at(-1)}>` : null;
}

// One attribute value: no characters that could end or escape it, and CSS
// functions only from ICON_FUNCTIONS.
function valueReason(attribute, value) {
  if (/[<&"'\\]/.test(value)) return "has <, &, a quote or \\ in a value";
  if (attribute === "xmlns" && value !== SVG_NS) return "has an xmlns other than SVG's";
  for (let paren = value.indexOf("("); paren >= 0; paren = value.indexOf("(", paren + 1)) {
    const name = /[A-Za-z0-9-]*$/.exec(value.slice(0, paren))[0].toLowerCase();
    if (!ICON_FUNCTIONS.has(name)) return `calls ${name}() but icons may call only url(#id), colours and transforms`;
    LOCAL_URL.lastIndex = paren;
    if (name === "url" && !LOCAL_URL.test(value)) return "has a url() other than url(#id)";
  }
  return null;
}

function hostReason(host) {
  return PRIVATE_SUFFIXES.some((suffix) => host.endsWith(suffix)) ? `${host} names a private network` : null;
}

function timeoutSeconds(timeout) {
  const value = Number(timeout.slice(0, -1));
  return timeout.endsWith("m") ? value * 60 : value;
}

function strings(value, path, out) {
  if (typeof value === "string") out.push([path, value]);
  else if (Array.isArray(value)) value.forEach((item, index) => strings(item, `${path}/${index}`, out));
  else if (value && typeof value === "object") for (const [key, item] of Object.entries(value)) strings(item, `${path}/${key}`, out);
  return out;
}

// The schemas always come from this checkout's recipes/schema, also for
// another recipe directory (backend/recipe's test recipes).
const validators = new Map();
function schemaValidator(format) {
  if (!validators.has(format)) {
    const schema = JSON.parse(readFileSync(join(here, `../../recipes/schema/zydra-recipe-${format}.schema.json`), "utf8"));
    validators.set(format, new Ajv({ allErrors: true, jsonPointers: true }).compile(schema));
  }
  return validators.get(format);
}

// A field at its default is left out, as backend/recipe's types serialize
// version 2's fields.
const some = (key, value, keep) => (keep ? { [key]: value } : {});
const nonEmpty = (key, list) => some(key, list, Array.isArray(list) && list.length > 0);
const present = (key, value) => some(key, value, value !== undefined && value !== null);

// The catalog's key order, which backend/recipe's types serialize in: the
// Rust round-trip test compares bytes. `maintainer`: a community recipe's
// "@login" (its README's front matter), else null and no key.
function normalize(recipe, icon, source, maintainer) {
  const credential = (item) =>
    "preset" in item
      ? { preset: item.preset, ...(item.help ? { help: item.help } : {}) }
      : "secret" in item
        ? { name: item.name, secret: item.secret, env: item.env, ...(item.help ? { help: item.help } : {}) }
        : {
            name: item.name,
            hosts: item.hosts,
            slot: item.slot,
            ...(item.slot === "header" ? { header: item.header } : { param: item.param }),
            ...(item.help ? { help: item.help } : {}),
          };
  const download = (item) => ({
    name: item.name,
    url: item.url,
    sha256: item.sha256,
    ...some("unpack", item.unpack, item.unpack !== undefined && item.unpack !== "none"),
    ...some("executable", true, item.executable === true),
  });
  const input = (item) => ({
    id: item.id,
    label: item.label,
    kind: item.kind,
    ...present("default", item.default),
    ...nonEmpty("choices", item.choices),
    ...present("min", item.min),
    ...present("max", item.max),
    ...present("env", item.env),
    ...present("help", item.help),
  });
  const file = (item) => ({ path: item.path, text: item.text, ...some("replace", true, item.replace === true) });
  const port = (item) => ({
    name: item.name,
    port: item.port,
    ...some("protocol", item.protocol, item.protocol !== undefined && item.protocol !== "tcp"),
    ...some("publish", item.publish, item.publish !== undefined && item.publish !== "none"),
    ...some("fixed", true, item.fixed === true),
    ...present("env", item.env),
  });
  const serviceHealth = (item) => ({
    ...present("tcp", item.tcp),
    ...(item.http ? { http: { port: item.http.port, path: item.http.path } } : {}),
    ...present("run", item.run),
    timeout: item.timeout,
  });
  const service = (item) => ({
    name: item.name,
    run: item.run,
    awake: item.awake,
    ...present("dir", item.dir),
    ...some("gpu", true, item.gpu === true),
    ...nonEmpty("after", item.after),
    ...(item.health ? { health: serviceHealth(item.health) } : {}),
    ...some("console", true, item.console === true),
  });
  const needs = recipe.needs;
  return {
    "zydra-recipe": recipe["zydra-recipe"],
    id: recipe.id,
    name: recipe.name,
    summary: recipe.summary,
    ...present("version", recipe.version),
    category: recipe.category,
    tags: recipe.tags ?? [],
    ...present("description", recipe.description),
    ...nonEmpty("notes", recipe.notes),
    ...present("docs", recipe.docs),
    ...nonEmpty("features", recipe.features),
    ...(recipe.audience ? { audience: Object.fromEntries(AUDIENCES.map((axis) => [axis, recipe.audience[axis]])) } : {}),
    ...present("popularity", recipe.popularity),
    needs: { plan: needs.plan, ...present("gpu", needs.gpu), ...present("memory-mb", needs["memory-mb"]), ...present("disk-mb", needs["disk-mb"]) },
    tools: recipe.tools ?? [],
    ...nonEmpty("packages", (recipe.packages ?? []).map((item) => (typeof item === "string" ? item : { attr: item.attr, unfree: item.unfree, licence: item.licence }))),
    ...nonEmpty("downloads", (recipe.downloads ?? []).map(download)),
    credentials: (recipe.credentials ?? []).map(credential),
    ...nonEmpty("model-signin", recipe["model-signin"]),
    ...nonEmpty("companion-of", recipe["companion-of"]),
    ...nonEmpty("inputs", (recipe.inputs ?? []).map(input)),
    setup: recipe.setup ?? [],
    ...(recipe.login ? { login: { user: recipe.login.user, ...nonEmpty("create", recipe.login.create) } } : {}),
    ...nonEmpty("data", recipe.data),
    ...nonEmpty("files", (recipe.files ?? []).map(file)),
    ...nonEmpty("ports", (recipe.ports ?? []).map(port)),
    services: (recipe.services ?? []).map(service),
    ...nonEmpty("upgrade", recipe.upgrade),
    ...nonEmpty("cleanup", recipe.cleanup),
    open: recipe.open ?? [],
    ...nonEmpty("ready", recipe.ready),
    ...(recipe.health ? { health: { run: recipe.health.run, timeout: recipe.health.timeout } } : {}),
    ...(recipe.progress?.length ? { progress: recipe.progress.map((line) => ({ label: line.label, match: line.match })) } : {}),
    facts: facts(recipe),
    ...(icon === null ? {} : { icon }),
    ...(maintainer === null ? {} : { maintainer }),
    source,
  };
}

const ENV = /^[A-Z_][A-Z0-9_]{0,63}$/;
const MAX_FILE_TEXT = 16 * 1024;
const MAX_NUMBER = 1_000_000_000;
const MAX_INPUT_TEXT = 200;
// Environment variables the desktop sets for every program, and the
// credential presets' (backend/creds wire.rs API_KEY_PRESETS). The same
// lists are in backend/recipe/src/validate.rs.
const RESERVED_ENVS = [
  "PATH", "HOME", "USER", "LOGNAME", "SHELL", "PWD", "TERM", "LANG", "TMPDIR", "DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR",
  "DBUS_SESSION_BUS_ADDRESS", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GH_TOKEN", "GITHUB_TOKEN",
];

/**
 * The names `text` refers to with `${NAME}` ($${ is a plain ${). Returns
 * {names, error}. The same rule as backend/recipe/src/inputs.rs.
 */
export function variables(text) {
  const names = [];
  for (let at = text.indexOf("$"); at >= 0; at = text.indexOf("$", at)) {
    if (text.startsWith("$${", at)) {
      at += 3;
    } else if (text.startsWith("${", at)) {
      const end = text.indexOf("}", at + 2);
      if (end < 0) return { names, error: "has a ${ without its }" };
      const name = text.slice(at + 2, end);
      if (!ENV.test(name)) return { names, error: `has \${${name}}, which is not an environment variable name` };
      names.push(name);
      at = end + 1;
    } else {
      at += 1;
    }
  }
  return { names, error: null };
}

const portEnv = (port) => port.env ?? `PORT_${port.name.toUpperCase().replaceAll("-", "_")}`;

// backend/creds wire.rs valid_host: a public DNS name.
function publicHost(host) {
  if (host.length > 253 || host !== host.toLowerCase() || host === "localhost" || hostReason(host)) return false;
  const labels = host.split(".");
  return (
    labels.length >= 2 &&
    labels.every((label) => label.length > 0 && label.length <= 63 && !label.startsWith("-") && !label.endsWith("-") && /^[a-z0-9-]+$/.test(label)) &&
    /[a-z]/.test(labels.at(-1))
  );
}

function webAddress(text) {
  try {
    const url = new URL(text);
    return (url.protocol === "http:" || url.protocol === "https:") && url.hostname !== "" && /^https?:\/\//.test(text) && text.length <= 300;
  } catch {
    return false;
  }
}

// An input's default as text (backend/recipe Input::default_text).
function defaultText(input) {
  if (input.default !== undefined) return String(input.default);
  if (input.kind === "number") return String(Math.min(Math.max(0, input.min ?? -Infinity), Math.max(input.max ?? Infinity, input.min ?? -Infinity)));
  if (input.kind === "choice") return input.choices?.[0] ?? "";
  return input.kind === "toggle" ? "false" : "";
}

// Why `value` is not one the input takes, or null (Input::check).
function inputReason(input, value) {
  if (input.kind === "text") {
    if ([...value].length > MAX_INPUT_TEXT || /[\n\r]/.test(value)) return `must be one line of at most ${MAX_INPUT_TEXT} characters`;
    const secret = secretReason(value);
    return controlReason(value) ?? (secret ? `${secret}; settings are not secrets, a recipe asks for those as credentials` : null);
  }
  if (input.kind === "number") {
    if (!/^-?[0-9]{1,10}$/.test(value)) return "must be a whole number";
    const min = input.min ?? -MAX_NUMBER;
    const max = input.max ?? MAX_NUMBER;
    return Number(value) < min || Number(value) > max ? `must be ${min} to ${max}` : null;
  }
  if (input.kind === "choice") return (input.choices ?? []).includes(value) ? null : `must be one of ${(input.choices ?? []).join(", ")}`;
  return ["true", "false", "on", "off", "yes", "no"].includes(value) ? null : "must be on or off";
}

// Version 2's rules the schema cannot say, as backend/recipe/src/validate.rs
// check_format_2.
function checkFormat2(recipe, errors, unique) {
  const ports = recipe.ports ?? [];
  const services = recipe.services ?? [];
  const data = recipe.data ?? [];
  const inputs = recipe.inputs ?? [];
  if (recipe.needs.plan === "gpu" && recipe.needs.gpu !== undefined && recipe.needs.gpu !== "required") {
    errors.push("/needs/gpu must be required when the plan is gpu");
  }
  const gpu = recipe.needs.plan === "gpu" ? "required" : (recipe.needs.gpu ?? "none");
  (recipe["companion-of"] ?? []).forEach((agent, index) => {
    if (agent === recipe.id) errors.push(`/companion-of/${index} must be another recipe's id`);
  });
  const packages = recipe.packages ?? [];
  unique("/packages", packages.map((item) => (typeof item === "string" ? item : item.attr)));
  packages.forEach((item, index) => {
    const [name, path] = typeof item === "string" ? [item, `/packages/${index}`] : [item.attr, `/packages/${index}/attr`];
    if (name.split(".").some((part) => part === "")) errors.push(`${path} must be a Nixpkgs attribute path like jdk21_headless or python312Packages.flask`);
  });
  const consoles = services.filter((item) => item.console === true).length;
  if (consoles > 0 && (recipe.open ?? []).length + consoles > 8) errors.push("/open must have at most 8 windows, each console service's counted");
  const downloads = recipe.downloads ?? [];
  unique("/downloads name", downloads.map((item) => item.name));
  downloads.forEach((item, index) => {
    const host = URL.canParse(item.url) ? new URL(item.url).hostname : "";
    if (!publicHost(host)) errors.push(`/downloads/${index}/url ${host} is not a public host name`);
    if (item.executable && (item.unpack ?? "none") !== "none") errors.push(`/downloads/${index}/executable only applies when unpack is none`);
  });
  unique("/inputs id", inputs.map((item) => item.id));
  inputs.forEach((item, index) => {
    const path = `/inputs/${index}`;
    if (item.kind === "choice" && !item.choices?.length) errors.push(`${path}/choices must have 1 to 32 items`);
    if (item.kind !== "choice" && item.choices !== undefined && item.choices.length) errors.push(`${path}/choices is only for kind choice`);
    for (const bound of ["min", "max"]) {
      if (item[bound] !== undefined && item.kind !== "number") errors.push(`${path}/${bound} is only for kind number`);
    }
    if (item.min !== undefined && item.max !== undefined && item.min > item.max) errors.push(`${path}/max must not be less than min`);
    const type = typeof item.default;
    const matches =
      item.default === undefined ||
      (type === "string" && (item.kind === "text" || item.kind === "choice")) ||
      (type === "number" && item.kind === "number") ||
      (type === "boolean" && item.kind === "toggle");
    const reason = matches ? inputReason(item, defaultText(item)) : "does not match the kind";
    if (reason) errors.push(`${path}/default ${reason}`);
  });
  unique("/ports name", ports.map((item) => item.name));
  unique("/ports port", ports.map((item) => `${item.port}/${item.protocol ?? "tcp"}`));
  ports.forEach((item, index) => {
    if ((item.protocol ?? "tcp") !== "udp") return;
    if (item.publish === "game") errors.push(`/ports/${index}/publish game is TCP only for now; a UDP port stays inside the desktop`);
    if (item.publish === "web") errors.push(`/ports/${index}/publish web needs a TCP port`);
  });
  // Env names: in-desktop secrets, inputs and ports, each once.
  const envs = (recipe.credentials ?? []).filter((item) => item.secret).map((item) => item.env);
  const own = [
    ...inputs.flatMap((item, index) => (item.env ? [[`/inputs/${index}/env`, item.env]] : [])),
    ...ports.map((item, index) => [`/ports/${index}/env`, portEnv(item)]),
  ];
  for (const [path, env] of own) {
    if (env.startsWith("ZYDRA_")) errors.push(`${path} ${env} must not start with ZYDRA_`);
    else if (RESERVED_ENVS.includes(env) || env.startsWith("LD_")) errors.push(`${path} ${env} is a name the desktop sets`);
    envs.push(env);
  }
  unique("/credentials, /inputs and /ports env", envs);
  const known = new Set([...inputs.filter((item) => item.env).map((item) => item.env), ...ports.map(portEnv)]);
  const files = recipe.files ?? [];
  unique("/files path", files.map((item) => item.path));
  files.forEach((item, index) => {
    const path = `/files/${index}`;
    if (item.path.split("/").some((part) => part === "." || part === "..")) errors.push(`${path}/path must be a relative path of at most 200 characters, without . or .. parts`);
    if (Buffer.byteLength(item.text) > MAX_FILE_TEXT) errors.push(`${path}/text must be at most ${MAX_FILE_TEXT} bytes`);
    const { names, error } = variables(item.text);
    if (error) errors.push(`${path}/text ${error}`);
    for (const name of names) {
      if (!known.has(name) && !name.startsWith("ZYDRA_")) {
        errors.push(`${path}/text names \${${name}}, which is not an input's env, a port's env or ZYDRA_*; write $\${ for a plain \${`);
      }
    }
  });
  const serviceNames = services.map((item) => item.name);
  const tcpPort = (name) => ports.some((item) => item.name === name && (item.protocol ?? "tcp") === "tcp");
  services.forEach((item, index) => {
    const path = `/services/${index}`;
    if (item.dir !== undefined) {
      const ok = item.dir === "data" ? data.length > 0 : data.includes(item.dir.slice("data/".length));
      if (!ok) errors.push(`${path}/dir must be data or data/<name> of a name under data`);
    }
    if (item.gpu && gpu === "none") errors.push(`${path}/gpu needs needs.gpu optional or required`);
    (item.after ?? []).forEach((after, afterIndex) => {
      if (after === item.name || !serviceNames.includes(after)) errors.push(`${path}/after/${afterIndex} ${after} is not another service`);
    });
    const health = item.health;
    if (!health) return;
    if (["tcp", "http", "run"].filter((key) => health[key] !== undefined).length !== 1) errors.push(`${path}/health must have exactly one of tcp, http and run`);
    if (health.tcp !== undefined && !tcpPort(health.tcp)) errors.push(`${path}/health/tcp ${health.tcp} is not a TCP port under ports`);
    if (health.http && !tcpPort(health.http.port)) errors.push(`${path}/health/http/port ${health.http.port} is not a TCP port under ports`);
    if (timeoutSeconds(health.timeout) > MAX_HEALTH_SECONDS) errors.push(`${path}/health/timeout is longer than ${MAX_HEALTH_SECONDS / 60}m`);
  });
  // services.after: no service waits for itself through others.
  const state = new Map();
  const visit = (name) => {
    if (state.get(name) === 1) return true;
    if (state.get(name) === 2) return false;
    state.set(name, 1);
    const service = services.find((item) => item.name === name);
    const cycle = (service?.after ?? []).some((after) => after !== name && serviceNames.includes(after) && visit(after));
    state.set(name, 2);
    return cycle;
  };
  const looping = serviceNames.find((name) => visit(name));
  if (looping !== undefined) errors.push(`/services after ${looping} waits for itself through other services`);
  if (!recipe.health && !services.every((item) => item.health)) errors.push("/health is required unless every service has its own");
  const envOfPorts = ports.map(portEnv);
  (recipe.open ?? []).forEach((item, index) => {
    if (item.website === undefined) return;
    const path = `/open/${index}/website`;
    const { names, error } = variables(item.website);
    if (error) return errors.push(`${path} ${error}`);
    for (const name of names) if (!envOfPorts.includes(name)) errors.push(`${path} names \${${name}}, which is not a port's env`);
    if (!webAddress(item.website.replace(/\$\{[A-Z0-9_]+\}/g, "20000"))) errors.push(`${path} must be a http or https address of at most 300 characters`);
  });
}

/**
 * One recipe from its YAML text. Returns {recipe, errors}: recipe is the
 * catalog entry when errors is empty. `dirName`: the id it must have.
 * `listed`: a catalog recipe, which must have its listing (features,
 * audience and popularity; recipes/SCHEMA.md). `maintainer`: a community
 * recipe's "@login", already checked (`readmeFrontMatter`).
 */
export function checkRecipe(source, { dirName, tools, icon = null, listed = false, maintainer = null }) {
  const errors = [];
  const doc = parseDocument(source, { prettyErrors: false, uniqueKeys: true });
  for (const error of [...doc.errors, ...doc.warnings]) errors.push(`YAML: ${error.message}`);
  if (errors.length) return { recipe: null, errors };
  const recipe = doc.toJS();
  const format = recipe?.["zydra-recipe"];
  if (format !== 1 && format !== 2) return { recipe: null, errors: ["/zydra-recipe must be 1 or 2"] };
  const validate = schemaValidator(format);
  if (!validate(recipe)) {
    for (const error of validate.errors) {
      const where = error.dataPath || "/";
      const extra = error.params?.additionalProperty ? ` (${error.params.additionalProperty})` : "";
      errors.push(`${where} ${error.message}${extra}`);
    }
    return { recipe: null, errors };
  }
  // A whole number YAML wrote without quotes.
  if (typeof recipe.version === "number") recipe.version = String(recipe.version);
  if (recipe.id !== dirName) errors.push(`/id ${recipe.id} must match its directory, recipes/${dirName}`);
  for (const tool of recipe.tools ?? []) {
    if (!tools.includes(tool)) errors.push(`/tools ${tool} is not a tool the desktop ships (recipes/shipped-tools.json)`);
  }
  const unique = (label, values) => {
    const seen = new Set();
    for (const value of values) {
      if (seen.has(value)) errors.push(`${label} ${value} appears twice`);
      seen.add(value);
    }
  };
  const credentials = recipe.credentials ?? [];
  unique("/credentials preset", credentials.filter((item) => item.preset).map((item) => item.preset));
  unique("/credentials name", credentials.filter((item) => item.name).map((item) => item.name));
  unique("/credentials env", credentials.filter((item) => item.env).map((item) => item.env));
  unique("/services name", (recipe.services ?? []).map((service) => service.name));
  for (const item of credentials) {
    for (const host of item.hosts ?? []) {
      const reason = hostReason(host);
      if (reason) errors.push(`/credentials ${reason}`);
    }
  }
  if (recipe.health && timeoutSeconds(recipe.health.timeout) > MAX_HEALTH_SECONDS) errors.push(`/health/timeout is longer than ${MAX_HEALTH_SECONDS / 60}m`);
  if (recipe.login && !(recipe.services ?? []).length) errors.push("/login needs a service: the login belongs to an app the recipe runs");
  if (format === 2) checkFormat2(recipe, errors, unique);
  checkListing(recipe, errors, listed);
  if (Buffer.byteLength(source) > MAX_RECIPE_TEXT) errors.push(`the file must be at most ${MAX_RECIPE_TEXT} bytes`);
  // No invisible or control characters, so the launch screen shows what
  // runs. The file and a file's text may have newlines but not tabs or
  // carriage returns.
  for (const [path, value] of strings(recipe, "", [])) {
    const control = controlReason(value, /^\/files\/[0-9]+\/text$/.test(path) ? "\n" : "");
    if (control) errors.push(`${path} ${control}`);
    const reason = secretReason(value);
    if (reason) errors.push(`${path} ${reason}; recipes ask for credentials, never carry them`);
  }
  const sourceControl = controlReason(source, "\n");
  if (sourceControl) errors.push(`the file ${sourceControl}`);
  // The whole text too: a secret in a comment would ship in `source`.
  const textReason = secretReason(source, { assignments: false });
  if (textReason) errors.push(`the file ${textReason}; recipes ask for credentials, never carry them`);
  for (const line of source.split("\n")) {
    const comment = line.trimStart();
    if (comment.startsWith("#") && secretReason(comment)) errors.push(`a comment ${secretReason(comment)}`);
  }
  if (icon !== null) {
    const reason = iconReason(icon);
    if (reason) errors.push(`${ICON_FILE} ${reason}`);
  }
  return { recipe: errors.length ? null : normalize(recipe, icon, source, maintainer), errors };
}

// The listing's rules a schema cannot say (backend/recipe validate.rs
// check_listing): features the fields back, an audience that names a
// crowd, Markdown with inline marks and https links only.
function checkListing(recipe, errors, listed) {
  if (listed) {
    for (const field of ["features", "audience", "popularity"]) {
      if (recipe[field] === undefined) errors.push(`/${field} is required in the catalog (recipes/SCHEMA.md)`);
    }
  }
  for (const feature of recipe.features ?? []) {
    const reason = featureReason(recipe, feature);
    if (reason) errors.push(`/features ${feature} ${reason}`);
  }
  if (recipe.audience && AUDIENCES.every((axis) => recipe.audience[axis] === 0)) errors.push("/audience must be above 0 for at least one crowd");
  const lines = [["/description", recipe.description], ...(recipe.notes ?? []).map((note, index) => [`/notes/${index}`, note])];
  for (const [path, text] of lines) {
    const reason = text === undefined ? null : markdownReason(text);
    if (reason) errors.push(`${path} ${reason}`);
  }
}

/**
 * The templates `zydra recipe new` starts from (backend/recipe/templates/
 * <name>/zydra-recipe.yaml and icon.svg, built into the Rust crate). Each
 * must check like a recipe whose id is its name. Returns the errors.
 */
export function checkTemplates(templatesDir, tools) {
  const errors = [];
  for (const entry of readdirSync(templatesDir).sort()) {
    const dir = join(templatesDir, entry);
    if (!statSync(dir).isDirectory()) continue;
    const files = readdirSync(dir);
    for (const file of [RECIPE_FILE, ICON_FILE]) {
      if (!files.includes(file)) errors.push(`templates/${entry}: no ${file}`);
    }
    if (!files.includes(RECIPE_FILE)) continue;
    const icon = files.includes(ICON_FILE) ? readFileSync(join(dir, ICON_FILE), "utf8") : null;
    const result = checkRecipe(readFileSync(join(dir, RECIPE_FILE), "utf8"), { dirName: entry, tools, icon });
    errors.push(...result.errors.map((error) => `templates/${entry}/${RECIPE_FILE}: ${error}`));
  }
  return errors;
}

/** The shipped tools in `file`, named `label` in errors. Returns {tools, error}. */
export function readTools(file, label = file) {
  let tools;
  try {
    tools = JSON.parse(readFileSync(file, "utf8"));
  } catch (error) {
    return { tools: null, error: `${label}: ${error.code === "ENOENT" ? "no such file" : error.message}` };
  }
  if (!Array.isArray(tools) || !tools.every((tool) => typeof tool === "string")) {
    return { tools: null, error: `${label}: must be a list of names` };
  }
  return { tools, error: null };
}

/**
 * Every recipe under `recipesDir`. Returns {catalog, errors}. `layout`:
 * "flat" (recipes/<id>, this repository's recipes/) or "categories" (the
 * recipes repository's <category>/<id>, `categoryRecipes`). `tools`: the
 * shipped tools' file, else recipesDir/shipped-tools.json.
 */
export function buildCatalog(recipesDir, { layout = "flat", tools: toolsFile = null } = {}) {
  if (layout !== "flat" && layout !== "categories") return { catalog: null, errors: [`--layout ${layout}: must be flat or categories`] };
  const { tools, error } = readTools(toolsFile ?? join(recipesDir, "shipped-tools.json"), toolsFile ?? "shipped-tools.json");
  if (error) return { catalog: null, errors: [error] };
  const errors = [];
  // Each recipe with the folder errors name it by.
  const found = layout === "categories" ? categoryRecipes(recipesDir, tools, errors) : flatRecipes(recipesDir, tools, errors);
  const recipes = found.map((item) => item.recipe);
  const folders = new Map(found.map((item) => [item.recipe.id, item.folder]));
  // A companion names the catalog agents it pairs with (backend/recipe Catalog::validate).
  const ids = new Set(recipes.map((recipe) => recipe.id));
  for (const recipe of recipes) {
    (recipe["companion-of"] ?? []).forEach((agent, index) => {
      if (!ids.has(agent)) errors.push(`${folders.get(recipe.id)}/${RECIPE_FILE}: /companion-of/${index} names ${agent}, which is not in the catalog`);
    });
  }
  if (!recipes.length && !errors.length) errors.push("no recipes");
  recipes.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return { catalog: errors.length ? null : { version: 1, recipes, ranked: rank(recipes) }, errors };
}

// A catalog id may not start with mine-: a user recipe's files are keyed
// mine-<id> (backend/recipe Catalog::validate says the same).
const mineReason = (id) => (id.startsWith("mine-") ? "/id must not start with mine-, which names your own recipes" : null);

// This repository's recipes/: recipes/<id>/zydra-recipe.yaml and an
// optional icon.svg.
function flatRecipes(recipesDir, tools, errors) {
  const found = [];
  for (const entry of readdirSync(recipesDir).sort()) {
    const dir = join(recipesDir, entry);
    if (!statSync(dir).isDirectory() || entry === "schema") continue;
    const files = readdirSync(dir);
    const extra = files.filter((file) => file !== RECIPE_FILE && file !== ICON_FILE);
    if (extra.length) errors.push(`recipes/${entry}: unexpected ${extra.join(", ")} (only ${RECIPE_FILE} and ${ICON_FILE})`);
    if (!files.includes(RECIPE_FILE)) {
      errors.push(`recipes/${entry}: no ${RECIPE_FILE}`);
      continue;
    }
    const icon = files.includes(ICON_FILE) ? readFileSync(join(dir, ICON_FILE), "utf8") : null;
    const result = checkRecipe(readFileSync(join(dir, RECIPE_FILE), "utf8"), { dirName: entry, tools, icon, listed: true });
    errors.push(...result.errors.map((error) => `recipes/${entry}/${RECIPE_FILE}: ${error}`));
    if (mineReason(entry)) errors.push(`recipes/${entry}/${RECIPE_FILE}: ${mineReason(entry)}`);
    if (result.recipe) found.push({ recipe: result.recipe, folder: `recipes/${entry}` });
  }
  return found;
}

const CATEGORY_FILE = "category.yaml";
const README_FILE = "README.md";
const RECIPE_FOLDER_FILES = [RECIPE_FILE, ICON_FILE, README_FILE];
const MAX_README_BYTES = 16 * 1024;
// "@" and a GitHub login: 1 to 39 letters, digits and single hyphens, not
// at either end. backend/recipe validate.rs MAINTAINER.
const MAINTAINER = /^@[A-Za-z0-9](?:-?[A-Za-z0-9]){0,38}$/;
// Folders at the recipes repository's top that are not categories.
const NOT_CATEGORIES = new Set(["checker"]);

// The categories format 2 has (its schema's enum): the only folders a
// category may be.
let knownCategories = null;
function categoryIds() {
  knownCategories ??= JSON.parse(readFileSync(join(here, "../../recipes/schema/zydra-recipe-2.schema.json"), "utf8")).properties.category.enum;
  return knownCategories;
}

const yamlValue = (text) => {
  const doc = parseDocument(text, { prettyErrors: false, uniqueKeys: true });
  const errors = [...doc.errors, ...doc.warnings].map((error) => `YAML: ${error.message}`);
  return errors.length ? { value: null, errors } : { value: doc.toJS(), errors };
};
const isMapping = (value) => value !== null && typeof value === "object" && !Array.isArray(value);

/**
 * Why a category's `category.yaml` (its text) is not right for the folder
 * `folder`: the keys id, name and summary only, the id its folder and a
 * category format 2 has, a name of 1 to 40 characters and a summary of 1 to
 * 200, no control characters. Returns the problems.
 */
export function categoryReasons(text, folder) {
  const { value, errors } = yamlValue(text);
  if (errors.length) return errors;
  if (!isMapping(value)) return ["must be a mapping of id, name and summary"];
  const keys = ["id", "name", "summary"];
  for (const key of Object.keys(value)) {
    if (!keys.includes(key)) errors.push(`/${key} is not a field (only id, name and summary)`);
  }
  for (const key of keys) {
    if (!(key in value)) errors.push(`/${key} is required`);
  }
  if ("id" in value) {
    if (value.id !== folder) errors.push(`/id ${value.id} must be its folder, ${folder}`);
    if (!categoryIds().includes(value.id)) errors.push(`/id ${value.id} is not a category recipes have (recipes/schema/zydra-recipe-2.schema.json)`);
  }
  for (const [key, max] of [["name", 40], ["summary", 200]]) {
    if (!(key in value)) continue;
    const text = value[key];
    const length = typeof text === "string" ? [...text].length : 0;
    if (length < 1 || length > max) errors.push(`/${key} must be text of 1 to ${max} characters`);
    else if (controlReason(text)) errors.push(`/${key} ${controlReason(text)}`);
  }
  return errors;
}

/**
 * A recipe folder's README.md (its text): at most 16 KB, no control
 * characters but newlines, no secrets, and front matter (a --- line, YAML, a
 * --- line) whose only key is `maintainer`: `zydra` or "@login". Returns
 * {maintainer, errors}: maintainer is "@login" for a community recipe, null
 * for Zydra's.
 */
export function readmeFrontMatter(text) {
  const errors = [];
  if (Buffer.byteLength(text) > MAX_README_BYTES) errors.push(`must be at most ${MAX_README_BYTES} bytes`);
  const control = controlReason(text, "\n");
  if (control) errors.push(control);
  const secret = secretReason(text);
  if (secret) errors.push(`${secret}; recipes ask for credentials, never carry them`);
  const lines = text.split("\n");
  const end = lines.indexOf("---", 1);
  if (lines[0] !== "---" || end === -1) {
    errors.push('must start with front matter: a --- line, maintainer: zydra or maintainer: "@login", a --- line');
    return { maintainer: null, errors };
  }
  const front = yamlValue(lines.slice(1, end).join("\n"));
  if (front.errors.length) return { maintainer: null, errors: [...errors, ...front.errors.map((error) => `front matter: ${error}`)] };
  if (!isMapping(front.value) || Object.keys(front.value).join() !== "maintainer") {
    errors.push("front matter must hold maintainer and nothing else");
    return { maintainer: null, errors };
  }
  const { maintainer } = front.value;
  if (maintainer !== "zydra" && !(typeof maintainer === "string" && MAINTAINER.test(maintainer))) {
    errors.push('front matter maintainer must be zydra or "@login" (a GitHub login, in quotes)');
  }
  return { maintainer: errors.length || maintainer === "zydra" ? null : maintainer, errors };
}

// The recipes repository's layout (recipes/SCHEMA.md "Categories and
// maintainers"): every top-level folder but dot folders and checker/ is a
// category, holding category.yaml and recipe folders of exactly
// zydra-recipe.yaml, icon.svg and README.md, all plain files (no links:
// a link would read a file from outside the tree). Top-level files are not
// read here (shipped-tools.json is the tools' default).
function categoryRecipes(recipesDir, tools, errors) {
  const found = [];
  const seen = new Map();
  for (const category of readdirSync(recipesDir).sort()) {
    if (category.startsWith(".") || NOT_CATEGORIES.has(category)) continue;
    const dir = join(recipesDir, category);
    if (!lstatSync(dir).isDirectory()) continue;
    const entries = readdirSync(dir).sort();
    if (!entries.includes(CATEGORY_FILE)) errors.push(`${category}: no ${CATEGORY_FILE}`);
    else if (!lstatSync(join(dir, CATEGORY_FILE)).isFile()) errors.push(`${category}/${CATEGORY_FILE}: must be a plain file`);
    else errors.push(...categoryReasons(readFileSync(join(dir, CATEGORY_FILE), "utf8"), category).map((error) => `${category}/${CATEGORY_FILE}: ${error}`));
    for (const entry of entries) {
      if (entry === CATEGORY_FILE) continue;
      const folder = `${category}/${entry}`;
      const path = join(dir, entry);
      if (!lstatSync(path).isDirectory()) {
        errors.push(`${folder}: unexpected (a category folder holds only ${CATEGORY_FILE} and recipe folders)`);
        continue;
      }
      if (seen.has(entry)) {
        errors.push(`${folder}: the id ${entry} is also ${seen.get(entry)}/${entry}; ids are unique across categories`);
        continue;
      }
      seen.set(entry, category);
      const files = readdirSync(path);
      const extra = files.filter((file) => !RECIPE_FOLDER_FILES.includes(file));
      if (extra.length) errors.push(`${folder}: unexpected ${extra.join(", ")} (only ${RECIPE_FOLDER_FILES.join(", ")})`);
      const missing = RECIPE_FOLDER_FILES.filter((file) => !files.includes(file));
      if (missing.length) errors.push(`${folder}: no ${missing.join(", ")}`);
      const linked = RECIPE_FOLDER_FILES.filter((file) => files.includes(file) && !lstatSync(join(path, file)).isFile());
      for (const file of linked) errors.push(`${folder}/${file}: must be a plain file, not a link or folder`);
      if (missing.length || linked.length) continue;
      const readme = readmeFrontMatter(readFileSync(join(path, README_FILE), "utf8"));
      errors.push(...readme.errors.map((error) => `${folder}/${README_FILE}: ${error}`));
      const icon = readFileSync(join(path, ICON_FILE), "utf8");
      const result = checkRecipe(readFileSync(join(path, RECIPE_FILE), "utf8"), { dirName: entry, tools, icon, listed: true, maintainer: readme.maintainer });
      errors.push(...result.errors.map((error) => `${folder}/${RECIPE_FILE}: ${error}`));
      if (mineReason(entry)) errors.push(`${folder}/${RECIPE_FILE}: ${mineReason(entry)}`);
      if (result.recipe && result.recipe.category !== category) errors.push(`${folder}/${RECIPE_FILE}: /category ${result.recipe.category} must be its folder, ${category}`);
      if (result.recipe && !readme.errors.length) found.push({ recipe: result.recipe, folder });
    }
  }
  return found;
}

export function serialize(catalog) {
  return `${JSON.stringify(catalog, null, 2)}\n`;
}

function write(file, text) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
}

function main(argv) {
  const option = (name) => {
    const index = argv.indexOf(name);
    return index === -1 ? null : argv[index + 1];
  };
  const outputs = option("--out")
    ? [resolve(option("--out"))]
    : [join(here, "../src/generated/recipes.json"), join(here, "../public/recipes.json")];
  const prebuilt = process.env.ZYDRA_RECIPES_CATALOG;
  let text;
  if (prebuilt) {
    text = readFileSync(prebuilt, "utf8");
    const catalog = JSON.parse(text);
    if (catalog.version !== 1 || !Array.isArray(catalog.recipes)) {
      console.error(`recipes: ${prebuilt} is not a version 1 catalog`);
      process.exit(1);
    }
  } else {
    const recipesDir = resolve(option("--recipes") ?? join(here, "../../recipes"));
    if (!existsSync(recipesDir)) {
      console.error(`recipes: no ${recipesDir}; pass --recipes DIR or ZYDRA_RECIPES_CATALOG=FILE`);
      process.exit(1);
    }
    // `--layout` with no value is refused, not taken for flat.
    const layout = argv.includes("--layout") ? String(option("--layout")) : "flat";
    const toolsFile = option("--tools") ? resolve(option("--tools")) : null;
    const { catalog, errors } = buildCatalog(recipesDir, { layout, tools: toolsFile });
    // The templates, against the same shipped tools. A checkout always has
    // them; --templates names another directory.
    const templatesDir = resolve(option("--templates") ?? join(here, "../../backend/recipe/templates"));
    if (existsSync(templatesDir)) {
      // An unreadable list is already among the errors.
      const { tools } = readTools(toolsFile ?? join(recipesDir, "shipped-tools.json"));
      if (tools) errors.push(...checkTemplates(templatesDir, tools));
    } else if (option("--templates")) {
      errors.push(`no ${templatesDir}`);
    }
    if (errors.length) {
      for (const error of errors) console.error(`recipes: ${error}`);
      process.exit(1);
    }
    text = serialize(catalog);
  }
  for (const file of outputs) write(file, text);
  // The site's copy also gets the icons, beside public/recipes.json; the nix catalog (--out) is the file alone.
  if (!option("--out")) {
    const icons = join(here, "../public/launch/icon");
    rmSync(icons, { recursive: true, force: true });
    for (const recipe of JSON.parse(text).recipes) if (recipe.icon) write(join(icons, `${recipe.id}.svg`), recipe.icon);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) main(process.argv.slice(2));
