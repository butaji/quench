//! The lane frame's property and element hosts: `PropertyFrame` and `ElementFrame`.

use quench_runtime::staged::Arenas;
use super::*;

impl<const ACC: u8, const MODE: u8> quench_runtime::staged::PropertyFrame<Concrete> for LaneFrame<ACC, MODE> {
    type Plans = LanePlans;

    #[inline(always)]
    fn plans(&self) -> LanePlans {
        LanePlans {
            read: self
                .plan
                .filter(|plan| plan.host.is_none() && plan.own.is_none())
                .map(|plan| (plan.ops, plan.len)),
            own: self.plan.and_then(|plan| plan.own),
            store: self.plan.and_then(|plan| plan.store),
            nested: self.plan.and_then(|plan| plan.nested.map(|(hops, _)| hops)),
            host: self.plan.and_then(|plan| plan.host),
            entry: self.plan.and_then(|plan| plan.entry),
        }
    }

    /// The nested chain's base: the register the record's site names, or the activation's `this`.
    #[inline(always)]
    fn nested_base(&mut self, stage: &mut Concrete<Arenas>, miss: ()) -> Option<u64> {
        let (_, base) = self.plan?.nested?;
        match base.register_index() {
            Some(register) => Some(self.tagged(stage, register)),
            None => self.field_this(stage, miss),
        }
    }

    /// The activation's `this` as the lane holds it: an unbound one (`Value::DELETED`) is no
    /// direct object, so the receiver's record test refuses it with no test of its own.
    #[inline(always)]
    fn field_this(&mut self, _stage: &mut Concrete<Arenas>, _miss: ()) -> Option<u64> {
        Some(self.this.to_bits())
    }

    /// The plain local a `GetField` of a local slot reads (`row_frame`'s `local_object`).
    #[inline]
    fn local_base(&mut self, _stage: &mut Concrete<Arenas>, _slot: u16, _miss: ()) -> Option<u64> {
        self.local_object
    }

    /// A direct object's record in the table, or, where the plan runs over any object part
    /// (`RecordPlan::other`), the object part of an array, function or builtin, out of line.
    #[inline(always)]
    fn receiver_record(
        &mut self,
        stage: &mut Concrete<Arenas>,
        _owner: quench_runtime::staged::property::Owner,
        object: u64,
        _readable: bool,
        miss: (),
    ) -> Option<quench_runtime::staged::ic::Reached<u64, bool>> {
        if let Some(RecordPlan { word: true, .. }) = self.plan {
            return Some(quench_runtime::staged::ic::Reached::bare(object));
        }
        let Some(RecordPlan {
            other: Some(heap),
            functions,
            ..
        }) = self.plan
        else {
            return self.undivided_receiver(stage, object, miss);
        };
        if functions && let Some(reached) = Self::function_receiver_of(heap, object) {
            return Some(reached);
        }
        if let Some(id) = Value::from_bits(object).direct_object_index() {
            return Some(quench_runtime::staged::ic::Reached::bare(
                quench_runtime::staged::object::object_record_at(stage, u64::from(id)),
            ));
        }
        // SAFETY: as above.
        let record = unsafe { &*heap }
            .heap_reads()
            .held_other_receiver(Value::from_bits(object))?;
        Some(quench_runtime::staged::ic::Reached::bare(
            record as *const quench_runtime::tier_surface::Object as u64,
        ))
    }

    /// Element rows keep no host step on `LaneFrame`: both reads and writes miss to their miss siblings.
    #[inline]
    fn reads_index_host(&self) -> bool {
        false
    }

    /// The intrinsic geometry getter of `atom` on the receiver `object` (`geometry_read_in_lane`).
    #[inline(always)]
    fn geometry_read(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        atom: Atom,
        _miss: (),
    ) -> Option<u64> {
        let steps = self.geometry?;
        geometry_read_in_lane(unsafe { vm(steps.context) }, Value::from_bits(object), atom)
            .map(Value::to_bits)
    }

