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

miss_projection! { @lane @raw
    /// A Wasm view's return: the Wasm activation's completion first, which a Wasm callee
    /// returns to far more often than to a script caller; any other takes
    /// `return_general_in_lane`'s order.
    pub(super) fn lane_return_wasm<>(cx, r, ip, i, view)
        let lane = LaneReturn::live(cx);
        => let Some(resumed) = quench_runtime::staged::wasm_activation::step_wasm_return_of(lane, r.get(Register::from_raw(i.a))), resume, else sibling!(return_general_in_lane)
}

struct ConstantReturnStage<const LEAF: u8> {
    script: completions::LaneScriptReturn<LEAF>,
    next: Ip,
}

impl<const LEAF: u8> quench_runtime::staged::call_return::ScriptReturn
    for ConstantReturnStage<LEAF>
{
    type Value = Value;
    type Returned = Resumed;
    fn leaf(&self) -> bool {
        self.script.leaf()
    }
    fn leaf_header(&mut self, value: Value) -> Option<Resumed> {
        self.script
            .leaf_header(value)
            .map(|res| completions::resumed_script(self.script.cx, res))
    }
    fn complete_leaf(&mut self, value: Value) -> Option<Resumed> {
        self.script
            .complete_leaf(value)
            .map(|res| completions::resumed_script(self.script.cx, res))
    }
    fn plain_header(&mut self, value: Value) -> Option<Resumed> {
        self.script
            .plain_header(value)
            .map(|res| completions::resumed_script(self.script.cx, res))
    }
    fn returning_run(&mut self) -> Option<usize> {
        self.script.returning_run()
    }
    fn pop_returning(&mut self, above: usize) {
        self.script.pop_returning(above);
    }
    fn side_return(&mut self, value: Value) -> Option<Resumed> {
        self.script
            .side_return(value)
            .map(|res| completions::resumed_script(self.script.cx, res))
    }
}

impl<const LEAF: u8> quench_runtime::staged::call_return::ConstantReturn
    for ConstantReturnStage<LEAF>
{
    fn complete_other(&mut self, value: Value) -> Option<Resumed> {
        complete_returning_in_lane(self.script.cx, self.next, value)
    }
}

/// The constant's return, or the `LoadConst`'s own record taken as the completion past the common one.
fn constant_return_step<const LEAF: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
    unsafe { (*(*cx).vm).reset_extra_returns_if_set() };
    let value = i.constant();
    let mut stage = ConstantReturnStage {
        script: completions::LaneScriptReturn::<LEAF>::running(cx),
        next: following(ip),
    };
    if let Some(resumed) = quench_runtime::staged::call_return::step_constant_return_of(&mut stage, value) {
        return resumed;
    }
    // The `LoadConst`, then its `Return` record (`specialize_constant_returns` pairs them on
    // one register), which completes every other activation in the lane: a general step
    // left the lane for the rest of the activation (semver-ranges: a constructor's
    // implicit `return;`, 184K general steps; 1.7% of its steady instructions).
    r.set(Register::from_raw(i.a), value);
    Resumed::At(r, following(ip), view)
}

miss_projection! { @return @raw
    /// `LoadConst` of the register the next record, a `Return`, returns
    /// (`specialize_constant_returns`): the constant's return in one record (`step_constant_return_of`).
    /// Any return past the common one completes as the `Return` record after it does: a
    /// constructor's implicit `return;` substitutes its receiver in the lane.
    pub(super) fn return_constant_miss<LEAF: u8>(cx, r, ip, i, view)
        chain [ resume constant_return_step::<LEAF>(cx, r, ip, i, view) ]
}

/// `return_record_in_lane` of a record whose value count is settled (`Vm::settle_return_count`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

miss_projection! { @return @raw
    /// A `Return` record's miss: a record of no values, which the staged decoder refuses
    /// (`RETURN_NO_VALUES`), settles its count and completes as the decoded record does
    /// (`return_counted_in_lane`); any other return takes `return_general_in_lane`.
    pub(super) fn return_miss<LEAF: u8>(cx, r, ip, i, view)
        => let Some(resumed) = if i.b == quench_runtime::bytecode::RETURN_NO_VALUES {
            // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
            unsafe { (*(*cx).vm).settle_return_count(true) };
            return_counted_in_lane::<LEAF>(cx, r, r.get(Register::from_raw(i.a)))
        } else {
            None
        }, resume, else sibling!(return_general_in_lane)
}

