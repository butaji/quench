//! Lane returns: the inlined run, lane body exits and the return records they settle.

use super::*;

/// The calls native code runs as their callees' rows: a lane body's (`LaneMethod`) or a loop region's
/// (`CallCode`), their frames, whether the frames' registers are in the activation's register file past
/// the caller's (a stitched body's or region's) and not in the scratch window the code fills, and the
/// registers of the function that makes them.
#[derive(Clone, Copy)]
pub(super) struct InlinedRun<'a> {
    pub(super) frames: &'a [crate::compiled::InlinedCall],
    pub(super) framed: bool,
    pub(super) caller_registers: u16,
}

impl<'a> InlinedRun<'a> {
    pub(super) fn of_body(method: &'a crate::compiled::LaneMethod) -> Self {
        Self {
            frames: &method.inlined,
            framed: method.framed(),
            caller_registers: method.caller_registers(),
        }
    }

    /// A BaseJIT region's: its frames' registers are in the register file.
    pub(super) fn of_region(calls: &'a crate::compiled::CallCode) -> Self {
        Self {
            frames: &calls.inlined,
            framed: true,
            caller_registers: calls.caller_registers(),
        }
    }
}

/// Where the lane continues after a run of `method`, `own`'s body, on the activation whose
/// registers are `r`: the activations of the native frames it left inside first
/// (`native_frames::advance_into_frames`), then the record its leave names in the innermost, or the
/// innermost's completion; `body_left_in_lane` adds the leave as feedback (`LaneMethod::feedback`).
pub(crate) enum LaneBodyLeft {
    /// Irreversible cancellation leaves the lane without dispatching another record.
    Terminated,
    Resume(Registers, Ip, Carried),
    /// The activation's body raised an exception (`Vm::lane_raised`) at the record: the
    /// lane unwinds from it, or the call that made the activation pops it (`body_calls::body_returned_in_lane`).
    Raised(Ip),
    /// The activation completes with the value, by the record.
    Completed(Ip, Value),
}

/// Lane-stack room a frameless call's growth reserves at least: a common window.
pub(super) const LANE_SCRIPT_WINDOW: usize = 4 * ACTIVATION_FILL_BLOCK;

lane_handler! {
    /// A Wasm view's return: the Wasm activation's completion first, which a Wasm callee
    /// returns to far more often than to a script caller; any other takes
    /// `return_general_in_lane`'s order.
    pub(super) fn lane_return_wasm<>(cx, r, ip, i, view) {
        let lane = &mut LaneReturn { cx, ip: std::ptr::null() };
        if let Some(resumed) =
            quench_runtime::staged::wasm_activation::step_wasm_return_of(lane, r.get(i.a))
        {
            resume!(cx, resumed)
        }
        sibling!(cx, return_general_in_lane, r, ip, view)
    }
}

#[cold]
#[inline(never)]
fn return_constant_past_op_cold<const LEAF: u8>(
    cx: *mut LaneContext,
    next: Ip,
    value: Value,
) -> Option<Resumed> {
    complete_past_op_in_lane::<LEAF>(cx, value).or_else(|| complete_returning_in_lane(cx, next, value))
}

return_handler! {
    /// `LoadConst` of the register the next record, a `Return`, returns
    /// (`specialize_constant_returns`): the constant's return in one record (`step_return_one_op_of`),
    /// with any other completion handled out of line (`return_constant_past_op_cold`).
    pub(super) fn return_constant_miss<LEAF: u8>(cx, r, ip, i, view) {
        // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
        unsafe { (*(*cx).vm).reset_extra_returns_if_set() };
        let value = i.constant();
        let mut stage = completions::LaneScriptReturn::<LEAF>::running(cx);
        let resumed = match quench_runtime::staged::call_return::step_return_one_op_of(&mut stage, value) {
            Some(returned) => Some(completions::resumed_script(cx, returned)),
            None => return_constant_past_op_cold::<LEAF>(cx, following(ip), value),
        };
        if let Some(resumed) = resumed {
            resume!(cx, resumed)
        }
        // The `LoadConst`, then its `Return` record (`specialize_constant_returns` pairs them on
        // one register), which completes every other activation in the lane: a general step
        // left the lane for the rest of the activation (semver-ranges: a constructor's
        // implicit `return;`, 184K general steps; 1.7% of its steady instructions).
        r.set(i.a, value);
        next!(cx, r, following(ip), view)
    }
}

/// `return_record_in_lane` of a record whose value count is settled (`Vm::settle_return_count`).
#[inline(always)]
pub(crate) fn return_counted_in_lane<const LEAF: u8>(
    cx: *mut LaneContext,
    window: Registers,
    value: Value,
) -> Option<Resumed> {
    let one_op = quench_runtime::staged::call_return::step_return_one_op_of(
        &mut completions::LaneScriptReturn::<LEAF> { cx, window },
        value,
    );
    match one_op {
        Some(returned) => Some(completions::resumed_script(cx, returned)),
        None => completions::complete_past_op_in_lane::<LEAF>(cx, value),
    }
}

