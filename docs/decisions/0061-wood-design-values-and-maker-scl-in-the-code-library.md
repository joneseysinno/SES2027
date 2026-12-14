# 0061 Wood design values and maker SCL live in the code library

Status: Proposed 2026-12-14

Context: the wood sheets carried their reference values in Rust match arms:
three species and three grades of Table 4A, nine timber lines, and generic
LVL/PSL/LSL grades "from maker literature" that matched no product. aj uses
Southern Pine and MSR lumber on some jobs, specifies Weyerhaeuser and Boise
Cascade SCL, and asked for every Table 4A grade and Table 4D. The tension size
factor also disagreed with Table 4A (finding F4).

Decision:

* **NDS Supplement tables are lookups in `nds-2018.code` and `nds-2024.code`.**
  Table 4A: `species grade -> Fb Ft Fv Fcp Fc E Emin` for DF-L, Hem-Fir and SPF,
  every grade (Select Structural, No.1&Btr, No.1, No.2, No.3, Stud,
  Construction, Standard, Utility), the species G, and the size factors of
  both grade groups. Table 4B: Southern Pine, every grade, by width class
  (values already for the size; CF only for 4 in. thick 8 in.+ and over 12 in.).
  Table 4C: MSR grades, with Fv, Fc⊥ and G from the species (footnote 2).
  Table 4D: `species grade use` for beams and stringers (BS) and posts and
  timbers (PT), DF-L and Southern Pine dense grades included, and the timber CM.
* **`ses_wood::lumber` holds keys, not numbers.** `lumber(stock, width)`,
  `size_factors`, `timber(species, grade, use)` read the library and say what
  it lacks ("Utility is 2 to 4 in. wide only"). `values()` stays for callers
  that cannot fail and reads a grade the species lacks as its nearest one.
* **A maker document is an edition.** Weyerhaeuser TJ-9020 (March 2024) and
  Boise Cascade ESR-1040 (September 2023) load like codes, one `tab` per
  product family. Each row is a product: true E, shear modulus G, Emin,
  depth exponent n, density, and whether it is sold for beams and columns.
  It shows on the code library screen, can be checked row by row, and a `?`
  becomes a note on the sheet. Products are keyed `edition/product`.
* **SCL deflection adds shear.** Both makers publish true E and use G = E/16
  in their formulas, so the beam adds M(x)/(κGA), κ = 5/6, to the bending
  shape. For a uniform load this is the makers' 270wL⁴/(Ebd³) + 28.8wL²/(Ebd).
* **Old generic SCL keys still read with their old numbers**, flagged as
  generic, and are no longer offered, so stored calcs do not move.
* The wood beam gains MSR grading and a solid timber member (6x8 to 10x16);
  the column gains MSR. Both methods go to 2.0.0; the diaphragm (6.0.0) and
  shear wall (2.0.0) change because F4 is fixed.

Consequences: correcting a value is a library edit with a check record, not a
code change. 2024 Tables 4A and 4C are marked `?` until compared with the
printed 2024 Supplement (the 2018 rows were checked against AWC's 2018 copy;
AWC's 2024 addenda touch Red Alder and Hem-Fir (North) only). SPF timbers,
maker densities, the Weyerhaeuser depth exponents and the Ft of three Boise
grades are `?`. Table 5B (glulam axial combinations) and MEL grades are not
loaded. Glulam is still three Rust rows (Table 5A) and is the next to move.
