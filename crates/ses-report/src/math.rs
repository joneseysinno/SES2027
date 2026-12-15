//! Calculation steps as typeset math, for every sheet and report.
//!
//! The sheet writes each step as three plain strings (symbolic formula, numbers
//! substituted, result), with several equations joined by " ;  ". This module
//! turns them into HTML a reviewer can follow like a hand calculation:
//!
//! * every equation gets its own line, and the formula, the substitution and
//!   the result of the same quantity are chained under one left-hand side:
//!   `Kₐ = tan²(45° − φ/2) = tan²(45° − 30°/2) = 0.333`, one `=` per line;
//! * `a / b` becomes a stacked fraction, `√(x)` a radical with a bar,
//!   `x^(1/3)` a superscript and `A_s,min` a subscript.
//!
//! The parser is forgiving: anything it does not recognise is printed as text,
//! so a new step never renders worse than the plain string it came from.

/// Styles for the HTML this module writes. Scoped under `.mx`.
pub const MATH_CSS: &str = r#"
.mx{font-family:"Cambria Math","STIX Two Math","Latin Modern Math","Cambria","Times New Roman",serif;font-size:13px;line-height:1.3;color:inherit}
.mx .eqs{display:grid;grid-template-columns:max-content max-content 1fr;column-gap:.35em;row-gap:.3em;align-items:center}
.mx .eqs .l{text-align:right;white-space:nowrap}
.mx .eqs .o{text-align:center}
.mx .eqs .r{min-width:0}
.mx .eqs .t{grid-column:1 / -1;font-family:inherit}
.mx .res{font-weight:700}
.mx .fr{display:inline-flex;flex-direction:column;vertical-align:middle;text-align:center;margin:0 .12em}
.mx .fr>span{display:block;padding:0 .2em;line-height:1.2}
.mx .fr>span+span{border-top:1px solid currentColor}
.mx .sq{white-space:nowrap}
.mx .sqi{border-top:1px solid currentColor;padding:0 .1em;margin-left:.02em}
.mx .bp{font-size:1.35em;vertical-align:-.08em;line-height:1}
.mx sub,.mx sup{font-size:.72em;line-height:0}
.mx .w{white-space:nowrap}
.mx.mt{font-family:inherit;font-size:inherit;line-height:inherit}
"#;

