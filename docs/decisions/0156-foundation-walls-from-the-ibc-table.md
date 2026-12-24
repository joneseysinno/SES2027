# 0156 House foundation walls: IBC soil loads, one centered curtain, and two checks that ask what the code asks

Status: Proposed 2026-12-23, for aj to confirm in the pull request (follows ADR
0021, 0026, 0035 and 0138).

## Context

A house foundation wall is a 6 or 8 in. wall with one curtain of bars near the
middle, often with no soils report. The retaining wall sheet could not draw or
check one held at the top (it always had two curtains), took soil pressure only
from φ or a typed equivalent fluid, and carried ASCE 7-22 snow at full strength
level into the service bearing check. The Bailey walls also failed two checks
for reasons the code does not give.

## Decision

1. **Soil load from IBC Table 1610.1** is a third way to set the pressure, by
   soil class: active for a free wall, at rest for one held at the top, and
   active for a wall to 8 ft held by a flexible diaphragm (1610.1).
2. **A held wall may have one centered curtain** up to 10 in. thick. The
   default is still two curtains.
3. **Service snow takes the factor of the edition**, 0.7 with ASCE 7-22. The
   factor is an own value.
4. **Earthquake earth pressure is asked for above 6 ft of backfill** in SDC D
   to F (IBC 1803.5.12), not for every wall.
5. **φM_n < M_cr is a limit on the slender-wall method of ACI 318-19 11.8, not
   on the wall.** Outside it (or above 0.06 f′c A_g) the nonsway magnifier of
   6.6.4.5 is used, as 11.4.1.3 provides. A section that is not
   tension-controlled still fails.
6. **Crack control uses the service bar stress** (24.3.2.1), not above ⅔f_y.
   With one centered curtain the flat ⅔f_y gave spacings under 6 in. for walls
   whose bars work at 14 ksi, and the designer answered with #7 at 6 in.
7. **Utah's empirical wall table** (Table 1807.1.6.4, Utah Code 15A-3-108) is
   shown beside the calculated wall when asked for. It never changes the
   verdict: the table is a separate path with its own conditions.

8. **The three results follow ADR 0148**: check rows, tables of every
   combination and case, loads handed on, and second looks by direct stiffness
   (held wall), pressure strips and a parabolic stress curve (free wall).
9. **A foundation wall starts at 8 in.** (aj, 2026-12-23: it makes framing on
   it easier). A new sheet opens on a free 4 ft wall, 8 in. thick, with soil to
   its top, instead of the 12 ft retaining wall, which stays as an example. The
   thickness is still an input, and a thinner wall as drawn can be checked with
   an own least thickness.

## Consequences

The method is version 11.0.0. Designed cantilever stems can come out with wider
bar spacing than before. The three IBC table values and the 6 ft rule were read
from published adoptions, not the ICC print, and are marked for confirmation in
the code library.
