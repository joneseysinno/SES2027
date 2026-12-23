# Decisions

One short file per decision that shapes how SES is built, numbered in order.
Keep it under a page, never rewrite history: if a decision changes, add a new
file that supersedes the old one and say so in both.

**There is no list here, on purpose.** The files are the list. A list typed by
hand was the one place every pull request wrote to, so it conflicted on almost
every merge. Do not add one back. To see every decision with its status:

```sh
sh scripts/decisions.sh
```

## Adding one

1. Get a number: `sh scripts/decisions.sh next`. It also looks at pushed
   branches that are not merged yet.
2. Write `NNNN-short-name.md`:

   ```md
   # NNNN What was decided, in one line

   Status: Proposed 2026-01-31

   Context: what was wrong or missing.

   Decision: what we do now, and why this way.

   Consequences: what gets easier, what it costs.
   ```

   The title and the status are what the list shows, so make them say enough.
3. Push it soon, so the next writer sees the number is taken.
4. Run `sh scripts/decisions.sh check`. GitHub runs it on every pull request
   too. If two branches took one number, the later one moves.
