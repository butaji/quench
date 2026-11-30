use super::*;

/// The running frame's environment storage and the environment that holds it, where a staged
/// environment row may read its slots: a captured frame of a non-root function whose every local
/// lives in its environment and whose `arguments` alias no parameter, in a run that holds no
/// environment window. `store` names the slot a write targets, which the function's self binding
/// keeps from the row.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn environment_of(cx: *mut LaneContext, store: Option<u16>)
    -> Option<(*mut quench_runtime::tier_surface::EnvironmentSlots, Value)> {
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return None;
    }
    let storage = super::super::frame_storage_in_lane(cx)?;
    let vm = unsafe { vm(cx) };
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if function.selective_capture_slots.is_some() || aliases_arguments(function)
        || store.is_some_and(|slot| function.is_self_binding_slot(usize::from(slot))) {
        return None;
    }
    Some((std::ptr::from_mut(storage), frame.env))
}

/// Whether a parameter's binding may live in the function's `arguments` object
/// (`mapped_arguments_slot`): a mapped object the function binds. A sloppy function that rebinds a
/// parameter (`var l1`) but never names `arguments` has none.
#[inline(always)]
pub(super) fn aliases_arguments(function: &quench_runtime::bytecode::Function) -> bool {
    function.arguments_slot.is_some() && function.arguments_alias_parameters()
}

/// `EnvironmentReads::slot_read`: slot `slot` of the frame's environment storage where its function
/// keeps that slot there (`Function::local_slot_uses_environment`), as `Vm::load_local_binding`
/// reads it; a binding in its dead zone, or any other function `environment_of` declines, is the
/// general path's.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
pub(super) unsafe fn environment_slot_read(cx: *mut (), slot: u16) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return None;
    }
    let storage = super::super::frame_storage_in_lane(cx)?;
    let vm = unsafe { vm(cx) };
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if !function.local_slot_uses_environment(usize::from(slot)) || aliases_arguments(function) {
        return None;
    }
    let mut stage = Concrete::new(std::ptr::null());
    if let Some(value) = quench_runtime::staged::environment::environment_slot(&mut stage, std::ptr::from_mut(storage) as u64, slot, ()) {
        return Some(Value::from_bits(value));
    }
    // A per-iteration copy shares every slot it does not renew with the slot's owner, which holds it
    // (`EnvironmentSlots::iteration_copy`): one hop, not the general path's binding search.
    vm.environment_slot_ordinary(frame.env, usize::from(slot))
}

/// `EnvironmentReads::slot_write`: the store to slot `slot` of the frame's environment where its function
/// keeps that slot there, as `environment_slot_read` reads it, through the owner of a shared slot past the
/// owner's barrier; `false` (the general path's binding rules) at a binding in its dead zone, the function's
/// own name, or any function `environment_slot_read` declines.
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(never)]
pub(super) unsafe fn environment_slot_write(cx: *mut (), slot: u16, value: Value) -> bool {
    let cx = cx.cast::<LaneContext>();
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return false;
    }
    let vm = unsafe { vm(cx) };
    if vm.with_scope_entered {
        return false;
    }
    let frame = &vm.frames[unsafe { (*cx).frame() }];
    // Only an activation that owns its environment keeps its slots there: an uncaptured frame's
    // `env` is its closure's, whose slot of the same index is another function's binding.
    if !frame.captured || frame.function == quench_runtime::vm::ROOT_FUNCTION_ID {
        return false;
    }
    let function = unsafe { &*(*cx).code }.function(frame.function as usize);
    if !function.local_slot_uses_environment(usize::from(slot)) || aliases_arguments(function)
        || function.is_self_binding_slot(usize::from(slot)) {
        return false;
    }
    let env = frame.env;
    vm.store_environment_slot_ordinary(env, usize::from(slot), value)
}

/// `EnvironmentReads::read`: the storage `environment_of` finds for a read.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn environment_read(cx: *mut ()) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    unsafe { environment_of(cx.cast(), None) }.map(|(storage, _)| storage)
}

/// `EnvironmentReads::write`: the storage `environment_of` finds for a store to `slot`, after the
/// environment's write barrier (`Heap::remember_cell`), as the general store takes it.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn environment_write_storage(cx: *mut (), slot: u16) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots> {
    let (storage, environment) = unsafe { environment_of(cx.cast(), Some(slot)) }?;
    unsafe { vm(cx.cast::<LaneContext>()) }.write_barrier(environment);
    Some(storage)
}

