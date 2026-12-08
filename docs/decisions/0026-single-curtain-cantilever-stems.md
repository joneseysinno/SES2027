# 0026 Cantilever stems may have one curtain

Status: Accepted 2026-12-08 (for testing). Follows 0022.
Context: aj (2026-12-08): "do we have to have a double curtain on a 8" thick
retaining wall? we want to make the 8" wall have a single curtain." The
designer always used two layers, and the stem-thickness step cited ACI 318-19
11.7.2.3 as "walls thicker than 10 in. need two layers" without its exception
for single-story basement walls and cantilever retaining walls.

Decision: a cantilever stem has a curtain layout, `Wall.curtain`:
`Double` (default), `SoilFace` (one layer at the soil-face cover) or `Center`
(one layer at h/2). `DesignBrief.curtain` fixes it; left blank, the designer
tries all three at each thickness and keeps the cheapest wall plus footing
that passes (aj chose "designer picks per wall").

With one curtain:
- `vert_outside` is the only vertical layer (`vert_inside` is kept equal to it
  so older readers see a sane value). Soil-face tension uses d = h − p,
  exposed-face tension (load at the top toward the backfill) uses d′ = p, with
  p the distance from the soil face to the curtain.
- Horizontal steel is one layer: ρ_t = A_s/(12h) against Table 11.6.1.
- Crack control (Table 24.3.2) uses the clear cover from each face in tension
  to the curtain, so a centered curtain needs close spacing (c_c ≈ h/2).
- Cover is checked from both faces to the curtain; the lap uses c_b = min(p,
  h − p, s/2).
- Drawing, schedule (no V2, one H1 layer), summary and the generated form
  (/design/curtain) follow. A propped wall is always two layers.

Consequences: retaining_wall 6 → 7 (results change: most cantilever designs
now come out single curtain at the soil face, since the cost ranking counts
only concrete and steel). Saved runs stay at 6 and are offered an upgrade.
The cost model has no labour or appearance term: an engineer who wants two
curtains on a wall people see fixes `Double`. The classic screen has no
curtain control yet (the generated form does).
