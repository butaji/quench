use super::*;

impl RecordPlan {
    /// The own-field store of the hint `(layout, slot)`: one compare of the record's layout id,
    /// whose entry names the storage form (`StorePlan::Layout`); what it refuses is the VM's.
    #[inline(always)]
    pub(crate) fn own_store(layout: u32, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        use quench_runtime::staged::property::{StoreJoin, StorePlan};
        let none = IcOp::GuardLayout(layout);
        let store = StorePlan::Layout { id: layout, slot, join: StoreJoin::Host };
        Self { ops: [none, none], len: 0, records, other: None, word: false, store: Some(store), functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// The store the hint `(layout, slot)` proves for a tracked (`narrow` false) or narrow store
    /// (`StorePlan::Hinted`), a refusal leaving to the VM's own-field store.
    #[inline(always)]
    pub(crate) fn own_hinted(layout: u32, slot: u16, records: u64, narrow: bool) -> Self {
        use quench_runtime::staged::property::{StoreJoin, StorePlan};
        let store = StorePlan::Hinted { id: layout, slot, narrow, join: StoreJoin::Host };
        Self { store: Some(store), ..Self::own_store(layout, slot, records) }
    }

    /// The store the hint `(layout, slot)` and the site's polymorphic entries prove
    /// (`StorePlan::Polymorphic`).
    #[inline(always)]
    pub(crate) fn own_polymorphic(layout: u32, slot: u16, records: u64) -> Self {
        let store = quench_runtime::staged::property::StorePlan::Polymorphic { id: layout, slot };
        Self { store: Some(store), ..Self::own_store(layout, slot, records) }
    }

    /// The general cached write of a public name (`StorePlan::Host`): the VM's cached store or
    /// add, which a refusal leaves to the lane's general store.
    #[inline(always)]
    pub(crate) fn general_store(records: u64) -> Self {
        Self { store: Some(quench_runtime::staged::property::StorePlan::Host), ..Self::own_store(0, 0, records) }
    }

    /// The adding store of a named store record whose site may add its property (`StorePlan::Add`):
    /// the VM's proved or cached add completes it (`PropertyFrame::field_add`).
    #[inline(always)]
    pub(crate) fn own_add() -> Self {
        Self { store: Some(quench_runtime::staged::property::StorePlan::Add), ..Self::own_store(0, 0, 0) }
    }

    /// The read of a string receiver through a `String.prototype` hint whose operands are
    /// `watch` and `value` (`IcOp::HeldString`), from the receiver's word.
    #[inline(always)]
    pub(crate) fn held_string(watch: u64, value: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::HeldString { watch, value };
        Self { ops: [held, held], len: 1, records: 0, other: None, word: true, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// The read of a number receiver through a `Number.prototype` hint whose operands are `watch`
    /// and `value` (`IcOp::HeldNumber`), from the receiver's word.
    #[inline(always)]
    pub(crate) fn held_number(watch: u64, value: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let held = IcOp::HeldNumber { watch, value };
        Self { ops: [held, held], len: 1, records: 0, other: None, word: true, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }

    /// The own field a getter's hint returns (`IcOp::GetterOwn`), over the object records the lane
    /// bound: the receiver's layout `guard`, the watch on its prototype and the slot `slot`.
    #[inline(always)]
    pub(crate) fn getter(guard: u64, watch: u64, slot: u16, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let read = IcOp::GetterOwn { guard, watch, slot };
        Self { ops: [read, read], len: 1, records, other: None, word: false, store: None, functions: false, nested: None, host: None, entry: None, own: None }
    }
}

impl RecordPlan {
    /// The nested read `a.b.c` of two own hops: `first` the record's hint (the layout and slot
    /// of the first object), `second` the site's entry for the intermediate object, each with the
    /// storage form its site fixed, and `base` the base the first hop reads. One shape compare and
    /// one slot load per hop.
    #[inline(always)]
    pub(crate) fn nested(first: (u32, u16, Form), second: (u32, u16, Form), base: quench_runtime::bytecode::FieldBase,
        records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let none = IcOp::GuardLayout(first.0);
        let hops = [(IcOp::GuardShape(first.0), first.1, first.2), (IcOp::GuardShape(second.0), second.1, second.2)];
        Self { ops: [none, none], len: 0, records, other: None, word: false, store: None, functions: false,
            nested: Some((hops, base)), host: None, entry: None, own: None }
    }

    /// `nested` whose second hop is the intermediate object's layout id `layout` in the fixed `form`
    /// (`IcOp::GuardFormed`): one compare of the record's own word proves its shape and form, so the hop
    /// reads its slot untested (`requicken_nested` stamped the id).
    #[inline(always)]
    pub(crate) fn nested_formed(first: (u32, u16, Form), (layout, slot, form): (u32, u16, Form),
        base: quench_runtime::bytecode::FieldBase, records: u64) -> Self {
        use quench_runtime::staged::ic::IcOp;
        let none = IcOp::GuardLayout(first.0);
        let bits = if matches!(form, Form::Packed) { quench_runtime::value_vec::INLINE_FORM } else { 0 };
        let hops = [(IcOp::GuardShape(first.0), first.1, first.2), (IcOp::GuardFormed { id: layout, form: bits }, slot, form)];
        Self { ops: [none, none], len: 0, records, other: None, word: false, store: None, functions: false,
            nested: Some((hops, base)), host: None, entry: None, own: None }
    }

    /// A read the frame's host answers (`plan`, a `FieldPlan::Geometry` or `FieldPlan::Length`):
    /// no record is addressed, so the plan's operands are the receiver's word alone.
    #[inline(always)]
    pub(crate) fn host_read(plan: quench_runtime::staged::property::FieldPlan<'static>) -> Self {
        let none = quench_runtime::staged::ic::IcOp::GuardShape(0);
        Self { ops: [none, none], len: 0, records: 0, other: None, word: false, store: None, functions: false, nested: None, host: Some(plan), entry: None, own: None }
    }
}

/// The plans a lane frame holds: the record's own read, its store, its nested chain, or its host read, or none.
#[derive(Clone, Copy)]
pub(crate) struct LanePlans {
    pub(super) read: Option<([quench_runtime::staged::ic::IcOp<'static>; 2], usize)>,
    pub(super) store: Option<quench_runtime::staged::property::StorePlan<'static>>,
    pub(super) nested: Option<[(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2]>,
    pub(super) host: Option<quench_runtime::staged::property::FieldPlan<'static>>,
    pub(super) entry: Option<quench_runtime::staged::property::EntryKind>,
    pub(super) own: Option<(u32, u16)>,
}

impl quench_runtime::staged::property::PlanSource for LanePlans {
    #[inline(always)]
    fn field_plan(&self, _lookup: quench_runtime::bytecode::FieldLookup) -> Option<quench_runtime::staged::property::FieldPlan<'_>> {
        if let Some(host) = self.host { return Some(host); }
        use quench_runtime::staged::property::FieldPlan;
        if let Some((layout, slot)) = self.own { return Some(FieldPlan::Own { layout, slot }); }
        match (self.read.as_ref(), self.entry) {
            (Some((ops, len)), Some(entry)) if *len > 0 => Some(FieldPlan::Hinted { ops: &ops[..*len], entry }),
            (_, Some(entry)) => Some(FieldPlan::Entry(entry)),
            (read, None) => read.map(|(ops, len)| FieldPlan::Ops(&ops[..*len])),
        }
    }
    /// A nested read's two own hops, as the record holds them.
    #[inline(always)]
    fn nested_hops(&self) -> Option<[(quench_runtime::staged::ic::IcOp<'static>, u16, Form); 2]> { self.nested }
    #[inline(always)]
    fn store_plan(&self, _site: u16) -> Option<quench_runtime::staged::property::StorePlan<'_>> {
        // The VM's own-field hit completes what the layout store refuses (`StoreJoin::Host`), and
        // the VM's adds complete an add record's store (`StorePlan::Add`).
        self.store
    }
}

impl<const ACC: u8> LaneFrame<ACC> {
    /// A frame for an operation that reads no `this`.
    #[inline(always)]
    pub(crate) fn new(registers: Registers, view: Carried) -> Self {
        Self { registers, view, accumulated: NO_ACCUMULATOR, this: Value::DELETED, trust_this: false, locals: None, host: None, captures: None, decisions: None,
            capture_slots: None, heap: None, frame_this: None, arguments: None, kept_binding: None, kept: 0, scope: None, environment: None, global_store: None, binary: None, unary: None, names: None, gc_values: None, clones: None, cleanups: None, string_cases: None, callee: None, globals: None, memory: None, memories: None, element_span: None, vectors: None, reads: Reads::NONE, window: None, plan: None, local_object: None, elements: None, geometry: None, stores: None, stored: None, typed: None, math: None, entries: None, wasm_return: None, raw_result: false, operands_int: false, suspends: None, entry: None, call: None, returns: None }
    }

    /// A frame whose allocation and deletion rows make their values in the lane context `cx`.
    #[inline(always)]
    pub(super) fn hosted(registers: Registers, view: Carried, cx: *mut LaneContext) -> Self {
        let host = LaneHost { cx: cx.cast(), allocate: lane_allocation, define: define_element_in_lane, delete: delete_value_in_lane,
            read_name: name_value_in_lane, type_of: type_of_in_lane, typeof_name: typeof_string_in_lane,
            set_name: set_function_name_in_lane, kept_values: kept_values, name: None,
            object_like: object_like_in_lane, awaits: AwaitSource::of(),
            constant_fields: constant_fields_value };
        Self { host: Some(host), ..Self::new(registers, view) }
    }

    /// This frame running a by-name load whose record resolved its name to `binding`.
    #[inline(always)]
    pub(super) fn named(mut self, binding: NameBinding) -> Self {
        if let Some(host) = self.host.as_mut() {
            host.name = Some(binding);
        }
        self
    }

    /// A frame that may read and write the activation's local slots.
    #[inline(always)]
    pub(super) fn with_locals(registers: Registers, view: Carried, this: Value,
        locals: *mut Value, len: usize) -> Self {
        Self { registers, view, this, locals: Some((locals, len)), host: None, captures: None, decisions: None,
            ..Self::new(registers, view) }
    }
}

/// The field reads a planned named read runs over the running lane's record: the cached read of
/// a site, the private field of a record, and the private store.
impl<const ACC: u8> LaneFrame<ACC> {
    /// The value of `register` as a row reads it (`Frame::read`), typed: a proven int32 operand
    /// (`operands_int`) is its value half re-tagged as a constant, so the staged row's tag tests fold;
    /// the carried accumulator stands for field B, the one register a single-operand row reads, and a
    /// row that reads several (one with heap records) reads the file, which every producer writes.
    #[inline(always)]
    pub(super) fn read_value(&self, register: Register) -> Value {
        if self.operands_int { return Value::integer(self.registers.get(register).to_bits() as u32 as i32); }
        if self.heap.is_some() || register != self.accumulated { return self.registers.get(register); }
        read::<ACC, ACC_B>(self.registers, register, self.view)
    }

    /// `cached_read` of a read whose private name, if any, has the private-name site
    /// `private_site` (`private_slot`); `0` for none, which reads it uncached.
    #[inline(always)]
    pub(crate) fn cached_read(
        cx: *mut LaneContext,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        private_site: usize,
    ) -> Option<Value> {
        let probe = {
            let vm = unsafe { vm(cx) };
            // A string's own `length`, which its chain never shadows, as a tokenizer's
            // `this.input.length` reads: no cache records a primitive's, and the probes below
            // all decline it (`Vm::cached_string_field_hit`).
            if atom == vm.length_atom {
                if let Some(length) = vm.string_length_value(object) {
                    return Some(length);
                }
                // An array's own `length` (`Vm::own_array_length`), which no field cache records
                // either, as `lane_get_length` reads it: a returning or local-based `GetField`
                // (`return rest.length`) otherwise reaches it only past the getter and miss paths.
                if let Some(length) = vm.own_array_length(object) {
                    return Some(Value::length(length));
                }
            }
            let class = vm.atom_class(atom);
            // A private field, which no field cache records, at its site.
            if private_site != 0 && class.contains(super::super::object::AtomClass::PRIVATE) {
                return Self::private_value(cx, private_site, code, object, atom);
            }
            // A typed array's geometry, which no field cache records (`AtomClass::VIRTUAL_FIELD`).
            if class.contains(super::super::object::AtomClass::VIRTUAL_FIELD)
                && let Some(value) = vm.typed_array_geometry_read(object, atom)
            {
                return Some(value);
            }
            vm.prepare_named_function_info_lookup(object, atom);
            vm.cached_field_hit(code, object, site)
        };
        match probe {
            super::super::object::FieldCacheProbe::Hit(value) => Some(value),
            // A proxy's handler answers its reads (`getter_activation_in_lane` runs the trap): no
            // getter entry or data lookup below holds one.
            super::super::object::FieldCacheProbe::Ineligible if unsafe { vm(cx) }.proxy_parts(object).is_some() => None,
            // An accessor's entry answers before the data lookups, which would walk the chain to
            // reach the same accessor and decline it.
            // A getter the lane cannot answer in place is the activation's to call
            // (`getter_activation_in_lane`); only a virtual field may still answer.
            probe => match unsafe { super::super::AccessorCall::of(cx).getter_read(object, atom, site) } {
                Some(Some(value)) => Some(value),
                Some(None) => unsafe { vm(cx) }.pure_virtual_field(object, atom),
                // SAFETY: the context outlives the lane run.
                None => Self::cached_miss(unsafe { vm(cx) }, code, object, atom, site, probe, unsafe { (*cx).registers }.env()),
            },
        }
    }

    /// `cached_read` past its probe. Out of line so that no handler inlining the probe
    /// keeps the lookups' stack locals, which would cost it the tail call to the next record.
    #[inline(never)]
    pub(super) fn cached_miss(
        vm: &mut Vm,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        probe: super::super::object::FieldCacheProbe,
        environment: Value,
    ) -> Option<Value> {
        // A private field reads from the object's private elements before any cache, as the
        // general loop's `GetField` does. Its home follows the running function and the
        // environment its frame would capture from: the lane's frame, or a frameless activation's
        // function and environment, whose frame would hold that environment as its closure's.
        if vm.is_private_name(atom) {
            return match vm.lane_stack.top_frame() {
                None => vm.private_field_value(code, object, atom),
                Some(activation) => {
                    let function = activation.script().map(|_| activation.function())?;
                    vm.memoized_private_field_value(code, environment, function, object, atom)
                }
            };
        }
        match probe {
            super::super::object::FieldCacheProbe::Hit(value) => Some(value),
            // The order `Vm::get_field_cached` takes: an array's `length` before the lookups.
            super::super::object::FieldCacheProbe::OrdinaryMiss => vm
                .array_length_field(object, atom)
                // The entries of a site past one shape, whose handler may be a nested site's or a
                // local base's, as the hashed row reads them.
                .or_else(|| vm.polymorphic_field_hit(code, object, site))
                .or_else(|| vm.cell_polymorphic_holder_hit(object, site))
                .or_else(|| vm.probed_field_miss_value(object, atom, site)),
            super::super::object::FieldCacheProbe::Ineligible => vm
                .array_length_field(object, atom)
                .or_else(|| vm.cached_string_field_hit(code, object, atom, site))
                .or_else(|| vm.cached_primitive_field_hit(object, atom)),
        }
        // A collection's `size` or a buffer view's field, which no cache records
        // (`AtomClass::VIRTUAL_FIELD`).
        .or_else(|| vm.pure_virtual_field(object, atom))
    }

    /// The private-name slot of `object`'s field `atom` at the record address `site`: the
    /// record's last shape and slot under the home its environment finds
    /// (`PrivateSiteHomes::field_slot`). `None` for an object without the field, a private
    /// method's or accessor's brand included.
    #[inline(always)]
    pub(crate) fn private_slot(cx: *mut LaneContext, site: usize,
        code: &ResidualProgram, object: Value, atom: quench_runtime::bytecode::Atom) -> Option<usize> {
        let scope = private_site_in_lane(cx)?;
        (unsafe { vm(cx) }).site_private_field_slot(code, site, scope, object, atom)
    }

    /// A `GetField` record's private field value at the record address `site` (`private_slot`):
    /// `None` for an object without the field, which the general path throws for, or a private
    /// method's or accessor's name, which it reads.
    #[inline(always)]
    pub(crate) fn private_value(cx: *mut LaneContext, site: usize,
        code: &ResidualProgram, object: Value, atom: quench_runtime::bytecode::Atom) -> Option<Value> {
        let slot = Self::private_slot(cx, site, code, object, atom)?;
        let vm = unsafe { vm(cx) };
        vm.heap_reads().property_get(vm.object_data(object)?, slot)
    }

    /// The store of private field `atom` of `object` at the record address `site`, under its
    /// brand there (`private_slot`). `false` leaves the store, a private accessor's or method's
    /// included, to the general path.
    #[inline(never)]
    pub(crate) fn private_store(cx: *mut LaneContext, site: usize,
        code: &ResidualProgram, object: Value, atom: quench_runtime::bytecode::Atom, value: Value) -> bool {
        let Some(slot) = Self::private_slot(cx, site, code, object, atom) else {
            return false;
        };
        (unsafe { vm(cx) }).store_property_slot(object, slot, value);
        true
    }
}
