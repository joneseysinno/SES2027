# 0211 A free foundation wall can count the soil on its other side

Status: Proposed 2026-12-25, for aj to confirm in the pull request (follows ADR
0156)

Context: most house stem walls have soil on both faces (aj, 2026-12-25: "Soil
on both sides"). The sheet took the soil on the toe side as weight only, so it
failed walls that have almost no net push. Typing the height difference as the
backfill is not a way round it: the net push is K γ (H d − d²/2), larger than
that of a wall d high.

Decision:

1. The "soil over the toe" is now the **soil height on the other side**, and a
   switch, **Filled on both sides**, makes it push back. Off is the wall filled
   on one side only, and is how every saved sheet opens.
2. The push back is at the same pressure per foot as the backfill, level, with
   no surcharge. Safety factors are on the net push (IBC 1807.2.3), at 1.0 times
   both sides. ASCE 7 2.4.1 would take 0.6 of a resisting H; the factor is an
   own value.
3. Strength takes the push back at 0.9 and adds a combination the other way,
   0.9 H against 1.6 H from the other side, for the exposed-face steel.
4. With the two heights within 6 in. of each other the stem retains nothing, so
   its least vertical steel is that of a wall (ACI 318-19 11.6.1) and not of a
   one-way slab (7.6.1.1).
5. The sheet reports, without judging, the wall filled on one side only and how
   far one side may lead the other, and warns to fill both sides together.
6. A wall held at the top ignores the inner soil, which is conservative. The
   earthquake increment is kept whole on the higher side.

Consequences: method 11.1.0. Items 2 and 4 are the engineer's judgement to
confirm. The push back must not be counted where that soil can be dug away.
