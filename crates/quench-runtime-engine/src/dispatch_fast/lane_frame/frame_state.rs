//! The lane frame's state: its constructors, the cached field read and the private-name read.

use super::*;

/// The frame `LaneFrame::new` starts from: every hook unset, the registers and the view given. Its fields are
/// listed once, here, so the constructor stays one expression.
macro_rules! vacant_frame {
    ($registers:expr, $view:expr) => {
        LaneFrame {
            registers: $registers,
            view: $view,
            accumulated: NO_ACCUMULATOR,
            this: Value::DELETED,
            trust_this: false,
            locals: None,
            host: None,
            captures: None,
            decisions: None,
            capture_slots: None,
            heap: None,
            frame_this: None,
            arguments: None,
            kept_binding: None,
            feedback: None,
            kept: 0,
            scope: None,
            environment: None,
            global_store: None,
            operators: None,
            names: None,
            gc_values: None,
            clones: None,
            cleanups: None,
            string_cases: None,
            callee: None,
            globals: None,
            memory: None,
            memories: None,
            element_span: None,
            rests_ordinary: false,
            vectors: None,
            reads: Reads::NONE,
            plan: None,
            local_object: None,
            geometry: None,
            stores: None,
            stored: None,
            typed: None,
            math: None,
            entries: None,
            wasm_return: None,
            raw_result: false,
            operands_int: false,
            suspends: None,
            entry: None,
            call: None,
            returns: None,
            edge: None,
        }
    };
}

impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    /// A frame for an operation that reads no `this`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn new(registers: Registers, view: Carried) -> Self {
        vacant_frame!(registers, view)
    }

    /// The frame of an instance-state row (`Decoder::WasmState`): it reads and writes the VM's
    /// globals and the running instance's slots through the lane context.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn instance_state(
        cx: *mut LaneContext,
        registers: Registers,
        view: Carried,
    ) -> Self {
        Self {
            globals: Some(WasmGlobals { context: cx }),
            ..Self::new(registers, view)
        }
    }

    /// A frame whose allocation and deletion rows make their values in the lane context `cx`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn hosted(registers: Registers, view: Carried, cx: *mut LaneContext) -> Self {
        Self {
            host: Some(LaneHost { cx, name: None }),
            ..Self::new(registers, view)
        }
    }

    /// This frame running a by-name load whose record resolved its name to `binding`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn named(mut self, binding: NameBinding) -> Self {
        if let Some(host) = self.host.as_mut() {
            host.name = Some(binding);
        }
        self
    }

    /// A frame that may read and write the activation's local slots: its frame's `len` live locals.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn with_locals(
        registers: Registers,
        view: Carried,
        this: Value,
        locals: *mut Value,
        len: usize,
    ) -> Self {
        Self {
            registers,
            view,
            this,
            locals: Some(LocalSlots { first: locals, len }),
            host: None,
            captures: None,
            decisions: None,
            ..Self::new(registers, view)
        }
    }

    /// A frame whose local slots are the window's, from `first` (`LocalSlots::UNBOUNDED`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn with_window_locals(
        registers: Registers,
        view: Carried,
        first: *mut Value,
    ) -> Self {
        Self {
            locals: Some(LocalSlots {
                first,
                len: LocalSlots::UNBOUNDED,
            }),
            ..Self::new(registers, view)
        }
    }

    /// The address of local `slot` of the running activation, the one addressing of the local rows: a window's
    /// or a Wasm activation's slot, or a frame's live local. `None` past a frame's locals.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn local_slot(&self, slot: u16) -> Option<*mut Value> {
        let LocalSlots { first, len } = self.locals?;
        if usize::from(slot) >= len {
            return None;
        }
        // SAFETY: `slot` is inside the activation's local slots: the window holds them, or `len` bounds a frame's.
        Some(unsafe { first.add(usize::from(slot)) })
    }
}