return_handler! {
    /// A `Return` record's miss: a record of no values (`RETURN_NO_VALUES`) settles its zero
    /// return count inline when no extra returns are pending and completes the activation
    /// without a stack frame; any multi-return cleanup or non-void return takes `return_general_in_lane`.
    pub(super) fn return_miss<LEAF: u8>(cx, r, ip, i, view) {
        if i.b != quench_runtime::bytecode::RETURN_NO_VALUES {
            sibling!(cx, return_general_in_lane, r, ip, view)
        }
        // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
        let vm = unsafe { vm(cx) };
        if vm.last_return_count() > 1 {
            sibling!(cx, return_general_in_lane, r, ip, view)
        }
        vm.set_zero_return_count_inline();
        let one_op = quench_runtime::staged::call_return::step_return_one_op_of(
            &mut completions::LaneScriptReturn::<LEAF> { cx, window: r },
            r.get(i.a),
        );
        if let Some(returned) = one_op {
            resume!(cx, completions::resumed_script(cx, returned))
        }
        sibling!(cx, return_past_op_miss::<LEAF>, r, ip, view)
    }
}

return_handler! {
    /// Cold tail continuation for `return_miss` when the caller frame requires slow-path pop.
    #[cold]
    #[inline(never)]
    pub(super) fn return_past_op_miss<LEAF: u8>(cx, r, ip, i, view) {
        if let Some(resumed) = return_counted_in_lane::<LEAF>(cx, r, r.get(i.a)) {
            resume!(cx, resumed)
        }
        sibling!(cx, return_general_in_lane, r, ip, view)
    }
}

lane_handler! {
    /// The return past the common one (`complete_past_op_in_lane`): another
    /// program's activation or leaf, which a cross-module return hits once before
    /// requickening to `return_cross_in_lane`; any other completion takes
    /// `return_other_in_lane`. Out of line, so the lane's return row keeps its registers.
    #[inline(never)]
    pub(super) fn return_general_in_lane<>(cx, r, ip, i, view) {
        let no_values = i.b == quench_runtime::bytecode::RETURN_NO_VALUES;
        // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
        unsafe { (*(*cx).vm).settle_return_count(no_values) };
        let value = r.get(i.a);
        let (callee_base, script) = unsafe { ((*cx).base, (*cx).script_calls) };
        if !unsafe { (*cx).leaf.call }.is_null() {
            let form = unsafe { (*cx).leaf.form };
            let is_cross = unsafe { (*cx).leaf.caller_program }.is_some();
            if let Some(returned) = complete_leaf_in_lane(cx, value, form) {
                if is_cross && script {
                    // SAFETY: `callee_base` is the returning view's base, captured before `complete_leaf_in_lane` restored caller.
                    unsafe { requicken_at(callee_base, ip, lane_row!(return_cross_in_lane)) };
                }
                resume!(cx, completions::resumed_script(cx, returned))
            }
        }
        if let Some(resumed) = quench_runtime::staged::call_return::step_cross_return_of(
            &mut completions::LaneChain { cx },
            value,
        ) {
            if script {
                // SAFETY: `callee_base` is the returning view's base, captured before `step_cross_return_of` switched to caller.
                unsafe { requicken_at(callee_base, ip, lane_row!(return_cross_in_lane)) };
            }
            resume!(cx, resumed)
        }
        sibling!(cx, return_other_in_lane, r, ip, view)
    }
}

lane_handler! {
    /// Specialized return handler for `Return` sites proven to return across programs
    /// (`return_general_in_lane` requickens here so subsequent returns skip `protocol_row`).
    #[inline(never)]
    pub(super) fn return_cross_in_lane<>(cx, r, ip, i, view) {
        // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
        unsafe { (*(*cx).vm).settle_return_count(i.b == quench_runtime::bytecode::RETURN_NO_VALUES) };
        let value = r.get(i.a);
        if !unsafe { (*cx).leaf.call }.is_null() {
            let form = unsafe { (*cx).leaf.form };
            if let Some(returned) = complete_leaf_in_lane(cx, value, form) {
                resume!(cx, completions::resumed_script(cx, returned))
            }
        }
        if let Some((caller_registers, next)) = return_cross_header(cx, value) {
            next!(cx, caller_registers, next, Carried::script(cx))
        }
        sibling!(cx, return_cross_fallback_in_lane, r, ip, view)
    }
}

