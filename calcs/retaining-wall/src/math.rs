//! Calculation steps as typeset math. The typesetting is shared by every
//! sheet (`ses_report::math`); this module adds the wall's own step type.

use crate::calc::Step;

pub use ses_report::math::{MATH_CSS, equations_html, expr_html, text_html};

/// The equations of one step as HTML (`<div class="mx">…</div>`).
pub fn step_html(step: &Step) -> String {
    equations_html(&step.formula, &step.subst, &step.result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every step of both wall types renders, with balanced tags.
    #[test]
    fn every_step_renders() {
        use crate::{Inputs, analyze, solve};
        let mut c = Inputs::cantilever_example();
        c.cant.slab = true;
        c.cant.wind_top = 400.0;
        c.cant.slope = 10.0;
        for i in [Inputs::default(), c] {
            let r = analyze(&solve(&i).inputs);
            assert!(!r.steps.is_empty());
            for st in &r.steps {
                let h = step_html(st);
                assert_eq!(
                    h.matches("<span").count(),
                    h.matches("</span>").count(),
                    "{}: {h}",
                    st.title
                );
                assert_eq!(
                    h.matches("<div").count(),
                    h.matches("</div>").count(),
                    "{}",
                    st.title
                );
            }
        }
    }
}
