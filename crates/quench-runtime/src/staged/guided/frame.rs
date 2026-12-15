//! The product's frame: each register's word is the pair of the inner frame's word and the abstract
//! half's, which the slots hold. `Frame` runs here; the other frame traits the row families run on
//! live in `frame_*.rs`, each forwarding to the inner frame with the same pairing.

use super::{Guided, GuidedCond, GuidedWord};
use crate::bytecode::{Operand, Register};
use crate::staged::abstract_frame::{Slot, constant_word};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::{Constant, Edge, Frame, Stage};
use crate::typed_ir::Type;
use words::{inner_cond, top, top_cond};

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
        if usize::from(register) >= self.registers {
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
        if usize::from(register) >= self.registers {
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

    fn fact(&self, register: Register) -> Self::Fact {
        self.inner.fact(register)
    }
    fn register_type(&self, register: Register) -> Option<Type> {
        self.inner.register_type(register)
    }
    fn refine(&mut self, register: Register, ty: Type, edge: Edge) {
        self.inner.refine(register, ty, edge)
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
    fn tagged_fact(&self, register: Register) -> Self::Fact {
        self.inner.tagged_fact(register)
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
    fn this(&mut self, stage: &mut Guided<S>) -> GuidedWord<S> {
        top::<S>(self.inner.this(stage.inner()))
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
    fn index_write(
        &mut self,
        stage: &mut Guided<S>,
        index: GuidedWord<S>,
        value: GuidedWord<S>,
        proof: S::Proof,
    ) -> Option<()> {
        self.inner
            .index_write(stage.inner(), index.0, value.0, proof)
    }
    fn object_like(&mut self, stage: &mut Guided<S>, word: GuidedWord<S>) -> Option<()> {
        self.inner.object_like(stage.inner(), word.0)
    }
    fn object_coercion_failed(&mut self, stage: &mut Guided<S>, word: GuidedWord<S>) {
        self.inner.object_coercion_failed(stage.inner(), word.0)
    }
    fn raise(&mut self, stage: &mut Guided<S>, source: Register) -> Option<Self::Control> {
        self.inner.raise(stage.inner(), source)
    }
    fn case_index(
        &mut self,
        stage: &mut Guided<S>,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.case_index(stage.inner(), source, start, count)?;
        Some((top::<S>(word), fact))
    }
    fn iterator_push(
        &mut self,
        stage: &mut Guided<S>,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        self.inner.iterator_push(stage.inner(), iterator, done)
    }
    fn iterator_pop(&mut self, stage: &mut Guided<S>) -> Option<()> {
        self.inner.iterator_pop(stage.inner())
    }
    fn safepoint(&mut self, stage: &mut Guided<S>, proof: S::Proof) -> Option<()> {
        self.inner.safepoint(stage.inner(), proof)
    }
    fn invalidation(&mut self, stage: &mut Guided<S>) -> Option<GuidedWord<S>> {
        self.inner.invalidation(stage.inner()).map(top::<S>)
    }
    fn realm_globals(&mut self, stage: &mut Guided<S>) -> Option<GuidedWord<S>> {
        self.inner.realm_globals(stage.inner()).map(top::<S>)
    }
    fn count_edge(&mut self, stage: &mut Guided<S>) -> Option<()> {
        self.inner.count_edge(stage.inner())
    }
    fn heap_records(
        &mut self,
        stage: &mut Guided<S>,
    ) -> Option<(GuidedWord<S>, GuidedWord<S>, GuidedWord<S>)> {
        let (table, objects, epoch) = self.inner.heap_records(stage.inner())?;
        Some((top::<S>(table), top::<S>(objects), top::<S>(epoch)))
    }
    fn object_records(&mut self, stage: &mut Guided<S>) -> Option<GuidedWord<S>> {
        self.inner.object_records(stage.inner()).map(top::<S>)
    }
    fn index_set_helper(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        key: GuidedWord<S>,
        value: GuidedWord<S>,
        proof: S::Proof,
    ) -> Option<()> {
        self.inner
            .index_set_helper(stage.inner(), base.0, key.0, value.0, proof)
    }
    fn field_store_miss(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: u32,
        site: u16,
        value: GuidedWord<S>,
        proof: S::Proof,
    ) -> Option<()> {
        self.inner
            .field_store_miss(stage.inner(), object.0, atom, site, value.0, proof)
    }
    fn ret(&mut self, stage: &mut Guided<S>, register: Register) -> Option<Self::Control> {
        self.inner.ret(stage.inner(), register)
    }
    fn returns_raw(&self) -> bool {
        self.inner.returns_raw()
    }
    fn return_raw(&mut self, stage: &mut Guided<S>, register: Register) -> Option<Self::Control> {
        self.inner.return_raw(stage.inner(), register)
    }
    fn this_value(&mut self, stage: &mut Guided<S>) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.this_value(stage.inner())?;
        Some((top::<S>(word), fact))
    }
    fn callee_value(&mut self, stage: &mut Guided<S>) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.callee_value(stage.inner())?;
        Some((top::<S>(word), fact))
    }
    fn rest_view(
        &mut self,
        stage: &mut Guided<S>,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.rest_view(stage.inner(), get, fixed, key)?;
        Some((top::<S>(word), fact))
    }
    fn type_of(
        &mut self,
        stage: &mut Guided<S>,
        word: GuidedWord<S>,
    ) -> Option<crate::staged::value::TypeofKind> {
        self.inner.type_of(stage.inner(), word.0)
    }
    fn typeof_string(
        &mut self,
        stage: &mut Guided<S>,
        name: GuidedWord<S>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.typeof_string(stage.inner(), name.0)?;
        Some((top::<S>(word), fact))
    }
    fn set_function_name(
        &mut self,
        stage: &mut Guided<S>,
        function: GuidedWord<S>,
        name: u32,
        site: u16,
    ) -> Option<()> {
        self.inner
            .set_function_name(stage.inner(), function.0, name, site)
    }
    fn capture_slot(
        &mut self,
        stage: &mut Guided<S>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.capture_slot(stage.inner(), depth, slot, root)?;
        Some((top::<S>(word), fact))
    }
    fn store_capture(
        &mut self,
        stage: &mut Guided<S>,
        depth: u16,
        slot: u16,
        value: GuidedWord<S>,
        fact: Self::Fact,
    ) -> Option<()> {
        self.inner
            .store_capture(stage.inner(), depth, slot, value.0, fact)
    }
    fn instance_of(
        &mut self,
        stage: &mut Guided<S>,
        value: GuidedWord<S>,
        constructor: GuidedWord<S>,
    ) -> Option<GuidedCond<S>> {
        self.inner
            .instance_of(stage.inner(), value.0, constructor.0)
            .map(top_cond::<S>)
    }
    fn direct_array(&mut self, stage: &mut Guided<S>, source: Register) -> Option<()> {
        self.inner.direct_array(stage.inner(), source)
    }
    fn array_length(
        &mut self,
        stage: &mut Guided<S>,
        source: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.array_length(stage.inner(), source)?;
        Some((top::<S>(word), fact))
    }
    fn typed_length(
        &mut self,
        stage: &mut Guided<S>,
        source: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.typed_length(stage.inner(), source)?;
        Some((top::<S>(word), fact))
    }
    fn array_append(
        &mut self,
        stage: &mut Guided<S>,
        array: Register,
        value: GuidedWord<S>,
    ) -> Option<()> {
        self.inner.array_append(stage.inner(), array, value.0)
    }
    fn truthiness(&mut self, stage: &mut Guided<S>, register: Register) -> Option<GuidedCond<S>> {
        self.inner
            .truthiness(stage.inner(), register)
            .map(top_cond::<S>)
    }
    fn truthiness_under(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        rule: crate::staged::TruthRule,
    ) -> Option<GuidedCond<S>> {
        self.inner.truthiness_under(stage.inner(), register, rule).map(top_cond::<S>)
    }
    fn branch(&mut self, stage: &mut Guided<S>, condition: GuidedCond<S>) -> Self::Control {
        self.inner.branch(stage.inner(), inner_cond::<S>(condition))
    }
    fn jump(&mut self, stage: &mut Guided<S>) -> Self::Control {
        self.inner.jump(stage.inner())
    }
    fn branch_table(
        &mut self,
        stage: &mut Guided<S>,
        index: GuidedWord<S>,
        entries: u32,
    ) -> Option<Self::Control> {
        self.inner.branch_table(stage.inner(), index.0, entries)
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
    fn load_local(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        miss: Option<S::Miss>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.load_local(stage.inner(), slot, miss)?;
        Some((top::<S>(word), fact))
    }
    fn store_local(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        value: GuidedWord<S>,
        miss: Option<S::Miss>,
    ) -> bool {
        self.inner.store_local(stage.inner(), slot, value.0, miss)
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
