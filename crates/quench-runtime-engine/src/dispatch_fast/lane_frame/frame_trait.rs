//! The lane frame as the staged `Frame` over `Concrete`: each method reads or writes the frame's state.

use super::*;

#[path = "frame_trait/memory.rs"]
mod memory;
#[path = "frame_trait/state.rs"]
mod state;
#[path = "frame_trait/vm_step.rs"]
mod vm_step;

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
        self.frame_rest_view(_stage, get, fixed, key)
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.read_value(register).to_bits()
    }

    #[inline(always)]
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, fact: Self::Fact) {
        self.frame_write(_stage, register, value, fact)
    }

    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        self.frame_this(_stage)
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
        self.frame_truthiness(_stage, register)
    }

    #[inline(always)]
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        self.frame_branch(_stage, condition)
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
        self.frame_branch_table(_stage, index, entries)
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
        self.frame_load_local(_stage, slot, _miss)
    }

    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        self.frame_allocate_value(_stage, destination, allocation, _proof)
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
        self.frame_case_index(_stage, source, start, count)
    }

    #[inline(always)]
    fn iterator_push(
        &mut self,
        _stage: &mut Concrete,
        iterator: Register,
        done: Register,
    ) -> Option<()> {
        self.frame_iterator_push(_stage, iterator, done)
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
        self.frame_store_local(_stage, slot, value, _miss)
    }

    /// A loop site's backward jump spends the lane's fuel (`LoopEdge`).
    #[inline]
    fn safepoint(&mut self, _stage: &mut Concrete, _proof: ()) -> Option<()> {
        self.edge_poll()
    }

    /// A loop site's backward jump takes the site's turn (`LoopEdge`).
    fn count_edge(&mut self, _stage: &mut Concrete) -> Option<()> {
        self.edge_count()
    }

    #[inline(always)]
    fn heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64)> {
        self.frame_heap_records(_stage)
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

    /// A row builds its frame anew, with every capability field set: where a call took its address, every field was
    /// stored before the row's first test (a fused loop step's `i++`, back edge and test ran 190 stores of 220
    /// instructions). The call runs over a copy instead, made and written back on its own cold path.
    #[inline(always)]
    fn out_of_line<R>(&mut self, call_out: impl FnOnce(&mut Self) -> R) -> R {
        // SAFETY: the copy stands for the frame while the call runs, which reads nothing else of it, and is written
        // back over it; a frame owns nothing to drop, and a call that unwinds leaves the frame as it was.
        let mut copy = std::mem::ManuallyDrop::new(unsafe { std::ptr::read(self) });
        let result = call_out(&mut copy);
        unsafe { std::ptr::write(self, std::mem::ManuallyDrop::into_inner(copy)) };
        result
    }

    #[inline(always)]
    fn vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: CallOut,
        result: Option<Register>,
    ) -> Option<(u64, Boxing)> {
        // A binary or equality call is the lane's pure operation over its operands' words: no frame handed over.
        if let Some((context, binary)) = self.binary
            && let Some((left, right, operator)) = super::frame_state::binary_call(operation)
        {
            let (left, right) = (self.operand_word(stage, left)?, self.operand_word(stage, right)?);
            // SAFETY: the running lane's context, live for the row's step.
            return unsafe { binary(context, operator, Value::from_bits(left), Value::from_bits(right)) }
                .map(|value| (value.to_bits(), Boxing::Value));
        }
        self.out_of_line(|frame| frame.out_of_line_vm_step(stage, operation, result))
    }

    /// `value instanceof constructor` by the VM's proof of the constructor's chain, else the ordinary walk
    /// (`Decisions::instance`), which runs no guest code; `None` where only the full algorithm decides.
    #[inline(always)]
    fn instance_of(&mut self, _stage: &mut Concrete, value: u64, constructor: u64) -> Option<bool> {
        self.frame_instance_of(_stage, value, constructor)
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
        self.frame_capture_slot(_stage, depth, slot, root)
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
        self.frame_return_raw(stage, register)
    }

    /// A `Return` record's value completes its activation in the lane (`return_record_in_lane`) at the
    /// record's leaf form; `None` for a record that is no `Return` of the family (`return_form`), or a
    /// completion the lane's rules decline, which leaves the record to its miss.
    #[inline(always)]
    fn ret(&mut self, _stage: &mut Concrete, register: Register) -> Option<LaneControl> {
        self.frame_ret(_stage, register)
    }
}

