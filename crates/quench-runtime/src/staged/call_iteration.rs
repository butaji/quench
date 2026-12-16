//! Composite call row of the iteration call family (call protocol v2): composed from the staged
//! protocol rows (`protocol`), Stage-generic, no alloc or std, so every tier runs the same rows.
//!
//! An iteration step is a `Call` whose result feeds `RequireIteratorResult`: a generator's or an
//! iterator's `next` (`Vm::iteration_step`). What the step's callee does (resume a generator over
//! its record, step an array or a collection) is heap work no row makes; what the call protocol
//! makes of it is a row:
//!
//! - admission of a resumed generator (`admit_resume`): the step's result register is no
//!   returning one (`resumes_at_site`, a site operand) and the activations hold one more
//!   (`call::admit_room`, the one compare every admission is made of);
//! - the step's reads (`reads_step`): the records after the step read its `done` and its
//!   `value`, so the step may hand both to the registers those reads write;
//! - the step's delivery (`step_yielded`, `step_finished`): the `done` word, and the value of a
//!   step that yielded one, into those registers, with no result object.
//!
//! The interpreter runs them on `Concrete` (`generator_windows::lane_resume_generator`, and
//! `step_iteration_reads_of` from the lane's for-of and destructuring steps); a step the lane
//! neither makes in place nor resumes takes the general step.

use crate::bytecode::Atom;
use super::call::admit_room;
use super::concrete_projection::concrete_projection;
use super::region::Region;
use super::{Stage, word_offset};
use crate::Value;
use crate::bytecode::{RETURN_REGISTER, Register};
use crate::staged::AllocKind;

/// The atoms the records after a step read of its result: `done` and `value`
/// (`Vm::runtime_atoms`), as raw words a tier compares the reads' operands against.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StepAtoms {
    pub done: u64,
    pub value: u64,
}

/// The registers a delivered step writes: the one its `done` read writes, the one its `value`
/// read writes, and for a destructuring step (`lane_binding_step`) the pattern's done flag the
/// record after the `done` read moves it to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StepReads {
    pub done: Register,
    pub value: Register,
    pub flag: Option<Register>,
}

/// Whether a step whose result goes to register `result` (the call record's A operand) may
/// resume its generator as an activation: a returning call completes its caller, which a
/// generator's step does not. A site operand, so a tier decides it at decode, no row.
#[inline]
pub const fn resumes_at_site(result: Register) -> bool {
    result.raw() & RETURN_REGISTER == 0
}

/// Admits a resumed generator's activation at index `depth` (the activations' count) within
/// `limit` (the lane stack's activation limit): `depth + 1` fits within `limit`, the one
/// compare of `call::admit_room`. Yields `depth`, the new activation's index; leaves at `miss`
/// where the activations are full. Reads and writes no memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_resume<S: Stage>(
    stage: &mut S,
    depth: S::Word,
    limit: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let needed = stage.add_imm(depth, 1u64);
    admit_room(stage, limit, needed, miss)?;
    Some(depth)
}

concrete_projection!(
    /// `admit_resume` on machine words, for the interpreter's own resume of a generator.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admit_resume(
        depth: usize as depth as u64,
        limit: usize as limit as u64,
    ) -> Option<usize> => admit_resume, with ((),), map |found: Option<u64>| found.map(|depth| depth as usize)
);

/// Whether the reads after a step, whose operands are the atoms `done` and `value`, read the
/// step's `done` and `value` (`atoms`): only then may the step skip its result object. A
/// condition, not a guard: a generator's step resumes whatever its reads are. Reads no memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn reads_step<S: Stage>(
    stage: &mut S,
    done: S::Word,
    value: S::Word,
    atoms: StepAtoms,
) -> S::Cond {
    let done = stage.eq_imm(done, atoms.done);
    let value = stage.eq_imm(value, atoms.value);
    stage.all(done, value)
}

concrete_projection!(
    /// `reads_step` on machine words: the reads' atom operands against the realm's atoms.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_reads_step(
        done: u32 as u64::from(done),
        value: u32 as u64::from(value),
        atoms: StepAtoms as atoms,
    ) -> bool => reads_step
);

/// Writes the done word `done` to the step's done register and, for a destructuring step, its
/// flag, in the window at `registers` (`Region::Frame`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn write_done<S: Stage>(stage: &mut S, registers: S::Word, reads: StepReads, done: S::Word) {
    let at = Region::Frame.mutable();
    stage.store_u64(at, registers, word_offset(reads.done), done);
    if let Some(flag) = reads.flag {
        stage.store_u64(at, registers, word_offset(flag), done);
    }
}

/// A step that yielded `value`: writes `false` to its done register (and flag) and `value` to
/// its value register in the window at `registers`. No result object is made: only those reads
/// would have observed it. The tier continues past the step's last read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_yielded<S: Stage>(
    stage: &mut S,
    registers: S::Word,
    reads: StepReads,
    value: S::Word,
) {
    let done = stage.constant(Value::FALSE.to_bits());
    write_done(stage, registers, reads, done);
    stage.store_u64(
        Region::Frame.mutable(),
        registers,
        word_offset(reads.value),
        value,
    );
}