lane_handler! {
    /// Cold fallback for `return_cross_in_lane` when the return is not a leaf or simple cross plain pop.
    #[cold]
    #[inline(never)]
    pub(super) fn return_cross_fallback_in_lane<>(cx, r, ip, i, view) {
        let value = r.get(i.a);
        if let Some(resumed) = quench_runtime::staged::call_return::step_cross_return_of(
            &mut completions::LaneChain { cx },
            value,
        ) {
            resume!(cx, resumed)
        }
        let window = Registers(unsafe { vm(cx) }.lane_stack.plain.registers.get());
        if let Some(returned) = lane_return_header::<false>(cx, window, value) {
            resume!(cx, completions::resumed_script(cx, returned))
        }
        sibling!(cx, return_other_in_lane, r, ip, view)
    }
}

/// Direct pop of a plain cross-program activation (`CROSSES_FLAG` only, caller keeps result),
/// skipping `ActivationView` construction and `pop_returning_frame`.
#[inline(always)]
fn return_cross_header(cx: *mut LaneContext, value: Value) -> Option<(Registers, Ip)> {
    use quench_runtime::staged::frame::{BODY_FLAG, CROSSES_FLAG, NATIVE_FLAG, SIDE_FLAGS};
    let vm = unsafe { vm(cx) };
    let stack: &mut LaneStack = &mut vm.lane_stack;
    if stack.plain.depth.get() == 0 {
        return None;
    }
    let window = Registers(stack.plain.registers.get());
    let packed = quench_runtime::staged::call_complete::frame_packed(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        window.0.expose_provenance() as u64,
    );
    if packed & (SIDE_FLAGS | BODY_FLAG | NATIVE_FLAG) != CROSSES_FLAG {
        return None;
    }
    let (call, caller_registers, caller_base) = window.plain_caller();
    // SAFETY: `call` belongs to the caller's live view.
    let destination = unsafe { (*call).a };
    if destination & quench_runtime::bytecode::RETURN_REGISTER != 0 {
        return None;
    }
    let caller_program = stack.sides.get_mut().pop()?.caller_program;
    quench_runtime::staged::protocol::pop_plain(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        stack.plain_frames_word() as u64,
        window.0.expose_provenance() as u64,
    );
    stack.frames_changed();
    // SAFETY: a plain window belongs to `stack.values`.
    unsafe { stack.values.set_top(window.0) };
    stack.drop_owned_from(stack.activation_count());
    enter_program_in_lane(cx, caller_program);
    unsafe { ((*cx).registers, (*cx).base) = (caller_registers, caller_base) };
    caller_registers.set(destination & quench_runtime::bytecode::REGISTER_MASK, value);
    Some((caller_registers, following(call)))
}

lane_handler! {
    /// `return_general_in_lane` of any other activation's completion; a frame's return is the
    /// general step's (`Vm::step` of the `Return` record, which leaves the lane to pop the frame).
    #[inline(never)]
    pub(super) fn return_other_in_lane<>(cx, r, ip, i, view) {
        let value = r.get(i.a);
        if let Some(resumed) = complete_native_step_in_lane(cx, value) {
            resume!(cx, resumed)
        }
        if let Some(resumed) = lane_complete_wasm_activation(cx, value) {
            resume!(cx, resumed)
        }
        if let Some(resumed) = quench_runtime::staged::call_return::step_returning_chain_of(
            &mut completions::LaneChain { cx },
            value,
        ) {
            resume!(cx, resumed)
        }
        if let Some(resumed) = complete_returning_in_lane(cx, ip, value) {
            resume!(cx, resumed)
        }
        resume!(cx, general_step(cx, r, ip, view))
    }
}

/// The lane's primitives of a Wasm activation's and a JavaScript import's return (`WasmReturn`):
/// `ip` is the returning record.
pub(super) struct LaneReturn {
    pub(super) cx: *mut LaneContext,
    pub(super) ip: Ip,
}

