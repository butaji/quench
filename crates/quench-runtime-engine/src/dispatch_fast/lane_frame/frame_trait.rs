//! The lane frame as the staged `Frame` over `Concrete`: each method reads or writes the frame's state.

use super::*;

impl<const ACC: u8> Frame<Concrete> for LaneFrame<ACC> {
    type Fact = Boxing;
    type Control = LaneControl;

    #[inline(always)]
    fn fact(&self, _register: Register) -> Self::Fact {
        Boxing::Value
    }

    /// A rest view's read from the values the running function kept (`kept_values`): a keeping
    /// activation's past its registers, or a frame's `original_arguments`, read in place.
    #[inline(always)]
    fn rest_view(
        &mut self,
        _stage: &mut Concrete,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(u64, Self::Fact)> {
        let host = self.host?;
        // SAFETY: the reader was made for the lane context this frame runs in.
        let (argc, first) = unsafe { (host.kept_values)(host.cx) }?;
        // A rest view's fixed parameters are a function's (`Function::params`), a `u16`.
        let fixed = fixed as u16;
        let length = argc.saturating_sub(fixed);
        if !get {
            return Some((Value::integer(i32::from(length)).to_bits(), Boxing::Value));
        }
        // A negative index wraps past every length, so one unsigned compare bounds it.
        let index = self
            .registers
            .get(key?)
            .as_int()
            .map(|index| index as u32)
            .filter(|index| *index < u32::from(length))?;
        // SAFETY: `first` holds `argc` values, past `fixed + index`.
        Some((
            unsafe { *first.add(usize::from(fixed) + index as usize) }.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.read_value(register).to_bits()
    }

    #[inline(always)]
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, fact: Self::Fact) {
        let value = match fact {
            Boxing::Value => Value::from_bits(value),
            // A raw result stores its double bits as they are: the next Number row of its raw pair
            // reads them as a double, and nothing else reads the register. A NaN keeps its canonical
            // form: its raw bits could fall in the boxed values' tag space.
            Boxing::Double if self.raw_result && !f64::from_bits(value).is_nan() => {
                Value::from_bits(value)
            }
            Boxing::Double => Value::number(f64::from_bits(value)),
        };
        self.registers.set(register, value);
    }

    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        if self.this.is_deleted()
            && let Some((context, read)) = self.frame_this
        {
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { read(context) }.unwrap_or(Value::DELETED).to_bits();
        }
        self.this.to_bits()
    }

    #[inline(always)]
    fn this_value(&mut self, stage: &mut Concrete) -> Option<(u64, Boxing)> {
        let this = self.this(stage);
        (this != Value::DELETED.to_bits()).then_some((this, Boxing::Value))
    }

    #[inline(always)]
    fn define_this(&mut self, _stage: &mut Concrete, destination: Register, this: u64) {
        self.registers.set(destination, Value::from_bits(this));
    }

    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Self::Fact) {
        (constant.value.to_bits(), Boxing::Value)
    }

    #[inline(always)]
    fn truthiness(&mut self, _stage: &mut Concrete, register: Register) -> Option<bool> {
        let value = self.read_value(register);
        match value.truthiness() {
            Some(truthy) => Some(truthy),
            // A string or another cell the word leaves: its cell decides it in place, where the
            // row carries the heap (a truthiness jump's, `row_frame_of`).
            // SAFETY: the heap outlives the row's step.
            None => self
                .heap
                .map(|heap| unsafe { &*heap }.heap_cell_truthy(value)),
        }
    }

