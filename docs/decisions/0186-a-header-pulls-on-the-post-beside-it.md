# 0186 A header pulls on the post beside it

Status: Accepted 2026-12-24 (coordinator's call, reported to aj)

Context: the shear wall sheet spread the roof uplift along the piers only.
The uplift over an opening goes through the header to the posts on each side,
where the hold-downs of the piers beside it stand. It was left out, so the
pull was too low beside wide openings.

Decision:

* A pier of a segmented wall adds H to the pull at its end beside an opening:
  half the opening's width times 0.6 of the uplift less 0.6 of the dead load
  on the header. H stands on the hold-down's line, so it adds to T whole.
* The dead load on the headers has its own box, since the wall over an
  opening weighs less than a full pier. Left blank, none is taken off.
* One pull is given per pier, for the worse end. A header with more dead load
  than uplift helps only a pier with an opening at both ends.
* For how the piers share the shear, H only uses up the dead load that keeps
  the hold-down slack. The stretch H makes by itself is there before any shear
  and is left out: counted in, it would relieve a narrow pier of its share.
* The header's push down is not added to the post's compression: it stands on
  its own trimmers, which the header and post sheets design.

Not covered: a gap between separate walls of a line, whose width the sheet
does not know; a portal frame, whose strap is APA's. Perforated and
force-transfer walls already count uplift over their whole length at the ends.

Consequences: `wood_shearwall` 6.0.0. Walls with no opening, or no uplift and
no header dead load typed, are unchanged.
