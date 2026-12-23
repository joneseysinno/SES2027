//! The last few answers of a worked-out question about a sheet.
//!
//! The form asks what a blank box means and what `L` is on every redraw,
//! and so does working the expressions; each answer is a full check of the
//! member. The inputs are almost always the same as a moment ago.

use std::cell::RefCell;

use serde_json::Value;

/// Answers kept.
const KEEP: usize = 4;

pub struct Recent<T>(RefCell<Vec<(Value, T)>>);

impl<T: Clone> Recent<T> {
    pub const fn new() -> Self {
        Recent(RefCell::new(Vec::new()))
    }

    pub fn get(&self, input: &Value, work: impl FnOnce() -> T) -> T {
        if let Some((_, t)) = self.0.borrow().iter().find(|(v, _)| v == input) {
            return t.clone();
        }
        let t = work();
        let mut kept = self.0.borrow_mut();
        kept.insert(0, (input.clone(), t.clone()));
        kept.truncate(KEEP);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_input_is_worked_once() {
        let r = Recent::new();
        let mut n = 0;
        for v in [1, 1, 2, 1] {
            assert_eq!(r.get(&Value::from(v), || { n += 1; v * 10 }), v * 10);
        }
        assert_eq!(n, 2);
    }
}
