//! How wide words are, without a screen to measure them on.

/// Line spacing, as a multiple of the text height.
pub const LEADING: f64 = 1.22;

/// Width of one character at height 1: Helvetica's own widths, which Arial
/// shares and Segoe UI stays under for digits and most letters.
fn advance(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | '\'' | '′' => 0.23,
        ' ' | '.' | ',' | ':' | ';' | '!' | 'f' | 't' | 'I' | '/' | '|' | '·' | '\\' | '[' | ']' => 0.29,
        '(' | ')' | '-' | 'r' | '"' | '″' | '°' | '²' | '³' => 0.36,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' => 0.51,
        'm' | 'M' | 'W' | '—' => 0.86,
        'w' | 'C' | 'D' | 'H' | 'N' | 'R' | 'U' | 'G' | 'O' | 'Q' | 'Δ' | 'Ω' => 0.75,
        'A'..='Z' | '&' => 0.67,
        '+' | '=' | '<' | '>' | '×' | '≤' | '≥' | '−' | '±' | '≈' => 0.59,
        '₀'..='₉' => 0.36,
        '%' => 0.89,
        _ => 0.57,
    }
}

pub fn width(text: &str, size: f64) -> f64 {
    // A little spare, so another font does not run past its box.
    text.chars().map(advance).sum::<f64>() * size * 1.03
}

/// Width and height of lines set together.
pub fn block(lines: &[String], size: f64) -> [f64; 2] {
    let w = lines.iter().map(|l| width(l, size)).fold(0.0, f64::max);
    [w, size * (1.0 + LEADING * (lines.len().max(1) - 1) as f64)]
}

/// Break `text` at spaces so no line passes `max`, when it can.
pub fn wrap(text: &str, size: f64, max: f64) -> Vec<String> {
    if width(text, size) <= max {
        return vec![text.to_string()];
    }
    // Aim for even lines rather than one full line and a stray word.
    let n = (width(text, size) / max).ceil().max(2.0);
    let aim = (width(text, size) / n * 1.12).min(max);
    let mut out: Vec<String> = vec![String::new()];
    for word in text.split(' ') {
        let last = out.last_mut().expect("never empty");
        let next = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || width(&next, size) <= aim {
            *last = next;
        } else {
            out.push(word.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_wraps_and_keeps_every_word() {
        let t = "buckles about the strong axis: ℓe/d = 26.2";
        let lines = wrap(t, 12.0, 120.0);
        assert!(lines.len() >= 2);
        assert_eq!(lines.join(" "), t);
        assert!(lines.iter().all(|l| width(l, 12.0) <= 120.0), "{lines:?}");
        assert_eq!(wrap("short", 12.0, 120.0), vec!["short"]);
    }
}
