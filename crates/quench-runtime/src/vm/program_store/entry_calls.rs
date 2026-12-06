use super::*;

impl JitTierManager {
    /// Apply JavaScript's bounded statistical promotion transition to the
    /// manager-owned tier record. ProgramStore handles only global counters
    /// and diagnostic side effects after this decision is complete.
    pub(super) fn note_js_entry(
        &mut self,
        tiers: &Tiers,
        function: u32,
        numeric: bool,
        first_entry_candidate: bool,
        compiled_functions: usize,
        can_track: bool,
    ) -> JsEntryStep {
        if self.is_wasm() {
            return JsEntryStep::Count;
        }
        let full = compiled_functions >= JS_JIT_MAX_FUNCTIONS;
        let Some(state) = self.js_mut(function) else {
            return self.first_js_entry(function, numeric, first_entry_candidate, full, can_track);
        };
        step_js_entry(state, tiers, numeric, first_entry_candidate, full)
    }

    /// The step of a function's first entry, which makes its tier record (`can_track`): a
    /// candidate for promotion at once, else a counted entry that starts observing.
    fn first_js_entry(
        &mut self,
        function: u32,
        numeric: bool,
        first_entry_candidate: bool,
        full: bool,
        can_track: bool,
    ) -> JsEntryStep {
        if !can_track {
            return JsEntryStep::Count;
        }
        let (initial, step) = if full {
            (JsTierState::Unsupported, JsEntryStep::Count)
        } else if first_entry_candidate {
            (
                JsTierState::PromotionPending,
                JsEntryStep::PromoteAndCompile,
            )
        } else {
            (
                JsTierState::Hot {
                    observations: 1,
                    numeric: u8::from(numeric),
                },
                JsEntryStep::Count,
            )
        };
        let inserted = self.js_insert(function, initial);
        debug_assert!(inserted);
        step
    }
}

/// The step of an entry into a function whose tier record is `state`, and the transition it
/// takes: a `Hot` record observes the entry (`hot_js_entry`), a pending promotion is compiled or
/// given up, and the other states only count the entry.
fn step_js_entry(
    state: &mut JsTierState,
    tiers: &Tiers,
    numeric: bool,
    first_entry_candidate: bool,
    full: bool,
) -> JsEntryStep {
    match state {
        JsTierState::Hot {
            observations,
            numeric: numeric_entries,
        } => {
            let (next, step) = hot_js_entry(
                tiers,
                observations,
                numeric_entries,
                numeric,
                first_entry_candidate,
                full,
            );
            if let Some(next) = next {
                *state = next;
            }
            step
        }
        JsTierState::PromotionPending if full => {
            *state = JsTierState::Unsupported;
            JsEntryStep::Count
        }
        JsTierState::PromotionPending if numeric => JsEntryStep::Compile,
        JsTierState::PromotionPending
        | JsTierState::Rejected { .. }
        | JsTierState::Unsupported
        | JsTierState::Compiled(_) => JsEntryStep::Count,
    }
}

/// The transition of a function whose record is `Hot`, observed once more: the observation and
/// numeric entry counts advance, and the promotion decision they give yields the next state
/// (`None` keeps the record as it is) and the step.
fn hot_js_entry(
    tiers: &Tiers,
    observations: &mut u8,
    numeric_entries: &mut u8,
    numeric: bool,
    first_entry_candidate: bool,
    full: bool,
) -> (Option<JsTierState>, JsEntryStep) {
    *observations = observations.saturating_add(1);
    *numeric_entries = numeric_entries.saturating_add(u8::from(numeric));
    let promotion = numeric_promotion_decision(tiers, *numeric_entries, *observations);
    if full {
        (Some(JsTierState::Unsupported), JsEntryStep::Count)
    } else if first_entry_candidate || (promotion == Some(true) && numeric) {
        (None, JsEntryStep::PromoteAndCompile)
    } else if promotion == Some(true) {
        (Some(JsTierState::PromotionPending), JsEntryStep::Promote)
    } else {
        let exhausted = promotion == Some(false) && *observations == u8::MAX;
        (
            exhausted.then_some(JsTierState::Unsupported),
            JsEntryStep::Count,
        )
    }
}
