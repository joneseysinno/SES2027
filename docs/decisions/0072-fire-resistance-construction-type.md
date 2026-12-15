# 0072 "Construction type" reads as the IBC fire-resistance type, and its options and info come from IBC Table 601 in the code library

Status: Proposed 2026-12-15

Context: aj (2026-12-15): "in our building criteria, construction type is
misleading. it should say fire resistence construction or something to that
effect. please come up with better wording than me. info should explain that
also. where is this from and show the table".

The criterion is IBC Chapter 6 "Type of Construction" (Section 602, Types
I-A to V-B), a fire classification. On a sheet that also picks the seismic
system, framing and foundation, "Construction type" reads like a structural
or material choice. The options were typed in the criteria file, the code
library had Table 601 as a title only, and IBC 2021/2024 Types IV-A, IV-B
and IV-C (mass timber) were missing.

Decision:

* The criterion is named **Fire-resistance construction type (IBC Ch. 6)**,
  cites IBC 602, and its help says what it is and is not, who usually sets
  it (the architect, with height and area in Chapter 5), and what the
  structural engineer does with it. The id `construction_type` and the
  option ids (`V-B`, ...) do not change, so saved picks keep working.
* IBC Table 601 (both editions) is library data, stored one row per type
  (`lookup type -> frame ext_bearing int_bearing int_nonbearing floor
  roof`, hours, quantity `fire.rating`, unit `h`) so each type is a node the
  pick points at. `-` = no hourly rating (HT, heavy timber). Every value is
  `?` until aj checks it against the printed code; footnotes are a
  paraphrased note.
* The exterior-wall table by fire separation distance is library data too:
  IBC 2021 Table 602, IBC 2024 Table 705.5 (`was tab 602`; the 2024 code
  moved it to Chapter 7, confirmed by the 2024 Section 602 text).
* The criteria file grows three generic words: `show-table <family> | <loc>
  [| across]` (a code table printed in the info part, skipped where the
  adopted edition lacks it; `across` prints stored rows as columns, as the
  code prints Table 601), `column <output> | <label>`, `blank <text>`.
  Options come `from-table IBC | Table 601`, grouped by type, and each
  option's info line lists its row's hours.
* `EngineerInput` gains `tables: Vec<InfoTable>`: code tables in the info
  part after the citations, the pick's column (or rows) marked, a verify
  mark while `?` remains, footnotes below.
* Criteria sheets' version 5 -> 6 (labels and verify marks change; no
  numbers). The building criteria audit textbook gains the topic.

Consequences: nothing computes with the type yet. Fire separation distance
is not measured from the drawing, allowable height and area are not checked,
and footnote reductions are notes only.
