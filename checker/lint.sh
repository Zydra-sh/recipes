#!/usr/bin/env bash
# The file rules of zydra-sh/recipes, beside the catalog checks
# (CONTRIBUTING.md, "Run the checker"). Every tracked file:
# - no symlinks, submodules or executable bits, nothing over 64 KB, no NUL
#   bytes outside checker/;
# - at the top only README.md, CONTRIBUTING.md, LICENSE, shipped-tools.json,
#   checker/ and .github/;
# - in a category folder only category.yaml and recipe folders, and in a
#   recipe folder only zydra-recipe.yaml, icon.svg and README.md.
# On a pull request (GITHUB_EVENT_NAME=pull_request, with PR_AUTHOR and
# BASE_SHA from the event), changes under checker/ or .github/ are refused
# unless the author is in checker/MAINTAINERS as it is at the base.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

problems=0
problem() {
  printf 'lint: %s\n' "$1" >&2
  problems=$((problems + 1))
}

name='[a-z0-9]+(-[a-z0-9]+)*'
while IFS= read -r -d '' entry; do
  meta=${entry%%$'\t'*}
  path=${entry#*$'\t'}
  mode=${meta%% *}
  object=${meta#* }
  object=${object%% *}
  case $mode in
    120000) problem "$path is a symlink"; continue ;;
    160000) problem "$path is a submodule"; continue ;;
    100755) problem "$path is executable (git update-index --chmod=-x $path)" ;;
  esac
  size=$(git cat-file -s "$object")
  if [ "$size" -gt 65536 ]; then
    problem "$path is $size bytes, more than 64 KB"
  fi
  case $path in
    checker/* | .github/*) continue ;;
    README.md | CONTRIBUTING.md | LICENSE | shipped-tools.json) ;;
    *)
      if [[ $path =~ ^$name/category\.yaml$ ]] || [[ $path =~ ^$name/$name/(zydra-recipe\.yaml|icon\.svg|README\.md)$ ]]; then
        :
      else
        problem "$path does not belong here: a recipe folder <category>/<id>/ holds only zydra-recipe.yaml, icon.svg and README.md"
      fi
      ;;
  esac
  if [ -f "$path" ] && grep -qP '\x00' -- "$path"; then
    problem "$path is binary"
  fi
done < <(git ls-files -s -z)

if [ "${GITHUB_EVENT_NAME:-}" = pull_request ]; then
  : "${BASE_SHA:?BASE_SHA is the pull request's base commit}"
  : "${PR_AUTHOR:?PR_AUTHOR is the pull request author's login}"
  changed=$(git diff --no-renames --name-only "$BASE_SHA" HEAD -- checker .github)
  if [ -n "$changed" ]; then
    maintainer=no
    while read -r login _; do
      case $login in '' | '#'*) continue ;; esac
      if [ "${login,,}" = "${PR_AUTHOR,,}" ]; then
        maintainer=yes
      fi
    done < <(git show "$BASE_SHA:checker/MAINTAINERS" 2>/dev/null || true)
    if [ $maintainer = no ]; then
      problem "@$PR_AUTHOR changed files a recipe pull request may not change (checker/MAINTAINERS): $(printf '%s ' $changed)"
    fi
  fi
fi

if [ $problems -gt 0 ]; then
  printf 'lint: %d problem(s)\n' $problems >&2
  exit 1
fi
printf 'lint: ok\n'
