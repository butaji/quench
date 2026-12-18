//! Determine which parts of a result its immediate observers need.
use super::*;

impl Flow<'_> {
    /// A declaration overwrites the dead-zone marker before any observer
    /// if its initializer only moves registers or loads constants. Keep the
    /// initializing store itself, including its captured cell and all uses.
    #[cfg_attr(not(stencil_build), inline(never))]
    fn overwritten_open(&self, source: u32, pc: usize, opened: u16) -> bool {
        let Some((program, ..)) = self.program.as_ref() else {
            return false;
        };
        if !program.record(source).handlers.is_empty() || self.code[pc].returns_from_frame() {
            return false;
        }
        for (at, &row) in self.code.iter().enumerate().skip(pc + 1) {
            if self.blocks.leaders.contains(at) || row.returns_from_frame() {
                return false;
            }
            match Operation::<(), ()>::decode(row, self.context) {
                Some(Operation::Move { .. } | Operation::LoadConst { .. }) => {}
                Some(Operation::StoreEnvLocal {
                    slot,
                    initialize: true,
                    ..
                }) => return slot == opened,
                _ => return false,
            }
        }
        false
    }

    pub(super) fn observed(
        &mut self,
        pc: usize,
        frame: &mut AbstractFrame,
        effect: Option<Effect>,
    ) -> Option<Effect> {
        if let Some(Effect::Open(slot)) = effect
            && self.overwritten_open(frame.at.0, pc, slot)
        {
            return Some(Effect::Virtual);
        }
        let Some(Effect::ParseNumber { source, grammar }) = effect else {
            return effect;
        };
        let result = self.code[pc].result_register();
        let Some((present, missing)) = self.presence_edges(pc, result) else {
            return effect;
        };
        let body = frame.at.0;
        if self.dead_after(body, present, result) && self.dead_after(body, missing, result) {
            let ty = crate::typed_ir::Type::language(crate::ValueType::Boolean);
            frame.write(&mut **self.stage.get_mut(), result, AbstractValue::TOP, ty);
            return Some(Effect::Recognize {
                source,
                grammar: &grammar.syntax,
            });
        }
        let default = self.integer_default(present, missing, result);
        let Some(default) = default else {
            return effect;
        };
        let row = crate::staged::host_rows::NumberOr::new(grammar, default);
        frame.write(
            &mut **self.stage.get_mut(),
            result,
            AbstractValue::TOP,
            crate::typed_ir::Type::NUMBER,
        );
        Some(Effect::NumberOr { source, row })
    }

    /// A single-entry presence test. Under this truth rule zero is present.
    #[cfg_attr(not(stencil_build), inline(never))]
    fn presence_edges(&self, pc: usize, result: Register) -> Option<(usize, usize)> {
        let branch = pc + 1;
        if self.code[pc].returns_from_frame() || self.blocks.leaders.contains(branch) {
            return None;
        }
        let next = *self.code.get(branch)?;
        let Operation::JumpIf {
            register,
            taken,
            truth: crate::staged::TruthRule::NullishOrFalse,
        } = Operation::<(), ()>::decode(next, self.context)?
        else {
            return None;
        };
        let edges = crate::bytecode::instruction_successors(branch, next);
        let &[following, target] = edges.as_slice() else {
            return None;
        };
        (result == register).then_some(if taken {
            (target, following)
        } else {
            (following, target)
        })
    }

    /// Only a pure overwrite that immediately rejoins the present arm
    /// can disappear. The regular truth row then proves its own edge.
    #[cfg_attr(not(stencil_build), inline(never))]
    fn integer_default(&self, present: usize, missing: usize, result: Register) -> Option<i32> {
        let load = *self.code.get(missing)?;
        if missing + 1 != present || load.returns_from_frame() {
            return None;
        }
        let Operation::LoadConst {
            destination,
            constant,
        } = Operation::<(), ()>::decode(load, self.context)?
        else {
            return None;
        };
        if destination != result {
            return None;
        }
        constant.value.as_int()
    }
}
