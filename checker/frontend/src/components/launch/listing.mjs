// A recipe's listing (recipes/SCHEMA.md): the facts every surface shows,
// worked out from the recipe's own fields, and the order #all and the home
// page list recipes in. Plain JavaScript so the catalog build step
// (scripts/recipes-catalog.mjs) and the site and web app (catalog.ts) run
// the same code: the build step writes `facts` and `ranked` into
// recipes.json, and backend/recipe repeats the facts and checks the order.

/** The Zydra features a recipe can show off, in the order chips list them. */
export const FEATURES = ["gpu", "hosting", "game-server", "agents", "local-ai", "always-on", "desktop-app", "self-hosted", "timeline"];

/** The crowds of the audience vector, in its order. */
export const AUDIENCES = ["gamers", "developers", "creatives"];

/** Who can run it: the free demo, the plan without a GPU, the plan with one. */
export const PLANS = ["demo", "cpu", "gpu"];

/** What a launch is allowed to do beyond running its commands, in the order the approval lists them. */
export const PERMISSIONS = ["internet", "gpu", "awake", "accounts", "secret-in-desktop", "downloads", "unfree"];

/**
 * The categories of `order` that have recipes, in that order, each with its count: the Launch grid filter's kinds
 * (catalog.ts `categories`, recipe-search.tsx `kinds`). A category a catalog fills shows there, from a release's own
 * catalog or the recipes repository's; one it leaves empty does not.
 * @template {string} C
 * @param {readonly C[]} order
 * @param {readonly { category: string }[]} recipes
 * @returns {{ id: C; count: number }[]}
 */
export const filledCategories = (order, recipes) =>
  order.map((id) => ({ id, count: recipes.filter((recipe) => recipe.category === id).length })).filter((category) => category.count > 0);

const usesGpu = (recipe) => recipe.needs.plan === "gpu" || (recipe.needs.gpu ?? "none") !== "none" || (recipe.services ?? []).some((service) => service.gpu === true);
const gpuRequired = (recipe) => recipe.needs.plan === "gpu" || recipe.needs.gpu === "required";
const published = (recipe, kind) => (recipe.ports ?? []).some((port) => port.publish === kind);

/** The most memory and disk a recipe may ask for in a demo: backend/recipe lib.rs `DEMO_MEMORY_MB` and `DEMO_DISK_MB`, which must match. */
const DEMO_MEMORY_MB = 1536;
const DEMO_DISK_MB = 3072;

/** Whether a demo has room for it, an unstated size counting as fitting (backend/recipe `Needs::fits_demo`). */
const fitsDemo = (recipe) => (recipe.needs["memory-mb"] ?? 0) <= DEMO_MEMORY_MB && (recipe.needs["disk-mb"] ?? 0) <= DEMO_DISK_MB;

/**
 * Why `recipe` may not claim `feature`, or null: a feature the fields
 * cannot back is refused (backend/recipe validate.rs `feature_problem`).
 */
export function featureReason(recipe, feature) {
  const services = recipe.services ?? [];
  const open = recipe.open ?? [];
  switch (feature) {
    case "gpu":
      return usesGpu(recipe) ? null : "needs needs.gpu, plan: gpu or a gpu service";
    case "hosting":
      return services.length && (published(recipe, "web") || open.some((item) => "website" in item)) ? null : "needs a service with a web page (a port published as web or a website to open)";
    case "game-server":
      return published(recipe, "game") || (services.length && recipe.tags?.includes("game-server")) ? null : "needs a port published as game, or a service and the game-server tag";
    case "always-on":
      return services.some((service) => service.awake) ? null : "needs a service with awake: true";
    case "desktop-app":
      return open.some((item) => "app" in item) ? null : "needs an app window in open";
    case "self-hosted":
      return services.length ? null : "needs a service";
    default:
      return null;
  }
}

/**
 * Why a listing's Markdown line is not one recipes may use, or null: only
 * inline marks, and links only to https addresses (backend/recipe
 * validate.rs `markdown_problem`).
 */
