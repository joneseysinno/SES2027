# 0042 Lintels as strut-and-tie coupling beams; result pictures

Status: Accepted 2026-12-10

Context: aj asked for result pictures that show the forces and stresses
around each opening, and better detailing pictures. aj designs 6 in ICF
walls with a single curtain, C-hooks and S-hooks, and asked to design the
concrete over an opening with the strut-and-tie method. The lintel was
checked with the wall shear equation and a Whitney section, and the only
detail picture was a generic jamb.

Decision: method `concrete.special_shearwall` 4.0.0.

* Each lintel is classified by 18.10.7 (ℓn/h and 4λ√f′c Acw): diagonal
  bars required (18.10.7.2), special moment frame beam (ℓn/h ≥ 4,
  18.10.7.1) or neither (18.10.7.3). The 18.10.7.2 exception is stated on
  the sheet. When diagonals are required the lintel fails.
* The lintel is then a strut-and-tie model (`ses_concrete::wall::stm`):
  top and bottom bars are the chord ties, one diagonal strut per panel,
  panels added until each strut is at least 25° from the ties (23.2.7),
  C-hooks are the vertical ties. φ = 0.75; fce = 0.85 βs f′c with βs 0.75
  when the web ρ is at least 0.0025 both ways (23.5.1), else 0.4; C-C-T end
  nodes βn 0.80; node faces 2d′ by 2d′. 23.11 for SDC D-F: struts and nodes
  at 0.8 fce, chords developed for 1.25 fy past each jamb. Chord tension is
  Vu (ℓn + a) / 2z. The chord D/C is the lintel's flexure ratio; strut,
  C-hook and angle are its shear ratio.
* Openings gain `hook_bar` and `hook_spacing_in` (C-hooks, default #4 at
  8 in; 0 means none).
* `result_views` draws, from a finished run: the wall elevation with each
  pier's V, P, M, τ and edge stresses and each lintel's forces and truss;
  per lintel the truss, the bars with C-hooks and anchorage lengths, and a
  section through the ICF core; and a plan of the horizontal bar hooking
  around the jamb bars. The sketch vocabulary gains `Fill::Opening` and
  `Stroke::{Rebar, Strut, Tie}`.

Caveats, said on the sheet: a conventional coupling beam under 18.10.7.3
strictly takes the 18.6 beam hoops, which a single 6 in curtain cannot
form; treating C-hooks as enough is engineering judgment. A lintel not
counted in the lateral system is not a coupling beam. Chapter 23 values
are flagged `?` until checked against a printed 318-19.
