# The recipe listing

Every recipe in `recipes/` describes itself with one shared set of fields, and every surface draws from those fields: the /launch grid, a recipe's own page, the home page's mini Launch, the web app's and the SSH Launch panels, and the approval screen. Markdown is kept to a short description and a few notes. Anything a field can say goes in that field and is never repeated in prose.

The listing sits on top of recipe format 2 (`recipes/schema/zydra-recipe-2.schema.json`). It also works in format 1, so older recipes did not need converting. The listing is pure data and never changes what a launch runs.

## What a recipe declares

| Field | Type | Required | Shown as |
|---|---|---|---|
| `name`, `summary`, `category`, `tags` | existing | yes | card title, one-line summary, filter, search |
| `description` | one line of Markdown, at most 400 characters | no | the paragraph under the summary on the recipe page |
| `notes` | up to 6 lines of Markdown, 200 characters each | no | a short "Good to know" list |
| `docs` | https address | no | a "Docs" link |
| `features` | 1 to 4 of the feature list below | catalog: yes | feature chips; used by the ranking |
| `audience` | `{gamers, developers, creatives}`, 0 to 100 each | catalog: yes | used by the ranking |
| `popularity` | 0 to 100 | catalog: yes | used by the ranking |
| `needs` (`plan`, `gpu`, `memory-mb`, `disk-mb`) | existing | yes | the Plans row and the size line |
| `credentials` | existing | no | the Credentials list, with where to get each key |
| `model-signin` | 1 to 4 of `claude-plan`, `codex-plan`, `anthropic-compatible`, `openai-compatible` | no | one "A model" need on the page; on the launch screen a row each, with a check where it is there, and Approve once one is |
| `companion-of` | 1 to 4 catalog recipe ids, such as `hermes-agent` | no | the agent's tooltip: "Hermes and:" with its companions' names |
| `ports` | existing | no | the Ports list, marked when one opens to the internet |
| `packages`, `downloads`, `data`, `services`, `open` | existing | no | the "What it does" steps and the permissions |
| `login` (`user`, `create`) | new | no | "Makes your login" on the approval; the result card's "Sign in as" and the password, shown once |
| `ready` | up to 4 lines of modal Markdown, 200 characters each | no | the last lines of the launch's result card: what to do first |

"Catalog: yes" means the build step (`frontend/scripts/recipes-catalog.mjs`) refuses a recipe under `recipes/` without the field. Your own recipes and the `zydra recipe new` templates may leave it out.

Markdown means inline marks only: `` `code` ``, `**bold**`, `*italic*` and `[text](https://...)`. Links must use https. No headings, lists or quotes. The description says what the thing is and why you would want it. It does not repeat the plan, the ports, the credentials or the data folder, because the page draws those from the fields.

### Model sign-in

An agent that can run on several models declares `model-signin` (format 2) instead of a model credential (owner, 2026-12-10: no required Anthropic key; plans and any Anthropic-compatible or OpenAI-compatible key). The launch screen shows one row for each, with a check where it is already there, and Approve unlocks once one is.

