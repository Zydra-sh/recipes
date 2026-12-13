<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/recipes-dark.webp">
  <img alt="recipes: ssh -t zydra.sh launch &lt;id&gt;" src=".github/assets/recipes-light.webp" width="100%">
</picture>

# Zydra recipes

Launch recipes for [Zydra](https://zydra.sh), the desktop you reach with `ssh zydra.sh`. A recipe is one YAML file that tells Zydra how to install an app in your desktop, set it up and open it. Hermes Agent, a Minecraft server, Jellyfin and Blender are all recipes.

This repository holds every recipe on [zydra.sh/launch](https://zydra.sh/launch/), and anyone can add one. Open a pull request; once a maintainer merges it, the recipe shows up on the site and in every desktop's Launch panel.

## Categories

| Folder | Category | What is in it |
|---|---|---|
| [agents](agents/) | Agents | AI agents that run in your desktop and keep working while you are away. |
| [chat-bots](chat-bots/) | Chat bots | Bots and chat servers for Discord, Telegram and IRC. |
| [coding](coding/) | Coding | Coding agents, editors, notebooks and other tools for writing software. |
| [automation](automation/) | Automation | Flows and push notifications that run on their own. |
| [self-hosted](self-hosted/) | Self-hosted | Web apps you host yourself, like notes, files, wikis and dashboards. |
| [games](games/) | Games | Games to play in the desktop, and servers your friends can join. |
| [media](media/) | Media | Servers for your music, films, books and live streams. |
| [network](network/) | Network | DNS ad blockers, file sync and other network services. |
| [ai](ai/) | AI | AI models and chat apps that run on the desktop itself. |
| [creative](creative/) | Creative | Apps for drawing, 3D, photos, video and sound. |

Each recipe has a folder of its own, like [agents/hermes-agent](agents/hermes-agent/), holding the recipe (`zydra-recipe.yaml`), its icon and a README.

## Launch a recipe

From your own computer, with the recipe's id (its folder name):

```sh
ssh -t zydra.sh launch hermes-agent
```

`ssh zydra.sh launch` lists every id. In the desktop, the Launch panel has the same list. Each recipe also has a page at `https://zydra.sh/launch/<id>/`.

Nothing runs until you approve the launch screen. It shows what the recipe installs, the ports it opens and the credentials it asks for.

## Add or change a recipe

[CONTRIBUTING.md](CONTRIBUTING.md) covers writing a recipe, testing it in your own desktop, running the checker and what review looks for.

## Licence

Everything here is MIT, see [LICENSE](LICENSE): the recipes, their READMEs, the icons and the checker in [checker/](checker/). One exception: where a recipe's icon is the app's own logo, the logo stays the mark of the app's owner. It is here only to name that app, and the MIT licence gives no rights to it.

The checker's dependencies are all under permissive licences (MIT, Apache-2.0, BSD, ISC, Unicode and similar). [checker/DEPENDENCIES](checker/DEPENDENCIES) lists each one, and CI refuses a dependency without such a licence.
