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
            return step;
        };
        match state {
            JsTierState::Hot {
                observations,
                numeric: numeric_entries,
            } => {
                *observations = observations.saturating_add(1);
                *numeric_entries = numeric_entries.saturating_add(u8::from(numeric));
                let promotion = numeric_promotion_decision(tiers, *numeric_entries, *observations);
                let (next, step) = if full {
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
                };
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
}
