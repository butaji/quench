//! Per-site operand-kind feedback of the lane's arithmetic and comparison records: which kinds of
//! operand a site met on the paths its quickened int32 handler declined, kept as the lattice the
//! specializers choose their variants from (`OperandClass`).
//!
//! A site is the record of a `Binary` or `JumpBinaryFalse` instruction, and its feedback one byte
//! of the view's feedback bytes, which lie in front of the records (`SpecializedRegion`): a handler finds
//! its byte from its record alone, `ip - base` bytes before the first record. A site's owner, which
//! subscribers and retirers name it by, is its byte's index in the thread's numbering (`site_owner`).
//! A byte is written
//! only where a step left int32: a quickened handler's miss and the out-of-line handlers that run
//! past it (`note_operands`), and a Number row that completed a double, an int32 overflow or a
//! `% 0` itself (`note_unless_int32`, whose int32 path is one tag test). It only ever gains bits,
//! and a site that stayed int32 holds `OperandKinds::NONE`: all int32, or never run. The interpreter
//! records it in every mode, JIT tiers or not. Readers combine it with what they sampled
//! (`Vm::region_operand_specializations`).
//!
//! Termination (law 2): a byte climbs the rungs `NONE` < exact (one kind) < small (at most four kinds, the shape-set
//! bound) < Dyn (every kind), one rung per gain. A gain past a small set goes straight to Dyn (`observe`), so a site
//! gains at most three times (the lattice height) and retires its readers at most three times.

use super::quickening::OPERAND_FEEDBACK;
use super::*;
use oxc_ast::ast::BinaryOperator;
use quench_rows::Lattice;
use quench_rows::lattice::rise;
use quench_rows::specialization::{Observed, SiteFact, Specialization};
use quench_runtime::code_dependencies::retire_site_feedback;
use quench_runtime::vm::specializations::Specializations;

pub(crate) use crate::compiled::lane_types::OperandClass;
pub use crate::compiled::lane_methods::OperandKindsOps1;
pub(crate) use quench_runtime::vm::engine_types::OperandKinds;

/// Whether an instruction's record has a feedback byte: the arithmetic and comparison
/// instructions whose lane handlers quicken on int32 operands.
pub(crate) fn has_operand_feedback(op: Op) -> bool {
    quench_runtime::staged::meaning::records_operand_feedback(op) || op.compares_and_jumps()
}

/// The lattice's rungs, by the number of kinds a byte holds: `NONE` (never declined), exact (one kind), small (at most
/// `SMALL_KINDS`, the shape-set bound), and Dyn (more, which `observe` collapses to every kind). Indexed by `count_ones`.
const RUNG_BY_KINDS: [usize; u8::BITS as usize + 1] = [0, 1, 2, 2, 2, 3, 3, 3, 3];
/// The most kinds a byte of each rung may gain to: a gain past it collapses to Dyn. A small set admits none, so it is
/// the rung's last step, and a site gains at most `RUNGS - 1` times (law 2).
const ADMITTED_KINDS: [u32; RUNGS] = [SMALL_KINDS, SMALL_KINDS, NO_GAIN, u8::BITS];
/// The rungs of the lattice: `NONE`, exact, small and Dyn.
const RUNGS: usize = 4;
/// The most kinds a small set holds.
const SMALL_KINDS: u32 = 4;
/// The kinds a small set admits beyond itself: none, so its next gain is Dyn.
const NO_GAIN: u32 = 0;

/// The same monotone transition admits declared, arithmetic and element facts.
/// A site whose classification has settled never inspects another operand. A gain moves the byte up one rung
/// (`RUNG_BY_KINDS`), or straight to Dyn past a small set (`ADMITTED_KINDS`), and retires the code that read site
/// `site` (`retire_site_feedback`); a steady site writes nothing. So a site retires at most `RUNGS - 1` times.
#[inline]
fn observe(cell: &std::cell::Cell<OperandKinds>, site: u32, fact: impl FnOnce() -> OperandKinds) -> bool {
    let mut held = cell.get();
    if held.settled() {
        return false;
    }
    let moved = rise(&mut held, fact(), admits).moved();
    if moved {
        cell.set(held);
        retire_site_feedback(site);
    }
    moved
}