/// The by-name load's binding as the row asks for it: the global `undefined` is a constant; any
/// other is the lane's own read (`GlobalFrame::global_read`) of what its record resolved.
impl<const ACC: u8> quench_runtime::staged::GlobalFrame<Concrete> for LaneFrame<ACC> {
    #[inline(always)]
    fn global_binding(&mut self, _proof: ()) -> GlobalBinding {
        match self.host.and_then(|host| host.name) {
            Some(NameBinding::Undefined) => GlobalBinding::Constant(Value::UNDEFINED),
            _ => GlobalBinding::Dynamic,
        }
    }

    #[inline(always)]
    fn global_constant(&mut self, _stage: &mut Concrete, destination: Register, value: Value) -> Option<()> {
        self.registers.set(destination, value);
        Some(())
    }

    #[inline(always)]
    fn global_read(&mut self, _stage: &mut Concrete, destination: Register, atom: u32, _site: u16, _ty: Type, _proof: ()) -> Option<()> {
        let host = self.host?;
        let Some(NameBinding::Read(read)) = host.name else { return None };
        // SAFETY: the reader was made for the lane context this frame runs in.
        let value = unsafe { (host.read_name)(host.cx, read, atom) }?;
        self.registers.set(destination, value);
        Some(())
    }

    /// `LoadNameTypeof`'s read of the name: the binding's value, where the binding answers it. An
    /// absent name answers nothing, which the row's miss settles (`typeof` reads it as `undefined`).
    #[inline(always)]
    fn global_typeof(&mut self, _stage: &mut Concrete, destination: Register, atom: u32, _site: u16) -> Option<()> {
        let host = self.host?;
        let value = match host.name? {
            NameBinding::Undefined => Value::UNDEFINED,
            // SAFETY: the reader was made for the lane context this frame runs in.
            NameBinding::Read(read) => unsafe { (host.read_name)(host.cx, read, atom) }?,
        };
        self.registers.set(destination, value);
        Some(())
    }
    #[inline(always)]
    fn global_write(&mut self, _stage: &mut Concrete, _source: Register, atom: u32, _site: u16, value: u64, _initialize: bool) -> Option<()> {
        let GlobalStore { cx, hint, store } = self.global_store?;
        // SAFETY: the store was made for the lane context this frame runs in.
        unsafe { store(cx, hint, atom, Value::from_bits(value)) }.then_some(())
    }
}

/// The store of `value` to the global object's own writable data field `atom` that `hint` names
/// (`GlobalFrame::global_write`): it runs no guest code, and `false` where the hint misses.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn global_name_store(cx: *mut (), hint: quench_runtime::vm::FieldCache, atom: u32, value: Value) -> bool {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    vm.hinted_own_field_store_hit(hint, vm.realm.globals, atom, value)
}

impl<const ACC: u8> quench_runtime::staged::PropertyFrame<Concrete> for LaneFrame<ACC> {
    type Plans = LanePlans;

    #[inline(always)]
    fn plans(&self) -> LanePlans {
        LanePlans {
            read: self.plan.filter(|plan| plan.host.is_none() && plan.own.is_none()).map(|plan| (plan.ops, plan.len)),
            own: self.plan.and_then(|plan| plan.own),
            store: self.plan.and_then(|plan| plan.store),
            nested: self.plan.and_then(|plan| plan.nested.map(|(hops, _)| hops)),
            host: self.plan.and_then(|plan| plan.host),
            entry: self.plan.and_then(|plan| plan.entry),
        }
    }

    /// The nested chain's base: the register the record's site names, or the activation's `this`.
    #[inline(always)]
    fn nested_base(&mut self, stage: &mut Concrete, miss: ()) -> Option<u64> {
        let (_, base) = self.plan?.nested?;
        match base.register_index() {
            Some(register) => Some(self.tagged(stage, register)),
            None => self.field_this(stage, miss),
        }
    }

    /// The activation's `this` as the lane holds it: an unbound one (`Value::DELETED`) is no
    /// direct object, so the receiver's record test refuses it with no test of its own.
    #[inline(always)]
    fn field_this(&mut self, _stage: &mut Concrete, _miss: ()) -> Option<u64> { Some(self.this.to_bits()) }

