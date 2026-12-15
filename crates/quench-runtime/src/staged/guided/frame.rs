//! The product's frame: each register's word is the pair of the inner frame's word and the abstract
//! half's, which the slots hold. `Frame` runs here; the other frame traits the row families run on
//! live in `frame_*.rs`, each forwarding to the inner frame with the same pairing.

use crate::bytecode::Atom;
use super::{Guided, GuidedCond, GuidedWord};
use crate::bytecode::{Operand, Register};
use crate::staged::abstract_frame::{Slot, constant_word};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::{Constant, Edge, Frame, Stage};
use crate::typed_ir::Type;
use words::{inner, inner_cond, top, top_cond};

#[path = "frame_arith.rs"]
mod arith;
#[path = "frame_call.rs"]
mod call;
#[path = "frame_element.rs"]
mod element;
#[path = "frame_host.rs"]
mod host;
#[path = "frame_wasm.rs"]
mod wasm;
#[path = "frame_words.rs"]
mod words;

/// A frame of the inner stage `Guided<S>` runs on, with the abstract half of each register.
///
/// The hooks that take a closure over the frame itself (`out_of_line`, `PropertyFrame::probed`,
/// `entried`, `stored` and `ElementFrame::element_probed`) keep their trait defaults: a closure over
/// this frame cannot be handed to the inner frame's method, so the inner frame's overrides of those
/// methods do not run.
pub struct GuidedFrame<'f, F> {
    pub inner: &'f mut F,
    input: fn(&F, Register) -> Slot,
    registers: usize,
    // A single-result row needs no allocation. Only additional distinct
    // destinations need a table, independent of the function's register count.
    first: Option<(Register, Slot)>,
    extra: rustc_hash::FxHashMap<Register, Slot>,
}

impl<'f, F> GuidedFrame<'f, F> {
    /// Read the immutable input facts lazily. The provider must keep answering
    /// the entry facts even after the inner frame emits a definition.
    pub fn new(inner: &'f mut F, registers: usize, input: fn(&F, Register) -> Slot) -> Self {
        Self {
            inner,
            input,
            registers,
            first: None,
            extra: Default::default(),
        }
    }

    pub fn slot(&self, register: Register) -> Slot {
        if register.index() >= self.registers {
            return Slot::ANY;
        }
        if let Some((first, slot)) = &self.first {
            if *first == register {
                return *slot;
            }
            if let Some(slot) = self.extra.get(&register) {
                return *slot;
            }
        }
        (self.input)(self.inner, register)
    }

    fn set_slot(&mut self, register: Register, slot: Slot) {
        if register.index() >= self.registers {
            return;
        }
        match self.first {
            Some((first, _)) if first != register => {
                self.extra.insert(register, slot);
            }
            _ => self.first = Some((register, slot)),
        }
    }

    fn slot_value(&self, register: Register) -> AbstractValue {
        self.slot(register).value
    }

    /// The abstract value an operand read answers: a register's slot, else TOP.
    fn operand_value(&self, operand: Operand) -> AbstractValue {
        operand
            .register_index()
            .map_or(AbstractValue::TOP, |register| self.slot_value(register))
    }

    /// `register` is written `value`: its type stays where the value does.
    fn write_slot(&mut self, register: Register, value: AbstractValue) {
        let old = self.slot(register);
        let ty = if old.value == value { old.ty } else { Type::ANY };
        self.set_slot(register, Slot { value, ty });
    }

    fn define_slot(&mut self, register: Register) {
        self.set_slot(register, Slot::ANY);
    }

    fn copy_slot(&mut self, destination: Register, source: Register) -> AbstractValue {
        let copied = self.slot(source);
        self.set_slot(destination, copied);
        copied.value
    }
}

