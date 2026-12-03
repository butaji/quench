//! The guard of a versioned loop (`loop_copy`): the block every outside entry into the head reaches. It runs the head's
//! captured loads in order (`emit_guard_loads`, before the fast copy), then tests each guard (`loop_access::guards_of`)
//! from the entry values: the counter's and the base's values there, the bound's last value (`bound + adjust`), and the
//! array's length. A guard holds over every iteration, so the fast copy needs no test per access; where one fails, the
//! checked copy runs.
use super::emit::{Emitter, Held};
use super::heap;
use super::kinds::{RANK_INT32, Val};
use super::loop_access::Bound;
use quench_layers::engine::closed_code::{self as code, ir, ir::types};

impl Emitter<'_, '_> {
    /// Emits the head's captured loads of the copy `copy`, in its guard block.
    pub(super) fn emit_guard_loads(&mut self, copy: usize) -> Result<(), String> {
        let (head, test) = (
            self.copies[copy].version.head,
            self.copies[copy].version.counter.test,
        );
        for pc in head..test {
            self.instruction(pc)?;
        }
        Ok(())
    }

    /// Emits the test of the copy `copy`'s guard and the branch to the fast or checked head, in its guard block.
    pub(super) fn emit_guard(&mut self, copy: usize) -> Result<(), String> {
        let guard = self.copies[copy].guard;
        let head = self.copies[copy].version.head;
        let fast = self.copies[copy]
            .entry()
            .ok_or("a loop head no fast block reaches")?;
        let checked = self.blocks[head].ok_or("a loop head no block reaches")?;
        self.b.switch_to_block(guard);
        let holds = self.guard_holds(copy)?;
        code::branch(self.b, holds, fast, checked);
        Ok(())
    }

    /// Whether every guard of the copy holds at the entry: the counter's last value in the body is the bound (read at the
    /// test, after the head's loads) plus `adjust`, so the iterations reach `last - counter` past the entry value.
    fn guard_holds(&mut self, copy: usize) -> Result<ir::Value, String> {
        let version = self.copies[copy].version.clone();
        let entry = self.state(version.head)?;
        let at_test = self.state(version.counter.test)?;
        let counter = self.int64(usize::from(version.counter.register), &entry)?;
        let bound = match version.counter.bound {
            Bound::Register(register) => self.int64(usize::from(register), &at_test)?,
            Bound::Constant(value) => code::constant(self.b, types::I64, value),
        };
        let last = code::offset(self.b, bound, version.counter.adjust);
        let reach = code::difference(self.b, last, counter);
        let mut holds: Option<ir::Value> = None;
        for guard in &version.guards {
            let base = self.int64(usize::from(guard.base), &entry)?;
            let length = self.array_length(usize::from(guard.array), &entry)?;
            let advance = match guard.stride {
                1 => reach,
                _ => code::constant(self.b, types::I64, 0),
            };
            let within = code::keys_within(self.b, base, advance, (guard.low, guard.high), length);
            holds = Some(match holds {
                Some(holds) => code::conjoin(self.b, holds, within),
                None => within,
            });
        }
        holds.ok_or_else(|| "a loop guard of no access".to_string())
    }

    /// The int32 in `slot` of kind `state[slot]`, as an int64.
    fn int64(&mut self, slot: usize, state: &[Val]) -> Result<ir::Value, String> {
        let kind = state.get(slot).ok_or("a loop guard past the frame")?;
        match self.read(slot, kind) {
            Held::Number(value, RANK_INT32) => Ok(code::sign_extended(self.b, value)),
            _ => Err(format!("a loop guard reads {kind:?} as no int32")),
        }
    }

    /// The length of the array in `slot`: its header's for a growing array (or a union of them), its literal's count
    /// otherwise.
    fn array_length(&mut self, slot: usize, state: &[Val]) -> Result<ir::Value, String> {
        let module = self.module;
        let facts = &module.analysis.facts;
        match state.get(slot) {
            Some(Val::Array(function, pc)) if facts.grown((*function, *pc)).is_none() => {
                let count = heap::literal_length(&module.analysis.bodies, facts, (*function, *pc))
                    .ok_or("a literal of no length")?;
                Ok(code::constant(self.b, types::I64, count as i64))
            }
            Some(Val::Array(..) | Val::Arrays(_)) => {
                let word = self.grown_length(slot);
                Ok(code::sign_extended(self.b, word))
            }
            _ => Err("a loop guard's array of no site".into()),
        }
    }
}
