//! The frame a Number row runs over: the operand facts and the results' representations it proves and defines.

use super::super::{
    AllocationFrame, CallFrame, ElementFrame, EnvironmentFrame, GeneralBinary, HostStepFrame, GlobalFrame, IntOf, NamedStore, NumberOf, NumericUpdate, PropertyFrame,
};
use super::super::{Concrete, Float64};
use super::*;
use crate::staged::ArenaStage;

/// Boxes an int32 `word` as a tagged Int32 when `boxes` is true, leaving unboxed frames as-is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn box_int_word<S: Stage>(
    stage: &mut S,
    boxes: bool,
    word: S::Word,
) -> S::Word {
    if boxes {
        let payload = stage.uextend32(word);
        crate::staged::value::int_word(stage, payload)
    } else {
        word
    }
}

/// Machine primitives for the two Number representations: int32 words hold the unsigned
/// low 32 bits, float64 words hold their IEEE bits.
///
/// A frame whose operands a numeric operation proves in its representation and whose result
/// it defines with that representation's fact: all a `Binary`, `Unary` or Number row reaches (`step_arith`,
/// `step_number`), so an operator row's frame holds this capability and nothing of a property, call or heap row.
/// The frame is the imperative edge: its operand reads
/// are where an unproved word is first consumed (`EdgeEvent::Miss`), the only place a row's operand
/// fact is tested; the row's body takes the `Int32`/`Float64` it hands back and holds no `FactEdge`.
pub trait ArithFrame<S: Stage>: Frame<S> {
    /// The int32 word of `operand`, proved here; `None` where it is none (a frame whose
    /// facts prove it, or whose guard branches away at `miss`, always answers `Some`).
    fn int_operand(&mut self, stage: &mut S, operand: Operand, miss: S::Miss) -> Option<IntOf<S>>;
    /// A register selected by the row layout has no operand kind to decode.
    /// Frames that carry operand facts can use the same proof as a general read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int_register(&mut self, stage: &mut S, register: Register, miss: S::Miss) -> Option<IntOf<S>> {
        self.int_operand(stage, Operand::register(register), miss)
    }

    /// The binary64 word of `operand`, proved here; `None` where it is no Number.
    fn number_operand(
        &mut self,
        stage: &mut S,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<NumberOf<S>>;
    /// Records the pair only on paths that can change the site's operand feedback.
    #[inline]
    fn observe_operands(&mut self, _stage: &mut S, _pair: [Operand; 2], _fact: OperandObservation) {}
    /// The int32 `operand` holds where the frame already proved it one, read with no test; `None`
    /// where it did not (a frame that keeps no facts never has).
    #[inline]
    fn held_int(&mut self, _stage: &mut S, _operand: Operand) -> Option<IntOf<S>> {
        None
    }
    /// An integer available without introducing a residual guard. A
    /// concrete frame may discharge the operand edge immediately.
    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn available_int(&mut self, stage: &mut S, operand: Operand) -> Option<IntOf<S>> {
        self.held_int(stage, operand)
    }

    /// The program constant `operand` names, where it names one: the value a numeric operation folds into
    /// its stage (`int32_word`, `float_word`: `i32_constant`, `f64_constant`) in place of reading it, in every
    /// tier. `None` for a register or a local, and where the frame holds no constant table.
    #[inline]
    fn constant_operand(&mut self, _operand: Operand) -> Option<crate::Value> {
        None
    }
    /// The proof that a register holds a Number: `Value<Number>` where the frame's words are real values, the
    /// stage's token where they are staged (`Emit`, `Stencil`, `Abstract`). It carries the word it proves, which
    /// its consumer reads through `NumberProof::word`.
    type Number: NumberProof<S>;
    /// Continue where `register` holds a Number; `None` where it does not, so nothing runs
    /// past it. A specializer may prove a narrower representation its facts favor (an
    /// untyped register taken for an int32), leaving at `miss` for the rest. A frame that proves
    /// no Number declines, as this default does.
    #[cfg_attr(stencil_build, inline(always))]
    fn prove_number(
        &mut self,
        _stage: &mut S,
        _register: Register,
        _miss: S::Miss,
    ) -> Option<Self::Number> {
        None
    }
    fn miss(&self) -> S::Miss;

    /// The tagged word of `operand`: a register's, or a constant the frame holds; `None` for any
    /// other operand, which leaves the row to the interpreter.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn operand_word(&mut self, stage: &mut S, operand: Operand) -> Option<S::Word> {
        operand
            .register_index()
            .map(|register| self.tagged(stage, register))
    }

    /// `operand`'s ToInt32, as a bitwise operator reads it: an int32 as it is, a Number by
    /// truncation; `None` where it is no Number, which leaves the row to the interpreter. A frame
    /// that proves int32 operands only reads them as such.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int32_operand(
        &mut self,
        stage: &mut S,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<IntOf<S>> {
        self.int_operand(stage, operand, miss)
    }

    /// The encoded prototype link (`ProtoLink::bits`) of `constructor`'s `prototype`, where the
    /// frame holds it as a Stable fact together with the constructor's absent `Symbol.hasInstance`
    /// and its plain, unbound call: a dependency on both retires the code that relied on them
    /// where one changes, so an `instanceof` of `constructor` walks the value's chain by words.
    /// `None` where the frame holds no such fact, which leaves `instanceof` to the VM.
    #[inline]
    fn stable_prototype(&mut self, _stage: &mut S, _constructor: Register) -> Option<S::Word> {
        None
    }

    /// Whether an IsHTMLDDA object can exist (the host provides one): a heap cell other than an
    /// object or array record may then be it, which no word decides.
    #[inline]
    fn html_dda_possible(&self) -> bool {
        true
    }

    /// The miss edge a local access uses, where this frame guards it. A frame whose locals
    /// are plain storage reads and writes them without a guard returns `None`, and its
    /// `load_local`/`store_local` then ignore the edge.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn local_miss(&self) -> Option<S::Miss> {
        Some(self.miss())
    }

    /// The word `write` takes for the int32 `word` this frame defines with `int_fact`: the
    /// int32 word itself, unless the frame keeps its registers tagged.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int_result(&mut self, stage: &mut S, word: S::Word) -> S::Word {
        box_int_word(stage, self.boxes_ints(), word)
    }

    /// Integer result encoding is a frame property. Applying it through the
    /// stage keeps both halves of a guided word in the same representation.
    #[inline]
    fn boxes_ints(&self) -> bool {
        self.tagged_number_fact().is_some()
    }

    fn int_fact(&self) -> Self::Fact;
    fn number_fact(&self) -> Self::Fact;

    /// The fact a Number takes where the frame keeps Numbers tagged: an int32 boxed in place and a binary64
    /// canonicalized (`box_number`), defined once by `number_arithmetic`. `None` where the frame keeps every
    /// Number unboxed, and a row defines its binary64 result with `number_fact` alone.
    #[inline]
    fn tagged_number_fact(&self) -> Option<Self::Fact> {
        None
    }

    /// An operand the frame's facts hold as an int32, or as an int32 or absent (`undefined`, `null`): its int32,
    /// and for the latter the test that it is present (an absent one reads as NaN, in the binary64 arm). `None`
    /// where the frame holds it otherwise.
    #[inline]
    fn optional_int(
        &mut self,
        _stage: &mut S,
        _operand: Operand,
    ) -> Option<(S::Word, Option<S::Cond>)> {
        None
    }

    /// Write `word`, of `fact`, to frame local slot `local` (a numeric local target); `false` where this
    /// frame keeps no locals of its own.
    #[inline]
    fn store_numeric_local(
        &mut self,
        _stage: &mut S,
        _local: Register,
        _word: S::Word,
        _fact: Self::Fact,
    ) -> bool {
        false
    }

    /// Whether a Number row its words leave takes the VM's general operator in place (`general_binary`,
    /// `general_unary`, `general_update`). A frame that keeps declining answers `false`, and the row stays unresolved.
    #[inline]
    fn general_operators(&self) -> bool {
        false
    }

    /// The VM's unary operator `operator` (an oxc `UnaryOperator`) of the register `source`, run in place
    /// where a row's words do not decide it: the word it defines with the fact the frame keeps of it.
    /// `None` where the frame has no host, or the operator raised, leaving the instruction to the interpreter.
    #[inline]
    fn general_unary(
        &mut self,
        _stage: &mut S,
        _operator: u32,
        _source: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The VM's binary operator `binary` (`Vm::binary`), run in place where a row's words do not decide it: the
    /// word it defines with the fact the frame keeps of it. `None` where the frame has no host, or the operator
    /// raised, leaving the instruction to the interpreter.
    #[inline]
    fn general_binary(&mut self, _stage: &mut S, _binary: GeneralBinary) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The truth of the VM's binary operator `binary` (ToBoolean of `Vm::binary`, `Vm::binary_truthy`), run in
    /// place where a comparison's words do not decide it: the canonical boolean with the fact the frame keeps of
    /// it. `None` where the frame has no host, or the operator raised, leaving the instruction to the interpreter.
    #[inline]
    fn general_decision(&mut self, _stage: &mut S, _binary: GeneralBinary) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The VM's numeric update `update` of the register `source` (ToNumeric, or a `++`/`--` step), run in
    /// place where a row's words do not decide it: the word it defines with the fact the frame keeps of it.
    /// `None` where the frame has no host, or the conversion raised, leaving the instruction to the interpreter.
    #[inline]
    fn general_update(
        &mut self,
        _stage: &mut S,
        _update: NumericUpdate,
        _source: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }
    /// Proof of the guest subtype, independent of the register's machine representation.
    #[inline(always)]
    fn guest_float(&self, _register: Register) -> bool {
        false
    }

    /// Preserve a float-producing exact row's subtype through copies and joins.
    #[inline(always)]
    fn float_result(&self, word: S::Word) -> S::Word {
        word
    }

    /// The int32 interval at this use, independent of the operand's home.
    #[cfg(not(stencil_build))]
    #[inline]
    fn integer_input(&mut self, _operand: Operand) -> Option<crate::typed_ir::IntRange> {
        None
    }

    /// The decoded Number operation `decoded` as the operands' Static facts specialize it (the domain,
    /// overflow and `-0` handling they decide, rule 1); `decoded` itself where the frame holds no such facts.
    #[cfg(not(stencil_build))]
    #[inline]
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        decoded
    }
    /// What the Static facts of a comparison's two operands say (`compare::PairFact`): two numbers of
    /// one domain, or two words compared by identity (addresses or `null`, booleans). `None` where the
    /// frame holds no such facts and the decoded comparison or the words decide it.
    #[cfg(not(stencil_build))]
    fn static_operands(
        &mut self,
        _stage: &mut S,
        _operands: [Operand; 2],
    ) -> Option<super::super::compare::PairFact> {
        None
    }
    /// The words of a pointer pair in the frame's representation (`PointerWords`): two words compared by identity and,
    /// where neither is nullish, by contents; or a Number-or-absent word against a sentinel.
    #[cfg(not(stencil_build))]
    fn pointer_words(
        &mut self,
        _stage: &mut S,
        _operands: [Operand; 2],
    ) -> Option<super::super::compare::PointerWords<S::Word>> {
        None
    }
    /// The contents comparison of two text words of a pointer pair (`PointerWords::Words`), in the frame's representation.
    #[cfg(not(stencil_build))]
    fn text_contents_equal(&mut self, _stage: &mut S, _words: [S::Word; 2]) -> Option<S::Cond> {
        None
    }
    /// The two operands of an absent-capable equality as the binary64 words it compares, and whether either is a
    /// Number-or-undefined (`PairFact::Absent`, `Stage::absent_equal_words`).
    #[cfg(not(stencil_build))]
    fn absent_words(
        &mut self,
        _stage: &mut S,
        _operands: [Operand; 2],
    ) -> Option<([S::Word; 2], bool)> {
        None
    }
    /// The equality of two numbers each of which may be absent (`PairFact::Absent`), strict or loose: a frame that
    /// reports that fact holds the words that tell `undefined`, `null` and the numbers apart.
    #[cfg(not(stencil_build))]
    fn absent_equal(
        &mut self,
        _stage: &mut S,
        _operands: [Operand; 2],
        _strict: bool,
    ) -> Option<S::Cond> {
        None
    }
    /// Whether an equality's two operands are each a direct object or `null` by their types, so that
    /// comparing their words by identity decides it (a value's `==` as a jump's `static_operands` does).
    /// A frame that keeps no such types answers `false`.
    #[cfg(not(stencil_build))]
    fn identity_typed(&mut self, _stage: &mut S, _operands: [Operand; 2]) -> bool {
        false
    }
}