/// Whether a byte holding `joined` is admitted from `held`: its rung's small set may gain to `ADMITTED_KINDS` kinds.
fn admits(held: &OperandKinds, joined: &OperandKinds) -> bool {
    joined.0.count_ones() <= ADMITTED_KINDS[RUNG_BY_KINDS[held.0.count_ones() as usize]]
}

/// Whether the running activation collects operand feedback (`LaneContext::collects_feedback`).
///
/// # Safety
/// `cx` is a valid pointer to the active `LaneContext`.
#[inline]
pub(crate) unsafe fn collects_feedback(cx: *mut LaneContext) -> bool {
    // SAFETY: caller guarantees `cx` is a valid active `LaneContext`.
    unsafe { (*cx).collects_feedback }
}

/// Whether both the running activation collects feedback and the active region allocated feedback bytes.
///
/// # Safety
/// `cx` is a valid pointer to the active `LaneContext` whose `base` is a `SpecializedRegion`'s first record.
#[inline]
unsafe fn region_has_feedback(cx: *mut LaneContext) -> bool {
    // SAFETY: caller guarantees `cx` and `(*cx).base` are valid.
    unsafe { collects_feedback(cx) && SpecializedRegion::has_feedback_at((*cx).base) }
}

/// The feedback owner (`SpecializedRegion::site_owner`) of the record at `ip` in the active region.
///
/// # Safety
/// The active region collects feedback for the row at `ip`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn feedback_site(cx: *mut LaneContext, ip: Ip) -> u32 {
    // SAFETY: the current record belongs to the active region.
    let base = unsafe { (*cx).base };
    unsafe { SpecializedRegion::site_owner(base, ip.offset_from_unsigned(base)) }
}

/// # Safety
/// The active region collects feedback for the row at `ip`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn feedback_cell<'a>(cx: *mut LaneContext, ip: Ip) -> &'a std::cell::Cell<OperandKinds> {
    // SAFETY: the current record belongs to the active region.
    unsafe {
        let base = (*cx).base;
        SpecializedRegion::operand_cell(base, ip.offset_from_unsigned(base))
    }
}

/// Notes the kinds of the operands `left` and `right` on the record at `ip`, where its
/// quickened handler declined them: a byte read, and written only where it gains a bit. Whether it gained.
///
/// # Safety
/// `ip` is a record of the running view, an arithmetic or comparison record
/// (`has_operand_feedback`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn note_operands(cx: *mut LaneContext, ip: Ip, left: Value, right: Value) -> bool {
    if !unsafe { region_has_feedback(cx) } {
        return false;
    }
    // SAFETY: as the function's own.
    let cell = unsafe { feedback_cell(cx, ip) };
    let site = unsafe { feedback_site(cx, ip) };
    observe(cell, site, || {
        // SAFETY: the lane owns the VM and the feedback byte is in the region.
        OperandKinds::of_pair(unsafe { vm(cx) }.heap_reads(), left, right)
    })
}

/// Whether opcode `op`'s rows note the operand pair of a step they complete past int32
/// (`note_unless_int32`): the arithmetic records (`Binary`, `NumericAdd`, `NumericMultiply`), whose
/// Number rows complete doubles, int32 overflow and `% 0` themselves, so their misses never see them.
/// The element records' and the field stores' byte holds element kinds instead (`note_element`).
pub(crate) const fn notes_number_operands(op: Op) -> bool {
    quench_runtime::staged::meaning::records_number_operands(op)
}

/// Cold slow path that writes a newly observed element kind byte and notifies dependent code.
///
/// # Safety
/// As `note_element_kinds`.
#[cold]
#[inline(never)]
unsafe fn note_element_kinds_cold(cx: *mut LaneContext, ip: Ip, kinds: OperandKinds) {
    // SAFETY: as `note_element_kinds`.
    let cell = unsafe { feedback_cell(cx, ip) };
    let site = unsafe { feedback_site(cx, ip) };
    observe(cell, site, || kinds);
}

/// Cold slow path classifying non-word values (strings, BigInts, other heap cells) for `note_element`.
///
/// # Safety
/// As `note_element`.
#[cold]
#[inline(never)]
unsafe fn note_element_cold(cx: *mut LaneContext, ip: Ip, element: OperandKinds, value: Value) {
    // SAFETY: the lane owns the VM and the feedback byte is in the region.
    let kinds = OperandKinds::of(unsafe { vm(cx) }.heap_reads(), value).join(element);
    unsafe { note_element_kinds_cold(cx, ip, kinds) };
}

