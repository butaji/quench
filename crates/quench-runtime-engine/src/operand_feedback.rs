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

pub(crate) use quench_runtime::vm::engine_types::OperandKinds;

/// The kinds of a site's operands ordered by how much a specialization must allow: a site never
/// declined (`Unseen`), only int32s, Numbers whose int32 step failed, anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum OperandClass {
    Unseen,
    Int32,
    Number,
    Any,
}

#[quench_macros::ext(OperandKindsOps1)]
impl OperandKinds {
    /// A site that never declined its int32 handler.
    pub(crate) const NONE: Self = Self(0);
    /// An int32 operand met in an execution that declined.
    pub(crate) const INT32: Self = Self(1 << 0);
    /// A Number that is no int32.
    pub(crate) const DOUBLE: Self = Self(1 << 1);
    /// A string operand.
    pub(crate) const STRING: Self = Self(1 << 2);
    /// A BigInt operand.
    pub(crate) const BIGINT: Self = Self(1 << 3);
    /// Any other operand: undefined, null, a boolean, an object, a symbol.
    pub(crate) const OTHER: Self = Self(1 << 4);
    /// Two int32 operands whose int32 step declined: the result left the int32 range.
    pub(crate) const WIDENED: Self = Self(1 << 5);
    const ELEMENTS: Self = Self(Self::DENSE.0 | Self::TYPED.0);
    /// The kinds past Numbers.
    const BEYOND_NUMBER: Self = Self(Self::STRING.0 | Self::BIGINT.0 | Self::OTHER.0);
    /// The kinds that make a Number site's int32 step fail.
    const WIDER_NUMBER: Self = Self(Self::DOUBLE.0 | Self::WIDENED.0);

    #[inline]
    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline(always)]
    pub(crate) const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[inline(always)]
    const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Where the site lies in the lattice `Unseen < Int32 < Number < Any`.
    pub(crate) const fn class(self) -> OperandClass {
        if self.intersects(Self::BEYOND_NUMBER) {
            OperandClass::Any
        } else if self.intersects(Self::WIDER_NUMBER) {
            OperandClass::Number
        } else if self.contains(Self::INT32) {
            OperandClass::Int32
        } else {
            OperandClass::Unseen
        }
    }

    pub(crate) const fn has_string(self) -> bool {
        self.contains(Self::STRING)
    }

    /// Whether an element site met a dense or typed element.
    pub(crate) const fn element_admitted(self) -> bool {
        self.intersects(Self::ELEMENTS)
    }

    /// The kind of one operand: int32 and double by their tags, a string or record by its handle's
    /// family, the rest out of line.
    #[inline(always)]
    fn of(heap: quench_runtime::vm::tier_queries::HeapReads<'_>, value: Value) -> Self {
        Self::of_tag(value).unwrap_or_else(|| Self::of_cell(heap, value))
    }

    /// The kind of one operand where its tag or handle family decides it (`of` without its cell
    /// lookup); `None` for a value whose cell decides it.
    #[inline(always)]
    fn of_tag(value: Value) -> Option<Self> {
        if value.as_int().is_some() {
            Some(Self::INT32)
        } else if value.is_double() {
            Some(Self::DOUBLE)
        } else if value.is_record() {
            Some(Self::OTHER)
        } else if value.direct_string_index().is_some() {
            Some(Self::STRING)
        } else {
            None
        }
    }

    /// The kind of a value whose family does not decide it: a legacy cell, a BigInt or other.
    #[cold]
    #[inline(never)]
    fn of_cell(heap: quench_runtime::vm::tier_queries::HeapReads<'_>, value: Value) -> Self {
        if matches!(
            heap.get(value),
            Some(quench_runtime::tier_surface::Cell::BigInt(_))
        ) {
            Self::BIGINT
        } else {
            Self::OTHER
        }
    }

    /// The kinds of an execution's two operands; two int32s that reach here widened.
    #[inline(always)]
    fn of_pair(
        heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
        left: Value,
        right: Value,
    ) -> Self {
        Self::joined(Self::of(heap, left), Self::of(heap, right))
    }

    /// The kinds an execution's operand pair notes: two int32s that reach a note widened.
    #[inline(always)]
    const fn joined(left: Self, right: Self) -> Self {
        let kinds = left.union(right);
        if kinds.0 == Self::INT32.0 {
            kinds.union(Self::WIDENED)
        } else {
            kinds
        }
    }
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
pub(crate) fn row_operands(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> (Value, Value) {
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
    if int32_words(left, right, result) {
        return;
    }
    // A pair whose kinds the byte holds already notes nothing, and calls nothing: the `===` of two
    // objects runs this on every execution.
    if let (Some(left_kind), Some(right_kind)) = (OperandKinds::of_tag(left), OperandKinds::of_tag(right))
        // SAFETY: the caller's contract.
        && OperandKinds(unsafe { feedback_cell((*cx).base, ip) }.get()).contains(OperandKinds::joined(left_kind, right_kind))
    {
        return;
    }
    // SAFETY: the caller's contract.
    unsafe { note_completed(cx, ip, left, right, result) }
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
            .made_lane_views(self.active_program)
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
