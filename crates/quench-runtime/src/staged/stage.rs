//! The binding-time domain every staged row is written over. Its own file, so the b-jit
//! stencil build (`quench-bjit/build.rs`) compiles the same trait the interpreter and the
//! specializers use.

use quench_edge::ShapeId;

#[path = "stage/parts.rs"]
mod parts;
pub use parts::*;
use parts::words;

use super::machine::Machine;
use super::region::Access;
use super::wasm::Width;
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

/// A binding-time domain: the 64-bit words an operation computes on, its conditions, and where
/// a failed guard goes. A 32-bit load zero-extends. Sealed: see `crate::projection`.
pub trait Stage: Machine + crate::projection::Sealed {
    /// The layout proof a field operation carries (a projection for Emit, `()` for Concrete).
    type Proof;
    type Cond: Copy;
    /// Where a failed guard leaves: nowhere for the interpreter, which knows the value; a
    /// native exit for a specializer.
    type Miss: Copy;
    /// A value that comes from the bytecode operand or the IC site record (a slot, a shape id,
    /// a field offset, a jump delta): known to Concrete and Emit, a patchable hole to a stencil.
    /// A fixed constant (a tag mask, a header offset) stays a plain Rust value.
    type Imm: Copy + From<u64> + From<u32>;
    /// A per-site operand `v` as this stage's `Imm`: every operand of the bytecode or of an IC
    /// site reaches the stage through here.
    fn site(&mut self, v: u64) -> Self::Imm;
    /// A shape id operand as this stage's `Imm`: a site operand (`site`), but in an ahead image's
    /// lowering a shape id tagged `ic::SYMBOLIC_SHAPE` names the image's shape recipe of that
    /// number, which the Cranelift stage emits as the symbol its loader resolves.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shape_site(&mut self, shape: ShapeId) -> Self::Imm {
        self.site(u64::from(shape.raw()))
    }
    /// A word of an ahead image's link (`ImageWord`) for holder guard key `key`, as this stage's
    /// `Imm`: the symbol the image's loader resolves. Only an ahead image's lowering, the
    /// Cranelift stage, is handed an op that names one (`ic::IcOp::HolderConstant`).
    fn image_word(&mut self, word: ImageWord, key: u32) -> Self::Imm {
        unreachable!("only an ahead image's lowering reads {word:?} of holder {key}")
    }
    fn constant(&mut self, bits: u64) -> Self::Word;
    /// The loads and stores say which alias region they touch and whether it can change while
    /// code runs (`Access`): a specializer tags the access so Cranelift may reorder and hoist
    /// it, and Concrete and the stencil stage ignore it.
    fn load_cell(&mut self, cell: LoadCell, at: Access, base: Self::Word, offset: i32)
        -> Self::Word;
    #[inline]
    fn load_u32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::U32, at, base, offset)
    }
    #[inline]
    fn load_u64(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::U64, at, base, offset)
    }
    /// The shared attention byte. Residual stages emit a mutable byte
    /// load. Concrete observes the owner's atomic publication directly.
    #[inline]
    fn load_attention(&mut self, address: Self::Word) -> Self::Word {
        self.load_u8(super::region::Region::Dispatch.mutable(), address, 0)
    }
    /// An 8-bit load, zero-extended (a narrow string's unit).
    #[inline]
    fn load_u8(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::U8, at, base, offset)
    }
    /// A 16-bit load, zero-extended (a wide string's unit).
    #[inline]
    fn load_u16(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::U16, at, base, offset)
    }
    /// A 64-bit load at the per-site offset `offset` (`site`).
    fn load_site(&mut self, at: Access, base: Self::Word, offset: Self::Imm) -> Self::Word;
    /// A load from a table that never changes while the process runs.
    fn load_table(&mut self, at: Access, address: Self::Word) -> Self::Word;
    /// Wrapping addition of two words: `Machine::operate` at `I64`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn add(&mut self, a: Self::Word, b: Self::Word) -> Self::Word {
        self.operate(IntegerBinary::Add, Width::I64, a, b)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn or(&mut self, a: Self::Word, b: Self::Word) -> Self::Word {
        self.operate(IntegerBinary::Or, Width::I64, a, b)
    }
    /// Bitwise and of two words.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn and(&mut self, a: Self::Word, b: Self::Word) -> Self::Word {
        self.operate(IntegerBinary::And, Width::I64, a, b)
    }
    /// Logical shift right of `a` by `b`, where `b` is below 64.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shr(&mut self, a: Self::Word, b: Self::Word) -> Self::Word {
        self.operate(IntegerBinary::ShiftRightUnsigned, Width::I64, a, b)
    }
    /// An immediate operand as a word: the one rule the `*_imm` operations derive from, each the
    /// word operation on it (a stage overrides one only where its immediate form differs, as an
    /// Emit comparison at the operand's own width).
    fn imm_word(&mut self, imm: Self::Imm) -> Self::Word;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn add_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let b = self.imm_word(imm.into());
        self.add(a, b)
    }
    /// `a` times the immediate, wrapping: `Machine::operate` at `I64` on the immediate's word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn mul_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let b = self.imm_word(imm.into());
        self.operate(IntegerBinary::Multiply, Width::I64, a, b)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn and_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let b = self.imm_word(imm.into());
        self.and(a, b)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn or_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let b = self.imm_word(imm.into());
        self.or(a, b)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shr_imm(&mut self, a: Self::Word, shift: impl Into<Self::Imm>) -> Self::Word {
        let b = self.imm_word(shift.into());
        self.shr(a, b)
    }
    /// The low 32 bits shifted right arithmetically, zero-extended to the word.
    fn sar32_imm(&mut self, a: Self::Word, shift: u32) -> Self::Word;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn eq_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let b = self.imm_word(imm.into());
        self.eq(a, b)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ne_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let equal = self.eq_imm(a, imm);
        self.not(equal)
    }
    /// Whether `a` exceeds `imm`, both unsigned.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ugt_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let b = self.imm_word(imm.into());
        self.ult(b, a)
    }
    /// Whether `a` is below `b`, both unsigned and of one width.
    fn ult(&mut self, a: Self::Word, b: Self::Word) -> Self::Cond;
    /// Whether the words `a` and `b` are equal, bit for bit.
    fn eq(&mut self, a: Self::Word, b: Self::Word) -> Self::Cond;
    /// A 32-bit word zero-extended to the full word (the full word unchanged).
    fn uextend32(&mut self, a: Self::Word) -> Self::Word;
    /// Wrapping subtraction of two words: `Machine::operate` at `I64`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn sub(&mut self, a: Self::Word, b: Self::Word) -> Self::Word {
        self.operate(IntegerBinary::Subtract, Width::I64, a, b)
    }
    /// `then` where `cond` holds, else `otherwise`, both already computed.
    fn select(&mut self, cond: Self::Cond, then: Self::Word, otherwise: Self::Word) -> Self::Word;
    fn store_cell(
        &mut self,
        cell: StoreCell,
        at: Access,
        base: Self::Word,
        offset: i32,
        value: Self::Word,
    );
    /// Stores the low 32 bits of `value`.
    #[inline]
    fn store_u32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::U32, at, base, offset, value)
    }
    #[inline]
    fn store_u64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::U64, at, base, offset, value)
    }
    /// A byte (`load_i8`) or a 16-bit element (`load_i16`, `load_u16`'s address need not be
    /// aligned) as an int32 word, sign-extended; `load_i32` is `load_u32`'s bits as an int32.
    #[inline]
    fn load_i8(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::I8, at, base, offset)
    }
    #[inline]
    fn load_i16(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::I16, at, base, offset)
    }
    #[inline]
    fn load_i32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::I32, at, base, offset)
    }
    /// A binary32 element: an `f32` word, which only `f32_to_f64` and `store_f32` take.
    #[inline]
    fn load_f32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::F32, at, base, offset)
    }
    /// A binary64 element: an `f64` word (the IEEE bits in an interpreter's word).
    #[inline]
    fn load_f64(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        self.load_cell(LoadCell::F64, at, base, offset)
    }
    /// The binary64 word whose IEEE bits are the 64-bit word `bits` (a double's value word): one
    /// `load_u64` serves both a test of an element's bits and its number.
    fn f64_from_bits(&mut self, bits: Self::Word) -> Self::Word;
    /// The `Value` bits of an `f64` word, as `Value::number` makes them: an integral double in
    /// int32 range is an int32, NaN is the canonical NaN, any other double its own bits.
    /// The binary64 is a proof (`staged::Float64`), so only a proved Number is boxed.
    fn box_number(&mut self, number: super::Float64<Self::Word>) -> Self::Word;
    /// The `Value` bits of an `f64` word preserving its float subtype (`Value::from_float_bits64`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn box_float(&mut self, number: super::Float64<Self::Word>) -> Self::Word
    where
        Self: Sized,
    {
        let bits = self.convert(ScalarConversionOperator::ReinterpretF64I64, number.word());
        let double = super::value::is_kind(self, bits, super::value::Kind::Double);
        let nan = self.constant(crate::value::ValueLayout::CANONICAL_NAN);
        self.select(double, bits, nan)
    }
    /// Stores the low 8 (`store_u8`) or 16 (`store_u16`) bits of `value`.
    #[inline]
    fn store_u8(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::U8, at, base, offset, value)
    }
    #[inline]
    fn store_u16(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::U16, at, base, offset, value)
    }
    #[inline]
    fn store_f32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::F32, at, base, offset, value)
    }
    #[inline]
    fn store_f64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_cell(StoreCell::F64, at, base, offset, value)
    }
    /// The `f64` word of an `f32` word, exactly: `Machine::convert` of `PromoteF32`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn f32_to_f64(&mut self, a: Self::Word) -> Self::Word {
        self.convert(ScalarConversionOperator::PromoteF32, a)
    }
    /// The `f32` word nearest an `f64` word, ties to even: `Machine::convert` of `DemoteF64`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn f64_to_f32(&mut self, a: Self::Word) -> Self::Word {
        self.convert(ScalarConversionOperator::DemoteF64, a)
    }
    /// ToUint8Clamp of an `f64` word, as an int32 word: NaN is zero, the rest clamps to 0..=255
    /// and rounds half to even.
    fn clamp_u8(&mut self, a: Self::Word) -> Self::Word;
    /// `store_u32` of a word no other thread observes (a loop's verified-integer slot write): a
    /// specializer may defer it to an exit. The interpreter has nothing to defer.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_private_u32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_u32(at, base, offset, value);
    }
    /// `store_u64` of a word no other thread observes (`store_private_u32`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_private_u64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        self.store_u64(at, base, offset, value);
    }
    /// Whether a store of `value` into object record `record_id` may proceed unobserved and
    /// without a barrier log: no slot representation observes the write, and the record is not
    /// one the barrier logs for this value. The one place the store barrier's layout is read;
    /// a stage without that layout answers no, and the store leaves at its miss.
    fn store_gate(
        &mut self,
        space: StagedRecordSpace,
        record_id: Self::Word,
        value: Self::Word,
    ) -> Self::Cond;
    /// `store_gate` of a store whose value the slot's type already holds (a store arm's proof,
    /// `property_write::arm_store`): it widens no slot representation, so slot observation has
    /// nothing to see and only the barrier's log is asked. A stage that cannot tell the two
    /// apart answers `store_gate`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn held_store_gate(
        &mut self,
        space: StagedRecordSpace,
        record_id: Self::Word,
        value: Self::Word,
    ) -> Self::Cond {
        self.store_gate(space, record_id, value)
    }
    /// Whether a store of a value the frame proved immediate needs no barrier log: such a store
    /// skips `store_gate`. The interpreter answers `true`, as no heap keeps counts; native code
    /// still reads the counts bit of the gate word (`STORE_WATCH_COUNTS`).
    fn immediate_store_open(&mut self) -> Self::Cond;
    fn not(&mut self, cond: Self::Cond) -> Self::Cond;
    /// Whether either condition holds.
    fn any(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond;
    /// `then` where `cond` holds, else `otherwise`.
    fn pick(&mut self, cond: Self::Cond, then: Self::Cond, otherwise: Self::Cond) -> Self::Cond;
    /// Whether both `a` and `b` hold.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn all(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond {
        let (neither_a, neither_b) = (self.not(a), self.not(b));
        let either = self.any(neither_a, neither_b);
        self.not(either)
    }
    /// ToBoolean of the Number whose IEEE double bits are `bits` (`number_truthiness` at f64).
    fn number_truthy(&mut self, bits: Self::Word) -> Self::Cond;
    /// Whether the shape word `shape` is one of `shapes`, sorted.
    fn shape_in(&mut self, shape: Self::Word, shapes: &[ShapeId]) -> Self::Cond;
    /// `shape_in` of a site's shapes, each a per-site operand: a stage with holes takes one hole
    /// per entry, in entry order whatever the shapes are; Concrete and Emit take `shape_in`.
    fn shape_in_site(&mut self, shape: Self::Word, shapes: &[ShapeId]) -> Self::Cond;
    /// The effect a row declares: a callee of `kind` runs here.
    fn call(&mut self, kind: CallKind);
    /// The effect a row declares: storage of `kind` is allocated here, and a collection may come due.
    fn allocate(&mut self, kind: AllocKind);
    /// The effect a row declares: the row reads or writes the heap at this point.
    fn heap_read(&mut self);
    fn heap_write(&mut self);
    /// The word `then` computes where `cond` holds, else `otherwise`'s.
    fn choose(
        &mut self,
        cond: Self::Cond,
        then: impl FnOnce(&mut Self) -> Self::Word,
        otherwise: impl FnOnce(&mut Self) -> Self::Word,
    ) -> Self::Word;
    /// Runs `then` where `cond` holds, else `cold` (the rare path), for their effects alone: no word joins them.
    /// A specializer lays `cold` out of line; the interpreter takes one as a plain `if`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn effect_if(
        &mut self,
        cond: Self::Cond,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        words::effect_if_by_rows(self, cond, then, cold);
    }
    /// `effect_if` on two conditions where the second is computed only past the first: `then` runs where `first`
    /// holds and then `second` does, else `cold`, which a specializer lays out once, out of line.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn effect_if_both(
        &mut self,
        first: Self::Cond,
        second: impl FnOnce(&mut Self) -> Self::Cond,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        // Where the stage knows `first`, `second` is computed only past it.
        let both = match self.known(first) {
            Some(false) => first,
            Some(true) => second(self),
            None => {
                let second = second(self);
                self.all(first, second)
            }
        };
        self.effect_if(both, then, cold);
    }
    /// A do-while over `N` loop-carried words, from `init`: `body` runs on the state and returns whether the loop
    /// goes on and the next state; the loop returns the state it last computed. The body is emitted once: a
    /// specializer's loop is a block whose parameters are the state, the interpreter's a Rust loop.
    fn loop_words<const N: usize>(
        &mut self,
        init: [Self::Word; N],
        body: impl FnMut(&mut Self, [Self::Word; N]) -> (Self::Cond, [Self::Word; N]),
    ) -> [Self::Word; N];
    /// `choose` whose arms may leave: each runs only on its own path, and a `None` from the taken
    /// arm (a guard inside it that failed) leaves the whole. The interpreter takes one arm as a
    /// plain `if`; a specializer's guard inside an arm is a branch to its miss block, so the arm's
    /// own cold path costs nothing on the other.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn choose_leaving(
        &mut self,
        cond: Self::Cond,
        then: impl FnOnce(&mut Self) -> Option<Self::Word>,
        otherwise: impl FnOnce(&mut Self) -> Option<Self::Word>,
    ) -> Option<Self::Word> {
        words::choose_leaving_by_rows(self, cond, then, otherwise)
    }
    /// Continues where `cond` holds; `None` where it does not, so nothing runs past it.
    fn guard(&mut self, cond: Self::Cond, miss: Self::Miss) -> Option<()>;
    /// `guard` on a status the code already holds (a callee's end), which dispatches and
    /// speculates nothing: a forced-deopt switch has nothing to force here.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn guard_status(&mut self, cond: Self::Cond, miss: Self::Miss) -> Option<()> {
        self.guard(cond, miss)
    }
    /// `cond`'s value where this stage knows it: the interpreter always does, a specializer
    /// never does for a value read from the heap.
    fn known(&self, cond: Self::Cond) -> Option<bool>;
    /// A call's window of `registers` words at `top`: the `prefix` constants (a bound function's
    /// arguments), then the `passed` arguments, the rest `undefined` (a word the caller made). A
    /// stage with a tuned fill runs it instead (`Concrete`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fill_window(
        &mut self,
        top: Self::Word,
        undefined: Self::Word,
        prefix: &[u64],
        passed: Passed<'_, Self::Word>,
        registers: u16,
    ) {
        fill_by_rows(self, top, undefined, prefix, passed, registers);
    }

    /// The first place `needle` occurs in `text` at or after `from` (`Forward`), or the last at or
    /// before `from` (`Backward`, clamped to the last start that fits), and whether one does: a span
    /// primitive (`spans`). A stage with a tuned search runs it instead of the rows (`Concrete`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn search_span(
        &mut self,
        direction: super::spans::Direction,
        text: super::spans::UnitSpan<Self::Word>,
        needle: super::spans::UnitSpan<Self::Word>,
        from: Self::Word,
    ) -> (Self::Cond, Self::Word)
    where
        Self: Sized,
    {
        match direction {
            super::spans::Direction::Forward => super::spans::find_by_rows(self, text, needle, from),
            super::spans::Direction::Backward => super::spans::rfind_by_rows(self, text, needle, from),
        }
    }

    /// Whether `needle`'s units are `text`'s from `start`, which the caller proves leaves room for
    /// them: a span primitive (`spans`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn span_equal_at(
        &mut self,
        text: super::spans::UnitSpan<Self::Word>,
        needle: super::spans::UnitSpan<Self::Word>,
        start: Self::Word,
    ) -> Self::Cond
    where
        Self: Sized,
    {
        super::spans::equal_at_by_rows(self, text, needle, start)
    }

    /// The `length` units at `source` written to `target`, of one width (two bytes a unit where
    /// `wide`), the runs apart: a span primitive (`spans`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn copy_span(&mut self, wide: bool, target: Self::Word, source: Self::Word, length: Self::Word)
    where
        Self: Sized,
    {
        super::spans::copy_by_rows(self, wide, target, source, length);
    }

    /// `unit` written to each of the `length` units at `target`: a span primitive (`spans`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fill_span(&mut self, wide: bool, target: Self::Word, unit: Self::Word, length: Self::Word)
    where
        Self: Sized,
    {
        super::spans::fill_by_rows(self, wide, target, unit, length);
    }

    /// The ASCII case map (upper or lower) of the `length` bytes at `source` written to `target`:
    /// a span primitive (`spans`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn case_span(&mut self, target: Self::Word, source: Self::Word, length: Self::Word, upper: bool)
    where
        Self: Sized,
    {
        super::spans::case_by_rows(self, target, source, length, upper);
    }

    /// The index of the first of the `length` bytes at `source` that the ASCII case map (upper or
    /// lower) changes, or `length` where it changes none: a span primitive (`spans`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn case_first_change_span(
        &mut self,
        source: Self::Word,
        length: Self::Word,
        upper: bool,
    ) -> Self::Word
    where
        Self: Sized,
    {
        super::spans::case_first_change_by_rows(self, source, length, upper)
    }

}

/// The tagless-final algebra of the staged rows, under the name the analyses use: one `Sem` per
/// interpretation. A row written over `Sem` runs as the interpreter (`Concrete`), a stencil
/// (`StencilStage`), Cranelift (`Emit`), the fact solver (`Abstract`), a recorder (`Trace`), or the
/// effect and cost summaries (`sem_effects`, `sem_cost`); an analysis is one more instance, not a
/// second walk over the opcodes. `Trace` is the pretty instance: it prints each primitive a row runs.
pub use self::Stage as Sem;