    /// The `length` of a receiver that is no array or string (`length_read`).
    #[inline(always)]
    fn length_read(&mut self, _stage: &mut Concrete<Arenas>, object: u64, _miss: ()) -> Option<u64> {
        let steps = self.geometry?;
        length_read(unsafe { vm(steps.context) }, Value::from_bits(object)).map(Value::to_bits)
    }

    /// The VM's entry lookup of `kind` for `object` (`EntryReads`): the polymorphic, hashed, holder
    /// or inherited answer at the row's site, which the row's record keeps as its hint where it does.
    #[inline(always)]
    fn field_entry(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _owner: quench_runtime::staged::property::Owner,
        object: u64,
        kind: quench_runtime::staged::property::EntryLookup,
        _miss: (),
    ) -> Option<u64> {
        use quench_runtime::staged::property::EntryLookup;
        let entries = self.entries?;
        // The row names the lookup its own `kind` reads, so each runs as a direct call the
        // compiler can inline into the row: an erased call per field read costs more than the hit.
        // SAFETY: the context is the lane context this frame runs in, and `site` its live record.
        let cx = entries.context;
        let object = Value::from_bits(object);
        let value = match kind {
            EntryLookup::Polymorphic => super::super::polymorphic_entry(cx, entries.site, object),
            EntryLookup::Hashed => super::super::hashed_entry(cx, entries.site, object),
            EntryLookup::Holder => super::super::holder_entry(cx, entries.site, object),
            EntryLookup::Inherited => super::super::inherited_entry(cx, entries.site, object),
        };
        value.map(Value::to_bits)
    }

    /// The VM's own-field store of `value` to `atom` through `site` (`LaneHelper::FieldSet`): the
    /// form hint it leaves is the record's, which the row writes once the store completes.
    #[inline(always)]
    fn field_store_host(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        atom: Atom,
        site: u16,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        // An unbound `this` is no object: the store leaves to the general path.
        if object.is_deleted() {
            return None;
        }
        let value = Value::from_bits(value);
        match self.plan.and_then(|plan| plan.store)? {
            quench_runtime::staged::property::StorePlan::Layout { .. }
            | quench_runtime::staged::property::StorePlan::Hinted { .. } => {
                self.stored = Some(field_own_store(stores.context, object, site, value)?);
                Some(())
            }
            quench_runtime::staged::property::StorePlan::Host => {
                field_general_store(stores.context, object, atom, site, value).then_some(())
            }
            _ => None,
        }
    }

    /// The array's barrier for a store into its own fields (`StorePlan::Cell`): the array records'
    /// log, as an element store's (`array_store_gate`).
    #[inline(always)]
    fn cell_store_gate(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        let heap = unsafe { &*self.plan?.other? }.heap_reads();
        heap.array_store_unlogged(Value::from_bits(object), Value::from_bits(value))
            .then_some(())
    }