    /// The plain local a `GetField` of a local slot reads (`row_frame`'s `local_object`).
    #[inline(always)]
    fn local_base(&mut self, _stage: &mut Concrete, _slot: u16, _miss: ()) -> Option<u64> { self.local_object }

    /// A direct object's record in the table, or, where the plan runs over any object part
    /// (`RecordPlan::other`), the object part of an array, function or builtin, out of line.
    #[inline(always)]
    fn receiver_record(&mut self, stage: &mut Concrete, _owner: quench_runtime::staged::property::Owner, object: u64, _readable: bool,
        miss: ()) -> Option<quench_runtime::staged::ic::Reached<u64, bool>> {
        if let Some(RecordPlan { word: true, .. }) = self.plan {
            return Some(quench_runtime::staged::ic::Reached::bare(object));
        }
        let Some(RecordPlan { records, other: Some(heap), functions, .. }) = self.plan else {
            if self.trust_this && object == self.this.to_bits() && let Some(records) = quench_runtime::staged::PropertyFrame::object_records(self, stage) {
                return Some(quench_runtime::staged::ic::Reached::bare(quench_runtime::staged::object::object_record_at(stage, records, object & u64::from(u32::MAX))));
            }
            return quench_runtime::staged::property::receiver(stage, self, object, miss);
        };
        // SAFETY: the heap is the lane's, live for the read.
        if functions && let Some(record) = unsafe { &*heap }.heap_reads().function_receiver(Value::from_bits(object)) {
            return Some(quench_runtime::staged::ic::Reached::bare(record as *const quench_runtime::tier_surface::Object as u64));
        }
        if let Some(id) = Value::from_bits(object).direct_object_index() {
            return Some(quench_runtime::staged::ic::Reached::bare(quench_runtime::staged::object::object_record_at(stage, records, u64::from(id))));
        }
        // SAFETY: as above.
        let record = unsafe { &*heap }.heap_reads().held_other_receiver(Value::from_bits(object))?;
        Some(quench_runtime::staged::ic::Reached::bare(record as *const quench_runtime::tier_surface::Object as u64))
    }

    /// `base[key]` past the dense and any-backing reads: the VM's element read at the row's site
    /// (`row_index_read`), which serves a hole, a symbol or string key, a typed or string element.
    #[inline(always)]
    fn index_get_host(&mut self, _stage: &mut Concrete, base: u64, key: u64, _miss: ()) -> Option<u64> {
        let steps = self.elements?;
        // SAFETY: the steps were made for the lane context this frame runs in.
        (steps.read)(steps.context, steps.site, Value::from_bits(base), Value::from_bits(key)).map(Value::to_bits)
    }

    /// The intrinsic geometry getter of `atom` on the receiver `object` (`geometry_read_in_lane`).
    #[inline(always)]
    fn geometry_read(&mut self, _stage: &mut Concrete, object: u64, atom: u32, _miss: ()) -> Option<u64> {
        let steps = self.geometry?;
        // SAFETY: the steps were made for the lane context this frame runs in.
        (steps.geometry)(steps.context, Value::from_bits(object), atom).map(Value::to_bits)
    }

    /// The `length` of a receiver that is no array or string (`length_read`).
    #[inline(always)]
    fn length_read(&mut self, _stage: &mut Concrete, object: u64, _miss: ()) -> Option<u64> {
        let steps = self.geometry?;
        // SAFETY: as `geometry_read`.
        (steps.length)(steps.context, Value::from_bits(object)).map(Value::to_bits)
    }

    /// The VM's entry lookup of `kind` for `object` (`EntryReads`): the polymorphic, hashed, holder
    /// or inherited answer at the row's site, which the row's record keeps as its hint where it does.
    #[inline(always)]
    fn field_entry(&mut self, _stage: &mut Concrete, _owner: quench_runtime::staged::property::Owner, object: u64,
        kind: quench_runtime::staged::property::EntryKind, _miss: ()) -> Option<u64> {
        use quench_runtime::staged::property::EntryKind;
        let entries = self.entries?;
        // The row names the lookup its own `kind` reads, so each runs as a direct call the
        // compiler can inline into the row: an erased call per field read costs more than the hit.
        // SAFETY: the context is the lane context this frame runs in, and `site` its live record.
        let cx = entries.context.cast::<LaneContext>();
        let object = Value::from_bits(object);
        let value = match kind {
            EntryKind::Polymorphic => super::super::polymorphic_entry(cx, entries.site, object),
            EntryKind::Hashed => super::super::hashed_entry(cx, entries.site, object),
            EntryKind::Holder => super::super::holder_entry(cx, entries.site, object),
            EntryKind::Inherited => super::super::inherited_entry(cx, entries.site, object),
        };
        value.map(Value::to_bits)
    }

