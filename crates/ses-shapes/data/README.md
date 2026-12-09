# Shape data

`w.csv`, `hp.csv`, `s.csv`, `m.csv`, `c.csv`, `mc.csv`, `l.csv`, `hss.csv`,
`hss_r.csv` and `pipe.csv` hold the AISC Shapes Database values (dimensions
in inches, properties in inches and plf) as packaged by **steelpy 1.1.1**
(PyPI, Apache License 2.0; see `LICENSE-steelpy.txt`). They were trimmed to
the columns SES uses: the outline dimensions, weight, area, I, S, Z, r about
both axes, and J. Nothing else was changed.

To refresh them, take the same columns from a newer AISC Shapes Database
(free from aisc.org) and check `cargo test -p ses-shapes`.