/// A line of prose (a check, a note, a reference title) with its symbols
/// typeset: subscripts, superscripts and roots. Plain text otherwise.
pub fn text_html(s: &str) -> String {
    format!(r#"<span class="mx mt">{}</span>"#, expr_html(s))
}

/// Where a chained value came from, for styling: the result is bold.
#[derive(Clone, Copy, PartialEq)]
enum From {
    Formula,
    Subst,
    Result,
}

struct Eq {
    lhs: String,
    rhs: Vec<(String, From)>,
}

/// Formula, substitution and result chained per quantity.
pub fn equations_html(formula: &str, subst: &str, result: &str) -> String {
    let mut eqs: Vec<Eq> = vec![];
    for (text, from) in [
        (formula, From::Formula),
        (subst, From::Subst),
        (result, From::Result),
    ] {
        for part in split_parts(text).into_iter().flat_map(split_assignments) {
            let segs: Vec<&str> = part.split(" = ").map(str::trim).collect();
            if segs.len() < 2 || segs[0].is_empty() {
                eqs.push(Eq {
                    lhs: String::new(),
                    rhs: vec![(part.to_string(), from)],
                });
                continue;
            }
            let lhs = segs[0];
            let rhs = segs[1..].iter().map(|s| (s.to_string(), from));
            match eqs.iter_mut().find(|e| !e.lhs.is_empty() && e.lhs == lhs) {
                Some(e) => {
                    for r in rhs {
                        if e.rhs.last().map(|l| &l.0) != Some(&r.0) {
                            e.rhs.push(r);
                        }
                    }
                }
                None => eqs.push(Eq {
                    lhs: lhs.to_string(),
                    rhs: rhs.collect(),
                }),
            }
        }
    }
    let mut out = String::from(r#"<div class="mx"><div class="eqs">"#);
    for e in &eqs {
        if e.lhs.is_empty() {
            for (r, from) in &e.rhs {
                let cls = if *from == From::Result { "t res" } else { "t" };
                out.push_str(&format!(r#"<div class="{cls}">{}</div>"#, expr_html(r)));
            }
            continue;
        }
        for (i, (r, from)) in e.rhs.iter().enumerate() {
            let lhs = if i == 0 {
                expr_html(&e.lhs)
            } else {
                String::new()
            };
            let cls = if *from == From::Result { "r res" } else { "r" };
            out.push_str(&format!(
                r#"<div class="l">{lhs}</div><div class="o">=</div><div class="{cls}">{}</div>"#,
                expr_html(r)
            ));
        }
    }
    out.push_str("</div></div>");
    out
}

/// "a ;  b,  c" → ["a", "b", "c"]. A single "; " or ", " is kept: it belongs
/// to the text (numbers like 60,000 and lists like "(3h, 18 in.)").
pub fn split_parts(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = s;
    loop {
        let cut = [" ;  ", ";  ", ",  "]
            .iter()
            .filter_map(|sep| rest.find(sep).map(|i| (i, sep.len())))
            .min_by_key(|(i, _)| *i);
        match cut {
            Some((i, n)) => {
                let p = rest[..i].trim();
                if !p.is_empty() {
                    out.push(p);
                }
                rest = &rest[i + n..];
            }
            None => {
                let p = rest.trim();
                if !p.is_empty() {
                    out.push(p);
                }
                break;
            }
        }
    }
    out
}

/// "f′c = 2500 psi, fy = 60000 psi" → ["f′c = 2500 psi", "fy = 60000 psi"].
/// A ", " splits only when what follows it, up to the next " = ", is one
/// short symbol (no space; "φPn,max" is one): "60,000" and "(3h, 18 in.)" stay whole,
/// and "a = b = c" stays one chain. A "; " splits whenever both sides are
/// equations ("ℓn/h = 1.33; Vu = 5.0 kip; 4λ√f′c Acw = 47.3 kip").
pub fn split_assignments(part: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = 0;
    let mut from = 0;
    loop {
        let comma = part[from..].find(", ").map(|k| (from + k, false));
        let semi = part[from..].find("; ").map(|k| (from + k, true));
        let next = match (comma, semi) {
            (Some(a), Some(b)) => Some(if a.0 < b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((at, strong)) = next else { break };
        let after = &part[at + 2..];
        let eq = if strong {
            let end = after.find("; ").unwrap_or(after.len());
            after[..end].contains(" = ")
        } else {
            after
                .find(" = ")
                .map(|e| &after[..e])
                .is_some_and(|sym| !sym.is_empty() && sym.chars().count() <= 12 && !sym.contains(' '))
        };
        // Only split when the piece before is itself an equation.
        if eq && part[start..at].contains(" = ") {
            out.push(part[start..at].trim());
            start = at + 2;
        }
        from = at + 2;
    }
    out.push(part[start..].trim());
    out.retain(|p| !p.is_empty());
    out
}

// ------------------------------------------------------------------ expressions

#[derive(Debug, Clone)]
enum Node {
    /// A word, number or symbol; may carry a subscript.
    Word(String),
    /// Whitespace between atoms.
    Space,
    /// An operator that ends a fraction's numerator: + − = ± ≤ ≥ < > , ; :
    Op(String),
    /// Parenthesised group with its brackets.
    Group(char, Vec<Node>, char),
    Frac(Vec<Node>, Vec<Node>),
    Sqrt(Vec<Node>),
    Sup(Vec<Node>),
    /// "/" left inline (units such as lb/ft, simple ratios such as φ/2).
    Slash,
}

/// One expression as HTML.
pub fn expr_html(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let nodes = parse_seq(&chars, &mut i, None);
    render(&nodes)
}

fn is_op(c: char) -> bool {
    matches!(
        c,
        '+' | '−' | '-' | '=' | '±' | '≤' | '≥' | '<' | '>' | '×' | '·'
    )
}

fn word_end(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '/' | '^' | '√' | ';')
}

fn parse_seq(cs: &[char], i: &mut usize, close: Option<char>) -> Vec<Node> {
    let mut out: Vec<Node> = vec![];
    while *i < cs.len() {
        let c = cs[*i];
        if Some(c) == close {
            *i += 1;
            return out;
        }
        match c {
            ' ' | '\t' | '\u{a0}' => {
                while *i < cs.len() && cs[*i].is_whitespace() {
                    *i += 1;
                }
                if !matches!(out.last(), Some(Node::Space)) {
                    out.push(Node::Space);
                }
            }
            '(' | '[' => {
                *i += 1;
                let cl = if c == '(' { ')' } else { ']' };
                let inner = parse_seq(cs, i, Some(cl));
                out.push(Node::Group(c, inner, cl));
            }
            ')' | ']' => {
                // Unmatched: print it.
                *i += 1;
                out.push(Node::Word(c.to_string()));
            }
            '√' => {
                *i += 1;
                let arg = parse_atom(cs, i);
                out.push(Node::Sqrt(match arg {
                    Some(Node::Group(_, inner, _)) => inner,
                    Some(n) => vec![n],
                    None => vec![],
                }));
            }
            '^' => {
                *i += 1;
                let arg = parse_atom(cs, i);
                out.push(Node::Sup(match arg {
                    Some(Node::Group(_, inner, _)) => inner,
                    Some(n) => vec![n],
                    None => vec![],
                }));
            }
            '/' => {
                *i += 1;
                let spaced_before = matches!(out.last(), Some(Node::Space));
                let spaced_after = cs.get(*i).is_some_and(|c| c.is_whitespace());
                if spaced_before && spaced_after {
                    // Stacked: numerator is the whole product back to the last operator.
                    while matches!(out.last(), Some(Node::Space)) {
                        out.pop();
                    }
                    let start = out
                        .iter()
                        .rposition(|n| matches!(n, Node::Op(o) if o != "×" && o != "·"))
                        .map(|p| p + 1)
                        .unwrap_or(0);
                    let mut num: Vec<Node> = out.drain(start..).collect();
                    while matches!(num.first(), Some(Node::Space)) {
                        num.remove(0);
                    }
                    if !num.is_empty() && start > 0 {
                        out.push(Node::Space);
                    }
                    while *i < cs.len() && cs[*i].is_whitespace() {
                        *i += 1;
                    }
                    let den = parse_atom_with_power(cs, i);
                    if num.is_empty() || den.is_empty() {
                        out.extend(num);
                        out.push(Node::Word("/".into()));
                        out.extend(den);
                    } else {
                        out.push(Node::Frac(strip_group(num), strip_group(den)));
                    }
                } else {
                    let prev_big = matches!(
                        out.last(),
                        Some(Node::Group(..) | Node::Sqrt(_) | Node::Frac(..))
                    );
                    let next_big = matches!(cs.get(*i), Some('(' | '√'));
                    if (prev_big || next_big)
                        && !spaced_before
                        && !matches!(out.last(), None | Some(Node::Space | Node::Op(_)))
                    {
                        let num = vec![out.pop().unwrap()];
                        let den = parse_atom_with_power(cs, i);
                        if den.is_empty() {
                            out.extend(num);
                            out.push(Node::Slash);
                        } else {
                            out.push(Node::Frac(strip_group(num), strip_group(den)));
                        }
                    } else {
                        out.push(Node::Slash);
                    }
                }
            }
            c if is_op(c) && is_standalone(cs, *i) => {
                *i += 1;
                out.push(Node::Op(c.to_string()));
            }
            ';' | ':' => {
                *i += 1;
                out.push(Node::Op(c.to_string()));
            }
            _ => {
                if let Some(n) = parse_word(cs, i) {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// An operator symbol surrounded by spaces (or at an edge) — not the hyphen
/// in "lb-ft" or the minus in "−5".
fn is_standalone(cs: &[char], i: usize) -> bool {
    let before = i == 0 || cs[i - 1].is_whitespace() || matches!(cs[i - 1], '(' | '[');
    let after = i + 1 >= cs.len() || cs[i + 1].is_whitespace();
    before && after || matches!(cs[i], '=' | '≤' | '≥' | '±' | '×') && (before || after)
}

/// One atom: a group, radical or word.
fn parse_atom(cs: &[char], i: &mut usize) -> Option<Node> {
    match cs.get(*i) {
        Some('(') | Some('[') => {
            let c = cs[*i];
            *i += 1;
            let cl = if c == '(' { ')' } else { ']' };
            let inner = parse_seq(cs, i, Some(cl));
            Some(Node::Group(c, inner, cl))
        }
        Some('√') => {
            *i += 1;
            let arg = parse_atom(cs, i);
            Some(Node::Sqrt(match arg {
                Some(Node::Group(_, inner, _)) => inner,
                Some(n) => vec![n],
                None => vec![],
            }))
        }
        Some(c) if !word_end(*c) => parse_word(cs, i),
        _ => None,
    }
}

/// A denominator: one atom and any power or juxtaposed group right after it
/// ("(2.1 × 12.00 × 12)²", "d_b^1.5", "V(y)").
fn parse_atom_with_power(cs: &[char], i: &mut usize) -> Vec<Node> {
    let mut v = vec![];
    if let Some(a) = parse_atom(cs, i) {
        v.push(a);
    }
    while let Some(&c) = cs.get(*i) {
        if c == '^' {
            *i += 1;
            let arg = parse_atom(cs, i);
            v.push(Node::Sup(match arg {
                Some(Node::Group(_, inner, _)) => inner,
                Some(n) => vec![n],
                None => vec![],
            }));
        } else if matches!(c, '²' | '³' | '⁴') {
            *i += 1;
            v.push(Node::Word(c.to_string()));
        } else {
            break;
        }
    }
    v
}

fn parse_word(cs: &[char], i: &mut usize) -> Option<Node> {
    let start = *i;
    while *i < cs.len() && !word_end(cs[*i]) {
        *i += 1;
    }
    if *i == start {
        *i += 1;
        return Some(Node::Word(cs[start].to_string()));
    }
    Some(Node::Word(cs[start..*i].iter().collect()))
}

/// A lone group loses its brackets inside a fraction: the bar groups it.
fn strip_group(mut v: Vec<Node>) -> Vec<Node> {
    if v.len() == 1
        && let Node::Group('(', inner, ')') = &v[0]
    {
        return inner.clone();
    }
    while matches!(v.last(), Some(Node::Space)) {
        v.pop();
    }
    v
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// "A_s,min" → A<sub>s,min</sub>; "M_u/φM_n" is split before this.
fn word_html(w: &str) -> String {
    // A trailing comma or period is punctuation, not part of a subscript.
    let (core, tail) = match w.char_indices().last() {
        Some((k, c)) if (c == ',' || c == '.') && w.len() > 1 && w.contains('_') => {
            (&w[..k], &w[k..])
        }
        _ => (w, ""),
    };
    match core.split_once('_') {
        Some((base, sub)) if !base.is_empty() && !sub.is_empty() => {
            format!("{}<sub>{}</sub>{}", esc(base), esc(sub), esc(tail))
        }
        _ => esc(w),
    }
}

fn text_len(v: &[Node]) -> usize {
    v.iter()
        .map(|n| match n {
            Node::Word(w) | Node::Op(w) => w.chars().count(),
            Node::Space | Node::Slash => 1,
            Node::Group(_, inner, _) => text_len(inner) + 2,
            Node::Frac(a, b) => text_len(a) + text_len(b) + 1,
            Node::Sqrt(inner) | Node::Sup(inner) => text_len(inner) + 1,
        })
        .sum()
}

fn has_frac(v: &[Node]) -> bool {
    v.iter().any(|n| match n {
        Node::Frac(..) => true,
        Node::Group(_, inner, _) | Node::Sqrt(inner) => has_frac(inner),
        _ => false,
    })
}

fn render(nodes: &[Node]) -> String {
    let mut s = String::new();
    for n in nodes {
        match n {
            Node::Word(w) => s.push_str(&word_html(w)),
            Node::Space => s.push(' '),
            Node::Op(o) => s.push_str(&esc(o)),
            Node::Slash => s.push('/'),
            Node::Group(o, inner, c) => {
                if has_frac(inner) {
                    s.push_str(&format!(
                        r#"<span class="bp">{}</span>{}<span class="bp">{}</span>"#,
                        o,
                        render(inner),
                        c
                    ));
                } else if text_len(inner) <= 24 {
                    // Short groups stay on one line; long ones (prose) may wrap.
                    s.push_str(&format!(
                        r#"<span class="w">{}{}{}</span>"#,
                        o,
                        render(inner),
                        c
                    ));
                } else {
                    s.push_str(&format!("{}{}{}", o, render(inner), c));
                }
            }
            Node::Frac(a, b) => s.push_str(&format!(
                r#"<span class="fr"><span>{}</span><span>{}</span></span>"#,
                render(a),
                render(b)
            )),
            Node::Sqrt(inner) => s.push_str(&format!(
                r#"<span class="sq">√<span class="sqi">{}</span></span>"#,
                render(inner)
            )),
            Node::Sup(inner) => s.push_str(&format!("<sup>{}</sup>", render(inner))),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractions_roots_and_subscripts() {
        let h = expr_html("FS = (μ ΣV + Pₚ) / (Pₐₕ + P_q)");
        assert!(
            h.contains(
                r#"<span class="fr"><span>μ ΣV + Pₚ</span><span>Pₐₕ + P<sub>q</sub></span></span>"#
            ),
            "{h}"
        );
        let h = expr_html("V_c = 8 λ_s ρ_w^(1/3) √f′c b d");
        assert!(
            h.contains("ρ<sub>w</sub><sup>1/3</sup>")
                && h.contains(r#"<span class="sqi">f′c</span>"#),
            "{h}"
        );
        // The numerator of a spaced fraction is the whole product.
        let h = expr_html("ℓ_dh = f_y ψ_e d_b^1.5 / (55 √f′c)");
        assert!(h.starts_with("ℓ<sub>dh</sub> = <span class=\"fr\"><span>f<sub>y</sub> ψ<sub>e</sub> d<sub>b</sub><sup>1.5</sup></span>"), "{h}");
        // Units stay inline.
        assert_eq!(expr_html("M = 13,920 lb-ft/ft"), "M = 13,920 lb-ft/ft");
        // Nested: 1/(1 − P_u/(0.75 P_c)).
        let h = expr_html("δ = 1/(1 − P_u/(0.75 P_c))");
        assert_eq!(h.matches("class=\"fr\"").count(), 2, "{h}");
        // Anything odd is still text.
        assert_eq!(expr_html("a ) b"), "a ) b");
        assert!(
            expr_html("x < y & z").contains("&lt;") && expr_html("x < y & z").contains("&amp;")
        );
    }

    #[test]
    fn chains_share_a_left_hand_side() {
        let h = equations_html(
            "Kₐ = tan²(45° − φ/2)",
            "Kₐ = tan²(45° − 30.0°/2)",
            "Kₐ = 0.333",
        );
        assert_eq!(h.matches(r#"<div class="o">=</div>"#).count(), 3, "{h}");
        assert_eq!(h.matches(r#"<div class="l"></div>"#).count(), 2);
        assert!(h.contains(r#"<div class="r res">0.333</div>"#));
        // Parts without "=" are lines of their own; ",  " splits too.
        let h = equations_html(
            "μ = tan δ ;  Pₚ = ½ Kₚ γ Dₚ²,  Dₚ = soil over toe",
            "",
            "passive resistance not counted",
        );
        assert!(
            h.contains(r#"<div class="t res">passive resistance not counted</div>"#),
            "{h}"
        );
        assert_eq!(h.matches(r#"<div class="o">=</div>"#).count(), 3);
    }

    #[test]
    fn a_list_of_values_is_one_line_each() {
        let h = equations_html(
            "3000 psi ≤ f′c ≤ 10000 psi",
            "f′c = 2500 psi, fy = 60000 psi, fyt = 60000 psi, λ = 1.00",
            "",
        );
        // Four separate left-hand sides, one "=" each.
        assert_eq!(h.matches(r#"<div class="o">=</div>"#).count(), 4, "{h}");
        assert_eq!(h.matches(r#"<div class="l"></div>"#).count(), 0, "{h}");
        assert_eq!(
            split_assignments("A = 60,000 lb, (3h, 18 in.) = s"),
            vec!["A = 60,000 lb, (3h, 18 in.) = s"]
        );
        assert_eq!(split_assignments("Vn = a = b"), vec!["Vn = a = b"]);
        assert_eq!(
            split_assignments("Po = 2354.9 kip, φPn,max = 1224.5 kip"),
            vec!["Po = 2354.9 kip", "φPn,max = 1224.5 kip"]
        );
        assert_eq!(
            split_assignments("hw = 10.0 ft, ℓw = 12.0 ft, tw = 6.00 in, hw/ℓw = 0.83"),
            vec!["hw = 10.0 ft", "ℓw = 12.0 ft", "tw = 6.00 in", "hw/ℓw = 0.83"]
        );
        assert_eq!(
            split_assignments("ℓn/h = 1.33; Vu = 5.00 kip; 4λ√f′c Acw = 4 × 1.00 = 47.3 kip"),
            vec!["ℓn/h = 1.33", "Vu = 5.00 kip", "4λ√f′c Acw = 4 × 1.00 = 47.3 kip"]
        );
        assert_eq!(split_assignments("τ = V/(tw·L); σ = P/A ± Mc/I"), vec!["τ = V/(tw·L)", "σ = P/A ± Mc/I"]);
        assert_eq!(split_assignments("Rule: see 18.10; a = b"), vec!["Rule: see 18.10; a = b"]);
    }
}
