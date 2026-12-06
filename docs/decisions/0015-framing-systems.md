# 0015 Floors call out a framing template; members are derived

Status: Accepted 2026-12-06
Context: aj wants drafting to be graph based and very different from
traditional CAD: a designer, drafter or engineer calls out a floor template
("F1") and changes a few numbers, and the framing, the checks, the details
and the schedules follow. Details and fasteners should live in the
templates, the fastener schedule should come from the drawing, details
should be checked on the load path and be easy to swap, and lumber is
ordered nominal. An engineer checks templates; drafters and engineers may
change the drawing, but only an engineer changes the calcs.

Decision: a floor part stores one **system** record: the template it calls
out and only what this floor changes (mark, span axis, joist, spacing, live
load, detail swaps, supports, openings, walls above, evidence). Everything
else is derived by `ses_framing::frame`, never stored: members, checks,
detail uses with their loads, findings, the lumber list, the fastener
schedule and the framing plan.

* Templates (`ses_framing::template`) are the office library: layers top
  down (dead load, structural depth), a joist, spacing, rim, blocking,
  limits, one detail per connection, and rules (opening framing, double
  under parallel walls, edge blocking, mid-span blocking). A template has
  `checked: Option<Checked>`; unchecked templates raise a finding.
* Details (`ses_framing::detail`) are keyed by connection and carry how they
  repeat (each place, along a length, per panel, per piece of hardware) and
  their capacity (bearing per NDS 3.10, an allowable, or not set). A detail
  whose capacity is not set warns when it is on the load path.
* Joists are checked by `ses_wood::joist::check_joist` (also the
  `floor_joist` calculator). NDS factors (CD, Cr, CF) are read from the code
  library; I-joist allowables are typed from maker literature and marked
  verify until an engineer checks them.
* Storage: one `framing_system` node (space 28) per framed floor, a compact
  CBOR record with numbered fields, linked by a `part.system` edge.
* Drafting: the framing plan is a `ses_calc::sketch::View` drawn to the
  office spec (`view::OFFICE`): joists dashed, built-up members, rims and
  blocking solid, beams shaded, with the callout and dimensions.

Consequences: a spacing or joist change re-frames and re-checks the floor
on the next read, and the schedules follow. Not yet: supports and openings
as their own graph nodes with links, member nodes linked to calc nodes
(`member.checked_by`), IRC span tables, walls and roofs as systems, the PDF
reader that turns scanned wall lines into wall nodes, and the wgpu drafting
engine. Supports and openings on Rickert are typed from sheet S-1.
