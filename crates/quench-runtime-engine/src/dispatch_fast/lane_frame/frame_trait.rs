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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn rest_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        get: bool,
        fixed: usize,
        key: Option<Register>,
    ) -> Option<(u64, Self::Fact)> {
        self.frame_rest_view(_stage, get, fixed, key)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.read_value(register).to_bits()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, fact: Self::Fact) {
        self.frame_write(_stage, register, value, fact)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        self.frame_this(_stage)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn this_value(&mut self, stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let this = self.this(stage);
        (this != Value::DELETED.to_bits()).then_some((this, Boxing::Value))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn define_this(&mut self, _stage: &mut Concrete<Arenas>, destination: Register, this: u64) {
        self.registers.set(destination, Value::from_bits(this));
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, Self::Fact) {
        (constant.value.to_bits(), Boxing::Value)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn truthiness(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<bool> {
        self.frame_truthiness(_stage, register)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> LaneControl {
        self.frame_branch(_stage, condition)
    }

    #[inline]
    fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> LaneControl {
        LaneControl::Edge(Edge::Target)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn branch_table(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        index: u64,
        entries: u32,
    ) -> Option<LaneControl> {
        self.frame_branch_table(_stage, index, entries)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, Boxing) {
        (Value::boolean(condition).to_bits(), Boxing::Value)
    }

    /// The local `slot` of the running activation: its window's where the run holds one
    /// (`window`), else the frame's. An uninitialized binding (the deleted marker) is the row's miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn object_like(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> Option<()> {
        let host = self.host?;
        // SAFETY: the test was made for the lane context this frame runs in.
        unsafe { object_like_in_lane(host.cx, Value::from_bits(word)) }.then_some(())
    }

    /// Writes local `slot` of the running activation, its window's where the run holds one (`window`).
    /// The window's environment is young (`window_environment`) or remembered, so a plain local
    /// needs no barrier: no collection runs in the lane.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn case_index(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        source: Register,
        start: u32,
        count: u16,
    ) -> Option<(u64, Self::Fact)> {
        self.frame_case_index(_stage, source, start, count)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn iterator_push(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        self.frame_iterator_push(_stage, iterator, done)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn iterator_pop(&mut self, _stage: &mut Concrete<Arenas>) -> Option<()> {
        let cleanups = self.cleanups?;
        // SAFETY: as `iterator_push`.
        unsafe { iterator_pop_in_lane(cleanups.context) }.then_some(())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        self.frame_store_local(_stage, slot, value, _miss)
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

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn for_in_valid_flags(&mut self, _stage: &mut Concrete<Arenas>) -> Option<u64> {
        self.frame_for_in_valid_flags(_stage)
    }

    /// The `typeof` kind of the heap value `word` (`type_of_in_lane`), for a `typeof` row.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn typeof_string(&mut self, _stage: &mut Concrete<Arenas>, name: u64) -> Option<(u64, Boxing)> {
        let host = self.host?;
        // SAFETY: as `type_of`.
        unsafe { typeof_string_in_lane(host.cx, name) }.map(|text| (text.to_bits(), Boxing::Value))
    }

    /// SetFunctionName of `function` (`set_function_name_in_lane`), for a naming row.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn instance_of(&mut self, _stage: &mut Concrete<Arenas>, value: u64, constructor: u64) -> Option<bool> {
        self.frame_instance_of(_stage, value, constructor)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn callee_value(&mut self, _stage: &mut Concrete<Arenas>) -> Option<(u64, Boxing)> {
        let cx = self.callee?;
        // SAFETY: the running lane's context, live for the row's step.
        Some((
            unsafe { crate::dispatch_fast::running_callee(cx) }?.to_bits(),
            Boxing::Value,
        ))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn capture_slot(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Boxing)> {
        self.frame_capture_slot(_stage, depth, slot, root)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn returns_raw(&self) -> bool {
        self.wasm_return.is_some()
    }

    /// A raw return's word completes the Wasm activation it returns from (`lane_complete_wasm_activation`),
    /// the word is the returned value where no tag claims it. The resumption
    /// is handed to `generated_row` (`LaneControl::Resumed`). A tag-claimed word, or no Wasm activation to
    /// return to, leaves the row to its miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn return_raw(&mut self, stage: &mut Concrete<Arenas>, register: Register) -> Option<LaneControl> {
        self.frame_return_raw(stage, register)
    }

    /// A `Return` record's value completes its activation in the lane (`return_record_in_lane`) at the
    /// record's leaf form; `None` for a record that is no `Return` of the family (`return_form`), or a
    /// completion the lane's rules decline, which leaves the record to its miss.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ret(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> Option<LaneControl> {
        self.frame_ret(_stage, register)
    }
}

/// The allocations of a superinstruction pair (`step_out_of_line`); a literal row's are its own frame's
/// (`LiteralFrame`).
impl<const ACC: u8> quench_runtime::staged::AllocationFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        self.frame_allocate_value(_stage, destination, allocation, _proof)
    }

    /// The VM's definition into a literal's fresh hole (`define_element_in_lane`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn protocol(
        &mut self,
        stage: &mut Concrete<Arenas>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, Boxing)> {
        self.out_of_line(|frame| frame.out_of_line_protocol(stage, step, operands))
    }
    /// Select the local operation before crossing into its out-of-line host.
    /// Only the selected operands escape, so the row need not materialize a frame.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn local_step(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        self.frame_local_step(step, operand)
    }

    /// The next key of a listed for-in snapshot (`listed_for_in_next`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn for_in_next(&mut self, stage: &mut Concrete<Arenas>, state: Register) -> Option<(u64, Boxing)> {
        let state = Value::from_bits(self.read(stage, state));
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { names_step::listed_for_in_next(self.names?, state) }
            .map(|key| (key.to_bits(), Boxing::Value))
    }
    /// ToPropertyKey of a primitive (`primitive_property_key`); an object's conversion is the general step's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn property_key(&mut self, stage: &mut Concrete<Arenas>, source: Register) -> Option<(u64, Boxing)> {
        let value = Value::from_bits(self.read(stage, source));
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { names_step::primitive_property_key(self.names?, value) }
            .map(|key| (key.to_bits(), Boxing::Value))
    }
}

