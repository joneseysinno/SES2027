# 0227 Calculations are tied to makers' documents by the source they print

Status: Accepted 2026-12-26 (aj: "lets build this with the recommendations",
step 7 of https://claude.ai/artifact/Xf8V5rr5S7978mNpsuafsf). Follows
[ADR 0135](0135-connectors-from-the-makers-table.md) and
[ADR 0203](0203-editions-and-project-copies.md).

Context: the plan wanted a new catalog edition to name the calculations it
affects, and a number to open the page it is from. The calculators read makers'
values from tables built into SES, not from the library, so no link in the
ledger says which PDF a number is from. The sheets do print it:
`Simpson Strong-Tie C-C-2026 p. 158-164`.

Decision:

* **The printed source is the link.** A document number and page are read out of
  the calculation's text, and matched with the edition's name, title or file
  name. Every calculation saved before today is tied at once, and a new
  calculator has nothing to declare.
* **A cited page opens in SES**, at the PDF page that carries that printed
  number. When the project does not have the document, SES says where it is or
  that it is missing.
* **A document lists the calculations that use its numbers**, on the project and,
  in the library, on every project the person may read. Those from an edition
  other than the one in use are marked to be checked.

Other ways: calculators that read the library's products would make the link
exact, but every value would wait for someone to type it, and the tables in SES
are tested. Links written at each save would miss the calculations that exist.

Consequences:

* **Taking a new edition changes no number.** The values in SES change when its
  tables do. The list says what to check, not what is wrong.
* A document whose name, title and file name have no number, such as
  `Wood catalog.pdf`, is not recognized. Give its edition the name `C-C-2026`.
* Connectors picked in drafting details are not listed yet, only calculations.
* A member sized from a product in the library (`sizing.uses`) is not listed; no
  screen makes that choice today.
