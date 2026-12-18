//! Composite call row of the environment call family (call protocol v2): composed from the staged
//! protocol rows (`protocol`), Stage-generic, no alloc or std, so every tier runs the same rows.
//!
//! An environment callee (`CallEntry::Environment`) runs on a window that holds, after its
//! `registers` words, the environment's entries (`ENTRY_*`, `ENTRY_WORDS` words), then its
//! `locals`, then every value the call passed (kept for legacy reflection). The words below
//! register 0 are the frame context (`frame::CONTEXT_*`); an environment activation keeps a full
//! activation record, so only `this`, `env` and `capture` are written there, never a plain header.
//!
//! What stays the tier's own (host work no row expresses): the returning-call admission, the
//! callee plan's legacy-reflection test for values past the parameters, the `with` scope test,
//! the rest array's allocation, the values' top, and the activation record's push.

mod step;
pub use step::EnvironmentEntry;

use super::protocol::{WindowContext, write_context};
use super::region::Region;
use super::{Passed, Stage, word_bytes};
use crate::Value;

/// The environment entries after a window's registers, in words from the first of them: the
/// environment, `DELETED` until one is made; the address of its slot storage; the captured mask;
/// then the in-place run header's words (`lay_out_entries`: the length word, whose listing bits are
/// zero, then the two link words, zero). The entry `ENTRY_SLOTS` names the header's address. The
/// locals, the storage's slots, follow at `ENTRY_WORDS`. The interpreter asserts these against
/// `dispatch_fast::WINDOW_*` and `heap::IN_PLACE_SLOTS_WORDS`.
pub const ENTRY_ENVIRONMENT: u16 = 0;
pub const ENTRY_SLOTS: u16 = 1;
pub const ENTRY_CAPTURED: u16 = 2;
pub const ENTRY_STORAGE: u16 = 3;
/// The in-place storage's words: the run header's (`heap::IN_PLACE_SLOTS_WORDS`).
pub const STORAGE_WORDS: u16 = 3;
/// Where the locals start, counted from the first entry (`crate::vm::engine_types::WINDOW_LOCALS`).
pub const ENTRY_WORDS: u16 = ENTRY_STORAGE + STORAGE_WORDS;

/// The byte offset of word `index` from a base, for indices past `u16` (locals plus values).
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn words_at(index: u32) -> i32 {
    (index * std::mem::size_of::<u64>() as u32) as i32
}

/// Lays out the environment entries at `entries` (the word after the window's registers) over
/// `locals` slots living in place: `write_entries` of `DELETED` and the in-place run header at
/// `ENTRY_STORAGE`: its length (`locals`, listing zero), then the two link words, zero. Reads
/// nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn lay_out_entries<S: Stage>(
    stage: &mut S,
    entries: S::Word,
    captured: u64,
    locals: u16,
) {
    let at = Region::Frame.mutable();
    let deleted = stage.constant(Value::DELETED.to_bits());
    let storage = stage.add_imm(entries, word_bytes(ENTRY_STORAGE));
    write_entries(stage, entries, deleted, storage, captured);
    // The header's `len` word holds `locals` in its low half, its listing size in the high half, zero.
    let count = stage.constant(u64::from(locals));
    stage.store_u64(at, storage, words_at(0), count);
    let zero = stage.constant(0);
    stage.store_u64(at, storage, words_at(1), zero);
    stage.store_u64(at, storage, words_at(u32::from(STORAGE_WORDS) - 1), zero);
}

/// Writes the three leading entries at `entries`: `ENTRY_ENVIRONMENT` (`environment`, `DELETED`
/// until one is made), `ENTRY_SLOTS` (`slots`, the slot storage's address) and `ENTRY_CAPTURED`
/// (`captured`). A window whose environment exists already (a resumed frame's own) writes these
/// alone; a fresh one lays out its in-place storage too (`lay_out_entries`). Reads nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn write_entries<S: Stage>(
    stage: &mut S,
    entries: S::Word,
    environment: S::Word,
    slots: S::Word,
    captured: u64,
) {
    let at = Region::Frame.mutable();
    stage.store_u64(
        at,
        entries,
        words_at(u32::from(ENTRY_ENVIRONMENT)),
        environment,
    );
    stage.store_u64(at, entries, words_at(u32::from(ENTRY_SLOTS)), slots);
    let captured = stage.constant(captured);
    stage.store_u64(at, entries, words_at(u32::from(ENTRY_CAPTURED)), captured);
}

/// Writes the `count` values at `arguments` into the window's locals at `local`: each of the
/// first `bound` past the first `in_registers` as its parameter's local, and every one after the
/// `locals`, as the value a frame keeps for legacy reflection. A parameter below `in_registers`
/// lives in its register (`EnvironmentPassed::in_registers`), and its local stays `undefined`, as
/// a frame clears a promoted parameter's slot (`Frame::place_parameters`). Reads the
/// `count` values; writes `count + min(count, bound) - min(count, in_registers)` words. (The
/// interpreter's copy of the passed values, on `Concrete`.)
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn write_arguments<S: Stage>(
    stage: &mut S,
    local: S::Word,
    locals: u16,
    (arguments, count): (S::Word, u16),
    (in_registers, bound): (u16, u16),
) {
    let at = Region::Frame.mutable();
    for slot in 0..u32::from(count) {
        let value = stage.load_u64(at, arguments, words_at(slot));
        if slot >= u32::from(in_registers) && slot < u32::from(bound) {
            stage.store_u64(at, local, words_at(slot), value);
        }
        stage.store_u64(at, local, words_at(u32::from(locals) + slot), value);
    }
}


