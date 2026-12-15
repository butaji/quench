//! The lane frame as the staged `Frame` over `Concrete`: each method reads or writes the frame's state.

use quench_runtime::staged::Arenas;
use super::*;

#[path = "frame_trait/memory.rs"]
mod memory;
#[path = "frame_trait/state.rs"]
mod state;
#[path = "frame_trait/vm_step.rs"]
mod vm_step;
#[path = "frame_trait/wasm.rs"]
mod wasm;

impl<const ACC: u8> Frame<Concrete<Arenas>> for LaneFrame<ACC> {
    type Fact = Boxing;
    type Control = LaneControl;

    #[inline]
    fn fact(&self, _register: Register) -> Self::Fact {
        Boxing::Value
    }

    /// A rest view's read from the values the running function kept (`kept_values`): a keeping
    /// activation's past its registers, or a frame's `original_arguments`, read in place.
    #[inline(always)]
    fn rest_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(u64, Self::Fact)> {
        let host = self.host?;
        // SAFETY: the context is the running lane's.
        let (argc, first) = unsafe { kept_values(host.cx) }?;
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
    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.read_value(register).to_bits()
    }

    #[inline(always)]
    fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, fact: Self::Fact) {
        self.frame_write(_stage, register, value, fact)
    }

    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        self.frame_this(_stage)
    }

    #[inline(always)]
    fn this_value(&mut self, stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let this = self.this(stage);
        (this != Value::DELETED.to_bits()).then_some((this, Boxing::Value))
    }

    #[inline(always)]
    fn define_this(&mut self, _stage: &mut Concrete<Arenas>, destination: Register, this: u64) {
        self.registers.set(destination, Value::from_bits(this));
    }

    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, Self::Fact) {
        (constant.value.to_bits(), Boxing::Value)
    }

    #[inline(always)]
    fn truthiness(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<bool> {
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
    fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> LaneControl {
        LaneControl::branch(condition)
    }

    #[inline]
    fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> LaneControl {
        LaneControl::Edge(Edge::Target)
    }

    #[inline(always)]
    fn branch_table(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        index: u64,
        entries: u32,
    ) -> Option<LaneControl> {
        // The selector is an int32 word, zero-extended; any selector past the cases takes the default.
        Some(LaneControl::Edge(Edge::Entry(
            (index as u32).min(entries - 1),
        )))
    }

    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, Boxing) {
        (Value::boolean(condition).to_bits(), Boxing::Value)
    }

    /// The local `slot` of the running activation: its window's where the run holds one
    /// (`window`), else the frame's. An uninitialized binding (the deleted marker) is the row's miss.
    #[inline(always)]
    fn load_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Boxing)> {
        self.frame_load_local(_stage, slot, _miss)
    }

    /// The VM's `is_object_like` of `word` (`object_like_in_lane`): any object kind, which a direct
    /// record test does not all prove.
    #[inline(always)]
    fn object_like(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> Option<()> {
        let host = self.host?;
        // SAFETY: the test was made for the lane context this frame runs in.
        unsafe { object_like_in_lane(host.cx, Value::from_bits(word)) }.then_some(())
    }

    /// Writes local `slot` of the running activation, its window's where the run holds one (`window`).
    /// The window's environment is young (`window_environment`) or remembered, so a plain local
    /// needs no barrier: no collection runs in the lane.
    #[inline(always)]
    fn case_index(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, Self::Fact)> {
        let cases = self.string_cases?;
        let value = self.read_value(source);
        // SAFETY: the running lane's context, and the filter the record's operand names (null where none).
        let index = unsafe {
            crate::dispatch_fast::string_case_filter::case_index_in_lane(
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
        _stage: &mut Concrete<Arenas>,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: the context the cleanup stack was made for is the running lane's.
        unsafe {
            super::super::string_types::iterator_push_in_lane(cleanups.context, iterator, done)
        };
        Some(())
    }

    #[inline(always)]
    fn iterator_pop(&mut self, _stage: &mut Concrete<Arenas>) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: as `iterator_push`.
        unsafe { iterator_pop_in_lane(cleanups.context) }.then_some(())
    }

    #[inline(always)]
    fn store_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        let Some(local) = self.local_slot(slot) else {
            return false;
        };
        // SAFETY: as `frame_load_local`'s read of the same local.
        unsafe { *local = Value::from_bits(value) };
        true
    }

    /// A loop site's backward jump spends the lane's fuel (`LoopEdge`).
    #[inline]
    fn safepoint(&mut self, _stage: &mut Concrete<Arenas>, _proof: ()) -> Option<()> {
        self.edge_poll()
    }

    /// A loop site's backward jump takes the site's turn (`LoopEdge`).
    fn count_edge(&mut self, _stage: &mut Concrete<Arenas>) -> Option<()> {
        self.edge_count()
    }

    #[inline(always)]
    fn for_in_valid_flags(&mut self, _stage: &mut Concrete<Arenas>) -> Option<u64> {
        self.heap?;
        Some(quench_runtime::tier_surface::for_in_valid_base())
    }

    /// The `typeof` kind of the heap value `word` (`type_of_in_lane`), for a `typeof` row.
    #[inline(always)]
    fn type_of(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        word: u64,
    ) -> Option<quench_runtime::staged::value::TypeofKind> {
        let host = self.host?;
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { type_of_in_lane(host.cx, Value::from_bits(word)) }
    }

    /// The interned `typeof` result string of the name index `name` (`typeof_string_in_lane`).
    #[inline(always)]
    fn typeof_string(&mut self, _stage: &mut Concrete<Arenas>, name: u64) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: as `type_of`.
        unsafe { typeof_string_in_lane(host.cx, name) }.map(|text| (text.to_bits(), Boxing::Value))
    }

    /// SetFunctionName of `function` (`set_function_name_in_lane`), for a naming row.
    #[inline(always)]
    fn set_function_name(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        function: u64,
        name: Atom,
        site: u16,
    ) -> Option<()> {
        let host = self.host?;
        // SAFETY: as `type_of`.
        unsafe { set_function_name_in_lane(host.cx, Value::from_bits(function), name, site) }
    }

    /// A row builds its frame anew, with every capability field set: where a call took its address, every field was
    /// stored before the row's first test (a fused loop step's `i++`, back edge and test ran 190 stores of 220
    /// instructions). The call runs over a copy instead, made and written back on its own cold path.
    #[inline(always)]
    fn out_of_line<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        // SAFETY: the copy stands for the frame while the call runs, which reads nothing else of it, and is written
        // back over it; a frame owns nothing to drop, and a call that unwinds leaves the frame as it was.
        let mut copy = std::mem::ManuallyDrop::new(unsafe { std::ptr::read(self) });
        let result = run(&mut copy);
        unsafe { std::ptr::write(self, std::mem::ManuallyDrop::into_inner(copy)) };
        result
    }

    /// `value instanceof constructor` by the VM's proof of the constructor's chain, else the ordinary walk
    /// (`Decisions::instance`), which runs no guest code; `None` where only the full algorithm decides.
    #[inline(always)]
    fn instance_of(&mut self, _stage: &mut Concrete<Arenas>, value: u64, constructor: u64) -> Option<bool> {
        self.decisions?
            .instance(Value::from_bits(value), Value::from_bits(constructor))
    }

    #[inline(always)]
    fn callee_value(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let cx = self.callee?;
        // SAFETY: the running lane's context, live for the row's step.
        Some((
            unsafe { crate::dispatch_fast::running_callee(cx) }?.to_bits(),
            Boxing::Value,
        ))
    }

    #[inline(always)]
    fn capture_slot(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Boxing)> {
        // The own scope's slot first, each test its own branch: the read is the hot capture.
        if depth == 0 && !root
            && let Some(slots) = self.capture_slots
            // SAFETY: the running function's dense storage, found this run
            // (`LaneContext::capture`); the scoped read retains the bounds and marker checks.
            && let Some(value) = unsafe { quench_runtime::tier_surface::EnvironmentRuns::read_storage(slots, slot) }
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
        _stage: &mut Concrete<Arenas>,
        depth: u16,
        slot: u16,
        value: u64,
        _fact: Boxing,
    ) -> Option<()> {
        let captures = self.captures?;
        captures
            .store(depth, slot, Value::from_bits(value))
            .then_some(())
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
    fn return_raw(&mut self, stage: &mut Concrete<Arenas>, register: Register) -> Option<LaneControl> {
        let cx = self.wasm_return?;
        let value = Value::from_bits64(self.raw_read(stage, register)?)?;
        // SAFETY: the running lane's context, which `row_frame` took the completion from.
        let resumed = super::super::lane_complete_wasm_activation(cx, value)?;
        Some(LaneControl::Resumed(resumed))
    }

    /// A `Return` record's value completes its activation in the lane (`return_record_in_lane`) at the
    /// record's leaf form; `None` for a record that is no `Return` of the family (`return_form`), or a
    /// completion the lane's rules decline, which leaves the record to its miss.
    #[inline(always)]
    fn ret(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<LaneControl> {
        let (cx, leaf) = self.returns?;
        let value = self.read_value(register);
        // A leaf past the table's last form completes as the last form.
        let form = usize::from(leaf).min(RETURN_IN_LANE.len() - 1);
        let resumed = RETURN_IN_LANE[form](cx, self.registers, value)?;
        Some(LaneControl::Resumed(resumed))
    }
}

/// The allocations of a superinstruction pair (`step_out_of_line`); a literal row's are its own frame's
/// (`LiteralFrame`).
impl<const ACC: u8> quench_runtime::staged::AllocationFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        let host = self.host?;
        // SAFETY: the maker was made for the lane context this frame runs in, and the scope was read for
        // the record's ip (`ScopeReads::closure`).
        let value =
            unsafe { allocation_value(self.scope, host.cx, self.registers, allocation) }?;
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    /// The VM's definition into a literal's fresh hole (`define_element_in_lane`).
    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        array: u64,
        index: u32,
        value: u64,
    ) -> Option<()> {
        let host = self.host?;
        // SAFETY: the lane context is the running row's.
        unsafe { define_element_in_lane(host.cx, array, index, value) }.then_some(())
    }
}

