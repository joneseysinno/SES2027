# 0163 One change moves every sheet that uses it

Status: Accepted 2026-12-24 (aj: "site and building values should be available to the whole project ... these should be linked so one change will change all downstream")

Context: a number box could follow a project value only where its method had
declared the input in `Method::links`, by the exact quantity. Most boxes had
not, most criteria numbers were not published, and no calculated result was.
S_DS was published in g and refused by an S_DS box. An expression could name
a criteria value, but nothing recorded that it did, so nothing moved when the
value did.

Decision:

* Every number on the design criteria sheets is a shared value, with or
  without a library quantity, under the heading it is printed under.
* A method lists what other sheets design for in `Method::gives`. The store
  keeps those as values too (space 86), under a name made from the sheet's
  title (`roof_beam/support_a/dead`). The name holds still while a sheet uses
  it, and a new sheet never takes the name of a deleted one that is still
  written somewhere.
* A link is an expression that is one name (`seismic_sds`). Every number box
  and load cell takes one. Each name used is a `calc.input` edge, so "used
  by", stale flags and the graph see it. A loop between sheets is refused.
* After every save the server runs the sheets downstream, sources first, in
  the background. Issued sheets, and sheets waiting on an upgrade, are left
  alone and say they are stale. A sheet that can no longer be worked keeps
  its last result and says why. One that stops passing is put in the
  project's activity.

`Method::links` stays: it links a new sheet by itself, by quantity.

Consequences: a new result is linkable by adding a line to `gives`. Results
move without anyone opening the sheet, which is the point and also the risk:
issue a sheet to freeze it. Level matters when linking a force: wind and
seismic from the diaphragm are strength level, hold-down and drag forces are
ASD, and the label says which.
