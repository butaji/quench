//! What a body's callees may do to its caller's proofs, and what their bodies prove of the values they return. A call
//! site with no recorded callee of its own is a native its callee register holds (`Callees::natives`), whose effects and
//! returns the native's signature flags name.

use super::*;
use crate::compiled::base_region::arg_facts::{ArgFact, Forget, ReturnFact};
use quench_rows::Lattice;
use quench_runtime::tier_surface::Native;

impl Callees {
    /// What the call at `pc` may do to its caller's proofs: the union over the callees its site recorded; a native's
    /// effect where it recorded none, else unknown.
    pub fn call_effects(&self, pc: usize) -> CallEffects {
        match self.at.get(pc).and_then(Option::as_ref) {
            Some(range) => self.effects[range.clone()]
                .iter()
                .fold(CallEffects::NONE, |summary, effects| summary.join(*effects)),
            None => self.native_at(pc).map_or(CallEffects::UNKNOWN, native_effects),
        }
    }

    /// What the call at `pc` returns, as its callees' bodies prove: the join over the callees its site recorded; a
    /// native's return where it recorded none, else dropped as unrecorded.
    pub fn call_returns(&self, pc: usize) -> ReturnFact {
        match self.at.get(pc).and_then(Option::as_ref) {
            Some(range) => ReturnFact::join_all(self.returns[range.clone()].iter().copied()),
            None => self
                .native_at(pc)
                .map_or(ReturnFact::forget(Forget::Unrecorded), native_returns),
        }
    }

    /// The native function the call at `pc`'s callee register holds, where `natives` names one.
    fn native_at(&self, pc: usize) -> Option<Native> {
        self.natives.get(pc)?.as_ref().map(|(_, native, _)| *native)
    }
}

/// What a call of `native` may do to a caller's proofs: a time-value reader runs no guest code and writes nothing; any
/// other native may run guest code through its arguments' conversions.
fn native_effects(native: Native) -> CallEffects {
    if native.answers_time_value() {
        CallEffects::NONE
    } else {
        CallEffects::UNKNOWN
    }
}

/// What a call of `native` returns: a `Math` function answers a Number whatever its arguments, and `Math.imul` and
/// `Math.clz32` an int32 (ToInt32 results); the signature names no other return.
fn native_returns(native: Native) -> ReturnFact {
    if matches!(native, Native::MathImul | Native::MathClz32) {
        ArgFact::INT32
    } else if native.is_math_function() {
        ArgFact::new(quench_runtime::staged::value::language::NUMBER, None)
    } else {
        ArgFact::forget(Forget::Native)
    }
}

/// Lua internal helpers that consume the caller's multi-return count side channel.
const LUA_MULTI_RETURN_HELPERS: [&str; 5] = [
    "\0host:qlua_take_extra",
    "\0host:qlua_take_extra1",
    "\0host:qlua_pack_tail",
    "\0host:qlua_append_tail",
    "\0host:qlua_ret_tail",
];

/// Whether `shape`'s region ignores the callee's dynamic return count (neither tail-returning nor
/// invoking any Lua multi-return helper in `region`).
pub(super) fn ignores_return_count(
    region: &LoopRegion,
    program: &ResidualProgram,
    shape: &CallShape,
) -> bool {
    if shape.returning {
        return false;
    }
    !region.instructions().iter().any(|&instruction| {
        quench_runtime::staged::meaning_facts::loaded_name_atom(instruction)
            .and_then(|atom| program.atoms.get(atom.index()))
            .is_some_and(|name| LUA_MULTI_RETURN_HELPERS.contains(&name))
    })
}

/// Notes a refused inline in the trace's rejections, by why it was refused.
pub(super) fn note_inline_refusal<E: std::fmt::Debug>(why: &E) {
    super::super::note(|_, rejects| {
        *rejects
            .entry(format!("inline refused: {why:?}"))
            .or_default() += 1
    })
}