impl quench_runtime::staged::wasm_activation::WasmReturn for LaneReturn {
    type Resume = Resumed;
    type Popped = (ActivationView, MemoryView);
    type Value = Value;
    type Export = Option<quench_runtime::WasmType>;
    type Import = ToWasmCall;
    #[inline(always)]
    fn innermost(&mut self) -> Option<(bool, u64)> {
        let top = unsafe { vm(self.cx) }.lane_stack.top_frame()?;
        // SAFETY: the call record belongs to the caller's live view.
        Some((
            top.completion().is_some(),
            u64::from(unsafe { (*top.call()).a }),
        ))
    }
    #[inline(always)]
    fn pop(&mut self) -> Self::Popped {
        let frame = unsafe { vm(self.cx) }
            .lane_stack
            .pop_activation()
            .expect("the returning activation is the innermost");
        let memory = restore_caller_in_lane(self.cx, &frame).0;
        (frame, memory)
    }
    fn export_result(&mut self, popped: &Self::Popped) -> Option<Self::Export> {
        popped.0.export_result()
    }
    #[inline(always)]
    fn enter_script_caller(&mut self, popped: &Self::Popped) {
        enter_program_in_lane(self.cx, popped.0.caller_program());
        unsafe {
            ((*self.cx).inline_calls, (*self.cx).instance) = (false, Value::DELETED);
            set_script_calls_in_lane(self.cx, true)
        };
    }
    fn export_value(&mut self, value: Value, export: Self::Export) -> Value {
        unsafe { vm(self.cx) }.wasm_export_result(value, export)
    }
    #[inline(always)]
    fn import(&mut self) -> ToWasmCall {
        unsafe { vm(self.cx) }
            .lane_stack
            .top_frame()
            .expect("the import's activation is the innermost")
            .payload()
            .to_wasm()
    }
    #[inline(always)]
    fn import_value(&mut self, call: ToWasmCall, value: Value) -> Option<Value> {
        let vm = unsafe { vm(self.cx) };
        match call.result {
            None => Some(Value::UNDEFINED),
            Some(ty) => value
                .as_number()
                .and_then(|number| {
                    quench_runtime::staged::wasm_activation::import_result(ty, number)
                })
                .map(|wasm| vm.encode_wasm_value(wasm)),
        }
    }
    #[inline(always)]
    fn enter_wasm_caller(&mut self, call: ToWasmCall, popped: &mut Self::Popped) {
        let cx = self.cx;
        enter_program_in_lane(cx, popped.0.caller_program());
        let memory = call.memory.map_or(MemoryView::NONE, |binding| {
            let fresh = memory_view(unsafe { vm(cx) }, binding);
            unsafe { (*cx).resolved = (binding, fresh) };
            fresh
        });
        unsafe {
            ((*cx).inline_calls, (*cx).instance, (*cx).memory) = (true, call.instance, memory);
            set_script_calls_in_lane(cx, false)
        };
        popped.1 = memory;
    }
    fn return_from_frame(&mut self, value: Value) -> Resumed {
        Resumed::Exit(frame_return(unsafe { vm(self.cx) }, self.ip, value))
    }
    #[inline(always)]
    fn resume_caller(&mut self, (frame, memory): Self::Popped, value: Value) -> Resumed {
        resume_after_call_in_lane(&frame, memory, value)
    }
}

/// The value-producing records that may return their result from the frame
/// (`returns_in_lane`), as `returning_miss` parameters.
pub(super) const RETURNING_FIELD: u8 = 0;

pub(super) const RETURNING_UNARY: u8 = 1;

pub(super) const RETURNING_BINARY: u8 = 2;

pub(super) const RETURNING_OBJECT: u8 = 3;

pub(super) const RETURNING_LITERAL: u8 = 4;

/// A `RETURNING_FIELD` read of a register or `this` at a site that reads neither `name` nor
/// `length`: the site's primary own entry (`Vm::primary_own_field_hit`), installed by
/// `row_returning_field_first`.
pub(super) const RETURNING_FIELD_OWN: u8 = 5;

/// `RETURNING_FIELD_OWN` at a site past one shape (`Vm::polymorphic_field_hit`).
pub(super) const RETURNING_FIELD_POLYMORPHIC: u8 = 6;

/// `RETURNING_FIELD_OWN` at a site whose primary entry names a prototype holder
/// (`Vm::primary_holder_field_hit`).
pub(super) const RETURNING_FIELD_HOLDER: u8 = 7;

/// `RETURNING_FIELD_OWN` at a site with an inherited entry (`Vm::inherited_field_hit`).
pub(super) const RETURNING_FIELD_INHERITED: u8 = 8;

/// `RETURNING_FIELD` of a nested site whose steps hit primary own entries
/// (`nested_hit_in_lane`).
pub(super) const RETURNING_FIELD_NESTED: u8 = 9;

/// A returning `MakeObjectLiteral` (`return { ... }`): the literal the `MakeObjectLiteral` row
/// makes, returned from the frame.
pub(super) const RETURNING_OBJECT_LITERAL: u8 = 10;

/// `RETURNING_FIELD` of a private name of a register or `this`: the site's private field
/// (`LaneFrame::private_value`); a method, accessor or missing field takes `RETURNING_FIELD`.
pub(super) const RETURNING_FIELD_PRIVATE: u8 = 11;

/// `RETURNING_FIELD` at a site whose reads met a getter (`FieldSiteTier::Getter`): the getter
/// activation first, as `get_field_getter_miss` makes it, so no cached data probe precedes it.
pub(super) const RETURNING_FIELD_GETTER: u8 = 12;
