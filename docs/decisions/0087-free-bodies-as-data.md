# 0087 Free bodies are data, drawn one way on every sheet

Status: Proposed 2026-12-16. The tags and key table are superseded by
[ADR 0124](0124-pictures-laid-out-for-their-size.md): values go on the drawing.

Context: aj (2026-12-16): "the detailed result page needs to show free body
diagrams for every calculation. a picture is worth a thousand words. we need
to go through every analysis sheet and update refactor the detail results
with free body diagrams that make it easier to review." ADR 0078 asked for a
picture beside every step, and 24 sheets still had none. The two sheets that
had them (special wall, wood beam) each drew their own arrows by hand, so
two free bodies on two sheets did not look alike, and nothing proved that a
picture agreed with the numbers beside it.

Decision:

* `ses_calc::fbd::FreeBody` is a small graph, not a drawing: **nodes**
  (points), **members** (edges between two nodes, with a depth), and
  **actions** (edges from a load, reaction or cut force onto a node or a
  stretch of a member: a force, a couple, or a linear line load along any
  direction). It knows no domain: a post, a footing strip, a beam, a wall
  are all nodes, members and actions. A method builds one from its inputs
  and its outcome, which already live on the graph, so the picture is
  derived and never stored (tables and pictures are views of the graph).
* One renderer, `FreeBody::sketch`, gives every sheet the same look:
  * forces drawn **to scale** on one scale per picture (line loads on their
    own), with the scale printed under it;
  * short **tags** on the drawing (P1, w1, R1, M1, C1 for a cut, or a tag
    the method names: Pu, M2, qu) and every number in a **key table**
    under the picture, so words never stack on lines (lesson of PR 58);
  * an **equilibrium row**: ΣFx, ΣFy, ΣM about the first node;
  * **N, V, M diagrams** along any straight member (`with_diagrams`), cut by
    cut from the same actions, drawn beside the member whatever its
    direction (below a beam, beside a column), largest value in the key.
* Supports are statics, not typing: `hold(a, b, dir)` (pin + roller),
  `fix(a)` (fixed end) and `cut(a)` (the forces a section exposes) add the
  reactions that balance the applied actions. `simple_span` and `standing`
  build the common shapes.
* `StepFigure.body` keeps the free body beside its view.
  `Work::open_bodies` lists balanced bodies that do not close, and
  `ses-calcs/src/levels.rs` fails on any: a free body can never disagree
  with its own statics. Sheets also test that the body reproduces the
  sheet's governing number (the footing cantilever's moment is Mu, the
  concrete beam's peak moment is Mu).
* `Work::add_view` / `add_body` / `of_steps` / `titles` replace the
  per-sheet figure bookkeeping.
* `cargo run -p ses-report --example detailed -- <method> out.html [json]`
  prints a method's detailed results to look at the pictures.

First batch (this PR): wood column (post with the cap couple P·e and wind,
N and M), concrete column (Pu, end moments in single or double curvature,
the shears they need, N, M, V), concrete beam (factored uniform load and
the lintel's arching triangle, V and M; the sheet now outputs the factored
loads, 2.1.0, no number changed), foundation (service strip, factored strip,
the cantilever cut at the column face; its one-way shear, always computed,
now prints as step 3 with a textbook topic). `NOT_YET` shrinks from 23 to
19, and its cap from 24 to 19.

Consequences:

* The wood beam and special wall keep their own pictures for now; moving
  their free bodies onto `FreeBody` is the next refactor, so all sheets read
  the same.
* Findings while drawing (not changed, for aj): the wood column adds the cap
  moment P·e to the wind's midheight moment w·h²/8, an upper bound up to
  about twice the true peak of the drawn moment diagram; the foundation
  design aid fixes f′c at 3,000 psi and #5 at 12 in (the office minimum is
  2,500 psi) and does not check punching shear.