    #[inline(always)]
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        LaneControl::Edge(if condition {
            Edge::Target
        } else {
            Edge::Following
        })
    }

    #[inline(always)]
    fn jump(&mut self, _stage: &mut Concrete) -> LaneControl {
        LaneControl::Edge(Edge::Target)
    }

    #[inline(always)]
    fn branch_table(
        &mut self,
        _stage: &mut Concrete,
        index: u64,
        entries: u32,
    ) -> Option<LaneControl> {
        // The selector is an int32 word, zero-extended; any selector past the cases takes the default.
        Some(LaneControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, Boxing) {
        (Value::boolean(condition).to_bits(), Boxing::Value)
    }

    /// The local `slot` of the running activation: its window's where the run holds one
    /// (`window`), else the frame's. An uninitialized binding (the deleted marker) is the row's miss.
    #[inline(always)]
    fn load_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Boxing)> {
        let value = match self.window {
            // SAFETY: a window record's slot is one of its function's locals, which the window holds
            // after its environment and slots words (`activate_environment_in_lane`).
            Some(window) => unsafe {
                *window.add(usize::from(super::super::WINDOW_LOCALS) + usize::from(slot))
            },
            None => {
                let (locals, len) = self.locals?;
                if usize::from(slot) >= len {
                    return None;
                }
                // SAFETY: `slot` is inside the activation's live local slots.
                unsafe { *locals.add(usize::from(slot)) }
            }
        };
        (!value.is_deleted()).then_some((value.to_bits(), Boxing::Value))
    }

    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let host = self.host?;
        // SAFETY: the maker was made for the lane context this frame runs in; a window's closure is
        // made over the window's scope, at the record's ip (`ScopeReads::closure`).
        let value = match (self.scope, &allocation) {
            (Some(scope), Allocation::Closure { .. }) => unsafe {
                (scope.closure)(
                    scope.context,
                    self.registers,
                    scope.ip,
                    scope.function,
                    scope.window,
                )
            }?,
            _ => unsafe { (host.allocate)(host.cx, self.registers, allocation) }?,
        };
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut Concrete,
        array: u64,
        index: u32,
        value: u64,
    ) -> Option<()> {
        let host = self.host?;
        // SAFETY: the definer was made for the lane context this frame runs in.
        unsafe { (host.define)(host.cx, array, index, value) }.then_some(())
    }

    /// The VM's `is_object_like` of `word` (`object_like_in_lane`): any object kind, which a direct
    /// record test does not all prove.
    #[inline(always)]
    fn object_like(&mut self, _stage: &mut Concrete, word: u64) -> Option<()> {
        let host = self.host?;
        // SAFETY: the test was made for the lane context this frame runs in.
        unsafe { (host.object_like)(host.cx, Value::from_bits(word)) }.then_some(())
    }

    /// Writes local `slot` of the running activation, its window's where the run holds one (`window`).
    /// The window's environment is young (`window_environment`) or remembered, so a plain local
    /// needs no barrier: no collection runs in the lane.
    #[inline(always)]
    fn case_index(
        &mut self,
        _stage: &mut Concrete,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, Self::Fact)> {
        let cases = self.string_cases?;
        let value = self.read_value(source);
        // SAFETY: the running lane's context, and the filter the record's operand names (null where none).
        let index = unsafe {
            (cases.index)(
                cases.context,
                cases.filter,
                value,
                start as usize,
                usize::from(count),
            )
        };
        Some((Value::integer(index as i32).to_bits(), Boxing::Value))
    }

    #[inline(always)]
    fn iterator_push(
        &mut self,
        _stage: &mut Concrete,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: the context the cleanup stack was made for is the running lane's.
        unsafe { (cleanups.push)(cleanups.context, iterator, done) };
        Some(())
    }

    #[inline(always)]
    fn iterator_pop(&mut self, _stage: &mut Concrete) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: as `iterator_push`.
        unsafe { (cleanups.pop)(cleanups.context) }.then_some(())
    }

    #[inline(always)]
    fn store_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        match self.window {
            // SAFETY: as `load_local`'s read of the window's local.
            Some(window) => unsafe {
                *window.add(usize::from(super::super::WINDOW_LOCALS) + usize::from(slot)) =
                    Value::from_bits(value)
            },
            None => {
                let Some((locals, len)) = self.locals else {
                    return false;
                };
                if usize::from(slot) >= len {
                    return false;
                }
                // SAFETY: `slot` is inside the activation's live local slots.
                unsafe { *locals.add(usize::from(slot)) = Value::from_bits(value) };
            }
        }
        true
    }

    #[inline(always)]
    fn heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64)> {
        // SAFETY: the running lane's heap, live for the row's step.
        let heap = unsafe { &*self.heap? }.heap_reads();
        Some((
            heap.array_record_base()? as u64,
            heap.object_record_base()? as u64,
            heap.collection_epoch(),
        ))
    }

    /// The `typeof` kind of the heap value `word` (`type_of_in_lane`), for a `typeof` row.
    #[inline(always)]
    fn type_of(
        &mut self,
        _stage: &mut Concrete,
        word: u64,
    ) -> Option<quench_runtime::staged::value::TypeofKind> {
        let host = self.host?;
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { (host.type_of)(host.cx, Value::from_bits(word)) }
    }

    /// The interned `typeof` result string of the name index `name` (`typeof_string_in_lane`).
    #[inline(always)]
    fn typeof_string(&mut self, _stage: &mut Concrete, name: u64) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: as `type_of`.
        unsafe { (host.typeof_name)(host.cx, name) }.map(|text| (text.to_bits(), Boxing::Value))
    }

    /// SetFunctionName of `function` (`set_function_name_in_lane`), for a naming row.
    #[inline(always)]
    fn set_function_name(
        &mut self,
        _stage: &mut Concrete,
        function: u64,
        name: u32,
        site: u16,
    ) -> Option<()> {
        let host = self.host?;
        // SAFETY: as `type_of`.
        unsafe { (host.set_name)(host.cx, Value::from_bits(function), name, site) }
    }

    #[inline(always)]
    fn vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: CallOut,
        _result: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        // A receiver's constant fields test reads one cache entry and the receiver's shape in place.
        if let CallOut::Protocol {
            step: quench_runtime::staged::Protocol::ConstantFieldsHeld { site },
            operands: [_, Some(receiver)],
        } = operation
        {
            let host = self.host?;
            let receiver = self.read_value(receiver);
            // SAFETY: the host's context is the running lane's.
            let held = unsafe { (host.constant_fields)(host.cx, receiver, site) };
            return Some((Value::boolean(held).to_bits(), Boxing::Value));
        }
        if let Some((context, binary)) = self.binary
            && let Some((left, right, operator)) = binary_call(operation)
        {
            let (left, right) = (
                self.operand_word(stage, left)?,
                self.operand_word(stage, right)?,
            );
            let (left, right) = (Value::from_bits(left), Value::from_bits(right));
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { binary(context, operator, left, right) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        if let (CallOut::Unary { operator, value }, Some((context, _)), Some(unary)) =
            (operation, self.binary, self.unary)
        {
            let operand = self.read_value(value);
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { unary(context, operator, operand) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        match operation {
            CallOut::Decide {
                left,
                right,
                operator,
            } => {
                let Decisions {
                    context, decide, ..
                } = self.decisions?;
                let (left, right) = (self.read_value(left), self.read_value(right));
                decide(context, operator, left, right)
                    .map(|holds| (Value::boolean(holds).to_bits(), Boxing::Value))
            }
            // A Wasm GC value step: the interpreter's own (`Vm::wasm_gc_value_step`) over the running
            // frame's registers, inlined, so a row of one opcode keeps only that opcode's arm. A trap or
            // miss, which writes nothing, is the row's miss: the general step raises it.
            // The frame carries `gc_values` only for a GC value row (`row_frame_of`), whose opcode the
            // step is instantiated for, so the test folds.
            CallOut::Protocol { step, .. }
                if let Some((context, next, gc_step)) = self.gc_values
                    && let Some(instruction) = step.wasm_instruction() =>
            {
                // SAFETY: the running lane's context and register file, live for the row's step.
                unsafe { gc_step(context.cast(), self.registers, instruction, next) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            CallOut::Protocol { .. } | CallOut::ForInNext { .. } | CallOut::PropertyKey { .. } => {
                let (context, step) = self.names?;
                let operands = operation.operands().fixed;
                // Element by element, not `<[_; 2]>::map`, whose closure left out of line takes the
                // frame's address and keeps every field of the frame in memory on each row entry.
                let first = match operands[0] {
                    Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
                    None => None,
                };
                let second = match operands[1] {
                    Some(operand) => self.operand_word(stage, operand).map(Value::from_bits),
                    None => None,
                };
                let operands = [first, second];
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { step(context, operation, operands) }
                    .map(|value| (value.to_bits(), Boxing::Value))
            }
            // A slot of a selectively captured environment (`environment_slot_read`).
            CallOut::LoadEnvLocal { slot } => {
                let EnvironmentReads {
                    context, slot_read, ..
                } = self.environment?;
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_read(context, slot) }.map(|value| (value.to_bits(), Boxing::Value))
            }
            // A non-initializing store to a slot the frame's whole-storage write declines (`environment_slot_write`).
            CallOut::StoreEnvLocal {
                source,
                slot,
                initialize: false,
            } if self.scope.is_none() => {
                let EnvironmentReads {
                    context,
                    slot_write,
                    ..
                } = self.environment?;
                let value = self.registers.get(source);
                // SAFETY: the running lane's context, live for the row's step.
                unsafe { slot_write(context, slot, value) }
                    .then_some((value.to_bits(), Boxing::Value))
            }
            // The clone defines no register; its word is a placeholder the row does not write.
            CallOut::CloneEnv { plan } => {
                let EnvironmentClones {
                    context,
                    window,
                    run,
                } = self.clones?;
                // SAFETY: the running lane's context and register file, live for the row's step.
                unsafe { run(context, self.registers, window, plan) }
                    .then_some((Value::UNDEFINED.to_bits(), Boxing::Value))
            }
            _ => None,
        }
    }

    #[inline(always)]
    fn arguments_length(&mut self, _stage: &mut Concrete, slot: u16) -> Option<(u64, Boxing)> {
        let (context, count) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        Some((unsafe { count(context, slot) }?.to_bits(), Boxing::Value))
    }

    /// The kept value at `index` of a keeping activation's `arguments` binding in local `slot`: the
    /// value after the running function's registers (`kept`), in range of the activation's count.
    #[inline(always)]
    fn argument(&mut self, _stage: &mut Concrete, slot: u16, index: u64) -> Option<(u64, Boxing)> {
        let (context, count) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { count(context, slot) }?.as_int()?;
        let index = Value::from_bits(index)
            .as_int()
            .and_then(|index| u16::try_from(index).ok())?;
        if i32::from(index) >= count {
            return None;
        }
        Some((
            self.registers.get(self.kept + index).to_bits(),
            Boxing::Value,
        ))
    }

    /// The keeping activation's `arguments` binding in local `slot` (`kept_binding`): the marker a forwarding
    /// read passes on, the object it makes at its last read, or a frame's binding as the Vm reads it.
    #[inline(always)]
    fn arguments_binding(&mut self, _stage: &mut Concrete, slot: u16) -> Option<(u64, Boxing)> {
        let (context, binding) = self.kept_binding?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        Some((
            unsafe { binding(context, self.registers, slot) }?.to_bits(),
            Boxing::Value,
        ))
    }

    /// `value instanceof constructor` by the VM's proof of the constructor's chain, else the ordinary walk
    /// (`Decisions::instance`), which runs no guest code; `None` where only the full algorithm decides.
    #[inline(always)]
    fn instance_of(&mut self, _stage: &mut Concrete, value: u64, constructor: u64) -> Option<bool> {
        let Decisions {
            context, instance, ..
        } = self.decisions?;
        instance(
            context,
            Value::from_bits(value),
            Value::from_bits(constructor),
        )
    }

    /// The by-name read through the window's scope (`ScopeReads::name`): the destination and the call
    /// receiver are written by the callout, which finds the binding the scope holds.
    #[inline(always)]
    fn scoped_name(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        receiver: Option<Register>,
        atom: u32,
    ) -> Option<()> {
        let ScopeReads {
            context,
            ip,
            name,
            site,
            ..
        } = self.scope?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe {
            name(
                context,
                self.registers,
                ip,
                atom,
                destination,
                receiver,
                site,
            )
        }
        .then_some(())
    }

    /// The store of `value` to the `with` object the window's scope holds the name in (`ScopeReads::store`).
    #[inline(always)]
    fn scoped_store(&mut self, _stage: &mut Concrete, atom: u32, value: u64) -> Option<()> {
        let ScopeReads {
            context, ip, store, ..
        } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe { store(context, self.registers, ip, atom, value) }.then_some(())
    }

    /// The store of `value` to local `slot` through the window's scope (`ScopeReads::local`).
    #[inline(always)]
    fn scoped_local_store(&mut self, _stage: &mut Concrete, slot: u16, value: u64) -> Option<()> {
        let ScopeReads {
            context, ip, local, ..
        } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe { local(context, self.registers, ip, slot, value) }.then_some(())
    }

    #[inline(always)]
    fn callee_value(&mut self, _stage: &mut Concrete) -> Option<(u64, Boxing)> {
        let (context, read) = self.callee?;
        // SAFETY: the running lane's context, live for the row's step.
        Some((unsafe { read(context) }?.to_bits(), Boxing::Value))
    }

    #[inline(always)]
    fn capture_slot(
        &mut self,
        _stage: &mut Concrete,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Boxing)> {
        // The own scope's slot first, each test its own branch: the read is the hot capture.
        if depth == 0 && !root
            && let Some(slots) = self.capture_slots
            // SAFETY: the running function's dense storage, found this run
            // (`LaneContext::capture`); the scoped read retains the bounds and marker checks.
            && let Some(value) = unsafe { quench_runtime::tier_surface::EnvironmentSlots::read_storage(slots, slot) }
        {
            return Some((value.to_bits(), Boxing::Value));
        }
        Some((
            self.reads.capture(depth, slot, root)?.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline(always)]
    fn store_capture(
        &mut self,
        _stage: &mut Concrete,
        depth: u16,
        slot: u16,
        value: u64,
    ) -> Option<()> {
        let CaptureStores { context, store } = self.captures?;
        store(context, depth, slot, Value::from_bits(value)).then_some(())
    }

    #[inline(always)]
    fn environment(&mut self, _stage: &mut Concrete) -> Option<(u64, Boxing)> {
        let EnvironmentReads { context, read, .. } = self.environment?;
        // SAFETY: the running lane's context, live for the row's step.
        let storage = unsafe { read(context) }?;
        Some((storage as u64, Boxing::Value))
    }

    #[inline(always)]
    fn environment_write(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        // A window whose names resolve through its scope leaves its local stores to the scope's rules (`scoped_local_store`).
        if self.scope.is_some() {
            return None;
        }
        let EnvironmentReads { context, write, .. } = self.environment?;
        // SAFETY: as `environment`; `write` took the environment's barrier, and no collection runs in the lane.
        let storage = unsafe { write(context, slot) }?;
        // An initializing store defines over the binding's dead zone; any other stores to a live binding.
        let value = Value::from_bits(value);
        let stored = if initialize {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_define(
                    storage, slot, value,
                )
            }
        } else {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_store(
                    storage, slot, value,
                )
            }
        };
        stored.then_some(())
    }

    /// A Wasm scalar read straight from the register file (never the carried accumulator, which
    /// stands for one operand only). An i32 or f32 is its encoded integer; a 64-bit payload is held
    /// in place where untagged; a raw f64 is its word.
    #[inline(always)]
    fn wasm_read(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        rep: WasmRep,
    ) -> Option<u64> {
        let value = self.registers.get(register);
        Some(match rep {
            WasmRep::Int32 => u64::from(value.as_int()? as u32),
            WasmRep::Bits64 => value.bits64()?,
            WasmRep::RawBits64 | WasmRep::Tagged => value.to_bits(),
        })
    }

    /// Define `register` with a Wasm scalar `word` in `rep`'s representation: an i32 or f32 as an
    /// encoded integer, a boxed 64-bit payload only where it is untagged (else the row leaves), a
    /// raw f64 or a tagged word as it is.
    #[inline(always)]
    fn wasm_write(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        word: u64,
        rep: WasmRep,
    ) -> Option<u64> {
        let value = match rep {
            WasmRep::Int32 => self.view.integers.encode(word as u32 as i32),
            WasmRep::Bits64 => Value::from_bits64(word)?,
            WasmRep::RawBits64 | WasmRep::Tagged => Value::from_bits(word),
        };
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    /// A raw register's word, read as it is: a raw i64 or f64 record's operand (`raw_representation`)
    /// is its machine word, so no tag is checked and nothing is unboxed.
    #[inline(always)]
    fn raw_read(&mut self, _stage: &mut Concrete, register: Register) -> Option<u64> {
        Some(self.registers.get(register).to_bits())
    }

    /// Define `register` with the raw machine word `word`, as the raw record's result: stored as the
    /// register's bits, with no boxing (a word a tag claims is stored as it is).
    #[inline(always)]
    fn raw_write(&mut self, _stage: &mut Concrete, register: Register, word: u64) -> Option<u64> {
        self.registers.set(register, Value::from_bits(word));
        Some(word)
    }

    /// The row of a raw return (`returns_raw_row`) holds the Wasm completion it hands its word to.
    #[inline(always)]
    fn returns_raw(&self) -> bool {
        self.wasm_return.is_some()
    }

    /// A raw return's word completes the Wasm activation it returns from (`lane_complete_wasm_activation`),
    /// the word is the returned value where no tag claims it. The resumption
    /// is handed to `generated_row` (`LaneControl::Resumed`). A tag-claimed word, or no Wasm activation to
    /// return to, leaves the row to its miss.
    #[inline(always)]
    fn return_raw(&mut self, stage: &mut Concrete, register: Register) -> Option<LaneControl> {
        let (context, complete) = self.wasm_return?;
        let value = Value::from_bits64(self.raw_read(stage, register)?)?;
        // SAFETY: the running lane's context, which `row_frame` took the completion from.
        let resumed = unsafe { complete(context, value) }?;
        Some(LaneControl::Resumed(resumed))
    }

    /// A `Return` record's value completes its activation in the lane (`return_record_in_lane`) at the
    /// record's leaf form; `None` for a record that is no `Return` of the family (`return_form`), or a
    /// completion the lane's rules decline, which leaves the record to its miss.
    #[inline(always)]
    fn ret(&mut self, _stage: &mut Concrete, register: Register) -> Option<LaneControl> {
        let (cx, leaf) = self.returns?;
        let value = self.read_value(register);
        let resumed = match leaf {
            0 => return_record_in_lane::<0>(cx, self.registers, value),
            1 => return_record_in_lane::<1>(cx, self.registers, value),
            2 => return_record_in_lane::<2>(cx, self.registers, value),
            3 => return_record_in_lane::<3>(cx, self.registers, value),
            _ => return_record_in_lane::<4>(cx, self.registers, value),
        }?;
        Some(LaneControl::Resumed(resumed))
    }

    /// The VM's load of the global bound in `binding`, where the frame holds the rules (`globals`).
    #[inline(always)]
    fn wasm_global_load(&mut self, _stage: &mut Concrete, binding: u64) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe { (globals.load)(globals.context, Value::from_bits(binding))? };
        Some(value.to_bits())
    }

    /// The VM's store of `value` to the mutable global bound in `binding`, where the frame holds the
    /// rules (`globals`); a binding that is no such global leaves the row to its miss.
    #[inline(always)]
    fn wasm_global_store(&mut self, _stage: &mut Concrete, binding: u64, value: u64) -> Option<()> {
        let globals = self.globals?;
        // SAFETY: as for `wasm_global_load`.
        let stored = unsafe {
            (globals.store)(
                globals.context,
                Value::from_bits(binding),
                Value::from_bits(value),
            )
        };
        stored.then_some(())
    }

    /// The running instance's slot `slot`, as its register encoding, where the lane holds the
    /// instance-state rules (`globals`).
    #[inline(always)]
    fn wasm_instance_slot(&mut self, _stage: &mut Concrete, slot: u32) -> Option<u64> {
        let globals = self.globals?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        let value = unsafe { (globals.instance_slot)(globals.context, slot) }?;
        Some(value.to_bits())
    }

    /// The 16 bytes of the vector `register` holds, where the lane holds the vector rules (`vectors`).
    #[inline(always)]
    fn vector(&mut self, _stage: &mut Concrete, register: Register) -> Option<[u8; 16]> {
        let vectors = self.vectors?;
        // SAFETY: the context is the running lane's, which `row_frame` took it from.
        unsafe { (vectors.read)(vectors.context, self.registers.get(register)) }
    }

    /// The 16 bytes of the vector constant `constant` names: the constant's word, read as a vector.
    #[inline(always)]
    fn vector_constant(&mut self, stage: &mut Concrete, constant: Constant) -> Option<[u8; 16]> {
        let vectors = self.vectors?;
        let (word, _) = <Self as Frame<Concrete>>::constant(self, stage, constant);
        // SAFETY: as for `vector`.
        unsafe { (vectors.read)(vectors.context, Value::from_bits(word)) }
    }

    /// Define `register` with the vector `bytes` in a fresh cell, answering its word.
    #[inline(always)]
    fn set_vector(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        let vectors = self.vectors?;
        // SAFETY: as for `vector`.
        let value = unsafe { (vectors.alloc)(vectors.context, bytes) }?;
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    /// The bytes of the function's memory, where the row addresses them directly (`memory`).
    #[inline(always)]
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        let (bytes, length) = self.memory?;
        if length == 0 {
            return Some(Default::default());
        }
        // SAFETY: `bytes` is the memory the view resolved in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some(unsafe { std::slice::from_raw_parts_mut(bytes, length) })
    }

    /// The bytes of the Wasm memory value in `register`, resolved through the lane context
    /// (`wasm_memory_of`), and its index type. A memory the lane cannot address leaves the row.
    #[inline(always)]
    fn wasm_memory(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        let WasmMemories {
            context, resolve, ..
        } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        let (bytes, length, wide) = unsafe { resolve(context, self.registers.get(register)) }?;
        if length == 0 {
            return Some((Default::default(), wide));
        }
        // SAFETY: `bytes` is the memory the value names in this lane run, `length` bytes long; the
        // frame holds no other borrow of it.
        Some((
            unsafe { std::slice::from_raw_parts_mut(bytes, length) },
            wide,
        ))
    }

    /// The page size of the Wasm memory value in `register`, through the lane context.
    #[inline(always)]
    fn wasm_memory_page_bits(&mut self, _stage: &mut Concrete, register: Register) -> Option<u32> {
        let WasmMemories {
            context, page_bits, ..
        } = self.memories?;
        // SAFETY: the context is the running lane's, live for the row's step.
        unsafe { page_bits(context, self.registers.get(register)) }
    }
}
