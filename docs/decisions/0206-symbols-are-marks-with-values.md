# 0206 A symbol is a mark with values, drawn from a definition

Status: Proposed 2026-12-25 (aj: "custom markup for engineering symbols", "i
don't want these to be stamps", and markup that follows a scale). aj has not
yet confirmed this reading of "not stamps". Extends 0199.

Context: aj's Brown set carries 54 boxed callouts, 39 beam tag boxes and two
snow drift triangles, each drawn by hand from boxes, lines and text that do
not know about each other. The two triangles are 10.5 ft long at the plan's
scale and their words say 10 ft.

Decision:

* **A placed symbol is a mark** (kind `Symbol`): it says which symbol, which
  version, and what was typed into it. Saving, history, undo, live drawing
  and who may change it are those of every other mark (0199).
* **Values are changed one at a time.** Two people changing the load and the
  width of one drift both get theirs.
* **The drawing is worked out, never stored.** Each place in a definition is
  a formula (0104) in points of paper, along and across the symbol. `ft` is a
  foot of building at the scale where the symbol stands. `width*ft` is real
  size and `12` is paper size, so one part can be both: a drift's length is
  real and its height stands for the load.
* **A part drawn at real size needs a scale.** Without one the symbol is not
  placed, and says why. If a scale is taken away later, the symbol says so in
  its place. A corrected scale corrects every symbol.
* **A definition is data** (`suites/library/symbols.json`), and the screen
  knows no symbol by name. A placed symbol keeps its version, so every
  version ever shipped stays in the file and a new one never changes a sheet.
* The first four, from aj's own sets: beam tag, size callout, snow drift,
  square footing.
* **An engineer makes the rest.** A definition is one ledger record (space
  94) in the same form as the file. It is for its maker, one project, or the
  office. The maker, those who work on the project, and any engineer may
  change it, in that order (aj: "keep history and those with permission can
  change").
* **Each save is a version, and a sheet keeps the one it was drawn with.**
  The mark then offers the newer one, and taking it is a change to the mark
  with its own history and undo. A symbol is never deleted, only no longer
  offered. Saving is a button here, not automatic: every save is a version
  that sheets may name.
* **Two people saving one symbol**: the second is told, and chooses to save
  theirs as the newest or as another symbol. The first stays in the history.
* **A sheet carries its definitions.** Whoever may read a sheet sees its
  symbols, even one kept for its maker alone.
* **No formula has to be typed.** Parts are drawn at real or paper size, and
  a part's width or height can be set by a value from a list. Words stand a
  fixed distance on paper past the edge they follow. The formulas this writes
  can be read and changed.
* **Marks already on a sheet can become a symbol**, real size where the sheet
  has a scale there.

Consequences:

* The four that come with SES are changed by copying them. They stay in the
  file, so a sheet never waits for an install to be filled.
* A value removed in a newer version stays with the mark, unseen, so going
  back brings it back.
* A symbol being made is not kept until it is saved. Leaving the page loses it.
* These are not yet prototypes (0083): a prototype describes a thing in the
  building, and a symbol how something looks on paper. A symbol that places
  or names a real beam should point at one.
* An SES older than a symbol says it does not have it, and draws nothing.