    /// The store through the record's hint, tracked or narrow (`StorePlan::Hinted`).
    #[inline(always)]
    fn field_store_hinted(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        _site: u16,
        value: u64,
        hint: (u32, u16),
        narrow: bool,
    ) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() {
            return None;
        }
        let hint = quench_runtime::vm::FieldCache::own(hint.0, quench_rows::SlotIndex::from_word(u32::from(hint.1)));
        field_hinted_store(
            stores.context,
            object,
            Value::from_bits(value),
            hint,
            narrow,
        )
        .then_some(())
    }

    /// The store through the record's hint, the site's polymorphic entries, or the proved add
    /// (`StorePlan::Polymorphic`); the entry a polymorphic store hit is the record's hint.
    #[inline(always)]
    fn field_store_polymorphic(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        atom: Atom,
        site: u16,
        value: u64,
        hint: (u32, u16),
    ) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() {
            return None;
        }
        let value = Value::from_bits(value);
        let hint = quench_runtime::vm::FieldCache::own(hint.0, quench_rows::SlotIndex::from_word(u32::from(hint.1)));
        if super::hosts::field_hinted_own_store(stores.context, object, value, hint) {
            return Some(());
        }
        if let Some(own) =
            super::hosts::field_polymorphic_store(stores.context, object, site, value)
        {
            self.stored = Some(own);
            return Some(());
        }
        super::hosts::field_proved_store(stores.context, stores.typed, object, atom, site, value).then_some(())
    }

    /// The VM's add of `value` to `atom` of `object` through `site` (`LaneHelper::FieldAdd`): the
    /// proved add, else the cached one; a refused add leaves to the general path.
    #[inline(always)]
    fn field_add(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        object: u64,
        atom: Atom,
        site: u16,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() {
            return None;
        }
        let value = Value::from_bits(value);
        let added = super::hosts::field_proved_store(stores.context, stores.typed, object, atom, site, value)
            || super::hosts::field_primary_store(stores.context, stores.typed, object, atom, site, value);
        added.then_some(())
    }

    /// The VM's Math call of `callee` on the first `count` of `arguments` (`MathCalls`), which a
    /// Math row runs past its field read; a callee or argument the VM does not compute leaves
    /// the call to its record.
    #[inline(always)]
    fn math_call(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        callee: u64,
        arguments: [u64; 2],
        count: usize,
    ) -> Option<u64> {
        let math = self.math?;
        let arguments = [
            Value::from_bits(arguments[0]),
            Value::from_bits(arguments[1]),
        ];
        math.call(Value::from_bits(callee), &arguments[..count])
            .map(Value::to_bits)
    }

    /// The VM's own-field store of `value` on `this` through `site` (`FieldStores`'s
    /// `sink`), the store a sinking read makes after its read; an unbound `this` leaves it to the
    /// general path.
    #[inline(always)]
    fn sink_store(&mut self, _stage: &mut Concrete<Arenas>, site: u16, value: u64) -> Option<()> {
        let stores = self.stores?;
        if self.this.is_deleted() {
            return None;
        }
        super::hosts::field_sink_store(stores.context, self.this, site, Value::from_bits(value))
            .then_some(())
    }

    #[inline(always)]
    fn delete_property(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        base: u64,
        key: u64,
        _strict: bool,
        _miss: (),
    ) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: the deleter was made for the lane context this frame runs in.
        let deleted = unsafe {
            super::lane_values::delete_value_in_lane(
                host.cx,
                Value::from_bits(base),
                Value::from_bits(key),
            )
        }?;
        Some((deleted.to_bits(), Boxing::Value))
    }
}

impl<const ACC: u8, const MODE: u8> quench_runtime::staged::ElementFrame<Concrete> for LaneFrame<ACC, MODE> {
    /// The array records of the heap an element row reads (`row_frame` binds it).
    #[inline(always)]
    fn array_records(&mut self, stage: &mut Concrete<Arenas>) -> Option<()> {
        // A span replaces the per-access proof. Additions still need the live record.
        if self.element_span.is_some() {
            return None;
        }
        self.addition_records(stage)
    }

    #[inline(always)]
    fn addition_records(&mut self, stage: &mut Concrete<Arenas>) -> Option<()> {
        // SAFETY: the heap is the lane's, live for the row.
        // The live table: a direct array receiver proves it reserved, and any other receiver
        // leaves at the access's family test before it is addressed.
        self.element_heap()
            .map(|heap| unsafe { &*heap }.heap_reads().live_array_records() as u64)
    }

