//! Per-site operand-kind feedback of the lane's arithmetic and comparison records: which kinds of
//! operand a site met on the paths its quickened int32 handler declined, kept as the lattice the
//! specializers choose their variants from (`OperandClass`).
//!
//! A site is the record of a `Binary` or `JumpBinaryFalse` instruction, and its feedback one byte
//! of the view's feedback bytes, which lie in front of the records (`Records`): a handler finds
//! its byte from its record alone, `ip - base` bytes before the first record. A byte is written
//! only where a step left int32: a quickened handler's miss and the out-of-line handlers that run
//! past it (`note_operands`), and a Number row that completed a double, an int32 overflow or a
//! `% 0` itself (`note_unless_int32`, whose int32 path is one tag test). It only ever gains bits,
//! and a site that stayed int32 holds `OperandKinds::NONE`: all int32, or never run. Readers
//! combine it with what they sampled (`Vm::site_operand_kinds`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use oxc_ast::ast::BinaryOperator;

/// The size of one record, which the feedback bytes in front of the records are counted in.
const RECORD_BYTES: usize = std::mem::size_of::<LaneInstruction>();

#[path = "operand_feedback/kinds.rs"]
mod kinds;
pub(crate) use kinds::OperandClass;
pub use kinds::OperandKindsOps1;
pub(crate) use quench_runtime::vm::engine_types::OperandKinds;

/// Whether the running lane records operand feedback: only the native tiers read it
/// (`Vm::site_operand_kinds`), so a run in which no tier runs (`--no-jit`) records none and its rows
/// read no operands for it.
#[inline(always)]
pub(crate) fn recorded(cx: *mut LaneContext) -> bool {
    // SAFETY: the running lane's context.
    unsafe { (*cx).tiers_run }
}

/// Whether an instruction's record has a feedback byte: the arithmetic and comparison
/// instructions whose lane handlers quicken on int32 operands.
pub(crate) fn has_operand_feedback(op: Op) -> bool {
    quench_runtime::staged::meaning::records_operand_feedback(op) || op.compares_and_jumps()
}

/// The feedback byte of the record at `ip` of the view whose first record is `base`.
///
/// # Safety
/// `ip` is a record of the view starting at `base`, which holds feedback bytes (`Records::new`).
#[inline(always)]
unsafe fn feedback_cell<'a>(base: Ip, ip: Ip) -> &'a std::cell::Cell<u8> {
    // SAFETY: the record's byte is `pc + 1` bytes before the first record, inside the
    // allocation of the view's records (`Records`), which the view owns.
    unsafe {
        &*base
            .cast::<std::cell::Cell<u8>>()
            .sub(ip.offset_from(base) as usize + 1)
    }
}

/// Notes the kinds of the operands `left` and `right` on the record at `ip`, where its
/// quickened handler declined them: a byte read, and written only where it gains a bit.
///
/// # Safety
/// `ip` is a record of the running view, an arithmetic or comparison record
/// (`has_operand_feedback`).
#[inline(always)]
pub(crate) unsafe fn note_operands(cx: *mut LaneContext, ip: Ip, left: Value, right: Value) {
    // SAFETY: as the function's own.
    let (heap, cell) = unsafe { (vm(cx).heap_reads(), feedback_cell((*cx).base, ip)) };
    let seen = OperandKinds(cell.get());
    if seen.settled() {
        return;
    }
    let kinds = seen.union(OperandKinds::of_pair(heap, left, right));
    if kinds != seen {
        cell.set(kinds.0);
    }
}

/// Whether opcode `op`'s rows note the operand pair of a step they complete past int32
/// (`note_unless_int32`): the arithmetic records (`Binary`, `NumericAdd`, `NumericMultiply`), whose
/// Number rows complete doubles, int32 overflow and `% 0` themselves, so their misses never see them.
/// The element records' byte holds element kinds instead (`note_element`).
pub(crate) const fn notes_number_operands(op: Op) -> bool {
    quench_runtime::staged::meaning::records_number_operands(op)
}