    /// The VM's own-field store of `value` to `atom` through `site` (`LaneHelper::FieldSet`): the
    /// form hint it leaves is the record's, which the row writes once the store completes.
    #[inline(always)]
    fn field_store_host(&mut self, _stage: &mut Concrete, object: u64, atom: u32, site: u16, value: u64, _miss: ()) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        // An unbound `this` is no object: the store leaves to the general path.
        if object.is_deleted() { return None; }
        let value = Value::from_bits(value);
        match self.plan.and_then(|plan| plan.store)? {
            quench_runtime::staged::property::StorePlan::Layout { .. } | quench_runtime::staged::property::StorePlan::Hinted { .. } => {
                self.stored = Some((stores.own)(stores.context, object, atom, site, value)?);
                Some(())
            }
            quench_runtime::staged::property::StorePlan::Host => (stores.general)(stores.context, object, atom, site, value).then_some(()),
            _ => None,
        }
    }

    /// The store through the record's hint, tracked or narrow (`StorePlan::Hinted`).
    #[inline(always)]
    fn field_store_hinted(&mut self, _stage: &mut Concrete, object: u64, atom: u32, _site: u16, value: u64,
        hint: (u32, u16), narrow: bool) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() { return None; }
        let hint = quench_runtime::vm::FieldCache::own(hint.0, hint.1);
        (stores.hinted)(stores.context, object, atom, Value::from_bits(value), hint, narrow).then_some(())
    }

    /// The store through the record's hint, the site's polymorphic entries, or the proved add
    /// (`StorePlan::Polymorphic`); the entry a polymorphic store hit is the record's hint.
    #[inline(always)]
    fn field_store_polymorphic(&mut self, _stage: &mut Concrete, object: u64, atom: u32, site: u16, value: u64,
        hint: (u32, u16)) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() { return None; }
        let value = Value::from_bits(value);
        let hint = quench_runtime::vm::FieldCache::own(hint.0, hint.1);
        if (stores.hinted_own)(stores.context, object, atom, value, hint) { return Some(()); }
        if let Some(own) = (stores.polymorphic)(stores.context, object, atom, site, value) {
            self.stored = Some(own);
            return Some(());
        }
        (stores.proved)(stores.context, object, atom, site, value).then_some(())
    }

    /// The VM's add of `value` to `atom` of `object` through `site` (`LaneHelper::FieldAdd`): the
    /// proved add, else the cached one; a refused add leaves to the general path.
    #[inline(always)]
    fn field_add(&mut self, _stage: &mut Concrete, object: u64, atom: u32, site: u16, value: u64, _miss: ()) -> Option<()> {
        let stores = self.stores?;
        let object = Value::from_bits(object);
        if object.is_deleted() { return None; }
        let value = Value::from_bits(value);
        let added = (stores.proved)(stores.context, object, atom, site, value)
            || (stores.primary)(stores.context, object, atom, site, value);
        added.then_some(())
    }

    /// The VM's Math call of `callee` on the first `count` of `arguments` (`MathCalls`), which a
    /// Math row runs past its field read; a callee or argument the VM does not compute leaves
    /// the call to its record.
    #[inline(always)]
    fn math_call(&mut self, _stage: &mut Concrete, callee: u64, arguments: [u64; 2], count: usize) -> Option<u64> {
        let MathCalls { context, call } = self.math?;
        let arguments = [Value::from_bits(arguments[0]), Value::from_bits(arguments[1])];
        call(context, Value::from_bits(callee), &arguments[..count]).map(Value::to_bits)
    }

    /// The VM's own-field store of `value` to `atom` on `this` through `site` (`FieldStores`'s
    /// `sink`), the store a sinking read makes after its read; an unbound `this` leaves it to the
    /// general path.
    #[inline(always)]
    fn sink_store(&mut self, _stage: &mut Concrete, atom: u32, site: u16, value: u64) -> Option<()> {
        let stores = self.stores?;
        if self.this.is_deleted() { return None; }
        (stores.sink)(stores.context, self.this, atom, site, Value::from_bits(value)).then_some(())
    }

    #[inline(always)]
    fn delete_property(&mut self, _stage: &mut Concrete, base: u64, key: u64, _strict: bool, _miss: ()) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: the deleter was made for the lane context this frame runs in.
        let deleted = unsafe { (host.delete)(host.cx, Value::from_bits(base), Value::from_bits(key)) }?;
        Some((deleted.to_bits(), Boxing::Value))
    }

    /// The live object record table, which an `instanceof` walk and a planned read address.
    #[inline(always)]
    fn object_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        if let Some(plan) = self.plan { return Some(plan.records); }
        let Decisions { context, records, .. } = self.decisions?;
        records(context)
    }
}