impl<S: Stage, F: Frame<S>> Frame<Guided<S>> for GuidedFrame<'_, F> {
    type Fact = <F as Frame<S>>::Fact;
    type Control = <F as Frame<S>>::Control;

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn refine(&mut self, register: Register, ty: Type, edge: Edge) => pass;
            fn this(&mut self, @stage stage: &mut Guided<S>) -> GuidedWord<S> => word;
            fn index_write(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word index: GuidedWord<S>,
                @word value: GuidedWord<S>,
                proof: S::Proof,
            ) -> Option<()> => pass;
            fn object_like(&mut self, @stage stage: &mut Guided<S>, @word word: GuidedWord<S>) -> Option<()> => pass;
            fn object_coercion_failed(&mut self, @stage stage: &mut Guided<S>, @word word: GuidedWord<S>) => pass;
            fn raise(&mut self, @stage stage: &mut Guided<S>, source: Register) -> Option<Self::Control> => pass;
            fn case_index(
                &mut self,
                @stage stage: &mut Guided<S>,
                source: Register,
                start: u32,
                count: u16,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn iterator_push(
                &mut self,
                @stage stage: &mut Guided<S>,
                iterator: Register,
                done: Register,
            ) -> Option<()> => pass;
            fn iterator_pop(&mut self, @stage stage: &mut Guided<S>) -> Option<()> => pass;
            fn safepoint(&mut self, @stage stage: &mut Guided<S>, proof: S::Proof) -> Option<()> => pass;
            fn realm_globals(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn count_edge(&mut self, @stage stage: &mut Guided<S>) -> Option<()> => pass;
            fn for_in_valid_flags(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn index_set_helper(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word base: GuidedWord<S>,
                @word key: GuidedWord<S>,
                @word value: GuidedWord<S>,
                proof: S::Proof,
            ) -> Option<()> => pass;
            fn field_store_miss(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                @word value: GuidedWord<S>,
                proof: S::Proof,
            ) -> Option<()> => pass;
            fn ret(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<Self::Control> => pass;
            fn return_raw(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<Self::Control> => pass;
            fn this_value(&mut self, @stage stage: &mut Guided<S>) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn callee_value(&mut self, @stage stage: &mut Guided<S>) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn rest_view(
                &mut self,
                @stage stage: &mut Guided<S>,
                get: bool,
                fixed: usize,
                key: Option<Register>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn type_of(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word word: GuidedWord<S>,
            ) -> Option<crate::staged::value::TypeofKind> => pass;
            fn typeof_string(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word name: GuidedWord<S>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn set_function_name(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word function: GuidedWord<S>,
                name: Atom,
                site: u16,
            ) -> Option<()> => pass;
            fn capture_slot(
                &mut self,
                @stage stage: &mut Guided<S>,
                depth: u16,
                slot: u16,
                root: bool,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn store_capture(
                &mut self,
                @stage stage: &mut Guided<S>,
                depth: u16,
                slot: u16,
                @word value: GuidedWord<S>,
                fact: Self::Fact,
            ) -> Option<()> => pass;
            fn instance_of(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word value: GuidedWord<S>,
                @word constructor: GuidedWord<S>,
            ) -> Option<GuidedCond<S>> => opt_cond;
            fn direct_array(&mut self, @stage stage: &mut Guided<S>, source: Register) -> Option<()> => pass;
            fn array_length(&mut self, @stage stage: &mut Guided<S>, source: Register) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn typed_length(&mut self, @stage stage: &mut Guided<S>, source: Register) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn array_append(
                &mut self,
                @stage stage: &mut Guided<S>,
                array: Register,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
            fn truthiness(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<GuidedCond<S>> => opt_cond;
            fn truthiness_under(
                &mut self,
                @stage stage: &mut Guided<S>,
                register: Register,
                rule: crate::staged::TruthRule,
            ) -> Option<GuidedCond<S>> => opt_cond;
            fn branch(&mut self, @stage stage: &mut Guided<S>, @cond condition: GuidedCond<S>) -> Self::Control => pass;
            fn jump(&mut self, @stage stage: &mut Guided<S>) -> Self::Control => pass;
            fn branch_table(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word index: GuidedWord<S>,
                entries: u32,
            ) -> Option<Self::Control> => pass;
            fn load_local(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                miss: Option<S::Miss>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn store_local(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                @word value: GuidedWord<S>,
                miss: Option<S::Miss>,
            ) -> bool => pass;
        }
        shared {
            fn fact(&self, register: Register) -> Self::Fact => pass;
            fn register_type(&self, register: Register) -> Option<Type> => pass;
            fn tagged_fact(&self, register: Register) -> Self::Fact => pass;
            fn returns_raw(&self) -> bool => pass;
        }
    }

    fn read(&mut self, stage: &mut Guided<S>, register: Register) -> GuidedWord<S> {
        let word = self.inner.read(stage.inner(), register);
        (word, self.slot_value(register))
    }
    fn tagged(&mut self, stage: &mut Guided<S>, register: Register) -> GuidedWord<S> {
        let word = self.inner.tagged(stage.inner(), register);
        (word, self.slot_value(register))
    }
    fn write(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        value: GuidedWord<S>,
        fact: Self::Fact,
    ) {
        self.inner.write(stage.inner(), register, value.0, fact);
        self.write_slot(register, value.1);
    }
    fn move_register(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        source: Register,
    ) -> GuidedWord<S> {
        let word = self.inner.move_register(stage.inner(), destination, source);
        (word, self.copy_slot(destination, source))
    }
    fn define_this(&mut self, stage: &mut Guided<S>, destination: Register, this: GuidedWord<S>) {
        self.inner.define_this(stage.inner(), destination, this.0);
        self.define_slot(destination);
    }
    fn constant(
        &mut self,
        stage: &mut Guided<S>,
        constant: Constant,
    ) -> (GuidedWord<S>, Self::Fact) {
        let (word, fact) = self.inner.constant(stage.inner(), constant);
        ((word, constant_word(constant).0), fact)
    }
    fn boolean(
        &mut self,
        stage: &mut Guided<S>,
        condition: GuidedCond<S>,
    ) -> (GuidedWord<S>, Self::Fact) {
        let (word, fact) = self
            .inner
            .boolean(stage.inner(), inner_cond::<S>(condition));
        (top::<S>(word), fact)
    }
    fn copy_to_local(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        source: Register,
        miss: Option<S::Miss>,
    ) -> Option<GuidedWord<S>> {
        let word = self
            .inner
            .copy_to_local(stage.inner(), slot, source, miss)?;
        Some((word, self.slot_value(source)))
    }
}
