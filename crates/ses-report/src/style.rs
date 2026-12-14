//! The one look of every printed analysis document: report, audit sheet,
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
.fig{break-inside:avoid;margin:6px 0}
.fig svg{width:100%;max-width:7.2in;height:auto;max-height:3.6in;display:block;margin:0 auto;border:1px solid #bbb}
.fig figcaption,.fig .cap{font-size:9.5px;color:#444;text-align:center;margin-top:2px}
.fig table.key{width:auto;margin:3px auto 0;font-size:9.5px}
.figs{display:grid;grid-template-columns:1fr 1fr;gap:8px}
.lead{break-inside:avoid;margin-top:8px}
.after-lead{break-before:page}
.lead svg{width:100%;height:auto;border:1px solid #999}
.sources{font-size:10px}
h2.tight{margin-top:10px}
.pb{break-before:page}
@media screen{body{background:#e9e9e9}.page{background:#fff;margin:12px auto;box-shadow:0 1px 4px rgba(0,0,0,.2);padding:.5in .55in}}
"#;

/// The audit sheet's own pieces: sign-off grid, tick boxes, comment lines.
pub const AUDIT_CSS: &str = r#"
.audit .box{display:inline-block;width:10px;height:10px;border:1px solid #333;vertical-align:-1px;margin-right:3px}
.audit td.tick{width:28px;text-align:center}
.audit th.tick{width:28px;text-align:center;font-size:9px}
.audit td.line{height:20px}
.audit table.signoff td{height:26px}
.audit table.signoff td.disp{font-size:9.5px;white-space:nowrap}
.audit .verify{font-size:9.5px;white-space:nowrap}
.audit .verify.agree{color:#1d6b35}
.audit .verify.differ{color:#a11818;font-weight:700}
.audit .verify.open{color:#666}
.audit .astep{border:1px solid #999;margin:6px 0;break-inside:avoid}
.audit .astep .hd{display:flex;justify-content:space-between;gap:8px;background:#f2f2f2;padding:3px 6px;border-bottom:1px solid #999;font-weight:600}
.audit .astep .bd{padding:4px 6px}
.audit .astep table{margin:4px 0 0}
.audit .legend{font-size:9.5px;color:#333}
.audit .stamp{border:1px dashed #666;height:1.1in}
"#;