    /// The object records of the same heap, where a direct object's elements live.
    #[inline(always)]
    fn indexed_object_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        // SAFETY: as in `array_records`.
        self.element_heap()
            .map(|heap| unsafe { &*heap }.heap_reads().live_object_records() as u64)
    }

    /// The held index-free chain proof's word (`heap::index_free_chain_link_address`).
    #[inline(always)]
    fn index_free_chain(&mut self, _stage: &mut Concrete<Arenas>) -> Option<u64> {
        Some(quench_runtime::tier_surface::index_free_chain_link())
    }

    /// The row rests on the ordinary-elements proof its quickening took (`FLAG_ORDINARY`).
    #[inline(always)]
    fn rests_on_ordinary(&self) -> bool {
        self.rests_ordinary
    }

    /// The lane keeps no views: a read takes the element of any backing in place.
    #[inline]
    fn reads_any_backing(&self) -> bool {
        true
    }

    /// The lane's registers hold values: a typed element reads as `Value::number` encodes it.
    #[inline]
    fn typed_values(&self) -> bool {
        true
    }

    /// The array a proof of the lane's span gives (`proof_span`), where the row is one a proof names (`FLAG_SET`);
    /// `None` where the slot does not prove the array, which the protocol row then checks.
    #[inline(always)]
    fn proved_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        (base, object): (Register, u64),
        writable: bool,
    ) -> Option<quench_runtime::staged::elements::DenseView<u64>> {
        let cx = self.element_span?;
        let object = Value::from_bits(object);
        // SAFETY: the context and its proofs are the running lane's, live for the row.
        let (values, length, origin) =
            unsafe { super::super::proof_span(cx.cast(), base, object, writable) }?;
        Some(quench_runtime::staged::elements::DenseView {
            values: values.as_ptr() as u64,
            length: length as u64,
            packed: false,
            within: false,
            double: None,
            uncounted: false,
            origin: Some(u64::from(origin)),
        })
    }

    /// The typed view of `base` for the element kind the site observed (`TYPED_KIND_SITES`): the view
    /// proof's loads, which leave to the host path (the general step, `row_index_write`) where
    /// they fail. A row with no typed site keeps no view, as before.
    #[inline(always)]
    fn kept_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        base: u64,
        writable: bool,
    ) -> Option<quench_runtime::staged::element_rows::ElementView<u64>> {
        let (native, directory) = self.typed?;
        let access = quench_runtime::staged::typed_view::ViewAccess {
            kind: Some(native),
            writable,
        };
        quench_runtime::staged::typed_view::concrete_typed_access(
            directory,
            Value::from_bits(base),
            access,
        )
        .map(quench_runtime::staged::element_rows::ElementView::Typed)
    }

    /// The array's write barrier admits `value` unlogged (`Heap::array_store_unlogged`).
    #[inline(always)]
    fn array_store_gate(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        base: u64,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        let value = Value::from_bits(value);
        // The span establishes the record family. Only a reference needs its mark bit.
        if self.element_span.is_some() && !value.is_heap() {
            return Some(());
        }
        // SAFETY: as `array_records`.
        let heap = unsafe { &*self.element_heap()? }.heap_reads();
        heap.array_store_unlogged(Value::from_bits(base), value)
            .then_some(())
    }
}

impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    /// The heap an element row addresses: the lane's own (`heap`), or, in an operator row, the heap of its lane
    /// context, which the operator row keeps no `heap` for (its reads take the register file).
    #[inline(always)]
    fn element_heap(&self) -> Option<*const Vm> {
        if const { MODE == MODE_OPERATOR } {
            // SAFETY: the running lane's context, live for the row's step.
            Some(unsafe { vm(self.host?.cx) } as *const Vm)
        } else {
            self.heap
        }
    }

    /// The function record of `object` a plan that starts from functions reads first (`function_receiver`).
    #[inline(always)]
    fn function_receiver_of(
        heap: *const Vm,
        object: u64,
    ) -> Option<quench_runtime::staged::ic::Reached<u64, bool>> {
        // SAFETY: the heap is the lane's, live for the read.
        unsafe { &*heap }
            .heap_reads()
            .function_receiver(Value::from_bits(object))
            .map(|record| {
                quench_runtime::staged::ic::Reached::bare(
                    record as *const quench_runtime::tier_surface::Object as u64,
                )
            })
    }

    /// The receiver of a row whose plan divides no objects: a trusted `this`'s direct record, else the
    /// property stage's own receiver (`property::receiver`).
    #[inline(always)]
    fn undivided_receiver(
        &mut self,
        stage: &mut Concrete<Arenas>,
        object: u64,
        miss: (),
    ) -> Option<quench_runtime::staged::ic::Reached<u64, bool>> {
        if self.trust_this && object == self.this.to_bits() {
            return Some(quench_runtime::staged::ic::Reached::bare(
                quench_runtime::staged::object::object_record_at(stage, object & u64::from(u32::MAX)),
            ));
        }
        quench_runtime::staged::property::receiver(stage, object, miss)
    }
}
