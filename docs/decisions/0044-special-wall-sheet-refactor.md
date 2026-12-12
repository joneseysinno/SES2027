# 0044 Special wall sheet: geometry, loading, construction

Status: Accepted 2026-12-12

Context: `concrete.special_shearwall` (ADR 0039 to 0043) took one demand
(`vu_kips` at `load_height_ft`), a typed cover and fully typed
reinforcement, in pods that mixed geometry and reinforcement. Most of the
walls aj designs are 6 in ICF cores with low force and many windows and
doors. For those the engineer wants the minimum the code allows, and wants to
see why. The sheet also drew the reinforcement in the picture meant to
show geometry, and Cs had to be copied by hand.

Decision: method `concrete.special_shearwall` 5.0.0, three pods.

1. **Wall** is geometry only (hw, ℓw, tw, openings) with a geometry drawing.
2. **Loading** has the free body diagram and a table of loads. Each load has
   a name, a kind (wind, seismic, earth), kips and an optional height.
   Each load is its own case with its own Vu and Mu and the checks run per
   case. Wind, seismic and earth are never combined here; the engineer's
   combinations belong to the project. Cs is a linked input
   (`LinkField` `/cs`, quantity `seismic.cs`, new in the static library
   seed), so it comes from the design criteria. It applies the wall's own
   weight as an inertial force in the seismic case.
3. **Construction** has sub-pods:
   * **Properties.** Cover condition Exposed or ICF. Cover is the Table
     20.5.1.3.1 minimum unless typed. Exposed: 1.5 in for bars up to #5,
     2 in for #6 and larger (the largest of the horizontal and tie bars
     decides). ICF: the interior wall row, 0.75 in. A typed cover below the
     minimum fails.
   * **General wall properties.** Web mode Minimum by default. Minimum is
     the smallest layout that passes: ρℓ and ρt from Table 11.6.1 (0.0012
     and 0.0020 for bars at most #5 with fy at least 60 ksi) when Vu does
     not exceed Acv λ√f′c (18.10.2.1), otherwise at least 0.0025 (18.10.2.1);
     spacing at most 18 in; ρℓ not below ρt when hw/ℓw is at most 2
     (18.10.4.3). One curtain when tw is at most 6 in, two when it is
     thicker. Two curtains are also required by 18.10.2.2 when hw/ℓw is 2
     or more or Vu exceeds 2 Acv λ√f′c, and by 11.7.2.3 above 10 in. Entered
     mode takes the typed bars and checks them.
   * **Boundary reinforcement.** Extent Auto by default: cover + s/2 at
     each end, rounded up to 0.5 in, grown only where 18.10.6 needs a
     special element (length per 18.10.6.4) or where ordinary ties are
     needed (18.10.6.5, ρ above 400/fy). Entered mode checks typed lengths.

ICF, low force and many openings, and how the sheet treats them:

* ACI 318 has no ICF provision, and ACI 332 is not in the library. The
  concrete core is a cast-in-place wall. The forms add no strength. The
  cover row is the interior wall one, since the forms protect the core. This
  is an interpretation, flagged `?` in the library.
* Low force. When every pier stress is at or below λ√f′c, the Table 11.6.1
  relief and the single curtain stand. When Vu is higher the relief is
  lost, the 0.0025 minimum applies, and two curtains may be required.
* Openings. Segments between openings are checked per case as piers or
  walls (pier: h/ℓ at least 2 and ℓ/tw at most 6, 18.10.8). Pier edges are
  held to 0.2 f′c (18.10.6.3). Reinforcement around openings keeps its
  own sub-pod.
* The sheet warns when f′c is below 3000 psi and when the minimum web is tight.

Justification is data. Steps 3 (cover), 4 (web) and 5 (extent) on the sheet
name each provision, give the numbers, and give the reason; the sheet shows
each beside the matching sub-pod. Every citation is checked by
`ses-calcs`. The library notes for 11.7.2.3, 18.10.6.3, 18.10.8 and
20.5.1.3.1 were extended; those that are interpretation carry `?`.

Inputs that changed: `vu_kips` and `load_height_ft` became `loads`; `cover_in`
is optional; new `cover_condition`, `web_mode`, `extent_mode`. `migrate`
turns a v4 input into one load (kind seismic when self-weight was on, else
wind) with the typed cover, web and extents kept (modes "entered"), so a stored
v4 calculation gives its previous numbers after review. Goldens: the blank is
now the 6 in ICF starter, and three cases were recorded (typed reference wall
with the v4 numbers, ICF exposed with wind and seismic, 12 in two curtains).

Consequences: the sheet is shorter to fill in for the common wall. A change to
Table 11.6.1 or 18.10.2 moves the minimum without touching stored
inputs. Typed values still win, and are checked.

Open code questions: see the pull request.