/// A finished step: writes `true` to its done register (and flag) in the window at
/// `registers`; the value register keeps its word. Yields the done word. The tier continues at
/// the step's exit, the record that tests the `done` just written.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_finished<S: Stage>(
    stage: &mut S,
    registers: S::Word,
    reads: StepReads,
) -> S::Word {
    let done = stage.constant(Value::TRUE.to_bits());
    write_done(stage, registers, reads, done);
    done
}

concrete_projection!(
    /// `step_yielded` on the interpreter's window `registers` (register 0's address).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_step_yielded(
        registers: *mut Value as registers.expose_provenance() as u64,
        reads: StepReads,
        value: Value as value.to_bits(),
    ) => step_yielded
);

concrete_projection!(
    /// `step_finished` on the interpreter's window `registers` (register 0's address).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_step_finished(
        registers: *mut Value as registers.expose_provenance() as u64,
        reads: StepReads,
    ) => step_finished, map |_| ()
);

/// The outcome of an iterator's step made in place (`IterationFrame::step_in_place`): the value
/// it yielded, or its end.
pub enum InPlace<W> {
    Yielded(W),
    Finished,
}

/// The records of an iteration step a tier delivers (`step_iteration_of`): the call's method and
/// iterator registers, the atom operands of the reads after it, and the registers those reads write.
#[derive(Clone, Copy)]
pub struct StepSite {
    pub method: Register,
    pub iterator: Register,
    pub done_atom: Atom,
    pub value_atom: Atom,
    pub reads: StepReads,
}

/// A frame the iteration row steps over: its registers, the realm's step atoms, the heap step of an
/// iterator that runs no guest code, and where the step continues.
pub trait IterationFrame<S: Stage> {
    type Control;
    /// The frame's register window: register 0's address.
    fn window(&mut self, stage: &mut S) -> S::Word;
    /// `register`'s tagged word.
    fn register(&mut self, stage: &mut S, register: Register) -> S::Word;
    /// The atoms `done` and `value` of the running realm.
    fn atoms(&mut self) -> StepAtoms;
    /// `iterator`'s step by `method` where it runs no guest code (an array, String, Map or Set
    /// iterator over its intact `next`); `None` where the frame does not make it.
    fn step_in_place(
        &mut self,
        stage: &mut S,
        method: S::Word,
        iterator: S::Word,
    ) -> Option<InPlace<S::Word>>;
    /// The continuation of a delivered step: past its value read where it `yielded`, else at its exit.
    fn continues(&mut self, yielded: bool) -> Self::Control;
}

/// The iteration step's row: where the records after the step read its `done` and `value`
/// (`reads_step`) and the frame steps the iterator in place, the step's delivery into those
/// registers (`step_yielded`, `step_finished`) with no result object, then its continuation.
/// Leaves at `miss` (`None`) for any other step, which the full call makes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_iteration_of<S: Stage, F: IterationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    site: StepSite,
    miss: S::Miss,
) -> Option<F::Control> {
    let atoms = frame.atoms();
    let done = stage.constant(u64::from(site.done_atom.raw()));
    let value = stage.constant(u64::from(site.value_atom.raw()));
    let reads = reads_step(stage, done, value, atoms);
    stage.guard(reads, miss)?;
    let method = frame.register(stage, site.method);
    let iterator = frame.register(stage, site.iterator);
    // `step_in_place` reads the iterator record and its array's elements, advances the iterator's
    // position or done flag, and makes a step result where the kind builds one; it runs no guest code.
    stage.heap_read();
    stage.heap_write();
    stage.allocate(AllocKind::Record);
    let step = frame.step_in_place(stage, method, iterator)?;
    let window = frame.window(stage);
    Some(match step {
        InPlace::Yielded(value) => {
            step_yielded(stage, window, site.reads, value);
            frame.continues(true)
        }
        InPlace::Finished => {
            step_finished(stage, window, site.reads);
            frame.continues(false)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ATOMS: StepAtoms = StepAtoms { done: 3, value: 4 };

    #[test]
    fn a_resume_is_admitted_below_the_limit_and_not_for_a_returning_call() {
        assert_eq!(concrete_admit_resume(0, 1), Some(0));
        assert_eq!(concrete_admit_resume(1, 1), None);
        assert!(resumes_at_site(Register::from_raw(5)) && !resumes_at_site(Register::from_raw(5 | RETURN_REGISTER)));
    }

    #[test]
    fn the_reads_must_be_done_then_value() {
        assert!(concrete_reads_step(3, 4, ATOMS));
        assert!(!concrete_reads_step(4, 3, ATOMS));
    }

    #[test]
    fn a_delivery_writes_done_and_flag_and_the_value_only_once_yielded() {
        let marker = Value::integer(77);
        let mut window = [marker; 4];
        let reads = StepReads {
            done: Register::from_raw(0),
            value: Register::from_raw(2),
            flag: Some(Register::from_raw(1)),
        };
        concrete_step_yielded(window.as_mut_ptr(), reads, Value::integer(9));
        assert_eq!(
            window,
            [Value::FALSE, Value::FALSE, Value::integer(9), marker]
        );
        let mut window = [marker; 4];
        concrete_step_finished(
            window.as_mut_ptr(),
            StepReads {
                flag: None,
                ..reads
            },
        );
        assert_eq!(
            window,
            [Value::TRUE, marker, marker, marker],
            "a finished step leaves the value register"
        );
    }
}