impl<const ACC: u8> quench_runtime::staged::ElementFrame<Concrete> for LaneFrame<ACC> {
    /// The array records of the heap an element row reads (`row_frame` binds it).
    #[inline(always)]
    fn array_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        // SAFETY: the heap is the lane's, live for the row.
        // The live table: a direct array receiver proves it reserved, and any other receiver
        // leaves at the access's family test before it is addressed.
        self.heap.map(|heap| unsafe { &*heap }.heap_reads().live_array_records() as u64)
    }

    /// The VM's element store at the row's site (`row_index_write`): an added element, a hole, a
    /// typed or string-keyed store, a symbol or a plain index property. A refusal leaves to `miss`.
    #[inline(always)]
    fn index_set_host(&mut self, _stage: &mut Concrete, base: u64, key: u64, value: u64, _miss: ()) -> Option<()> {
        let steps = self.elements?;
        // SAFETY: as `index_get_host`.
        (steps.write)(steps.context, steps.site, Value::from_bits(base), Value::from_bits(key), Value::from_bits(value))
            .then_some(())
    }

    /// The lane keeps no views: a read takes the element of any backing in place.
    #[inline(always)]
    fn reads_any_backing(&self) -> bool { true }

    /// The lane's registers hold values: a typed element reads as `Value::number` encodes it.
    #[inline(always)]
    fn typed_values(&self) -> bool { true }

    /// The array a proof of the lane's span gives (`proof_span`), where the row is one a proof names;
    /// `None` where the slot does not prove the array, which proves it on the access's own check.
    #[inline(always)]
    fn proved_view(&mut self, _stage: &mut Concrete, base: Register, writable: bool) -> Option<quench_runtime::staged::elements::DenseView<u64>> {
        let (context, span) = self.element_span?;
        let object = self.read_value(base);
        // SAFETY: the context and its proofs are the running lane's, live for the row.
        let (values, length) = unsafe { span(context, base, object, writable) }?;
        Some(quench_runtime::staged::elements::DenseView { values: values.as_ptr() as u64, length: length as u64, packed: false, within: false, double: None, uncounted: false })
    }

    /// The typed view of `base` for the element kind the site observed (`TYPED_KIND_SITES`): the view
    /// proof's loads, which leave to the host path (`row_index_read_miss`, `row_index_write`) where
    /// they fail. A row with no typed site keeps no view, as before.
    #[inline(always)]
    fn kept_view(&mut self, _stage: &mut Concrete, base: u64, writable: bool) -> Option<quench_runtime::staged::element_rows::ElementView<u64>> {
        let (native, directory) = self.typed?;
        let access = quench_runtime::staged::typed_view::ViewAccess { kind: Some(native), writable };
        quench_runtime::staged::typed_view::concrete_typed_access(directory, Value::from_bits(base), access)
            .map(quench_runtime::staged::element_rows::ElementView::Typed)
    }

    /// The array's write barrier admits `value` unlogged (`Heap::array_store_unlogged`).
    #[inline(always)]
    fn array_store_gate(&mut self, _stage: &mut Concrete, base: u64, value: u64, _miss: ()) -> Option<()> {
        // SAFETY: as `array_records`.
        let heap = unsafe { &*self.heap? }.heap_reads();
        heap.array_store_unlogged(Value::from_bits(base), Value::from_bits(value)).then_some(())
    }
}
