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

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn stored_optional(&mut self, @stage stage: &mut Guided<S>, register: Register) -> Option<GuidedWord<S>> => opt_word;
            fn stored_number(
                &mut self,
                @stage stage: &mut Guided<S>,
                register: Register,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn field_this(&mut self, @stage stage: &mut Guided<S>, miss: S::Miss) -> Option<GuidedWord<S>> => opt_word;
            fn nested_base(&mut self, @stage stage: &mut Guided<S>, miss: S::Miss) -> Option<GuidedWord<S>> => opt_word;
            fn proven_shape(&mut self, @stage stage: &mut Guided<S>, owner: Owner) -> Option<ShapeId> => pass;
            fn hold_prototype(
                &mut self,
                @stage stage: &mut Guided<S>,
                shape: ShapeId,
                miss: S::Miss,
            ) -> Option<()> => pass;
            fn local_base(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn known_value(&mut self, @stage stage: &mut Guided<S>, owner: Owner) -> Option<GuidedWord<S>> => opt_word;
            fn hoisted(&mut self, @stage stage: &mut Guided<S>, lookup: FieldLookup) -> Option<GuidedWord<S>> => opt_word;
            fn entry_field(&mut self, @stage stage: &mut Guided<S>, lookup: FieldLookup) -> Option<GuidedWord<S>> => opt_word;
            fn field_probe(
                &mut self,
                @stage stage: &mut Guided<S>,
                owner: Owner,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn geometry_read(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn length_read(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn field_entry(
                &mut self,
                @stage stage: &mut Guided<S>,
                owner: Owner,
                @word object: GuidedWord<S>,
                kind: EntryLookup,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn field_get_host(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn private_field(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn field_add(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                @word value: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<()> => pass;
            fn field_store_host(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                @word value: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<()> => pass;
            fn field_store_hinted(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                site: u16,
                @word value: GuidedWord<S>,
                hint: (u32, u16),
                narrow: bool,
            ) -> Option<()> => pass;
            fn field_store_polymorphic(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word object: GuidedWord<S>,
                atom: Atom,
                site: u16,
                @word value: GuidedWord<S>,
                hint: (u32, u16),
            ) -> Option<()> => pass;
            fn sink_store(&mut self, @stage stage: &mut Guided<S>, site: u16, @word value: GuidedWord<S>) -> Option<()> => pass;
            fn entry_slot_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                site: u16,
                @word value: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<()> => pass;
            fn store_admitted(&mut self, @stage stage: &mut Guided<S>, miss: S::Miss) -> Option<()> => pass;
            fn delete_property(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word base: GuidedWord<S>,
                @word key: GuidedWord<S>,
                strict: bool,
                miss: S::Miss,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn index_get_host(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word base: GuidedWord<S>,
                @word key: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
        }
        shared {
            fn plans(&self) -> Self::Plans => pass;
            fn value_fact(&self, register: Register) -> Type => pass;
            fn reads_index_host(&self) -> bool => pass;
        }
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
}

impl<S: ArenaStage, F: ElementFrame<S>> ElementFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn element_store(&mut self, @stage stage: &mut Guided<S>, store: KeyedStore) -> Option<GuidedWord<S>> => opt_word;
            #[cfg(not(stencil_build))]
            fn planned_element(
                &mut self,
                @stage stage: &mut Guided<S>,
                base: Register,
                key: Operand,
            ) -> Option<GuidedWord<S>> => opt_word;
            #[cfg(not(stencil_build))]
            fn planned_element_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                base: Register,
                key: Register,
                value: Register,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn index_free_chain(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn lookup_clear_shape(&mut self, @stage stage: &mut Guided<S>) -> Option<GuidedWord<S>> => opt_word;
            fn addition_records(&mut self, @stage stage: &mut Guided<S>) -> Option<()> => pass;
            fn array_records(&mut self, @stage stage: &mut Guided<S>) -> Option<()> => pass;
            fn tagged_index_word(
                &mut self,
                @stage stage: &mut Guided<S>,
                key: Operand,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn index_key(
                &mut self,
                @stage stage: &mut Guided<S>,
                key: Operand,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn index_offset(
                &mut self,
                @stage stage: &mut Guided<S>,
                key: Operand,
                miss: S::Miss,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn array_store_gate(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word base: GuidedWord<S>,
                @word value: GuidedWord<S>,
                miss: S::Miss,
            ) -> Option<()> => pass;
        }
        shared {
            #[cfg(not(stencil_build))]
            fn named_key(&self, key: Operand) -> Option<Atom> => pass;
            fn general_stores(&self) -> bool => pass;
            fn general_loads(&self) -> bool => pass;
            fn reads_any_backing(&self) -> bool => pass;
            fn typed_values(&self) -> bool => pass;
        }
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
    fn proved_view(
        &mut self,
        stage: &mut Guided<S>,
        object: GuidedWord<S>,
        writable: bool,
    ) -> Option<DenseView<GuidedWord<S>>> {
        self.inner
            .proved_view(stage.inner(), inner::<S>(object), writable)
            .map(|view| map_dense(view, top::<S>))
    }
    fn key_word(&mut self, stage: &mut Guided<S>, key: Operand) -> Option<GuidedWord<S>> {
        let word = self.inner.key_word(stage.inner(), key)?;
        Some((word, self.operand_value(key)))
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
}