export function markdownReason(text) {
  for (const match of text.matchAll(/\]\(([^)]*)\)/g)) {
    if (!/^https:\/\/[^\s()<>"]+$/.test(match[1])) return `links to ${match[1]}, which is not an https address`;
  }
  if (/^\s*(#|- |\* |> |\d+\. )/.test(text)) return "starts a block (heading, list or quote); listings take inline marks only";
  return null;
}

/**
 * The facts a recipe's fields say, for every surface: which plans run it
 * and what the launch is allowed to do. backend/recipe `Recipe::derived_facts`
 * works out the same and refuses a catalog whose facts differ.
 */
export function facts(recipe) {
  const credentials = recipe.credentials ?? [];
  const has = {
    internet: published(recipe, "web") || published(recipe, "game"),
    gpu: usesGpu(recipe),
    awake: (recipe.services ?? []).some((service) => service.awake),
    accounts: credentials.some((item) => !("secret" in item)),
    "secret-in-desktop": credentials.some((item) => "secret" in item),
    downloads: (recipe.downloads ?? []).length > 0,
    unfree: (recipe.packages ?? []).some((item) => typeof item !== "string"),
  };
  return {
    plans: gpuRequired(recipe) ? ["gpu"] : fitsDemo(recipe) ? [...PLANS] : PLANS.filter((plan) => plan !== "demo"),
    permissions: PERMISSIONS.filter((permission) => has[permission]),
  };
}

/**
 * Whether a recipe's page is for search engines: it says something of this recipe that no other catalog can, its
 * own notes, its ports (with the zydra.page address they get) or the memory and disk it asks for. A page with none of
 * these repeats its summary and the template around it, so it says noindex and stays out of the sitemap
 * (routes/launch/[id], scripts/llms-texts.mjs) until its recipe gains one: Google counts many near-alike pages as
 * scaled content.
 */
export function indexed(recipe) {
  return (recipe.notes ?? []).length > 0 || (recipe.ports ?? []).length > 0 || Boolean(recipe.needs?.["memory-mb"] || recipe.needs?.["disk-mb"]);
}

/** The ranking's weights: popularity, distance from the crowds already served, how new its features are. */
export const WEIGHTS = { popularity: 0.45, audience: 0.3, features: 0.25 };

/** Owner, 2026-12-10: Hermes Agent leads the listing, so it is the first cell of the welcome card and of every Launch grid. */
export const LEAD = ["hermes-agent"];
/** Owner, 2026-12-10 (OpenClaw 2026-12-11): these show within the first nine (the home page's mini Launch, the Launch page's headlines, a Launch grid's first rows) wherever the score would put them later. */
export const WITHIN_NINE = ["craft-anything", "mike", "openclaw"];
const NINE = 9;

const audienceOf = (recipe) => AUDIENCES.map((axis) => (recipe.audience?.[axis] ?? 0) / 100);
const distance = (a, b) => Math.hypot(...a.map((value, index) => value - b[index]));

/**
 * The recipes in the order #all and the home page show them: greedy and
 * MMR-like, each next recipe the one with the most popularity plus
 * distance (in the audience vector) from those already chosen plus how new
 * its features are. A feature already shown n times counts 1 / (n + 1), and
 * a recipe's features count by their mean, so a second game server scores
 * low until every other feature has had its turn, and later rows stay
 * varied too. Ties go to the more popular, then the lower id.
 * `popularity` may map an id to a 0..100 weight that replaces the recipe's
 * own (launch counts). `lead` ids come first, in their order, and count as
 * chosen for the rest; `withinNine` ids the score puts after the ninth take
 * the last places of the nine. Returns the ids.
 */
export function rank(recipes, { popularity = {}, weights = WEIGHTS, lead = LEAD, withinNine = WITHIN_NINE } = {}) {
  const items = recipes.map((recipe) => ({
    id: recipe.id,
    popularity: (popularity[recipe.id] ?? recipe.popularity ?? 0) / 100,
    audience: audienceOf(recipe),
    features: recipe.features ?? [],
  }));
  const chosen = [];
  const shown = new Map();
  const left = [...items];
  const choose = (index) => {
    const [item] = left.splice(index, 1);
    chosen.push(item);
    for (const feature of item.features) shown.set(feature, (shown.get(feature) ?? 0) + 1);
  };
  for (const id of lead) {
    const index = left.findIndex((item) => item.id === id);
    if (index >= 0) choose(index);
  }
  while (left.length) {
    let best = -1;
    let bestScore = -Infinity;
    left.forEach((item, index) => {
      // The farthest two audience vectors are sqrt(3) apart; one crowd
      // against another is sqrt(2), which counts as wholly new.
      const near = chosen.length ? Math.min(...chosen.map((other) => distance(item.audience, other.audience))) : Math.SQRT2;
      const fresh = item.features.length ? item.features.reduce((sum, feature) => sum + 1 / (1 + (shown.get(feature) ?? 0)), 0) / item.features.length : 0;
      const score = weights.popularity * item.popularity + weights.audience * Math.min(1, near / Math.SQRT2) + weights.features * fresh;
      const other = left[best];
      if (score > bestScore + 1e-9 || (Math.abs(score - bestScore) <= 1e-9 && (item.popularity > other.popularity || (item.popularity === other.popularity && item.id < other.id)))) {
        best = index;
        bestScore = score;
      }
    });
    choose(best);
  }
  const ids = chosen.map((item) => item.id);
  const late = withinNine.filter((id) => ids.indexOf(id) >= NINE);
  const order = ids.filter((id) => !late.includes(id));
  order.splice(Math.max(0, NINE - late.length), 0, ...late);
  return order;
}
