/// The colour of a badge or banner. One vocabulary for both, so a typo such
/// as `"banner bad"` vs `"banner error"` cannot happen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Ok,
    Info,
    Warn,
    Bad,
}

impl Tone {
    /// The CSS modifier class (`.badge.ok`, `.banner.bad`, ...).
    pub fn class(self) -> &'static str {
        match self {
            Tone::Neutral => "",
            Tone::Ok => "ok",
            Tone::Info => "info",
            Tone::Warn => "warn",
            Tone::Bad => "bad",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_match_the_stylesheet() {
        let css = crate::CSS;
        for tone in [Tone::Ok, Tone::Info, Tone::Warn, Tone::Bad] {
            let class = tone.class();
            assert!(
                css.contains(&format!(".badge.{class}")),
                "no .badge.{class}"
            );
            assert!(
                css.contains(&format!(".banner.{class}")),
                "no .banner.{class}"
            );
        }
    }
}
