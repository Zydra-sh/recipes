# The ruleset on main

`main.json` is the branch ruleset for `main`, in the format GitHub's rulesets API takes and its settings page imports:

- changes reach `main` only through a pull request;
- the pull request needs one approval from a code owner (`.github/CODEOWNERS`), and a new push dismisses an earlier approval;
- the `check` job (`.github/workflows/check.yml`) must pass;
- no force pushes and no deleting `main`;
- merge commits and squash merges only, no rebase merges;
- nobody bypasses it.

GitHub offers rulesets on a private repository only with a paid plan, so it goes on when the repository is public. As a repository admin, from a checkout:

```sh
gh api -X POST repos/Zydra-sh/recipes/rulesets --input .github/rulesets/main.json
```

or on GitHub: Settings, Rules, Rulesets, New ruleset, Import a ruleset, and pick `main.json`. Then check it: `gh api repos/Zydra-sh/recipes/rules/branches/main` lists the four rules. Zydra's host reads that same address and takes no commit merged on GitHub while it lacks the pull request rule.