- `claude-plan` is checked when Claude Code's own login is in the desktop (`~/.claude/.credentials.json`), and `codex-plan` when Codex's is (`~/.codex/auth.json`). For a recipe whose tools include `hermes`, `codex-plan` counts only Hermes' own Codex login (`~/.hermes/auth.json`), never Codex's: Hermes would refresh Codex's rotating token and sign Codex out. Their Sign in closes the launch screen and opens a terminal in the desktop with `claude auth login`, or `codex login` (`CODEX_HOME=/var/empty hermes auth add openai-codex` for a recipe whose tools include `hermes`, so Hermes finds no Codex login to import) (`zydra recipe signin REF KIND`); when it ends, the launch screen comes back with the check. Zydra never reads, copies, keeps or carries these logins (Anthropic's terms forbid a third party to "collect, store, or intermediate" Claude logins): the agent must use the vendor's own tool, as Hermes does through Nous' `claude-subscription-directsdk` plugin.
- `anthropic-compatible` and `openai-compatible` are keys in the account's credentials. Their row asks for the API's base URL (nothing typed: Anthropic's or OpenAI's own, the presets, which a demo may add) and then the key. A key for another address is a custom credential named `OpenAI-compatible <host>` (or `Anthropic-compatible <host>`), paid plans only. A row with a key offers Add another.
- Each launch writes `~/.config/zydra/models.json` before setup: `plans` (which plan logins are there) and `keys` (kind, name, host, base URL and the key's placeholder, which the proxy swaps for the key only on the way to that host). Setup and services read it there; `nix/zydra-os/hermes-models.sh` is the Hermes example.

### Companions

A service an agent uses, such as a memory server, declares `companion-of` (format 2) with the ids of the catalog agents it pairs with (owner, 2026-12-11: companions show in the agent's tooltip as "Hermes and:" and their names, not as tiles of their own in the first nine). The build step and `backend/recipe` refuse an id that is not another catalog recipe. A companion launches on its own as well, and its setup wires itself into the agents in the desktop, so its `ready` lines say how to use it with them. `recipes/hindsight` is the example: it registers its MCP endpoint with Hermes, Claude Code and Codex.

### Login

A web app whose first page would be an install form, a "create the first admin" page or a default password declares `login`, so it opens ready (owner, 2026-12-08: an app like Forgejo should be "proper instant"). The launch that runs setup generates a 24-character password of letters and digits and keeps it with `user` in `~/.config/zydra/recipes/<id>/credentials` (mode 0600). Setup and the `create` commands get `ZYDRA_LOGIN_USER`, `ZYDRA_LOGIN_PASSWORD` and `ZYDRA_LOGIN_FILE`; services, health checks and terminals do not. `create` (up to 8 commands) runs once the services pass their health check and before the website opens, for an app that makes its first account only through its running API. Make setup and `create` create-or-reset: a launch after `remove` makes a new password for data that still has the old account. The result card shows the password once, with Copy password, and names the file. Printed and saved output shows it as `[secret]`.

### Ready

`ready` is for what the person has to do once the app runs, which no field says: who makes the first account, where a model key goes, what the launch turned off on their behalf. The result card shows the lines under its ports, on SSH and in the web app alike. Keep each to one short sentence; what is good to know before the launch belongs in `notes`.

The lines are modal Markdown (owner, 2026-12-10: the card was "a literal wall of hard to read text"), the subset every launch and host dialog draws (`backend/src/ui/modal_markdown.rs`, `frontend/src/app/render/modal-markdown.ts`): `**bold**`, `*italic*`, `` `code` ``, `[text](https://...)` and bare `https://` addresses, and a line may be a `- ` bullet. `http://` links work too, for an app in the desktop: `[Open Mike](http://localhost:3000)`. A link is underlined in the accent colour and opens when clicked; a text-only terminal shows its address after its words. A line with none of these marks shows as written; a backslash makes a mark character literal (`\*`). Only catalog recipes' `ready` lines get the marks: a user or community recipe's show literally, so its words never make a link. (`description` and `notes` keep the listing's rules above: inline marks only, https links.)

### Awake

Every service says `awake: true` or `awake: false`; the recipe crate refuses one that leaves it out. While an awake service runs, its supervisor holds the recipe's `agent:<id>` keep-awake lease (`backend/src/recipe_runner/supervisor.rs`), and the keeper never parks a paid desktop that holds one: nobody needs to stay attached for a bot to answer or a game server to keep its players. A stop, a remove or the service's exit drops the lease, and the desktop parks again after its quiet window. Mark only what has to answer while the person is away: chat bots and gateways (`hermes-agent`, `hermes-telegram`, `telegram-bot`, `discord-bot`), game servers, automation that runs on a schedule. A web app the person opens now and then stays `awake: false`; its first visitor wakes a parked desktop. A demo is never held awake: its park is forced and its clock ends it. On a paid plan the launch's ready line adds "The desktop stays awake while it runs."

A Hermes Agent gateway (`hermes gateway run`) holds a paid desktop awake however it started (a terminal, the user service `hermes gateway install` writes, a container), not only from these recipes: the guest's activity census finds it by its command line and holds as `always-on:hermes-gateway` while the process lives (`backend/src/workload/activity.rs`).

### The published address

An app that writes its own address into links (Forgejo's clone links come from `ROOT_URL`) can read the address its port is published at from `~/.config/zydra/published-ports.json`: `{"ports":[{"port":3003,"url":"https://<label>.zydra.page","visibility":"public"}]}`, private ports included, game ports left out. zydra-guest rewrites it (in one rename) whenever what is published changes, so `{"ports":[]}` means nothing is published. Programs in the desktop can write the home too, so use it for links only, never to decide who may sign in. `recipes/forgejo` runs a small script as its service that sets `ROOT_URL` from it and restarts Forgejo when the address changes.

### Mail

Every desktop has a mailbox (owner, 2026-12-10): an SMTP listener that keeps what apps send (sign-up confirmations, password resets, notices) and shows each mail as a Zydra notification and in the Mailbox panel. Nothing leaves the desktop. Setup, files, health checks and services get its address as `ZYDRA_SMTP_HOST` (`172.30.0.2`, the desktop's own address, which its Docker containers reach as well) and `ZYDRA_SMTP_PORT` (`2525`), and a file's text can name them as `${ZYDRA_SMTP_HOST}` and `${ZYDRA_SMTP_PORT}`. The listener takes no login and offers no TLS, so set the app's SMTP user and password empty and its TLS or STARTTLS off. Any sender and recipient address works. The desktop's own mail address, the one the Mailbox shows and copies, is `ZYDRA_MAIL_ADDRESS` (`me@desktop.zydra.sh`, `${ZYDRA_MAIL_ADDRESS}` in a file's text): prefill an app's admin or sign-up address with it. Its domain has no mail server, so nothing sent to it can reach anyone outside the desktop. Point a recipe's outgoing mail at the mailbox by default, so the person gets the app's mail without setting anything up. `recipes/mike` sends Supabase's sign-up confirmations there.

### Features

A feature is a Zydra capability the recipe shows off. A feature has to be backed by the recipe's own fields, and the build step and `backend/recipe` both refuse one that is not.

| Feature | Meaning | Must have |
|---|---|---|
| `gpu` | uses the desktop's real GPU: 3D, video, games, shaders | `needs.plan: gpu`, `needs.gpu` other than `none`, or a `gpu: true` service |
| `hosting` | serves a web page that can go on the internet | a service, plus a port published as `web` or a website in `open` |
| `game-server` | a server friends join over the internet | a port published as `game`, or a service plus the `game-server` tag |
| `agents` | an AI agent that works for you | none |
| `local-ai` | runs AI models inside the desktop, no outside account | none |
| `always-on` | keeps running after you close your laptop | a service with `awake: true` |
| `desktop-app` | a full desktop app, in the browser or over SSH | an `app` window in `open` |
| `self-hosted` | your own private service | a service |
| `timeline` | shows off rewinding the whole machine | none |

### Audience

`audience` places a recipe among three crowds, each from 0 to 100: `gamers`, `developers` and `creatives`. A Minecraft server is about `{gamers: 95, developers: 15, creatives: 10}`. Blender is about `{gamers: 10, developers: 15, creatives: 95}`. A personal web page is about `{gamers: 5, developers: 70, creatives: 45}`. At least one crowd must be above 0.

### Popularity

`popularity` (0 to 100) is how many visitors we expect to want the recipe. For now it is our estimate, so keep it calibrated against these: Claude Code 95, Minecraft Paper 90, Blender 80, a local LLM 80, the web page 75, Jellyfin 70, Factorio 65, NetHack 30. Later the build can take launch counts instead (`rank(recipes, {popularity})`).

## What the build works out

The build step writes these into each catalog entry. `backend/recipe` (`Recipe::derived_facts`) works out the same values and refuses a catalog whose facts differ. They are never written in a recipe file.

- `facts.plans`: who can run it, from `needs`. The rule, in backend/recipe `Recipe::derived_facts` and listing.mjs `facts()` alike: `["gpu"]` when the recipe needs the GPU plan or a GPU, else `["demo", "cpu", "gpu"]` when it fits a demo (`memory-mb` at most 1536 and `disk-mb` at most 3072, `DEMO_MEMORY_MB`/`DEMO_DISK_MB`, a missing size counting as fitting), else `["cpu", "gpu"]` (the free demo, the plan without a GPU, the plan with one). The site gets prices and names from `pricing.ts`, so nothing about plans is copied into recipes.
- `facts.permissions`: what the launch may do beyond running its own commands, in this order:
  - `internet`: a port published as web or game;
  - `gpu`: it uses the GPU;
  - `awake`: an awake service keeps the desktop awake;
  - `accounts`: it uses one of your accounts through the host, which holds the key;
  - `secret-in-desktop`: it keeps a secret in a file inside the desktop;
  - `downloads`: it downloads files, each checked against its hash;
  - `unfree`: it installs software that is not free, with its licence line.

## The ranking

`rank` in `frontend/src/components/launch/listing.mjs` is the only ranking. The build step writes its result as the catalog's `ranked` list of every id. The site, the web app and the SSH panel read that list. `backend/recipe` checks that it names every recipe exactly once.

It is greedy and MMR-like. Each next recipe is the one with the highest score among those left:

$$0.45\,p + 0.30\,\min\!\Big(1, \tfrac{d}{\sqrt 2}\Big) + 0.25\,\overline{\tfrac{1}{1 + n_f}}$$

Here `p` is the popularity over 100, and `d` is the smallest distance from the recipe's audience vector to the vectors of the recipes already chosen. The last term is the mean over the recipe's features of 1 / (1 + n), where n counts the chosen recipes that already show that feature. So a second game server scores low until every other feature has had its turn, and later rows stay varied as well. Ties go to the more popular recipe, then the lower id.

Two placements are by hand (owner, 2026-12-10), the lists `LEAD` and `WITHIN_NINE` in `listing.mjs`. Hermes Agent comes first, so it is the first cell of the welcome card and of every Launch grid, and the score counts it as already chosen. Craft Anything, Mike and OpenClaw (owner, 2026-12-11) always show within the first nine: when the score puts one later, it takes one of the last places of the nine. Change a recipe's fields and the rest of the order follows.

`frontend/tests/recipes-ranking.test.mjs` checks that the score's top six recipes serve different crowds and show different features, and that the placements hold. The home page shows the first 6 to 9 recipes, as many as fit, and /launch#all lists everything in this order.

## Categories and maintainers

The community recipes repository, `zydra-sh/recipes` (private for now), keeps recipes in category folders: `<category>/category.yaml` and `<category>/<id>/`. The build step reads it with `node frontend/scripts/recipes-catalog.mjs --layout categories --recipes DIR --out FILE [--tools FILE]`, then `zydra-recipe-check FILE` (a binary of `backend/recipe`) loads the result as the front door and the guest do. This repository's `recipes/` keeps the flat layout until the cutover, and builds byte for byte as before.

- Every top-level folder but dot folders and `checker/` is a category. Its name is one of the ten in the format 2 schema's `category` enum (`recipes/schema/zydra-recipe-2.schema.json`), so a new category is a Zydra release first. Top-level files are not read, except `shipped-tools.json`.
- `category.yaml` holds exactly `id` (the folder's name), `name` (1 to 40 characters) and `summary` (1 to 200), with no control characters.
- A recipe folder holds exactly `zydra-recipe.yaml`, `icon.svg` and `README.md`, all plain files. The icon is required here. The recipe's `category` must be its folder, and ids stay unique across categories.
- `README.md` starts with front matter, a `---` line, YAML, a `---` line, whose only key is `maintainer`: `zydra` for a recipe Zydra maintains, or `"@login"` (quoted, a GitHub login) for a community recipe. The rest is free Markdown, at most 16 KB, with no control characters but newlines and nothing that looks like a secret.
- `--tools FILE` checks `tools` against that list in place of the repository's `shipped-tools.json`. The host passes its own release's list.

A community recipe's catalog entry gets `"maintainer": "@login"` after `icon` and before `source`. A recipe Zydra maintains gets no such key, so its entry, and a catalog of only Zydra's recipes, is unchanged. A recipe file never sets `maintainer`: `backend/recipe` refuses it there as it refuses `icon`, `facts` and `source`, and in a catalog it accepts only `@` and a GitHub login.

Where it shows: the launch approval's Source line says "Community recipe by @login in the Zydra catalog, reviewed by Zydra, version N." in place of "From the Zydra catalog, version N." (`backend/recipe/src/approval.rs`). The site's recipe page says "Community recipe by @login, reviewed by Zydra" with a link to the author's GitHub profile, and its Launch cards wear a muted "community" tag beside "paid plan".
