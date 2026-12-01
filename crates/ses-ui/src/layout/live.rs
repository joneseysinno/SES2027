//! Page generation and sheet memos so an input change always reaches the result.

use dioxus::prelude::*;

/// Counter a workbench bumps on every model write so sheet memos re-run.
pub fn use_page_generation() -> Signal<u64> {
    use_signal(|| 0u64)
}

/// Advance the page generation. Call after a model write that should refresh the sheet.
pub fn bump_generation(mut generation: Signal<u64>) {
    let next = generation.peek().saturating_add(1);
    generation.set(next);
}

/// Memo that depends on `generation` and whatever signals `calc` reads.
///
/// Prefer reading signals with the `()` form inside `calc` so nested `write()`
/// calls invalidate the memo.
pub fn use_sheet<T>(
    generation: Signal<u64>,
    mut calc: impl FnMut() -> T + 'static,
) -> Memo<T>
where
    T: PartialEq + Clone + 'static,
{
    use_memo(move || {
        let _ = generation();
        calc()
    })
}