impl<const ACC: u8> WasmFrame<Concrete> for LaneFrame<ACC> {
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
        self.frame_wasm_read(_stage, register, rep)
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
        self.frame_wasm_write(_stage, register, word, rep)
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

    /// The VM's load of the global bound in `binding`, where the frame holds the rules (`globals`).
    #[inline(always)]
    fn wasm_global_load(&mut self, _stage: &mut Concrete, binding: u64) -> Option<u64> {
        self.frame_wasm_global_load(_stage, binding)
    }

    /// The VM's store of `value` to the mutable global bound in `binding`, where the frame holds the
    /// rules (`globals`); a binding that is no such global leaves the row to its miss.
    #[inline(always)]
    fn wasm_global_store(&mut self, _stage: &mut Concrete, binding: u64, value: u64) -> Option<()> {
        self.frame_wasm_global_store(_stage, binding, value)
    }

    /// The running instance's slot `slot`, as its register encoding, where the lane holds the
    /// instance-state rules (`globals`).
    #[inline(always)]
    fn wasm_instance_slot(&mut self, _stage: &mut Concrete, slot: u32) -> Option<u64> {
        self.frame_wasm_instance_slot(_stage, slot)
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
        self.frame_vector_constant(stage, constant)
    }

    /// Define `register` with the vector `bytes` in a fresh cell, answering its word.
    #[inline(always)]
    fn set_vector(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        bytes: [u8; 16],
    ) -> Option<u64> {
        self.frame_set_vector(_stage, register, bytes)
    }

    /// The bytes of the function's memory, where the row addresses them directly (`memory`).
    #[inline(always)]
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        self.frame_direct_memory()
    }

    /// The bytes of the Wasm memory value in `register`, resolved through the lane context
    /// (`wasm_memory_of`), and its index type. A memory the lane cannot address leaves the row.
    #[inline(always)]
    fn wasm_memory(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        self.frame_wasm_memory(_stage, register)
    }

    /// The page size of the Wasm memory value in `register`, through the lane context.
    #[inline(always)]
    fn wasm_memory_page_bits(&mut self, _stage: &mut Concrete, register: Register) -> Option<u32> {
        self.frame_wasm_memory_page_bits(_stage, register)
    }
}

impl<const ACC: u8> EnvironmentFrame<Concrete> for LaneFrame<ACC> {
    #[inline(always)]
    fn environment(&mut self, _stage: &mut Concrete) -> Option<(u64, Boxing)> {
        self.frame_environment(_stage)
    }

    #[inline(always)]
    fn environment_write(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        self.frame_environment_write(_stage, slot, value, initialize)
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
        self.frame_argument(_stage, slot, index)
    }

    /// The keeping activation's `arguments` binding in local `slot` (`kept_binding`): the marker a forwarding
    /// read passes on, the object it makes at its last read, or a frame's binding as the Vm reads it.
    #[inline(always)]
    fn arguments_binding(&mut self, _stage: &mut Concrete, slot: u16) -> Option<(u64, Boxing)> {
        self.frame_arguments_binding(_stage, slot)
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
        self.frame_scoped_name(_stage, destination, receiver, atom)
    }

    /// The store of `value` to the `with` object the window's scope holds the name in (`ScopeReads::store`).
    #[inline(always)]
    fn scoped_store(&mut self, _stage: &mut Concrete, atom: u32, value: u64) -> Option<()> {
        self.frame_scoped_store(_stage, atom, value)
    }

    /// The store of `value` to local `slot` through the window's scope (`ScopeReads::local`).
    #[inline(always)]
    fn scoped_local_store(&mut self, _stage: &mut Concrete, slot: u16, value: u64) -> Option<()> {
        self.frame_scoped_local_store(_stage, slot, value)
    }
}