/// Notes the kind of `value`, an element an element record read or stored, with `element` (`DENSE`, or `TYPED` for a
/// typed array's record; `NONE` for the value a field store wrote): written only where the byte lacks those kinds, so
/// a steady site writes nothing.
///
/// # Safety
/// `ip` is a record of the running view that has a feedback byte (`has_operand_feedback`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn note_element(cx: *mut LaneContext, ip: Ip, element: OperandKinds, value: Value) {
    if !unsafe { region_has_feedback(cx) } {
        return;
    }
    if let Some(word_kind) = OperandKinds::of_word(value) {
        let kinds = word_kind.join(element);
        unsafe { note_element_kinds(cx, ip, kinds) };
        return;
    }
    unsafe { note_element_cold(cx, ip, element, value) };
}

/// Join an already classified element at the same site as a dynamic store.
///
/// # Safety
/// As `note_element`. The kinds must describe the completed access.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn note_element_kinds(cx: *mut LaneContext, ip: Ip, kinds: OperandKinds) {
    if !unsafe { region_has_feedback(cx) } {
        return;
    }
    // SAFETY: as the function's own.
    let cell = unsafe { feedback_cell(cx, ip) };
    if cell.get().contains(kinds) {
        return;
    }
    unsafe { note_element_kinds_cold(cx, ip, kinds) };
}

/// What a completed step's note found: an int32 pair (nothing noted), a pair the site's byte already held (the site
/// is steady: its form stops noting, `OPERANDS_NOTED`), or a pair that gained the byte a kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Noted {
    Int32,
    Steady,
    Gained,
}

impl Noted {
    #[inline(always)]
    fn of_gain(gained: bool) -> Self {
        if gained { Self::Gained } else { Self::Steady }
    }
}

/// The operand pair of an arithmetic or comparison record as `note_unless_int32` reads it, before
/// the step writes its register: a register, a constant or a plain local; an int32 for any other
/// operand, which notes nothing of it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn row_operands(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> (Value, Value) {
    let unread = Value::integer(0);
    (
        operand_value_in_lane(cx, r, i.b).unwrap_or(unread),
        operand_value_in_lane(cx, r, i.c).unwrap_or(unread),
    )
}

/// A comparison of two int32s returns a Boolean without widening. An arithmetic
/// overflow of that pair, on the other hand, must widen the site's feedback.
///
/// # Safety
/// As `note_operands`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn note_unless_int32(
    cx: *mut LaneContext,
    ip: Ip,
    (left, right): (Value, Value),
    result: Value,
) -> Noted {
    if !unsafe { region_has_feedback(cx) } {
        return Noted::Steady;
    }
    if Value::int_pair(left, right).is_some()
        && (result.as_int().is_some() || result.as_bool().is_some())
    {
        return Noted::Int32;
    }
    // SAFETY: the caller's contract.
    Noted::of_gain(unsafe { note_widened(cx, ip, (left, right)) })
}

/// A pair the staged row has already established needs feedback, including two
/// int32 operands whose arithmetic overflowed. The pair's tags need no second guard. Whether the byte gained.
///
/// # Safety
/// As `note_operands`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn note_widened(cx: *mut LaneContext, ip: Ip, (left, right): (Value, Value)) -> bool {
    if !unsafe { region_has_feedback(cx) } {
        return false;
    }
    // SAFETY: the caller's contract.
    !unsafe { noted_by_words(cx, ip, left, right) } && unsafe { note_completed(cx, ip, left, right) }
}

/// Whether the record's byte holds every class its operator form can still add: a Number form's
/// steps add only Number kinds, so `Number` is final for it (a pair past Numbers widens the form,
/// which notes on its own); the any form's is final once `settled`. The form requickens to its
/// non-noting twin then (`OPERANDS_NOTED`).
///
/// # Safety
/// As `note_operands`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn form_noted(cx: *mut LaneContext, ip: Ip, any: bool) -> bool {
    if !unsafe { region_has_feedback(cx) } {
        return true;
    }
    // SAFETY: the caller's contract.
    let kinds = unsafe { feedback_cell(cx, ip) }.get();
    if any {
        kinds.settled()
    } else {
        kinds.class() == OperandClass::Number
    }
}