/// The operand pair of an arithmetic or comparison record as `note_unless_int32` reads it, before
/// the step writes its register: a register, a constant or a plain local; an int32 for any other
/// operand, which notes nothing of it.
#[inline(always)]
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

/// Whether `left`, `right` and `result` are all int32 words: the value's own pair tag test (`Value::int_pair`).
#[inline(always)]
pub(crate) fn int32_words(left: Value, right: Value, result: Value) -> bool {
    Value::int_pair(left, right).is_some() && Value::int_pair(result, result).is_some()
}

/// Notes the operands of a step a quickened row completed at the record `ip`, unless the step stayed
/// int32 (`int32_words`): the int32 path pays the one tag test, and the rest notes out of line.
/// A row whose result is no number (a comparison) passes an operand as `result`.
///
/// # Safety
/// As `note_operands`.
#[inline(always)]
pub(crate) unsafe fn note_unless_int32(
    cx: *mut LaneContext,
    ip: Ip,
    (left, right): (Value, Value),
    result: Value,
) {
    // SAFETY: the caller's contract.
    if !int32_words(left, right, result) && !unsafe { noted_by_words(cx, ip, left, right) } {
        // SAFETY: the caller's contract.
        unsafe { note_completed(cx, ip, left, right, result) }
    }
}

/// Whether the record's byte already holds the kinds of two operands their words decide
/// (`OperandKinds::of_word`), other than two int32s, whose pair `of_pair` widens: the `===` of two
/// objects or a double's relation, repeated, reads one byte rather than noting out of line.
///
/// # Safety
/// As `note_operands`.
#[inline(always)]
pub(crate) unsafe fn noted_by_words(
    cx: *mut LaneContext,
    ip: Ip,
    left: Value,
    right: Value,
) -> bool {
    let (Some(left), Some(right)) = (OperandKinds::of_word(left), OperandKinds::of_word(right))
    else {
        return false;
    };
    let kinds = left.union(right);
    // SAFETY: as the function's own.
    kinds != OperandKinds::INT32
        && OperandKinds(unsafe { feedback_cell((*cx).base, ip) }.get()).contains(kinds)
}

/// `note_unless_int32`'s note: a relation's Boolean of two int32s stayed int32 and notes nothing.
#[cold]
#[inline(never)]
unsafe fn note_completed(cx: *mut LaneContext, ip: Ip, left: Value, right: Value, result: Value) {
    if result.as_bool().is_some() && Value::int_pair(left, right).is_some() {
        return;
    }
    // SAFETY: the caller's contract.
    unsafe { note_operands(cx, ip, left, right) }
}

pub(crate) use quench_runtime::vm::engine_types::Records;

#[quench_macros::ext(RecordsOps1)]
impl Records {
    /// A record that holds nothing, whose bytes the feedback bytes are.
    pub(crate) fn blank() -> LaneInstruction {
        LaneInstruction {
            handler: std::ptr::null(),
            operand: LaneOperand { jump: 0 },
            a: 0,
            b: 0,
            c: 0,
            call_link: std::cell::Cell::new(0),
            mode: 0,
        }
    }

    /// `records`, with feedback bytes (all `NONE`) in front of them where `feedback`.
    pub(crate) fn new(records: Box<[LaneInstruction]>, feedback: bool) -> Self {
        let front = if feedback {
            records.len().div_ceil(RECORD_BYTES)
        } else {
            0
        };
        // The records move into their own allocation, grown by the feedback records in front
        // (`reserve_exact`, so no slack), instead of being copied into a second one: a derivation
        // holds one copy of its records at its peak, not two.
        let mut vector = Vec::from(records);
        vector.reserve_exact(front);
        vector.splice(0..0, std::iter::repeat_with(Self::blank).take(front));
        let cells: Box<[std::cell::UnsafeCell<LaneInstruction>]> = vector
            .into_iter()
            .map(std::cell::UnsafeCell::new)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        // SAFETY: `front` records lie before the end of `cells`; the pointer keeps the whole
        // allocation's provenance, which the feedback bytes before it need, and the boxed
        // records never move.
        let first =
            unsafe { std::cell::UnsafeCell::raw_get(cells.as_ptr().add(front)).cast_const() };
        Self {
            cells,
            front,
            first,
        }
    }

