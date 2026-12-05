# 0012 Wind on the building: envelope where low-rise, directional otherwise, plus C&C

Status: Accepted 2026-12-05
Context: The Wind (building) sheet was a stub. aj chose on 2026-12-05 to
carry both MWFRS procedures: the envelope procedure (Ch. 28) where a
block is low-rise and the directional procedure (Ch. 27) otherwise, with
components and cladding (Ch. 30).

Decision: `ses_criteria::wind_building` works each block from Building
geometry: h (eave where the slope is 10° or less), Kh and qh from the
adopted edition's Table 26.10-1 and Eq. 26.10-1 (7-16 keeps Kd in qz,
7-22 moves it to the pressure equations; passing Kd to both makes the
same code right in either), MWFRS wall shear in both plan directions by
both procedures (case A across the ridge, case B along it, end zones 2a),
the minimum 16 psf, and C&C wall zones 4 and 5 and low-slope roof zones
1′ to 3 at the entered effective area with the worst sign of GCpi. The
envelope result is the design value where the block is low-rise (h ≤ 60 ft
and h ≤ its least width) unless the engineer picks directional
everywhere. Coefficients are new library encodings (`?`): Fig. 27.3-1,
Fig. 28.3-1, the a formula, 27.1.5 minimums, Fig. 30.3-1 and Fig. 30.3-2A
as log-linear readings of the curves.

Consequences:
* Wind shear per block and direction and C&C pressures are shared values
  (`wind.mwfrs_shear`, `wind.p`, `wind.qz`).
* Not covered: roof horizontal components and roof MWFRS pressures in the
  directional procedure for sloped roofs normal to the ridge, sloped-roof
  C&C (over 7°), h over 60 ft C&C, torsional load cases, parapet and
  overhang pressures, and shielding between blocks (each block stands
  alone).