impl<const ACC: u8> quench_runtime::staged::HostStepFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    /// A protocol step by the lane's fast arms (`frame_protocol`), out of line as every host step is.
    #[inline(always)]
    fn protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, Boxing)> {
        self.out_of_line(|frame| frame.out_of_line_protocol(stage, step, operands))
    }
    /// An environment slot or clone by the lane's own steps (`frame_local_step`), out of line as every host
    /// step is.
    #[inline(always)]
    fn local_step(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        self.out_of_line(|frame| frame.out_of_line_local_step(step, operand))
    }

    /// The next key of a listed for-in snapshot (`listed_for_in_next`).
    #[inline(always)]
    fn for_in_next(&mut self, stage: &mut Concrete<Arenas>, state: Register) -> Option<(u64, Boxing)> {
        let state = Value::from_bits(self.read(stage, state));
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { names_step::listed_for_in_next(self.names?, state) }
            .map(|key| (key.to_bits(), Boxing::Value))
    }
    /// ToPropertyKey of a primitive (`primitive_property_key`); an object's conversion is the general step's.
    #[inline(always)]
    fn property_key(&mut self, stage: &mut Concrete<Arenas>, source: Register) -> Option<(u64, Boxing)> {
        let value = Value::from_bits(self.read(stage, source));
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { names_step::primitive_property_key(self.names?, value) }
            .map(|key| (key.to_bits(), Boxing::Value))
    }
}

