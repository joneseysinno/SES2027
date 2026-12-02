# Decisions

One short file per decision that shapes how SES is built, numbered in order.
Copy the template, keep it under a page, never rewrite history: if a decision
changes, add a new file that supersedes the old one and say so in both.

| # | Decision | Status |
| --- | --- | --- |
| [0001](0001-one-save-path.md) | One save path for every screen; rules stay with each suite | Accepted 2026-12-01 |
| [0002](0002-versions-and-change-feed.md) | Versions in the graph, saves announced on a feed | Accepted 2026-12-02 |

## Template

```markdown
# NNNN Title

Status: Proposed | Accepted YYYY-MM-DD | Superseded by NNNN
Context: what problem forced a choice.
Decision: what we do now, in one or two sentences, then details.
Consequences: what gets easier, what gets harder, what is left to do.
```
