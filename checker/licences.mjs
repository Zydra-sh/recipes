// The recipe checker's dependency licences (recipes repository spec,
// section 8: the owner put the checker under MIT, 2026-12-13). The export
// copies this file to checker/licences.mjs in zydra-sh/recipes, where CI
// runs it beside the checker, and runs it there once itself.
//
//   node licences.mjs [--list] [CHECKER]
//
// CHECKER is the exported checker directory (default: this file's own).
// Every crate in `cargo metadata --locked` of CHECKER/Cargo.toml and every
// package in CHECKER/frontend/package-lock.json must carry a licence
// expression that one of ALLOWED satisfies; the checker's own two crates and
// npm package must say MIT. --list prints `kind name version licence`, one
// line each, sorted. Problems go to stderr as `licences: ...`, exit 1.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// Permissive licences whose terms an MIT-licensed project can ship beside
// and build with: notice-only or public-domain-like. No copyleft.
const ALLOWED = new Set([
  "MIT",
  "MIT-0",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "0BSD",
  "Zlib",
  "BSL-1.0",
  "Unlicense",
  "CC0-1.0",
  "Unicode-3.0",
  "Unicode-DFS-2016",
]);

const OWN = new Set(["zydra-recipe", "zydra-creds", "zydra-recipe-checker"]);

function fail(message) {
  console.error(`licences: ${message}`);
  process.exit(1);
}

/**
 * Whether the SPDX expression `text` is satisfied by ALLOWED: `OR` (and the
 * old `/`) needs one side, `AND` both, parentheses group, `WITH` binds an
 * exception to the licence before it.
 */
export function allowed(text) {
  const tokens = text.replaceAll("/", " OR ").match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;
  const peek = () => tokens[at];
  const take = () => tokens[at++];
  function primary() {
    if (peek() === "(") {
      take();
      const value = or();
      if (take() !== ")") throw new Error("unbalanced parentheses");
      return value;
    }
    let id = take();
    if (id === undefined || ["AND", "OR", "WITH", ")"].includes(id)) throw new Error("a licence is missing");
    if (peek() === "WITH") {
      take();
      id = `${id} WITH ${take()}`;
    }
    return ALLOWED.has(id);
  }
  function and() {
    let value = primary();
    while (peek() === "AND") {
      take();
      value = primary() && value;
    }
    return value;
  }
  function or() {
    let value = and();
    while (peek() === "OR") {
      take();
      value = and() || value;
    }
    return value;
  }
  const value = or();
  if (at !== tokens.length) throw new Error(`unexpected ${peek()}`);
  return value;
}

function main() {
  const args = process.argv.slice(2);
  const list = args.includes("--list");
  const rest = args.filter((arg) => arg !== "--list");
  if (rest.length > 1 || rest.some((arg) => arg.startsWith("-"))) fail("usage: node licences.mjs [--list] [CHECKER]");
  const checker = resolve(rest[0] ?? dirname(fileURLToPath(import.meta.url)));

  const rows = [];
  const metadata = spawnSync("cargo", ["metadata", "--locked", "--format-version", "1", "--manifest-path", join(checker, "Cargo.toml")], {
    encoding: "utf8",
    maxBuffer: 64 << 20,
  });
  if (metadata.status !== 0) fail(`cargo metadata failed: ${metadata.stderr}`);
  for (const pkg of JSON.parse(metadata.stdout).packages) rows.push(["crate", pkg.name, pkg.version, pkg.license ?? ""]);
  const lock = JSON.parse(readFileSync(join(checker, "frontend/package-lock.json"), "utf8"));
  for (const [path, pkg] of Object.entries(lock.packages)) {
    rows.push(["npm", path === "" ? lock.name : path.replace(/^.*node_modules\//, ""), pkg.version ?? lock.version ?? "", pkg.license ?? ""]);
  }
  rows.sort((a, b) => a.join(" ").localeCompare(b.join(" ")));

  const problems = [];
  for (const [kind, name, version, licence] of rows) {
    const what = `${kind} ${name} ${version}`;
    if (OWN.has(name)) {
      if (licence !== "MIT") problems.push(`${what} is the checker's own and must say MIT, not ${licence || "nothing"}`);
      continue;
    }
    if (!licence) {
      problems.push(`${what} names no licence`);
      continue;
    }
    try {
      if (!allowed(licence)) problems.push(`${what} is ${licence}, which no allowed licence satisfies`);
    } catch (error) {
      problems.push(`${what} has a licence expression that does not read (${licence}): ${error.message}`);
    }
  }
  if (problems.length) fail(problems.join("\nlicences: "));
  if (list) for (const row of rows) console.log(row.join(" "));
  else console.log(`licences: ok ${rows.filter((row) => row[0] === "crate").length} crates, ${rows.filter((row) => row[0] === "npm").length} npm packages`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
