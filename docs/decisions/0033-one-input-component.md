# 0033 One input component for every typed entry; pages follow the saved document

Status: Accepted 2026-12-09 (aj: "make sure all input are using the same
engineering input component ... a table that needs user input should still
use engineer input").

Context: aj saw values snap back to old values on almost every page, and
sometimes a value typed in one field changed another. The wood diaphragm fix
(PR 42) treated one page. An audit of the whole app found five causes that
share no single page:

1. **Dioxus writes an input's `value` on every render.** `value` is marked
   *volatile* in dioxus-html 0.7: the diff writes it even when the string is
   unchanged. On the desktop, events reach Rust synchronously but edits come
   back to the web view a frame later. A render made from keystroke *n*
   lands after keystroke *n+1* is in the box and replaces it. Fast typing of
   `4000` stored `400`; a field "snapped back" whenever a render carried the
   stored value instead of the typed one.
2. **Calculator workbenches kept a second copy that never followed the
   document.** Each workbench seeds a local `inp` from the run once and hands
   edits to the `Doc`. Nothing flowed the other way, so values the server
   filled in (linked f'c, fy, bearing) were never shown, then sent back on the
   next save, and leaving mid-save showed the stale seed on return.
3. **Linked inputs were editable**, but `evaluate()` overwrites them from the
   criteria on every save: a typed 3500 psi came back as 2500.
4. **The last edit was lost when leaving the page.** Hand-off to the `Doc`
   ran in an effect, after render; clicking away right after typing
   unmounted the page first.
5. **Entries were dropped or zeroed silently**: `12 psf` in a raw number box
   wiped it, `2.5` in an hours box became 0 through `unwrap_or(0)`, and the
   old input reverted unreadable text on blur without saying why.

Decision:

* **`ses_ui::EngineerInput` is the only box a person types into**, for
  numbers (unit-aware, `25'`, `300 in`, `12ft*15psf`), text (`text` +
  `on_text`, `live: false` to hand over on leaving), multi-line notes, and
  table cells (`compact`). `TextInput`, `NumberField`, `TextArea` and
  `InputButton` are thin wrappers over it. Selects, checkboxes, sliders and
  file pickers are not typed and stay native.
* **The box has no `value` attribute.** Its first text comes from
  `initial_value` (not volatile); later text is written by a small script
  only while the box is not focused (after leaving it, or when the page
  hands it a new value). Text mode also writes when the page deliberately
  replaces the text while focused (cleared after Enter added an item).
* **Unreadable entries stay in the box, red, with the reason** ("Not saved:
  ... Esc puts back the stored value"). Counts refuse fractions instead of
  rounding to 0 (`integer: true`). `ses_ui::read_number` is the one parser.
* **Workbenches follow the document** with `PageSave::use_follow`: changes
  to the stored copy are rebased into `inp` (`ses_ui::rebase`), and the last
  edit is handed over and flushed when the page unmounts.
* **Linked inputs are locked** with a "linked" badge and the reason, in the
  generated form (`CalcForm { locked }`), the classic retaining wall form,
  and the crane pad. "Entered on this calc" under Criteria links unlocks.

Consequences:

* One place to fix input behaviour; AGENTS.md rule 13 forbids raw text
  inputs.
* Native `select`/`checked` are still written every render. They change in
  one step, so nothing is lost, but a slider dragged on a slow page may
  stutter.
* Verified in the desktop app under Xvfb: `9.875` typed at 8 ms per key
  stored intact; `12.5` typed key by key shows each character; `11.25`
  typed then immediately leaving the page stored 11.25; `120in` in a ft box
  stored 10 and shows 10 after leaving. Before: `4000` stored `400`, f'c
  3500 came back 2500, a last edit vanished on return.
* Not done: a VirtualDom test of the input (needs a web view to show the
  race); select boxes still use `value:` (harmless, see above).