/// Whether the record's byte already holds the kinds of two operands their words decide
/// (`OperandKinds::of_word`), other than two int32s, whose pair `of_pair` widens: the `===` of two
/// objects or a double's relation, repeated, reads one byte rather than noting out of line.
///
/// # Safety
/// As `note_operands`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn noted_by_words(
    cx: *mut LaneContext,
    ip: Ip,
    left: Value,
    right: Value,
) -> bool {
    if !unsafe { region_has_feedback(cx) } {
        return true;
    }
    let (Some(left), Some(right)) = (OperandKinds::of_word(left), OperandKinds::of_word(right))
    else {
        return false;
    };
    let kinds = left.join(right);
    // SAFETY: as the function's own.
    kinds != OperandKinds::INT32 && unsafe { feedback_cell(cx, ip) }.get().contains(kinds)
}

/// The site's first observation of this operand class.
#[cold]
#[inline(never)]
unsafe fn note_completed(cx: *mut LaneContext, ip: Ip, left: Value, right: Value) -> bool {
    // SAFETY: the caller's contract.
    unsafe { note_operands(cx, ip, left, right) }
}

#[quench_macros::ext(OperandFeedbackVm)]
impl Vm {
    fn specialized_region(&self, program: ProgramId, function: u32) -> Option<&SpecializedRegion> {
        self.programs
            .views_in_lane(program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map(|view| &view.records)
    }

    /// The specializations of the instructions of `pcs` in `function`, resolved once for the whole region: what
    /// each instruction's specializers choose their int32, double, string or generic variants from, the kinds its
    /// int32 handler declined (`OperandKinds::of_specialization`). A function with no lane view, an instruction with no feedback
    /// byte, and a site that never declined all name `NONE`, whose readers fall back to what they sampled.
    pub(crate) fn region_operand_specializations(
        &self,
        program: ProgramId,
        function: u32,
        pcs: std::ops::RangeInclusive<usize>,
    ) -> Vec<Specialization> {
        let region = self.specialized_region(program, function);
        let specializations = self.specializations().borrow();
        pcs.map(|pc| operand_specialization(&specializations, function, region, pc))
            .collect()
    }
}

/// The specialization of the site at `pc` to the kinds its feedback byte holds, resting on the feedback
/// (`OPERAND_FEEDBACK`): the fact names what the byte holds, and the byte's own bits are what the edge saw.
fn operand_specialization(
    specializations: &Specializations,
    function: u32,
    region: Option<&SpecializedRegion>,
    pc: usize,
) -> Specialization {
    let kinds = u16::from(region_kinds(region, pc).0);
    let site = quench_runtime::vm::specializations::instr_site(function, pc)
        .expect("a region's pc fits a site");
    specializations
        .observe(
            site,
            OPERAND_FEEDBACK,
            (SiteFact::Operands(kinds), Observed::Operands(kinds)),
        )
        .expect("a region's pc and operand kinds fit a site fact")
        .into_specialization()
}

fn region_kinds(region: Option<&SpecializedRegion>, pc: usize) -> OperandKinds {
    region
        .and_then(|region| region.operands(pc))
        .map_or(OperandKinds::NONE, std::cell::Cell::get)
}

/// The language set of exactly String, as a declared parameter names it.
const STRING_LANGUAGES: u16 =
    quench_runtime::typed_ir::language_bit(quench_runtime::ValueType::String);
/// The language set of exactly Number, as a declared parameter names it.
const NUMBER_LANGUAGES: u16 =
    quench_runtime::typed_ir::language_bit(quench_runtime::ValueType::Number);

/// The declared language set (`Function::declared_parameters`) of the parameter that `register`
/// holds at entry, when it is exactly String or exactly Number.
fn declared_parameter_languages(
    function: &quench_runtime::bytecode::Function,
    register: quench_runtime::bytecode::Register,
) -> Option<u16> {
    let index = match function.parameter_registers {
        Some(base) => {
            let offset = register.index().checked_sub(base.index())?;
            u16::try_from(offset).ok().filter(|index| *index < function.params)?
        }
        None => {
            function
                .local_registers
                .iter()
                .find(|entry| entry.register == register && entry.local < function.params)?
                .local
        }
    };
    let languages = *function.declared_parameters().get(usize::from(index))?;
    (languages == STRING_LANGUAGES || languages == NUMBER_LANGUAGES).then_some(languages)
}

/// The operator (a `BinaryOperator`'s discriminant) of a `Binary`, `NumericAdd` or
/// `JumpBinaryFalse` instruction; `None` for any other.
fn site_operator(instruction: WideInstruction) -> Option<u32> {
    let op = instruction.op();
    match op.immediate_role() {
        quench_runtime::bytecode::ImmediateRole::BinaryOperator => {
            return Some(instruction.binary_operator());
        }
        role => {
            if let Some(operator) = role.fixed_binary_operator() {
                return Some(operator);
            }
        }
    }
    quench_runtime::bytecode::InstructionField::ALL
        .iter()
        .find(|&&field| {
            op.field_layout(field) == quench_runtime::bytecode::FieldLayout::BinaryOperator
        })
        .map(|&field| u32::from(instruction.field_value(field)))
}

/// Whether `operator` is the addition or a relation (`<`, `<=`, `>`, `>=`, `==`, `!=`, `===`, `!==`)
/// whose feedback a declared operand pair seeds.
fn seeds_operands(operator: u32) -> bool {
    [
        BinaryOperator::Addition,
        BinaryOperator::LessThan,
        BinaryOperator::LessEqualThan,
        BinaryOperator::GreaterThan,
        BinaryOperator::GreaterEqualThan,
        BinaryOperator::Equality,
        BinaryOperator::Inequality,
        BinaryOperator::StrictEquality,
        BinaryOperator::StrictInequality,
    ]
    .iter()
    .any(|seeded| *seeded as u32 == operator)
}

/// The kinds a site's operands would note after one observation, when both of its operands are
/// declared parameters of exactly String or exactly Number: String when either is a String (a
/// string operand is what the site notes), else the Number pair an int32 and a double make.
/// `NONE` for any other site.
fn declared_operand_kinds(
    function: &quench_runtime::bytecode::Function,
    instruction: WideInstruction,
) -> OperandKinds {
    let Some(_operator) = site_operator(instruction).filter(|operator| seeds_operands(*operator))
    else {
        return OperandKinds::NONE;
    };
    let languages = |register: Option<quench_runtime::bytecode::Register>| {
        register.and_then(|register| declared_parameter_languages(function, register))
    };
    let (Some(left), Some(right)) = (
        languages(instruction.operand_b().register_index()),
        languages(instruction.operand_c().register_index()),
    ) else {
        return OperandKinds::NONE;
    };
    if left == STRING_LANGUAGES || right == STRING_LANGUAGES {
        OperandKinds::STRING
    } else {
        OperandKinds::INT32.join(OperandKinds::DOUBLE)
    }
}

/// Seeds the feedback of the function's addition and comparison sites whose operands are declared
/// parameters (`declared_operand_kinds`), so each site's first handler choice is the one its
/// declared operands call for. A declaration is only a seed, since TypeScript is unsound: a wrong
/// seed costs one requickening, because the handler's guard checks the operands at run time.
///
/// An operand register counts as its parameter at entry; a parameter reassigned before the site
/// is seeded all the same, which a feedback hint tolerates.
pub(crate) fn seed_declared_feedback(
    function: &quench_runtime::bytecode::Function,
    decoded: &[WideInstruction],
    records: &SpecializedRegion,
) {
    if !records.has_feedback() || function.declared_parameters().is_empty() {
        return;
    }
    for (pc, instruction) in decoded.iter().copied().enumerate().take(records.len()) {
        let kinds = declared_operand_kinds(function, instruction);
        if kinds == OperandKinds::NONE {
            continue;
        }
        // SAFETY: the loop is bounded by the region's feedback column.
        let (cell, site) = unsafe {
            (
                SpecializedRegion::operand_cell(records.base(), pc),
                SpecializedRegion::site_owner(records.base(), pc),
            )
        };
        observe(cell, site, || kinds);
    }
}

#[cfg(all(test, not(quench_profiled)))]
#[path = "operand_feedback/tests.rs"]
mod tests;
