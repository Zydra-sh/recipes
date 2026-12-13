# The rulesets on main

Two branch rulesets for `main`, in the format GitHub's rulesets API takes and its settings page imports. They are two because GitHub lets a ruleset's bypass list skip all of its rules at once.

`main.json`, which nobody bypasses:
- the `check` job (`.github/workflows/check.yml`) must pass, so nothing reaches `main` except through a pull request whose checks ran;
- no force pushes and no deleting `main`.

`main-review.json`:
- changes reach `main` only through a pull request;
- the pull request needs one approval from a code owner (`.github/CODEOWNERS`), and a new push dismisses an earlier approval;
- merge commits and squash merges only, no rebase merges;
- the repository admin role may merge its own pull request without that approval (bypass mode "pull request": still a pull request, still the `check` job, never a direct push). The maintainers' own pull requests have nobody else to approve them; everyone else's need a maintainer's.

GitHub offers rulesets on a private repository only with a paid plan, so they go on when the repository is public. As a repository admin, from a checkout:

```sh
gh api -X POST repos/Zydra-sh/recipes/rulesets --input .github/rulesets/main.json
gh api -X POST repos/Zydra-sh/recipes/rulesets --input .github/rulesets/main-review.json
```

or on GitHub: Settings, Rules, Rulesets, New ruleset, Import a ruleset, once for each file. Then check them: `gh api repos/Zydra-sh/recipes/rules/branches/main` lists deletion, non_fast_forward, required_status_checks and pull_request. Zydra's host reads that same address and takes no commit merged on GitHub while it lacks the pull request rule with an approval.