/// The shape of an environment window, from the target and its view (`EnvironmentWindow`).
#[derive(Clone, Copy)]
pub struct EnvironmentShape {
    /// The callee's registers (`ScriptCallTarget::registers`), after which the entries start.
    pub registers: u16,
    /// The registers live at entry, which start `undefined` (`ScriptCallTarget::entry_registers`).
    pub live: u16,
    /// The environment's slots, the window's locals (`EnvironmentWindow::locals`).
    pub locals: u16,
    /// The slots the environment owns once made (`EnvironmentWindow::captured`).
    pub captured: u64,
}

impl EnvironmentShape {
    /// The window's words before its kept values: registers, entries, locals.
    #[inline]
    pub const fn held(self) -> usize {
        self.registers as usize + ENTRY_WORDS as usize + self.locals as usize
    }
}

/// The values an environment call passes to its window: `count` values at `arguments`, of which
/// the first `bound` are parameters, plus the locals the call binds itself: the rest array at its
/// parameter's local and the callee at a named function expression's own local.
#[derive(Clone, Copy)]
pub struct EnvironmentPassed<W> {
    pub arguments: W,
    pub count: u16,
    pub bound: u16,
    /// How many of the first values go to registers `0..in_registers` rather than to their
    /// parameters' locals: the parameters the compiler promoted in place, register `k` holding
    /// parameter `k` (`EnvironmentWindow::parameter_registers`, at most `bound`). A function that
    /// makes closures keeps those none of them names in registers (`CallPlan::environment_activation`).
    pub in_registers: u16,
    /// The rest parameter's local and the array the tier gathered for it.
    pub rest: Option<(u16, W)>,
    /// The self binding's local and the callee.
    pub self_binding: Option<(u16, W)>,
}

/// Enters an environment callee's window at `registers` (register 0), past its admission
/// (`call_activation::admit_activation`): the composite row of the family.
///
/// Writes, in order: the `live` registers, the first `passed.in_registers` their arguments and the
/// others `undefined` (`protocol::fill_call`); the environment
/// entries (`lay_out_entries`); the `locals` `undefined`; the passed values as parameter locals
/// and kept values (`write_arguments`); the rest array's and the self binding's locals; the frame
/// context (`protocol::write_context`). Reads only the passed values. Returns the address of the first
/// local. The tier then moves the values' top past `shape.held() + count` and the frame context,
/// and pushes the activation record (environment activations are never plain).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn enter_environment<S: Stage>(
    stage: &mut S,
    registers: S::Word,
    shape: EnvironmentShape,
    passed: EnvironmentPassed<S::Word>,
    context: WindowContext<S::Word>,
) -> S::Word {
    enter_registers(stage, registers, shape, passed);
    let entries = stage.add_imm(registers, word_bytes(shape.registers));
    lay_out_entries(stage, entries, shape.captured, shape.locals);
    let local = stage.add_imm(entries, word_bytes(ENTRY_WORDS));
    enter_locals(stage, local, shape.locals, passed);
    write_context(stage, registers, context);
    local
}

/// The live registers at entry: the parameters promoted in place start as their arguments, every
/// other live register `undefined`; a promoted parameter's register past the live ones is dead.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn enter_registers<S: Stage>(
    stage: &mut S,
    registers: S::Word,
    shape: EnvironmentShape,
    passed: EnvironmentPassed<S::Word>,
) {
    super::protocol::fill_call(
        stage,
        registers,
        &[],
        Passed::Window {
            arguments: passed.arguments,
            count: passed.in_registers,
        },
        shape.live,
    );
}

/// The window's locals at entry: `undefined`, the passed values as parameter locals and kept
/// values, then the rest array's and the self binding's locals.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn enter_locals<S: Stage>(
    stage: &mut S,
    local: S::Word,
    locals: u16,
    passed: EnvironmentPassed<S::Word>,
) {
    super::protocol::fill_call(
        stage,
        local,
        &[],
        Passed::Window {
            arguments: local,
            count: 0,
        },
        locals,
    );
    write_arguments(
        stage,
        local,
        locals,
        (passed.arguments, passed.count),
        (passed.in_registers, passed.bound),
    );
    let at = Region::Frame.mutable();
    if let Some((slot, gathered)) = passed.rest {
        stage.store_u64(at, local, words_at(u32::from(slot)), gathered);
    }
    if let Some((slot, callee)) = passed.self_binding {
        stage.store_u64(at, local, words_at(u32::from(slot)), callee);
    }
}

#[cfg(test)]
#[path = "call_environment/tests.rs"]
mod tests;
