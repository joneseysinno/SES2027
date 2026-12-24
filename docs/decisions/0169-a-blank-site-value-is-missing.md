# 0169 A blank site value is missing, not zero

Status: Accepted 2026-12-24 (aj: "site and building values should be available to the whole project")

Context: a stud wall or footing started with S_DS at 0, and a roof with no
leeward snow surcharge. A sheet made before the project had the value kept
the 0, left the load out and could pass. On a roof the surcharge linked by
itself but its width did not, so the load covered 0 ft.

Decision:

* An input that stands for a site or building value, and is unsafe as zero,
  is optional and its link is `LinkField::needed()`: S_DS on stud walls,
  footings and shear walls, and the leeward surcharge and its width on roofs.
* The store links a blank one on every create, save, refresh and upgrade when
  the project has exactly one such value. The box shows where it is from.
* With no value, a stud wall, footing or roof says NO PASS and what is missing, on screen, in
  print and as its first note. This holds only where the value matters: a
  footing with no seismic load does not ask for S_DS.
* A typed 0 is the engineer's number and is used.
* Stud walls and footings go to 4.0.0 and roof framing to 2.0.0. An old 0
  cannot be told from a blank, so upgrading a saved sheet clears it: it takes
  the project's value or says it is missing. A saved sheet with a number is
  not changed.

Not covered: inputs that start at a usual number instead of 0 (snow 30 psf,
bearing 1,500 psf, frost 30 in). They are not zero, but a sheet made before
the project has the value keeps them until it is linked. The shear wall
takes the project's S_DS but still only warns when there is none: its own
change follows, after its version 4.0.0.

Consequences: a new stud wall in a project with no seismic values does not
pass until S_DS is entered. That is the point.
