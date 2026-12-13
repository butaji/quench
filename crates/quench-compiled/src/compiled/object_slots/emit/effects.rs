//! Effect-only branches of the specializer's stage (`Stage::effect_if`, `Stage::effect_if_both`).

use super::Emit;
use crate::compiled::emit_machine::raw_slots;
use cranelift_codegen::ir;
use quench_runtime::staged::{emit_stage_rules, emitted_words};

impl Emit<'_, '_> {
    /// `then` where `first` holds and then `second` does (computed only past `first`), else `cold`, laid out once
    /// out of line; no word joins the arms.
    pub(super) fn effect_arms(
        &mut self,
        first: ir::Value,
        second: Option<impl FnOnce(&mut Self) -> ir::Value>,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        let (then_block, cold_block, join) = (
            emitted_words::new_block(self),
            emitted_words::new_block(self),
            emitted_words::new_block(self),
        );
        raw_slots::mark_cold(self, cold_block);
        match second {
            Some(second) => {
                let check = emitted_words::new_block(self);
                emit_stage_rules::branch_if(self, first, (check, &[]), (cold_block, &[]));
                emitted_words::enter(self, check);
                let second = second(self);
                emit_stage_rules::branch_if(self, second, (then_block, &[]), (cold_block, &[]));
            }
            None => emit_stage_rules::branch_if(self, first, (then_block, &[]), (cold_block, &[])),
        }
        emitted_words::enter(self, then_block);
        then(self);
        emit_stage_rules::goto(self, join, &[]);
        emitted_words::enter(self, cold_block);
        cold(self);
        emit_stage_rules::goto(self, join, &[]);
        emitted_words::enter(self, join);
    }
}
