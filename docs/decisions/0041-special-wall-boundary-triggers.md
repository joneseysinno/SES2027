# 0041 Special wall boundary elements only where 18.10.6 triggers them

Status: Accepted 2026-12-10

Context: aj reported that the special structural wall sheet (ADR 0039, 0040)
always failed on boundary elements, including the 6 in ICF walls aj designs
most. Two faults caused it:

* When no special element was triggered but an end's ρ exceeded 400/fy, the
  sheet ran the full special-element confinement (Ash from Eq. 18.7.5.4,
  hx ≤ 2b/3, s ≤ b/3). 18.10.6.5(a) asks for less: ties laid out per
  18.7.5.2(a)-(e) (hx ≤ 14 in) at the spacing of Table 18.10.6.5(b), and no
  Ash. On a 6 in wall with ICF cover the old check gave D/C near 16.
* The displacement trigger omitted the 1.5 on δu/hw that 318-19 added
  (Eq. 18.10.6.2a), and 18.10.6.2(b) (width √(0.025 c ℓw) or drift capacity
  δc/hw ≥ 1.5 δu/hw) and the 12 in width of 18.10.6.4 when c/ℓw ≥ 3/8 were
  missing. That error was unconservative, the opposite of the complaint, but
  it is fixed here too.

Decision: method `concrete.special_shearwall` 3.0.0 answers 18.10.6 in the
order the code asks it, as two steps on the sheet for each combination:

1. Trigger. 18.10.6.2 when hw/ℓw ≥ 2 and δu/hw is entered (c ≥ ℓw / (600 ·
   1.5 δu/hw), δu/hw ≥ 0.005), otherwise 18.10.6.3 (σ on the gross section
   > 0.2 f′c). The step shows the numbers, the verdict and the margin.
2. Edge. One of three outcomes:
   * special: 18.10.6.4 length, width (hu/16; 12 in when hw/ℓw ≥ 2 and
     c/ℓw ≥ 3/8), hx ≤ min(14, 2b/3), s ≤ min(b/3, 6db, so), Ash, height
     max(ℓw, Mu/4Vu), and for the displacement path 18.10.6.2(b)(ii) or
     (iii) (Vu stands in for Ve). Horizontal bars develop in the core.
   * ordinary: ρ at an end > 400/fy. Ties at that end only, spacing from
     Table 18.10.6.5(b) for the region near the critical section, hx ≤ 14 in,
     no Ash. The extent max(c − 0.1ℓw, c/2) is reported, not checked
     against the entered zone.
   * none: no boundary ties; the tie inputs are unused.
   18.10.6.5(b) hooks or U-stirrups are reported when Vu ≥ λ √f′c Acv.

ρ at an end is the end bars over the entered zone length times its
thickness (see Fig. R18.10.6.5). Thin walls (tw ≤ 8 in) get a note with the
limits that make a special element impractical at that thickness. The two
curtain requirement of 18.10.2.2 now names its reason (hw/ℓw ≥ 2 or Vu >
2λ√f′c Acv). Each combination carries `boundary_need` and
`boundary_trigger` for the result table.

The code library gains 18.7.5.2, 18.10.6.1, Eq. 18.10.6.2a/b, the 12 in
width and Table 18.10.6.5b; `ses-calcs` cross-checks them against
`ses-concrete`. All stay `?` until compared with a printed 318-19.

Consequences: a 2.x run opens as needing an upgrade; the input carries over
unchanged and the boundary result can change. The blank example now uses
δu/hw = 0.010 and shows the not-required path with 18.10.6.5 ties.
