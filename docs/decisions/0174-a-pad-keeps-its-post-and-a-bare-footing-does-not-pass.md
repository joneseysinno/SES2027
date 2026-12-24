# 0174 A pad keeps its post, and a footing with no load does not pass

Status: Proposed 2026-12-24 (found by trying "Run member checks" of ADR 0164 on
the Bailey set in the running app; aj reviews it with the pull request)

Context: saving the Building criteria writes the building's parts again and
worked out every force flow afresh from the parts' relationships. A takeoff
names the pad under each post itself, with no relationship, so those flows were
lost. The pad's sheet ran again with no load and changed from FAILS at 1.08 to
PASSES at 0.21.

Decision:

* **Saving the building keeps the flows it did not make** (`rederive_flows`).
  Ends the rules made follow the relationships as before; the others stay while
  both things exist.
* **A footing with no load from above does not pass.** It says NO PASS and what
  is missing, as for a blank site value (ADR 0169), however it came to be run.
* **A size nobody kept follows its load on every run**, not only while its page
  is open (`Method::follow`): beams and joists that run again after a criteria
  change take the first size in their table that works. A size kept with Use, or typed, is
  never changed.
* **A wall's wind and earthquake are not weight.** They push it sideways (ASCE 7
  chapter 30 and 12.11.1), so a wall surface gives only its other loads to what
  it stands on. Both still show in the Building criteria.

Consequences: a footing under a wall in a project with S_DS comes out slightly
lighter in its seismic rows when next run. The building's own earthquake
overturning and the vertical 0.2 S_DS D are not changed. A project whose pads
already lost their loads needs Build pressed once more.

Not covered: header end reactions on a strip footing, a beam's own weight on
its post, and loads typed on a beam reaching the post and pad (ADR 0179 adds them).
