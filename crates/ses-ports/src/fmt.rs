//! Plain formatting and parsing shared by the server (PDFs, messages) and every
//! UI. It lives here rather than in `ses-ui` because the server must not pull
//! in Dioxus; `ses-ui` re-exports all of it.

use std::str::FromStr;

use rust_decimal::Decimal;

/// `1234.5` -> `$1,234.50`; negatives read `-$12.00`.
pub fn fmt_money(amount: Decimal) -> String {
    let rounded = amount.round_dp(2);
    let negative = rounded.is_sign_negative() && !rounded.is_zero();
    let text = format!("{:.2}", rounded.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}${grouped}.{cents}", if negative { "-" } else { "" })
}

/// Read an amount typed by a person: `1500`, `1500.00`, `$1,500.00` and
/// ` 125.5 ` all parse. One rule for every money field in the app.
pub fn parse_money(text: &str) -> Option<Decimal> {
    let cleaned: String = text
        .trim()
        .trim_start_matches('$')
        .chars()
        .filter(|c| *c != ',')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    Decimal::from_str(cleaned.trim()).ok()
}

/// Format minutes as `H:MM` (for example 90 -> "1:30").
pub fn hours_minutes(minutes: u32) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// Parse "1.5", "1:30", "90m" or "2h" into whole minutes.
pub fn parse_duration(text: &str) -> Option<u32> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(stripped) = t.strip_suffix('m') {
        return stripped.trim().parse::<u32>().ok();
    }
    if let Some((h, m)) = t.split_once(':') {
        let h: u32 = h.trim().parse().ok()?;
        let m: u32 = m.trim().parse().ok()?;
        return (m < 60).then_some(h * 60 + m);
    }
    let hours: f64 = t.trim_end_matches('h').trim().parse().ok()?;
    (hours.is_finite() && hours >= 0.0).then(|| (hours * 60.0).round() as u32)
}

/// Today's date as `YYYY-MM-DD` in UTC (good enough as a default for a date field).
pub fn today() -> String {
    let secs = crate::now_ms() / 1000;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// The calendar day (`YYYY-MM-DD`) that instant `ms` falls on for someone
/// `offset_minutes` east of UTC (Denver in winter is -420).
pub fn local_date(ms: i64, offset_minutes: i32) -> String {
    let secs = ms.div_euclid(1000) + i64::from(offset_minutes) * 60;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// The first instant (ms) after `ms` at which the local day changes.
pub fn next_local_midnight(ms: i64, offset_minutes: i32) -> i64 {
    let off = i64::from(offset_minutes) * 60_000;
    ((ms + off).div_euclid(86_400_000) + 1) * 86_400_000 - off
}

/// `3725000` ms -> `1:02:05`.
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// A short timestamp such as `2026-11-19 14:05` (UTC).
pub fn stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    #[test]
    fn money_formats_with_grouping() {
        assert_eq!(fmt_money(dec("0")), "$0.00");
        assert_eq!(fmt_money(dec("5")), "$5.00");
        assert_eq!(fmt_money(dec("999.5")), "$999.50");
        assert_eq!(fmt_money(dec("1234.567")), "$1,234.57");
        assert_eq!(fmt_money(dec("1000000")), "$1,000,000.00");
        assert_eq!(fmt_money(dec("-12")), "-$12.00");
        assert_eq!(fmt_money(dec("-0.001")), "$0.00");
    }

    #[test]
    fn money_parses_the_way_people_type_it() {
        assert_eq!(parse_money("1500"), Some(dec("1500")));
        assert_eq!(parse_money("$1,500.00"), Some(dec("1500.00")));
        assert_eq!(parse_money(" 125.5 "), Some(dec("125.5")));
        assert_eq!(parse_money("$125"), Some(dec("125")));
        assert_eq!(parse_money(""), None);
        assert_eq!(parse_money("$"), None);
        assert_eq!(parse_money("abc"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1.5"), Some(90));
        assert_eq!(parse_duration("1:30"), Some(90));
        assert_eq!(parse_duration("90m"), Some(90));
        assert_eq!(parse_duration("2h"), Some(120));
        assert_eq!(parse_duration("1:75"), None);
        assert_eq!(parse_duration(""), None);
        assert_eq!(parse_duration("abc"), None);
        assert_eq!(hours_minutes(90), "1:30");
    }

    #[test]
    fn dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00");
        assert_eq!(stamp(1_700_000_000_000), "2023-11-14 22:13");
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        // 2026-12-02 03:00 UTC is still Dec 1 in Denver (UTC-7).
        let ms = 1_796_180_400_000;
        assert_eq!(local_date(ms, 0), "2026-12-02");
        assert_eq!(local_date(ms, -420), "2026-12-01");
        let mid = next_local_midnight(ms, -420);
        assert_eq!(local_date(mid, -420), "2026-12-02");
        assert_eq!(local_date(mid - 1, -420), "2026-12-01");
        assert_eq!(clock(3_725_000), "1:02:05");
        assert_eq!(today().len(), 10);
    }
}