/// The field reads a planned named read runs over the running lane's record: the cached read of
/// a site, the private field of a record, and the private store.
impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    /// The value of `register` as a row reads it (`Frame::read`), typed: a proven int32 operand
    /// (`operands_int`) is its value half re-tagged as a constant, so the staged row's tag tests fold;
    /// the carried accumulator stands for field B, the one register a single-operand row reads, and a
    /// row that reads several (one with heap records) reads the file, which every producer writes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn read_value(&self, register: Register) -> Value {
        if self.operands_int {
            return Value::integer(self.registers.get(register).to_bits() as u32 as i32);
        }
        if self.heap.is_some() {
            return self.registers.get(register);
        }
        carried_value::<ACC>(self.registers, self.view, self.accumulated, register)
    }

    /// The lane context of the row's pure operators, where it takes them (`lane_arith_frame!`).
    #[inline]
    pub(super) fn operators(&self) -> Option<*mut LaneContext> {
        self.operators
    }

    /// The steady decisions the row carries (`lane_arith_frame!`).
    #[inline]
    pub(super) fn decisions(&self) -> Option<Decisions> {
        self.decisions
    }

    /// Whether the record's form proved its register operands int32 (`lane_arith_frame!`).
    #[inline]
    pub(super) fn operands_int(&self) -> bool {
        self.operands_int
    }

    /// `cached_read` of a read whose private name, if any, has the private-name site
    /// `private_site` (`private_slot`); `0` for none, which reads it uncached.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn cached_read(
        cx: *mut LaneContext,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        private_site: usize,
    ) -> Option<Value> {
        match Self::cached_probe(cx, code, object, atom, site, private_site) {
            Ok(answer) => answer,
            Err(probe) => Self::cached_probed(cx, code, object, atom, site, probe),
        }
    }

    /// The answer a read's probe gives before any lookup past the field caches, or the probe that the
    /// lookups past them take (`cached_probed`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn cached_probe(
        cx: *mut LaneContext,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        private_site: usize,
    ) -> Result<Option<Value>, super::super::object::FieldCacheProbe> {
        let vm = unsafe { vm(cx) };
        // A string's own `length`, which its chain never shadows, as a tokenizer's
        // `this.input.length` reads: no cache records a primitive's, and the probes below
        // all decline it (`Vm::cached_string_field_hit`).
        if atom == vm.atom.length {
            if let Some(length) = vm.string_length_value(object) {
                return Ok(Some(length));
            }
            // An array's own `length` (`Vm::own_array_length`), which no field cache records
            // either: a returning or local-based `GetField`
            // (`return rest.length`) otherwise reaches it only past the getter and miss paths.
            if let Some(length) = vm.own_array_length(object) {
                return Ok(Some(Value::length(length)));
            }
        }
        let class = vm.atom_class(atom);
        // A private field, which no field cache records, at its site.
        if private_site != 0 && class.contains(super::super::object::AtomClass::PRIVATE) {
            return Ok(Self::private_value(cx, private_site, code, object, atom));
        }
        // A typed array's geometry, which no field cache records (`AtomClass::VIRTUAL_FIELD`).
        if class.contains(super::super::object::AtomClass::VIRTUAL_FIELD)
            && let Some(value) = vm.typed_array_geometry_read(object, atom)
        {
            return Ok(Some(value));
        }
        vm.prepare_named_function_info_lookup(object, atom);
        Err(vm.cached_field_hit(code, object, site))
    }

    /// The answer to a read whose probe missed the field caches: a proxy's trap, an accessor's getter, or the
    /// lookups past them (`cached_miss`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn cached_probed(
        cx: *mut LaneContext,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        probe: super::super::object::FieldCacheProbe,
    ) -> Option<Value> {
        match probe {
            super::super::object::FieldCacheProbe::Hit(value) => Some(value),
            // A proxy's handler answers its reads (`getter_activation_in_lane` runs the trap): no
            // getter entry or data lookup below holds one.
            super::super::object::FieldCacheProbe::Ineligible
                if unsafe { vm(cx) }.proxy_parts(object).is_some() =>
            {
                None
            }
            // An accessor's entry answers before the data lookups, which would walk the chain to
            // reach the same accessor and decline it.
            // A getter the lane cannot answer in place is the activation's to call
            // (`getter_activation_in_lane`); only a virtual field may still answer.
            probe => Self::cached_accessor(cx, code, object, atom, site, probe),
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
        if vm.is_private_name(atom) {
            return private_miss_value(vm, code, environment, object, atom);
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

    /// The answer to a probe past the proxy test: an accessor's getter, or the lookups past it (`cached_miss`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn cached_accessor(
        cx: *mut LaneContext,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
        site: u16,
        probe: super::super::object::FieldCacheProbe,
    ) -> Option<Value> {
        match unsafe { super::super::AccessorCall::of(cx).getter_read(object, atom, site) } {
            Some(Some(value)) => Some(value),
            Some(None) => unsafe { vm(cx) }.pure_virtual_field(object, atom),
            // SAFETY: the context outlives the lane run.
            None => Self::cached_miss(
                unsafe { vm(cx) },
                code,
                object,
                atom,
                site,
                probe,
                unsafe { (*cx).registers }.env(),
            ),
        }
    }

    /// A `GetField` record's private field value at the record address `site`
    /// (`private_field_slot_at_in_lane`, which answers a class evaluated once from the shape
    /// before it finds the running function's scope): `None` for an object without the field,
    /// which the general path throws for, or a private method's or accessor's name, which it reads.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn private_value(
        cx: *mut LaneContext,
        site: usize,
        code: &ResidualProgram,
        object: Value,
        atom: quench_runtime::bytecode::Atom,
    ) -> Option<Value> {
        let slot = crate::dispatch_fast::field_activations::private_field_slot_at_in_lane(cx, site, code, object, atom)?;
        let vm = unsafe { vm(cx) };
        vm.heap_reads().property_get(vm.object_data(object)?, slot.index())
    }
}

