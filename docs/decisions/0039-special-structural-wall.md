# 0039 Special structural wall: one wall, typed demands, ACI 318-19

Status: Accepted 2026-12-10

[0040](0040-wall-openings-and-loads.md) supersedes the sentences below that
say the engineer types Pu, Mu and Vu, and that openings, coupling beams and
wall piers are out of this method. The section checks in this decision still
stand.

Context: SES had no in-plane concrete shear wall. The concrete math that
existed is a single-layer Whitney beam, which is the wrong section for a
wall, and ACI 318 Chapter 18 was only a title in the code library. IBC 2021
and IBC 2024 both adopt ACI 318-19. ACI 318-25 is not in the library and is
not what those adoption bundles use.

Decision: method `concrete.special_shearwall` 1.0.0 checks one given special
structural wall at one critical section. The engineer types the factored
demands (Pu, Mu, Vu). The wall is rectangular, with optional thicker boundary
zones. It is symmetric until the right end is edited. The sheet reports five
governing ratios, in this order, and passes only when every one does: Shear,
Flexure, Axial, Reinforcement, Boundary.

* Shear is 18.10.4. Acv is the web only, so a barbell flange is not shear
  area. αc is 3 at hw/ℓw of 1.5 and below, 2 at 2.0 and above, and linear
  between. Vu is capped at φ times 8 Acv √f′c. φ is 0.75 unless 21.2.4.1
  requires 0.60 because Vn is below the shear that develops Mn, taken as
  Vu·Mn/Mu for the same combination. The fy inside Vn is not taken above
  60 ksi.
* Flexure and axial use plane sections, εcu = 0.003, the Whitney block and
  elastic-plastic bars. The neutral axis is solved at the given Pu
  (compression positive). φMn uses Table 21.2.2 for ties. φPn,max is 0.80 Po.
  Tension Pu is allowed, at 0.90 of the yield force of the bars.
* Web reinforcement is 18.10.2. The 0.0025 minimum may drop to Table 11.6.1
  only when Vu does not exceed Acv λ √f′c. That table now has a longitudinal
  column and a transverse column. When hw/ℓw is at most 2, ρℓ is not taken
  below ρt. (The first draft of this sheet had the inequality the other way.
  18.10.4.3 applies to the stockier wall.)
* Special boundary elements follow 18.10.6. The displacement check is used
  when hw/ℓw is at least 2 and δu/hw is entered, and that drift is not taken
  below 0.005. Otherwise the gross-section stress is compared with 0.2 f′c,
  and 0.15 f′c is reported as the stress where the element may stop. The
  required length, the hu/16 thickness, the confinement height
  max(ℓw, Mu/4Vu), Ash from 18.7.5.4 and the tie spacing are scored when a
  special element is required. When it is not, but an end's longitudinal
  ratio exceeds 400/fy, 18.10.6.5 still requires the 18.7.5 ties. Horizontal
  web bars are developed with Eq. 25.4.2.4a into the confined core when a
  special element is required. Lap class is reported, not designed.
* f′c links to `concrete.fc`. fy and fyt both link to `rebar.fy`; fyt is
  unlinked when the horizontal grade differs. There is no criteria port.
  Demands are not project values.

Out of this method, for later ones: coupling beams (18.10.7), wall piers
(18.10.8), openings, out-of-plane slender walls (11.8), and taking the shear
from a diaphragm. The section math lives in `ses-concrete` and does not read
the code library; `ses-calcs` cross-checks the two. Every new Chapter 18
equation is marked `?` until it is compared with a printed 318-19, and the
sheet says so.

Consequences: a stored run of this method is evidence of one wall at one
section. Adding a coupling beam or an opening is a new method, not a field
on this one. Changing a coefficient is a major version.
