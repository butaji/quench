//! `PropertyFrame` and `ElementFrame` of the product. The generic hooks that take the row's closures
//! (`probed`, `entried`, `stored`, `element_probed`) keep the trait's defaults; see `frame.rs`.

use crate::staged::ArenaStage;
use crate::bytecode::Atom;
use quench_edge::ShapeId;

use super::super::{Guided, GuidedCond, GuidedWord};
use super::GuidedFrame;
use super::words::{
    inner, inner_cond, inner_shaped, map_dense, map_element_view, map_layout, top, top_cond,
    top_fact,
};
use crate::bytecode::{FieldLookup, Operand, Register};
use crate::staged::element_rows::ElementView;
use crate::staged::elements::DenseView;
use crate::staged::ic::Reached;
use crate::staged::object::Layout;
use crate::staged::property::{EntryLookup, Owner};
use crate::staged::{ElementFrame, KeyedStore, PropertyFrame, Shaped};
use crate::typed_ir::Type;

impl<S: ArenaStage, F: PropertyFrame<S>> PropertyFrame<Guided<S>> for GuidedFrame<'_, F> {
    type Plans = <F as PropertyFrame<S>>::Plans;

    fn plans(&self) -> Self::Plans {
        self.inner.plans()
    }
    fn value_fact(&self, register: Register) -> Type {
        self.inner.value_fact(register)
    }
    fn stored_optional(&mut self, stage: &mut Guided<S>, register: Register) -> Option<GuidedWord<S>> {
        self.inner.stored_optional(stage.inner(), register).map(top::<S>)
    }
    fn stored_number(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .stored_number(stage.inner(), register, miss)
            .map(top::<S>)
    }
    fn field_this(&mut self, stage: &mut Guided<S>, miss: S::Miss) -> Option<GuidedWord<S>> {
        self.inner.field_this(stage.inner(), miss).map(top::<S>)
    }
    fn receiver_record(
        &mut self,
        stage: &mut Guided<S>,
        owner: Owner,
        object: GuidedWord<S>,
        readable: bool,
        miss: S::Miss,
    ) -> Option<Reached<GuidedWord<S>, GuidedCond<S>>> {
        let reached =
            self.inner
                .receiver_record(stage.inner(), owner, inner::<S>(object), readable, miss)?;
        Some(super::words::top_reached::<S>(reached))
    }
    fn nested_base(&mut self, stage: &mut Guided<S>, miss: S::Miss) -> Option<GuidedWord<S>> {
        self.inner.nested_base(stage.inner(), miss).map(top::<S>)
    }
    fn proven_shape(&mut self, stage: &mut Guided<S>, owner: Owner) -> Option<ShapeId> {
        self.inner.proven_shape(stage.inner(), owner)
    }
    fn prove_shape(
        &mut self,
        stage: &mut Guided<S>,
        owner: Owner,
        proof: (ShapeId, Shaped<GuidedWord<S>>),
        direct: bool,
    ) {
        self.inner.prove_shape(
            stage.inner(),
            owner,
            (proof.0, inner_shaped::<S>(proof.1)),
            direct,
        )
    }
    fn kept_layout(
        &self,
        owner: Owner,
        shape: ShapeId,
    ) -> Option<Layout<GuidedWord<S>, GuidedCond<S>>> {
        self.inner
            .kept_layout(owner, shape)
            .map(|layout| map_layout(layout, top::<S>, top_cond::<S>))
    }
    fn keep_layout(
        &mut self,
        owner: Owner,
        proof: (ShapeId, Shaped<GuidedWord<S>>),
        layout: Layout<GuidedWord<S>, GuidedCond<S>>,
    ) {
        let (shape, shaped) = proof;
        let inner_proof = Shaped::<S::Word>::by_token(inner::<S>(shaped.word()), shaped.fact());
        self.inner.keep_layout(
            owner,
            (shape, inner_proof),
            map_layout(layout, inner::<S>, inner_cond::<S>),
        )
    }
    fn hold_prototype(&mut self, stage: &mut Guided<S>, shape: ShapeId, miss: S::Miss) -> Option<()> {
        self.inner.hold_prototype(stage.inner(), shape, miss)
    }
    fn local_base(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .local_base(stage.inner(), slot, miss)
            .map(top::<S>)
    }
    fn known_value(&mut self, stage: &mut Guided<S>, owner: Owner) -> Option<GuidedWord<S>> {
        self.inner.known_value(stage.inner(), owner).map(top::<S>)
    }
    fn hoisted(&mut self, stage: &mut Guided<S>, lookup: FieldLookup) -> Option<GuidedWord<S>> {
        self.inner.hoisted(stage.inner(), lookup).map(top::<S>)
    }
    fn entry_field(&mut self, stage: &mut Guided<S>, lookup: FieldLookup) -> Option<GuidedWord<S>> {
        self.inner.entry_field(stage.inner(), lookup).map(top::<S>)
    }
    fn field_probe(
        &mut self,
        stage: &mut Guided<S>,
        owner: Owner,
        object: GuidedWord<S>,
        atom: Atom,
        site: u16,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .field_probe(stage.inner(), owner, inner::<S>(object), atom, site, miss)
            .map(top::<S>)
    }
    fn geometry_read(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .geometry_read(stage.inner(), inner::<S>(object), atom, miss)
            .map(top::<S>)
    }
    fn length_read(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .length_read(stage.inner(), inner::<S>(object), miss)
            .map(top::<S>)
    }
    fn field_entry(
        &mut self,
        stage: &mut Guided<S>,
        owner: Owner,
        object: GuidedWord<S>,
        kind: EntryLookup,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .field_entry(stage.inner(), owner, inner::<S>(object), kind, miss)
            .map(top::<S>)
    }
    fn field_get_host(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        site: u16,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .field_get_host(stage.inner(), inner::<S>(object), atom, site, miss)
            .map(top::<S>)
    }
    fn private_field(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .private_field(stage.inner(), inner::<S>(object), atom, miss)
            .map(top::<S>)
    }
    fn field_add(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        site: u16,
        value: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<()> {
        self.inner.field_add(
            stage.inner(),
            inner::<S>(object),
            atom,
            site,
            inner::<S>(value),
            miss,
        )
    }
    fn field_store_host(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        site: u16,
        value: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<()> {
        self.inner.field_store_host(
            stage.inner(),
            inner::<S>(object),
            atom,
            site,
            inner::<S>(value),
            miss,
        )
    }
    fn field_store_hinted(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        site: u16,
        value: GuidedWord<S>,
        hint: (u32, u16),
        narrow: bool,
    ) -> Option<()> {
        self.inner.field_store_hinted(
            stage.inner(),
            inner::<S>(object),
            site,
            inner::<S>(value),
            hint,
            narrow,
        )
    }
    fn field_store_polymorphic(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        atom: Atom,
        site: u16,
        value: GuidedWord<S>,
        hint: (u32, u16),
    ) -> Option<()> {
        self.inner.field_store_polymorphic(
            stage.inner(),
            inner::<S>(object),
            atom,
            site,
            inner::<S>(value),
            hint,
        )
    }
    fn math_call(
        &mut self,
        stage: &mut Guided<S>,
        callee: GuidedWord<S>,
        arguments: [GuidedWord<S>; 2],
        count: usize,
    ) -> Option<GuidedWord<S>> {
        let arguments = arguments.map(inner::<S>);
        self.inner
            .math_call(stage.inner(), inner::<S>(callee), arguments, count)
            .map(top::<S>)
    }
    fn sink_store(&mut self, stage: &mut Guided<S>, site: u16, value: GuidedWord<S>) -> Option<()> {
        self.inner
            .sink_store(stage.inner(), site, inner::<S>(value))
    }
    fn field_store_bound(
        &mut self,
        stage: &mut Guided<S>,
        owner: Owner,
        object: GuidedWord<S>,
        (atom, site): (Atom, u16),
        (value, fact): (GuidedWord<S>, Type),
        miss: S::Miss,
    ) -> Option<()> {
        self.inner.field_store_bound(
            stage.inner(),
            owner,
            inner::<S>(object),
            (atom, site),
            (inner::<S>(value), fact),
            miss,
        )
    }
    fn entry_slot_store(
        &mut self,
        stage: &mut Guided<S>,
        site: u16,
        value: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<()> {
        self.inner
            .entry_slot_store(stage.inner(), site, inner::<S>(value), miss)
    }
    fn store_admitted(&mut self, stage: &mut Guided<S>, miss: S::Miss) -> Option<()> {
        self.inner.store_admitted(stage.inner(), miss)
    }
    fn delete_property(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        key: GuidedWord<S>,
        strict: bool,
        miss: S::Miss,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.delete_property(
            stage.inner(),
            inner::<S>(base),
            inner::<S>(key),
            strict,
            miss,
        ))
    }
    fn reads_index_host(&self) -> bool {
        self.inner.reads_index_host()
    }
    fn index_get_host(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        key: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .index_get_host(stage.inner(), inner::<S>(base), inner::<S>(key), miss)
            .map(top::<S>)
    }
}

impl<S: ArenaStage, F: ElementFrame<S>> ElementFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn general_stores(&self) -> bool {
        self.inner.general_stores()
    }
    fn general_loads(&self) -> bool {
        self.inner.general_loads()
    }
    fn element_load(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
        destination: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let found = self
            .inner
            .element_load(stage.inner(), operands, destination);
        self.define_slot(destination);
        top_fact::<S, _>(found)
    }
    fn element_store(&mut self, stage: &mut Guided<S>, store: KeyedStore) -> Option<GuidedWord<S>> {
        self.inner.element_store(stage.inner(), store).map(top::<S>)
    }
    fn proved_view(
        &mut self,
        stage: &mut Guided<S>,
        (base, object): (Register, GuidedWord<S>),
        writable: bool,
    ) -> Option<DenseView<GuidedWord<S>>> {
        self.inner
            .proved_view(stage.inner(), (base, inner::<S>(object)), writable)
            .map(|view| map_dense(view, top::<S>))
    }
    #[cfg(not(stencil_build))]
    fn planned_element(
        &mut self,
        stage: &mut Guided<S>,
        base: Register,
        key: Operand,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .planned_element(stage.inner(), base, key)
            .map(top::<S>)
    }
    #[cfg(not(stencil_build))]
    fn named_key(&self, key: Operand) -> Option<Atom> {
        self.inner.named_key(key)
    }
    #[cfg(not(stencil_build))]
    fn planned_element_store(
        &mut self,
        stage: &mut Guided<S>,
        base: Register,
        key: Register,
        value: Register,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .planned_element_store(stage.inner(), base, key, value)
            .map(top::<S>)
    }
    #[cfg(not(stencil_build))]
    fn growth_within(&self, stage: &mut Guided<S>) -> Option<GuidedCond<S>> {
        self.inner.growth_within(stage.inner()).map(top_cond::<S>)
    }
    #[cfg(not(stencil_build))]
    fn grow_store(&mut self, stage: &mut Guided<S>, value: Register) -> Option<GuidedWord<S>> {
        self.inner.grow_store(stage.inner(), value).map(top::<S>)
    }
    fn index_free_chain(&mut self, stage: &mut Guided<S>) -> Option<GuidedWord<S>> {
        self.inner.index_free_chain(stage.inner()).map(top::<S>)
    }
    fn addition_records(&mut self, stage: &mut Guided<S>) -> Option<()> {
        self.inner.addition_records(stage.inner())
    }
    fn array_records(&mut self, stage: &mut Guided<S>) -> Option<()> {
        self.inner.array_records(stage.inner())
    }
    fn key_word(&mut self, stage: &mut Guided<S>, key: Operand) -> Option<GuidedWord<S>> {
        let word = self.inner.key_word(stage.inner(), key)?;
        Some((word, self.operand_value(key)))
    }
    fn index_key(
        &mut self,
        stage: &mut Guided<S>,
        key: Operand,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner.index_key(stage.inner(), key, miss).map(top::<S>)
    }
    fn index_offset(
        &mut self,
        stage: &mut Guided<S>,
        key: Operand,
        miss: S::Miss,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .index_offset(stage.inner(), key, miss)
            .map(top::<S>)
    }
    fn reads_any_backing(&self) -> bool {
        self.inner.reads_any_backing()
    }
    fn typed_values(&self) -> bool {
        self.inner.typed_values()
    }
    fn kept_view(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        writable: bool,
    ) -> Option<ElementView<GuidedWord<S>>> {
        self.inner
            .kept_view(stage.inner(), inner::<S>(base), writable)
            .map(|view| map_element_view(view, top::<S>))
    }
    fn keep_view(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        writable: bool,
        view: DenseView<GuidedWord<S>>,
    ) {
        self.inner.keep_view(
            stage.inner(),
            inner::<S>(base),
            writable,
            map_dense(view, inner::<S>),
        )
    }
    fn array_store_gate(
        &mut self,
        stage: &mut Guided<S>,
        base: GuidedWord<S>,
        value: GuidedWord<S>,
        miss: S::Miss,
    ) -> Option<()> {
        self.inner
            .array_store_gate(stage.inner(), inner::<S>(base), inner::<S>(value), miss)
    }
}
