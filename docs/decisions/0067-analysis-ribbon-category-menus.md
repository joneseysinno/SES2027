# 0067 The analysis ribbon opens sheets from a category menu

Status: Proposed 2026-12-15
Context: Design criteria, Gravity, Lateral, and Foundation each put every
sheet on the analysis ribbon as its own pill. Design criteria already has
six. Gravity, lateral, and foundation grow the same way, and the pills sit
in one wrapping row, so the ribbon runs out of room.

Decision: each of those four categories is one button: a stroke icon, the
category name, and a chevron. The button opens a menu of that category's
sheets. The open sheet's category stays filled, and its row in the menu is
marked. Criteria sheets still navigate to the sheet. Every other sheet
still creates a run on the chosen project. A new sheet joins a menu by
being listed in `suites/analysis-ui/src/groups.rs`; it does not add a pill.
The project tree still lists saved runs. The code library stays a pill.

Consequences: the analysis ribbon stays four category buttons plus the code
library, however many sheets there are. Opening one menu closes the others.
The tree is unchanged, so a saved run is still opened from there, not from
the menu.
