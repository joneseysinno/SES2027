#!/usr/bin/env sh
# The decision records in docs/decisions: list them, pick a number, check them.
#
#   sh scripts/decisions.sh          every decision: number, status, title
#   sh scripts/decisions.sh next     the next number nobody has taken
#   sh scripts/decisions.sh check    fail if two decisions share a number
#
# There is no list file to edit. The files are the list, so two pull requests
# never write to the same line. "next" and "check" also look at the pushed
# branches that are not on main yet, so two writers do not take one number.
# On Windows, run it from Git Bash.
set -eu
cd "$(dirname "$0")/.."
dir=docs/decisions
main=origin/main

# Two decisions were both numbered 0026 before this check existed, and the
# code cites the first. Do not add to this.
old_pair=0026-single-curtain-cantilever-stems.md

here() { ls "$dir" | grep -E '^[0-9]{4}-.*\.md$' | grep -vFx "$old_pair"; }
on() { git ls-tree --name-only "$1" "$dir/" | sed 's|.*/||' | grep -E '^[0-9]{4}-.*\.md$' || true; }

# This branch's name on origin. GitHub checks out a merge, not the branch, and
# gives the name in GITHUB_HEAD_REF.
mine() { echo "origin/${GITHUB_HEAD_REF:-$(git branch --show-current)}"; }

# Pushed branches that are not on main yet, without this one.
others() {
  git for-each-ref --no-merged "$main" --format='%(refname:short)' refs/remotes/origin |
    grep -vFx -e origin -e origin/HEAD -e "$main" -e "$(mine)" || true
}

# When a branch ($1) first added a decision ($2). Not committed yet: now.
added() {
  t=$(git log --diff-filter=A --format=%ct "$main..$1" -- "$dir/$2" | tail -n 1)
  echo "${t:-$(date +%s)}"
}

fetch() {
  git fetch --quiet origin || echo "Could not reach GitHub; using the branches fetched last." >&2
}

list() {
  for f in "$dir"/[0-9][0-9][0-9][0-9]-*.md; do
    awk '
      NR == 1 { sub(/^# */, ""); number = $1; sub(/^[^ ]+ */, ""); title = $0 }
      /^[-* ]*Status:/ {
        if (tolower($0) ~ /superseded by/) title = title " [superseded, all or part: see file]"
        gsub(/[*]/, ""); sub(/^[- ]*Status: */, ""); sub(/ *[(.;].*/, "")
        status = $0; exit
      }
      END { printf "%s  %-20s  %s\n", number, status, title }' "$f"
  done
}

next() {
  fetch
  last=$({ here; on "$main"; for b in $(others); do on "$b"; done; } | cut -c1-4 | sort -n | tail -n 1)
  echo "$last" | awk '{ printf "%04d\n", $1 + 1 }'
}

check() {
  bad=0
  for n in $(here | cut -c1-4 | sort | uniq -d); do
    echo "Decision $n is used twice:"
    here | grep "^$n-" | sed 's/^/  /'
    bad=1
  done

  # A number another open branch took first. The later one moves.
  fetch
  on_main=$(on "$main")
  for f in $(here); do
    echo "$on_main" | grep -qFx "$f" && continue
    n=$(echo "$f" | cut -c1-4)
    for b in $(others); do
      for g in $(on "$b" | grep "^$n-" || true); do
        [ "$g" = "$f" ] && continue
        echo "$on_main" | grep -qFx "$g" && continue
        if [ "$(added "$b" "$g")" -le "$(added HEAD "$f")" ]; then
          echo "Decision $n ($f) was taken first by $g on $b."
          bad=1
        else
          echo "Note: $g on $b also uses $n. This branch had it first, so that one moves."
        fi
      done
    done
  done

  if [ "$bad" = 1 ]; then
    echo "Rename yours to the number from: sh scripts/decisions.sh next"
    echo "Change its title and every place that cites it too."
    exit 1
  fi
  echo "Every decision has its own number."
}

case "${1:-list}" in
  list) list ;;
  next) next ;;
  check) check ;;
  *) echo "usage: sh scripts/decisions.sh [list|next|check]" >&2; exit 2 ;;
esac