impl<const ACC: u8> EnvironmentFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    #[inline(always)]
    fn environment(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let EnvironmentReads { context, window } = self.environment?;
        // SAFETY: the running lane's context, live for the row's step.
        let storage = unsafe { environment_read(context, window) }?;
        Some((storage as u64, Boxing::Value))
    }

    #[inline(always)]
    fn environment_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        // A window whose names resolve through its scope leaves its local stores to the scope's rules (`scoped_local_store`).
        if self.scope.is_some() {
            return None;
        }
        let EnvironmentReads { context, window } = self.environment?;
        // SAFETY: as `environment`; `write` took the environment's barrier, and no collection runs in the lane.
        let storage = unsafe { environment_write_storage(context, slot, window) }?;
        // An initializing store defines over the binding's dead zone; any other stores to a live binding.
        let value = Value::from_bits(value);
        let mut stage = unsafe { environment_stage(context) };
        let storage = storage as u64;
        let stored = if initialize {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_define(
                    &mut stage, storage, slot, value,
                )
            }
        } else {
            unsafe {
                quench_runtime::staged::environment::concrete_environment_slot_store(
                    &mut stage, storage, slot, value,
                )
            }
        };
        stored.then_some(())
    }

    #[inline(always)]
    fn arguments_length(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        let (cx, flag) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { Self::read_arguments_count(cx, flag, slot) }?;
        Some((count.to_bits(), Boxing::Value))
    }

    /// The kept value at `index` of a keeping activation's `arguments` binding in local `slot`: the
    /// value after the running function's registers (`kept`), in range of the activation's count.
    #[inline(always)]
    fn argument(&mut self, _stage: &mut Concrete<Arenas>, slot: u16, index: u64) -> Option<(u64, Boxing)> {
        let (cx, flag) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { Self::read_arguments_count(cx, flag, slot) }?.as_int()?;
        let index = Value::from_bits(index)
            .as_int()
            .and_then(|index| u16::try_from(index).ok())?;
        if i32::from(index) >= count {
            return None;
        }
        Some((
            self.registers.get(Register::from_raw(self.kept + index)).to_bits(),
            Boxing::Value,
        ))
    }

    /// The keeping activation's `arguments` binding in local `slot` (`kept_binding`): the marker a forwarding
    /// read passes on, the object it makes at its last read, or a frame's binding as the Vm reads it.
    #[inline(always)]
    fn arguments_binding(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        let (cx, object) = self.kept_binding?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        let value = unsafe {
            if object {
                crate::dispatch_fast::kept_arguments_binding::<true>(cx, self.registers, slot)
            } else {
                crate::dispatch_fast::kept_arguments_binding::<false>(cx, self.registers, slot)
            }
        }?;
        Some((value.to_bits(), Boxing::Value))
    }

    /// The by-name read through the window's scope (`ScopeReads::name`): the destination and the call
    /// receiver are written by the callout, which finds the binding the scope holds.
    #[inline(always)]
    fn scoped_name(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        receiver: Option<Register>,
        atom: Atom,
    ) -> Option<()> {
        let ScopeReads {
            context, ip, site, ..
        } = self.scope?;
        // SAFETY: the running lane's context and register file, live for the row's step.
        unsafe {
            super::super::scoped_names::scoped_name_into(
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
    fn scoped_store(&mut self, _stage: &mut Concrete<Arenas>, atom: Atom, value: u64) -> Option<()> {
        let ScopeReads { context, ip, .. } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe {
            super::super::scoped_names::scoped_store_into(context, self.registers, ip, atom, value)
        }
        .then_some(())
    }

    /// The store of `value` to local `slot` through the window's scope (`ScopeReads::local`).
    #[inline(always)]
    fn scoped_local_store(&mut self, _stage: &mut Concrete<Arenas>, slot: u16, value: u64) -> Option<()> {
        let ScopeReads { context, ip, .. } = self.scope?;
        // SAFETY: as `scoped_name`.
        unsafe {
            super::super::scoped_names::scoped_local_store_into(
                context,
                self.registers,
                ip,
                slot,
                value,
            )
        }
        .then_some(())
    }
}