    fn has_feedback(&self) -> bool {
        self.front != 0
    }
}

#[quench_macros::ext(LaneViewOpsX2)]
impl LaneView {
    /// The kinds the record at `pc` met where its int32 handler declined; `NONE` where the
    /// instruction has no feedback byte.
    pub(crate) fn operand_kinds(&self, pc: usize) -> OperandKinds {
        if !self.records.has_feedback() || pc >= self.records.len() {
            return OperandKinds::NONE;
        }
        let base = self.records.base();
        // SAFETY: `pc` names a record of this view, which holds feedback bytes.
        OperandKinds(unsafe { feedback_cell(base, base.add(pc)) }.get())
    }

    /// Adds `kind` to the feedback byte of the element record at `pc` (`note_element_kind`), unless it holds it.
    pub(crate) fn note_element(&self, pc: usize, kind: OperandKinds) {
        if self.records.has_feedback() && pc < self.records.len() {
            let base = self.records.base();
            // SAFETY: `pc` names a record of this view, which holds feedback bytes.
            let cell = unsafe { feedback_cell(base, base.add(pc)) };
            cell.set(cell.get() | (kind.0 & !cell.get()));
        }
    }
}

#[quench_macros::ext(OperandFeedbackVm)]
impl Vm {
    /// Notes that the element access at `pc` of frame `f` met `kind`, in the frame function's lane view.
    pub(crate) fn note_element_kind(&self, f: usize, pc: usize, kind: OperandKinds) {
        let function = self.frames[f].function as usize;
        let view = self
            .programs
            .made_lane_views(self.active.program)
            .and_then(|views| views.get(function));
        if let Some(view) = view.and_then(quench_runtime::vm::program_store::derived_lane_view) {
            view.note_element(pc, kind);
        }
    }

    /// The kinds the instruction at `pc` of `function` met where its int32 handler declined,
    /// for the specializers that choose int32, double, string or generic variants: `NONE` for
    /// a function with no lane view (the kinds are recorded by it only), an instruction with
    /// no feedback byte, and a site that never declined, whose readers fall back to what they
    /// sampled.
    pub(crate) fn site_operand_kinds(
        &self,
        program: ProgramId,
        function: u32,
        pc: usize,
    ) -> OperandKinds {
        self.programs
            .views_in_lane(program)
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .map_or(OperandKinds::NONE, |view| view.operand_kinds(pc))
    }

    /// `site_operand_kinds` of each instruction in `pcs` of `function`, in order.
    pub(crate) fn region_operand_kinds(
        &self,
        program: ProgramId,
        function: u32,
        pcs: std::ops::RangeInclusive<usize>,
    ) -> Vec<OperandKinds> {
        pcs.map(|pc| self.site_operand_kinds(program, function, pc))
            .collect()
    }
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
    register: u16,
) -> Option<u16> {
    let index = match function.parameter_registers {
        Some(base) => register
            .checked_sub(base)
            .filter(|index| *index < function.params)?,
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
        quench_runtime::bytecode::ImmediateRole::AdditionOperator => {
            return Some(BinaryOperator::Addition as u32);
        }
        quench_runtime::bytecode::ImmediateRole::BinaryOperator => {
            return Some(instruction.binary_operator());
        }
        _ => {}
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
    let languages = |register: Option<u16>| {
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
        OperandKinds::INT32.union(OperandKinds::DOUBLE)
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
    records: &Records,
) {
    if !records.has_feedback() {
        return;
    }
    let base = records.base();
    for (pc, instruction) in function.instructions().enumerate().take(records.len()) {
        let kinds = declared_operand_kinds(function, instruction);
        if kinds == OperandKinds::NONE {
            continue;
        }
        // SAFETY: `pc` names a record of `records`, which holds feedback bytes (`Records::new`).
        let cell = unsafe { feedback_cell(base, base.add(pc)) };
        cell.set(OperandKinds(cell.get()).union(kinds).0);
    }
}

#[cfg(all(test, not(quench_profiled)))]
#[path = "operand_feedback/tests.rs"]
mod tests;
