# 0056 Wood and concrete columns: two worksheets, fed by the force flow, sized by an optimizer

Status: Proposed 2026-12-14
Context: aj: "we need to build the structural analysis pages for the wood
concrete columns. the user enters in the length and loads--or come from the
drawings and the solver--and the solver will optimize the column size."

Read as two worksheets (a wood post and a reinforced concrete column), not a
composite wood-concrete member. "The solver" is read as the force flow
(loads from the members above, ADR 0049 / building types) plus a size
optimizer; SES has no frame solver yet, so end moments are typed.

## Decision

**`wood.column` 1.0.0** (`ses_wood::column`, `calcs/members/src/wood_column.rs`).
NDS 2024 ASD. Sawn posts (4x4 to 8x8; 6x6 and up from Table 4D), built-up
2-4 ply studs (15.3, Kf 0.6 nailed / 0.75 bolted), glulam, and SCL (PSL).
CP by Eq. 3.7-1 with c 0.8 / 0.9, ℓe = Ke ℓu (Table G1), weak axis
unbraced length or sheathed (studs braced by the wall). Every ASCE 7 2.4.1
combination with its own CD; combinations whose W, E, S or Lr are absent are
skipped. Eccentric load and wind on the face give Eq. 3.9-3. Bearing on
the plate (Fc⊥ of the softer of post and plate) or end grain on concrete.
Uplift 0.6D − 0.6W / 0.6D − 0.7E reported as tension. Also: P′ against
height and the tallest height that passes (bisection).

**`concrete.column` 1.0.0** (`ses_concrete::column`,
`calcs/members/src/concrete_column.rs`). ACI 318-19, rectangular tied or
round tied/spiral. Strain-compatibility P-M diagram (both axes on a
rectangle), φ by Table 21.2.2 with the transition, φPn,max cap.
Combinations from the library's Table 5.3.1 rows (absent cases masked,
duplicates removed, wind and seismic both signs). Slenderness: 6.2.5.1
limits (34 + 12 M1/M2 ≤ 40 braced; 22 sway; M1/M2 negative in single
curvature), moment magnifier with EIeff = 0.4EcIg/(1+βdns), Cm,
M2,min = Pu(0.6 + 0.03h); sway frames magnify with the column's own Pu/Pc
(a storey sum needs the frame). Shear with Nu/6Ag, ρg 1-8 %, bar count and
clear spacing, tie size/spacing (25.7.2) or spiral ratio (25.7.3.3).
f′c and fy link to the project criteria (office 2,500 psi minimum).

**Loads.** Each sheet takes (a) `loads`, the case loads that arrive on the
force flow from members above, (b) tributary areas typed as psf × width ×
length, (c) point loads in lb, and (d) concrete only: end moments by case.
Building types now check wood wall kings/trimmers and post-line posts with
`wood.column`, and a new `column/concrete` type with `concrete.column`,
each fed `/loads` by `flow.force` and `/height_ft` by `size.z`. The wood
beam now passes its larger end reaction per case on `/link` (1.2.0), so a
header feeds its trimmers and a beam its posts.

**Optimizer.** Each result carries `optimized`: the smallest section that
passes under the same height, loads and materials. Wood: smallest area in
the sizing families (sawn, built-up, PSL, glulam), the user's kind first,
narrowest-width filter for walls. Concrete: sizes up from the smallest side
(or holding b at a wall thickness), and for each size the least steel and
ties/spiral that detail. The page shows "your design and the optimized
design" side by side with Use optimized, and a sizing table with Use.

## Not done

Biaxial bending (rectangles check each axis on its own), LRFD for wood,
storey-level ΣPu/ΣPc for sway, second-order analysis, columns in a frame
solver, fire design, Southern Pine, connection design, timber values beyond
the common grades (flagged verify on the page).
