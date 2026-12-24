//! The one look of every printed analysis document: report, audit textbook,
//! and the retaining wall's own packages. Compact type, so a page holds a
//! page's worth of work.

/// Page, type, tables, steps and figures.
pub const REPORT_CSS: &str = r#"
@page{size:letter;margin:.5in .55in}
*{box-sizing:border-box}
body{margin:0;background:#fff;color:#111;font:11px/1.4 "Segoe UI",Arial,Helvetica,sans-serif}
.page{max-width:7.5in;margin:0 auto;padding:12px}
h1{font-size:16px;margin:0 0 2px}
h2{font-size:12.5px;margin:16px 0 6px;padding-bottom:2px;border-bottom:1.5px solid #111;break-after:avoid}
h3{font-size:11.5px;margin:10px 0 4px;break-after:avoid}
p{margin:4px 0}
.sub{color:#444;margin:0 0 8px}
.muted{color:#555}
.meta{display:grid;grid-template-columns:repeat(4,1fr);border:1px solid #111;margin:8px 0}
.meta div{padding:4px 6px;border-right:1px solid #111;min-height:30px}
.meta div:nth-child(4n){border-right:0}
.meta div:nth-child(n+5){border-top:1px solid #111}
.meta b{display:block;font-size:8.5px;text-transform:uppercase;letter-spacing:.04em;color:#444;font-weight:600}
.banner{padding:6px 8px;border:1.5px solid;margin:6px 0;font-weight:600}
.banner.ok{border-color:#1d6b35;color:#1d6b35}
.banner.bad{border-color:#a11818;color:#a11818}
.banner.warn{border-color:#9a6700;color:#7a5200}
.summary{margin:4px 0 8px}
.warn{margin:3px 0;padding-left:16px}
table{border-collapse:collapse;width:100%;font-size:10.5px;margin:4px 0}
th,td{border:1px solid #999;padding:2px 5px;text-align:left;vertical-align:top}
th{background:#eee;font-weight:600}
td.n,th.n{white-space:nowrap;width:3.2em}
td.ok{color:#1d6b35;font-weight:700;white-space:nowrap}
td.ng{color:#a11818;font-weight:700;white-space:nowrap}
td.r,th.r{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}
tr.gov td{font-weight:700}
table.kv td:first-child{width:34%;color:#333}
table.kv .fx{font-size:90%;color:#555;font-style:italic}
.step{border:1px solid #bbb;border-radius:3px;margin:6px 0;padding:6px 8px;break-inside:avoid}
.step h3{font-size:11.5px;margin:0 0 3px}
.step h3 .num{color:#444;margin-right:6px}
.refs{font-size:9.5px;color:#333;margin:0 0 4px}
.refs span{display:inline-block;margin-right:10px}
.refs .src{font-weight:700}
.check{margin-top:4px;font-weight:600}
.check.ok{color:#1d6b35}
.check.bad{color:#a11818}
.note{font-size:10px;color:#333;margin-top:4px}
.in3{display:grid;grid-template-columns:repeat(3,1fr);gap:1px 14px;font-size:10.5px}
.in2{columns:2;column-gap:18px;font-size:10px}
.in2 div{display:flex;justify-content:space-between;gap:8px;border-bottom:1px solid #ddd;padding:1px 0;break-inside:avoid}
.in2 b{white-space:nowrap}
.tb2{display:grid;grid-template-columns:1fr 1fr;gap:0 14px}
.tb2 .wide{grid-column:1/-1}
.in3 b{font-weight:400;color:#444}
span.ok{color:#1d6b35;font-weight:700}span.ng{color:#a11818;font-weight:700}
.fig{break-inside:avoid;margin:6px 0}
.fig svg{max-width:100%;height:auto;display:block;margin:0 auto;border:1px solid #bbb}
.fig figcaption,.fig .cap{font-size:9.5px;color:#444;text-align:center;margin-top:2px}
.figs{display:grid;grid-template-columns:1fr 1fr;gap:8px}
.lead{break-inside:avoid;margin-top:8px}
.after-lead{break-before:page}
.lead svg{max-width:100%;height:auto;border:1px solid #999}
.sources{font-size:10px}
h2.tight{margin-top:10px}
.pb{break-before:page}
@media screen{body{background:#e9e9e9}.page{background:#fff;margin:12px auto;box-shadow:0 1px 4px rgba(0,0,0,.2);padding:.5in .55in}}
.detail{border-left:3px solid #ccd;padding-left:8px;margin:10px 0}
.beside{display:grid;grid-template-columns:1fr 1fr;gap:0 12px;align-items:start}
.beside>div{min-width:0}
.steps2{columns:2;column-gap:12px}
.beside .step:first-child,.steps2 .step:first-child{margin-top:0}
.figbox{break-inside:avoid;margin:0 0 8px}
.figs-of{font-size:9.5px;color:#444;margin:-3px 0 6px 8px}
.opened{break-inside:auto;margin:6px 0 10px}
.opened table{font-size:9.5px}
tr{break-inside:avoid}
thead{display:table-header-group}
.inputs2{columns:2;column-gap:14px}
.inputs2 h3{margin-top:4px}
.inputs2 .across{column-span:all}
.inputs2 table.kv td:first-child{width:48%}
.basis{margin:-4px 0 6px;font-size:10px;color:#333}
.audited{font-size:9.5px;margin:2px 0 0}
table.audit td:first-child{width:30%}
table.audit td.look{color:#1a4f8a;font-weight:700}
.figcap{font-size:10.5px;font-weight:600;margin:6px 0 2px;break-after:avoid}
"#;

/// The audit textbook's own pieces: topics, tick boxes, derivation lines.
pub const BOOK_CSS: &str = r#"
.book .topic{margin-top:4px}
.book .topic h2{break-before:auto}
.book .keyeq{border:1px solid #bbb;background:#f7f7f7;padding:4px 8px;margin:4px 0 6px;break-inside:avoid}
.book .keyeq div{margin:2px 0}
.book .deq{margin:3px 0 3px 18px}
.book .deq .gap,.bookp .deq .gap{display:inline-block;width:1.6em}
.book ul{margin:3px 0;padding-left:18px}
.book ol.toc{columns:2;font-size:10.5px}
.book .legend{font-size:9.5px;color:#333}
.book .bx{display:inline-block;width:12px;height:12px;border:1px solid #333;text-align:center;line-height:11px;font-size:10px;font-weight:700;vertical-align:-2px}
.book .bx.ok{color:#1d6b35;border-color:#1d6b35}
.book .bx.bad{color:#a11818;border-color:#a11818}
.book .bx.half{color:#1a4f8a;border-color:#1a4f8a}
.book .bx.stale{color:#9a6700;border-color:#9a6700}
.book table.vt{break-inside:avoid}
.book table.vt td.bxc,.book table.vt th.bxc{width:22px;text-align:center}
.book .vl{color:#9a6700;font-size:9.5px}
.book .verify{font-size:9.5px;margin:1px 0 0 8px}
.book .verify.agree{color:#1d6b35}
.book .verify.differ{color:#a11818;font-weight:700}
.book ul.src li{margin:2px 0}
"#;
