# Contributing a recipe

A recipe here becomes a launch on [zydra.sh/launch](https://zydra.sh/launch/) for everyone who uses Zydra. So the bar is this: someone who has never heard of the app clicks Launch, reads the approval and gets a working app, with nothing on the screen they did not agree to.

Look through the category folders first. If the app already has a recipe, improve that one instead of adding a second.

## Write the recipe

### Start from something that works

In your Zydra desktop, `zydra recipe templates` lists the starting points (`blank`, `bot`, `game`, `gpu` and `web`), and

```sh
zydra recipe new --template web my-app
```

makes your own recipe `mine/my-app` from one. The Launch panel's form does the same. You can also copy the folder of a recipe here that does something close to yours: a game server, a web app behind a login, an agent.

Every field is described in [checker/recipes/SCHEMA.md](checker/recipes/SCHEMA.md), and the exact rules are in the JSON schemas beside it. Write format 2 (`zydra-recipe: 2`). The catalog needs three fields your own recipes may leave out: `features`, `audience` and `popularity`. SCHEMA.md explains how to pick each.

### The folder

A recipe lives in `<category>/<id>/`:

- `<category>` is one of the ten category folders, and the recipe's `category:` field must name the same one.
- `<id>` is the recipe's `id`: lowercase letters, digits and dashes. It must be new across the whole repository, not just its category.
- The folder holds exactly three files: `zydra-recipe.yaml`, `icon.svg` and `README.md`. Nothing else, no symlinks, no executable bits, nothing over 64 KB.

### README.md

It starts with front matter naming the recipe's maintainer, then any Markdown you like (at most 16 KB):

```markdown
---
maintainer: "@your-login"
---

# My app

What it is, what the launch sets up, anything a person should know.
```

`maintainer` is your GitHub login with an `@`, in quotes. As maintainer you keep the recipe working, and you are asked to review changes others make to it. Recipes Zydra wrote and keeps say `maintainer: zydra`; only Zydra uses that value.

### The icon

`icon.svg` is required, at most 32 KB, and drawn with a small part of SVG: paths and shapes (`path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`), groups, gradients, clip paths, masks, and `title` or `desc`. No `text`, no images, no `style` elements, no scripts, no links and no references to other files. `url()` only points inside the icon (`url(#id)`). The checker says which element or attribute it refused.

The icon must be one of these:

- your own drawing;
- an icon under a free licence, with the licence and where it came from noted in the recipe's README;
- the app's own logo, used only to name that app.

## Test it in your desktop

Run the recipe in your own Zydra desktop before you open a pull request. In a terminal there, clone your fork and install the folder as one of your own recipes:

```sh
git clone https://github.com/<your-login>/recipes
cd recipes
zydra recipe install ./games/my-game
zydra recipe test mine/my-game
```

`install` copies the recipe in as `mine/my-game` and runs nothing. `test` runs nothing either: it checks the file, each package and download, and the ports, and prints the approval a launch would show. Then launch it, from the Launch panel's My recipes tab or from your own computer:

```sh
ssh -t zydra.sh launch mine/my-game
```

Approve the launch screen and use the app the way a new person would. `zydra recipe logs mine/my-game` prints the setup, health check and service output if something goes wrong.

To try a change, edit your copy with `zydra recipe edit mine/my-game`, or remove it and install the folder again:

```sh
zydra recipe remove mine/my-game
zydra recipe install ./games/my-game
```

`remove` keeps the recipe's data unless you add `--delete-data`. You can also install straight from a link to the file, like `zydra recipe install https://raw.githubusercontent.com/<your-login>/recipes/<branch>/games/my-game/zydra-recipe.yaml`. Installing the same link again updates it. A link brings no icon.

## Run the checker

CI runs these on every pull request, and you can run them yourself with Node.js 22, a stable Rust toolchain, bash and git. From the top of the repository:

```sh
npm ci --prefix checker/frontend
node checker/frontend/scripts/recipes-catalog.mjs --layout categories --recipes . --out /tmp/catalog.json
cargo run --locked --release --manifest-path checker/Cargo.toml --bin zydra-recipe-check -- --max-entry-bytes 49152 /tmp/catalog.json
bash checker/lint.sh
```

The first command installs the two npm packages the build needs. The second builds the catalog the way zydra.sh does and checks every recipe, icon and README. The third loads that catalog with Zydra's own Rust code, which repeats every check and prints `ok <count> recipes sha256 <digest>`. The last one checks the files themselves: names, sizes, symlinks and executable bits.

`checker/` is Zydra's code, exported from Zydra at the commit in [checker/SOURCE](checker/SOURCE). Do not change it, or `.github/`, in a recipe pull request. If the checker is wrong, open an issue.

## Licence

This repository is under the MIT licence ([LICENSE](LICENSE)). What you contribute is under the same licence, as section D.6 of the [GitHub Terms of Service](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service) says for any repository. Open a pull request only for work you have the right to submit that way. For icons, see "The icon" above.

## What gets rejected

- Secrets, or anything that looks like one: keys, tokens, passwords, private keys. A recipe asks for credentials through `credentials` or `model-signin`, and Zydra keeps them. The checker refuses values that look like keys in fields, comments and the README.
- Downloads without a `sha256`, or from anywhere other than the project's official releases.
- Setup that pipes something from the internet into a shell (`curl ... | sh`).
- Telemetry the person did not ask for, and mining.
- Ports published to the internet when the app does not need it.
- An admin panel on the internet without a login.
- Software that is not free without its licence line (`unfree` and `licence` on the package).
- A name, summary or icon that misleads about what the app is or who makes it.
- A duplicate of a recipe that is already here.
- `maintainer: zydra` from anyone but Zydra.
- Changes to `checker/` or `.github/` in a recipe pull request.

## How review works

The owner reviews every pull request and merges it. CI must pass first. A merged recipe reaches zydra.sh within about 15 minutes. If a merged recipe turns out to be a problem, Zydra can block it at once, without waiting for another pull request.