/// The private field of `object` a miss reads, from the object's private elements before any cache, as the
/// general loop's `GetField` does. Its home follows the running function and the environment its frame would
/// capture from: the lane's frame, or a frameless activation's function and environment, whose frame would
/// hold that environment as its closure's.
#[inline]
pub(crate) fn private_miss_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    environment: Value,
    object: Value,
    atom: quench_runtime::bytecode::Atom,
) -> Option<Value> {
    match vm.lane_stack.top_frame() {
        None => vm.private_field_value(code, object, atom),
        Some(activation) => {
            let function = activation.script().map(|_| activation.function())?;
            vm.memoized_private_field_value(code, environment, function, object, atom)
        }
    }
}

/// The lane frame's fact about a word: how it becomes a register's `Value`. Staged rows hand an
/// int32 result already boxed (`NumericFrame::int_result`) and a binary64 result as its raw bits
/// (`number_fact`), which the write boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Boxing {
    Value,
    Double,
}

impl Boxing {
    /// The register value of `word` under this fact. A `raw` result stores its double bits as they are:
    /// the next Number row of its raw pair reads them as a double, and nothing else reads the register.
    /// A NaN keeps its canonical form: its raw bits could fall in the boxed values' tag space.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn boxed(self, word: u64, raw: bool) -> Value {
        match self {
            Boxing::Value => Value::from_bits(word),
            Boxing::Double if raw && !f64::from_bits(word).is_nan() => Value::from_bits(word),
            Boxing::Double => Value::number(f64::from_bits(word)),
        }
    }
}

/// The value of `register` as a row reads it from the register file `registers`: the carried accumulator
/// (`view`) stands for the register `accumulated` alone, the file's word for any other.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn carried_value<const ACC: u8>(
    registers: Registers,
    view: Carried,
    accumulated: u16,
    register: Register,
) -> Value {
    if register.raw() != accumulated {
        return registers.get(register);
    }
    read::<ACC, ACC_B>(registers, register.raw(), view)
}