impl<const ACC: u8> EnvironmentFrame<Concrete<Arenas>> for LaneFrame<ACC> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn environment(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        self.frame_environment(_stage, slot)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn environment_write(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        self.frame_environment_write(_stage, slot, value, initialize)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn arguments_length(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        let (cx, flag) = self.arguments?;
        // SAFETY: the running lane's context, live for the row's step.
        let count = unsafe { Self::read_arguments_count(cx, flag, slot) }?;
        Some((count.to_bits(), Boxing::Value))
    }

    /// The kept value at `index` of a keeping activation's `arguments` binding in local `slot`: the
    /// value after the running function's registers (`kept`), in range of the activation's count.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn argument(&mut self, _stage: &mut Concrete<Arenas>, slot: u16, index: u64) -> Option<(u64, Boxing)> {
        self.frame_argument(_stage, slot, index)
    }

    /// The keeping activation's `arguments` binding in local `slot` (`kept_binding`): the marker a forwarding
    /// read passes on, the object it makes at its last read, or a frame's binding as the Vm reads it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn arguments_binding(&mut self, _stage: &mut Concrete<Arenas>, slot: u16) -> Option<(u64, Boxing)> {
        self.frame_arguments_binding(_stage, slot)
    }

    /// The by-name read through the window's scope (`ScopeReads::name`): the destination and the call
    /// receiver are written by the callout, which finds the binding the scope holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scoped_name(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        receiver: Option<Register>,
        atom: Atom,
    ) -> Option<()> {
        self.frame_scoped_name(_stage, destination, receiver, atom)
    }

    /// The store of `value` to the `with` object the window's scope holds the name in (`ScopeReads::store`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scoped_store(&mut self, _stage: &mut Concrete<Arenas>, atom: Atom, value: u64) -> Option<()> {
        self.frame_scoped_store(_stage, atom, value)
    }

    /// The store of `value` to local `slot` through the window's scope (`ScopeReads::local`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scoped_local_store(&mut self, _stage: &mut Concrete<Arenas>, slot: u16, value: u64) -> Option<()> {
        self.frame_scoped_local_store(_stage, slot, value)
    }
}
