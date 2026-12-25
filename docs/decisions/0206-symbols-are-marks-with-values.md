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

Consequences:

* A symbol an engineer makes needs a home in the ledger with the same fields,
  and a screen to draw it. The file then becomes what a new install starts
  with. That is the next step, and it changes no placed symbol.
* These are not yet prototypes (0083): a prototype describes a thing in the
  building, and a symbol how something looks on paper. A symbol that places
  or names a real beam should point at one.
* An SES older than a symbol says it does not have it, and draws nothing.
