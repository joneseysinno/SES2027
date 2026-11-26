//! Pieces shared by the desktop shell and every suite's UI, so a new suite
//! looks and behaves like the others without copying code.

mod icons;

use dioxus::prelude::*;
pub use icons::Icon;
use ses_ports::auth::PersonDto;
pub use ses_ports::client::{ApiClient, ApiError};
use ses_ports::{NodeRef, Principal};

/// The application stylesheet. The shell injects it once.
pub const CSS: &str = include_str!("../assets/ses.css");

/// The signed-in API client (provided by the shell).
pub fn use_api() -> ApiClient {
    use_context::<ApiClient>()
}

/// The signed-in person (provided by the shell for everything it renders after sign-in).
pub fn use_principal() -> Principal {
    use_context::<Principal>()
}

/// Everyone in the directory; use [`person_name`] to label a `NodeRef`.
pub fn use_directory() -> Resource<Result<Vec<PersonDto>, ApiError>> {
    let api = use_api();
    use_resource(move || {
        let api = api.clone();
        async move { api.get::<Vec<PersonDto>>("/api/people").await }
    })
}

/// A readable name for a person reference, or a placeholder if unknown.
pub fn person_name(directory: &Resource<Result<Vec<PersonDto>, ApiError>>, id: &NodeRef) -> String {
    match &*directory.read() {
        Some(Ok(people)) => people
            .iter()
            .find(|p| p.id == *id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "(unknown)".to_string()),
        _ => "…".to_string(),
    }
}

/// Run a button action in the background. A failure lands in `error` so the
/// page can show it; success clears any earlier message.
pub fn act<F>(mut error: Signal<Option<String>>, work: F)
where
    F: std::future::Future<Output = Result<(), ApiError>> + 'static,
{
    spawn(async move {
        match work.await {
            Ok(()) => error.set(None),
            Err(e) => error.set(Some(e.to_string())),
        }
    });
}

/// Fetch again. Takes the resource by value so async blocks can call it.
pub fn reload<T: 'static>(mut resource: Resource<T>) {
    resource.restart();
}

/// Show an error message if there is one.
pub fn show_error(error: Signal<Option<String>>) -> Element {
    match error() {
        Some(message) => rsx! { Banner { kind: "error", message } },
        None => rsx! {},
    }
}

/// Show a loading note, an error, or the loaded value.
pub fn show<T: 'static>(res: Resource<Result<T, ApiError>>, render: impl FnOnce(&T) -> Element) -> Element {
    match &*res.read() {
        None => rsx! { div { class: "loading", "Loading…" } },
        Some(Err(e)) => rsx! { Banner { kind: "error", message: e.to_string() } },
        Some(Ok(value)) => render(value),
    }
}

/// `kind` is one of `error`, `info`, `ok`, `warn`.
#[component]
pub fn Banner(kind: String, message: String) -> Element {
    rsx! { div { class: "banner {kind}", "{message}" } }
}

#[component]
pub fn PageHeader(title: String, subtitle: Option<String>, children: Element) -> Element {
    rsx! {
        div { class: "page-header",
            div {
                h1 { "{title}" }
                if let Some(sub) = subtitle {
                    div { class: "sub", "{sub}" }
                }
            }
            div { class: "actions", {children} }
        }
    }
}

/// A coloured pill. `tone` is one of `ok`, `warn`, `bad`, `info`, or empty.
#[component]
pub fn Badge(text: String, tone: Option<String>) -> Element {
    let tone = tone.unwrap_or_default();
    rsx! { span { class: "badge {tone}", "{text}" } }
}

/// Format minutes as `H:MM` (for example 90 -> "1:30").
pub fn hours_minutes(minutes: u32) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// Parse "1.5", "1:30", or "90m" into whole minutes.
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
    let secs = ses_ports::now_ms() / 1000;
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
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

/// A short local-agnostic timestamp such as `2026-11-19 14:05` (UTC).
pub fn stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, (rem % 3600) / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(today().len(), 10);
    }
}