/// A proof that a register holds a Number, read as the word of the stage that proved it.
pub trait NumberProof<S: Stage>: Sized {
    /// The proved Number's word in `stage`.
    fn word(self, stage: &mut S) -> S::Word;
}

/// A Number proof a staged stage holds as its own word (`Emit`, `Abstract`): the token carries the word it
/// was proven from, so no consumer re-reads the register. Moved into the one consumer that reads its word.
#[derive(Debug)]
pub struct Proven<W>(W);

impl<W> Proven<W> {
    /// The proof of a Number the word `word` holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn of(word: W) -> Self {
        Proven(word)
    }
}

impl<S: Stage> NumberProof<S> for Proven<S::Word> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn word(self, _stage: &mut S) -> S::Word {
        self.0
    }
}

/// The interpreter's Number proof: a tagged value a `Value<Number>` checked, its word.
#[cfg(not(stencil_build))]
impl<A: Copy> NumberProof<Concrete<A>> for quench_edge::Value<quench_edge::Number> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn word(self, _stage: &mut Concrete<A>) -> u64 {
        self.word()
    }
}

/// The b-jit place proof: a binary64 the place holds, its IEEE bits.
impl<A: Copy> NumberProof<Concrete<A>> for Float64<u64> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn word(self, _stage: &mut Concrete<A>) -> u64 {
        self.word()
    }
}