/// The completion of a return past the common one, or `None` where `return_other_in_lane` takes it.
fn return_general_step(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Option<Resumed> {
    let no_values = i.b == quench_runtime::bytecode::RETURN_NO_VALUES;
    // SAFETY: `cx` points to the active `LaneContext`, whose `vm` outlives every lane call.
    unsafe { (*(*cx).vm).settle_return_count(no_values) };
    let value = r.get(Register::from_raw(i.a));
    if let Some(resumed) = complete_native_step_in_lane(cx, value) {
        return Some(resumed);
    }
    if let Some(resumed) = lane_complete_wasm_activation(cx, value) {
        return Some(resumed);
    }
    if let Some(resumed) = quench_runtime::staged::call_return::step_cross_return_of(
        &mut completions::LaneChain { cx },
        value,
    ) {
        return Some(resumed);
    }
    quench_runtime::staged::call_return::step_returning_chain_of(
        &mut completions::LaneChain { cx },
        value,
    )
}

miss_projection! { @lane @raw
    /// The return past the common one (`complete_past_op_in_lane`): another
    /// program's activation, which a program that calls across programs returns from as
    /// often as the common return; any other completion takes `return_other_in_lane`. Out of
    /// line, so the lane's return row keeps its registers.
    #[inline(never)]
    pub(super) fn return_general_in_lane<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = return_general_step(cx, r, i), else sibling!(return_other_in_lane); resume resumed ]
}

miss_projection! { @lane @raw
    /// `return_general_in_lane` of any other activation's completion; a frame's return is the
    /// general step's (`Vm::step` of the `Return` record, which leaves the lane to pop the frame).
    #[inline(never)]
    pub(super) fn return_other_in_lane<>(cx, r, ip, i, view)
        => let Some(resumed) = complete_returning_in_lane(cx, ip, r.get(Register::from_raw(i.a))), resume
}

/// A return consumes the live activation. Only its retired state can resume the caller.
pub(super) struct LaneReturn<State = Live> {
    cx: *mut LaneContext,
    state: State,
}

pub(super) struct Live;
pub(super) struct Retired {
    frame: ActivationView,
    memory: MemoryView,
}

impl LaneReturn<Live> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn live(cx: *mut LaneContext) -> Self {
        Self { cx, state: Live }
    }
}

impl quench_runtime::staged::wasm_activation::WasmReturn for LaneReturn<Live> {
    type Resume = Resumed;
    type Popped = LaneReturn<Retired>;
    type ReturnIp = Ip;
    type Value = Value;
    type Export = Option<quench_runtime::WasmType>;
    type Import = ToWasmCall;
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn innermost(&mut self) -> Option<(bool, u64)> {
        let top = unsafe { vm(self.cx) }.lane_stack.top_frame()?;
        // SAFETY: the call record belongs to the caller's live view.
        Some((
            top.completion().is_some(),
            u64::from(unsafe { (*top.call()).a }),
        ))
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn pop(self) -> Self::Popped {
        let frame = unsafe { vm(self.cx) }
            .lane_stack
            .pop_activation()
            .expect("the returning activation is the innermost");
        let memory = restore_caller_in_lane(self.cx, &frame).0;
        LaneReturn { cx: self.cx, state: Retired { frame, memory } }
    }
    fn export_result(popped: &Self::Popped) -> Option<Self::Export> {
        popped.state.frame.export_result()
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter_script_caller(popped: &Self::Popped) {
        enter_program_in_lane(popped.cx, popped.state.frame.caller_program());
        unsafe {
            ((*popped.cx).inline_calls, (*popped.cx).instance) = (false, Value::DELETED);
            set_hosts_script_calls_in_lane(popped.cx, true)
        };
    }
    fn export_value(popped: &Self::Popped, value: Value, export: Self::Export) -> Value {
        unsafe { vm(popped.cx) }.wasm_export_result(value, export)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn import(&mut self) -> ToWasmCall {
        unsafe { vm(self.cx) }
            .lane_stack
            .top_frame()
            .expect("the import's activation is the innermost")
            .payload()
            .to_wasm()
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter_wasm_caller(call: ToWasmCall, popped: &mut Self::Popped) {
        let cx = popped.cx;
        enter_program_in_lane(cx, popped.state.frame.caller_program());
        let memory = call.memory.map_or(MemoryView::NONE, |binding| {
            let fresh = memory_view(unsafe { vm(cx) }, binding);
            unsafe { (*cx).resolved = (binding, fresh) };
            fresh
        });
        unsafe {
            ((*cx).inline_calls, (*cx).instance, (*cx).memory) = (true, call.instance, memory);
            set_hosts_script_calls_in_lane(cx, false)
        };
        popped.state.memory = memory;
    }
    fn return_from_frame(self, ip: Ip, value: Value) -> Resumed {
        Resumed::Exit(frame_return(unsafe { vm(self.cx) }, ip, value))
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn resume_caller(popped: Self::Popped, value: Value) -> Resumed {
        resume_after_call_in_lane(&popped.state.frame, popped.state.memory, value)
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