/// The frame `step` runs over: the operator rows' capability (`ArithFrame`) with every other row family's,
/// and the VM's named loads and stores a property row its plan leaves takes in place.
pub trait NumericFrame<S: ArenaStage>:
    ArithFrame<S>
    + AllocationFrame<S>
    + GlobalFrame<S>
    + PropertyFrame<S>
    + ElementFrame<S>
    + CallFrame<S>
    + EnvironmentFrame<S>
    + HostStepFrame<S>
{
    /// The shard module of this frame type's out-of-line `step` (`step_out_of_line`), 0 to 3: frame types with
    /// large instances name different shards, so that each instance gets its own codegen unit.
    const STEP_SHARD: u8 = 0;

    /// The VM's named read `lookup` (`Vm::load_field_step`) into `destination`: a site's nested chain, or an atom
    /// read of its base through the cache, a getter running in place where the frame takes it. The word it defines
    /// with the fact the frame keeps of it; `None` where the frame has no host, or the read raised or pushed its
    /// getter, leaving the instruction to the interpreter.
    #[inline]
    fn field_load(
        &mut self,
        _stage: &mut S,
        _lookup: FieldLookup,
        _destination: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The VM's named store `store`: a placeholder word where it stored. `None` where the frame has no host, or the
    /// store raised, leaving the instruction to the interpreter.
    #[inline]
    fn field_store(&mut self, _stage: &mut S, _store: NamedStore) -> Option<S::Word> {
        None
    }
}
