//! Call rows: the static form of a call record, its activations, and the returning row.

use super::*;

/// The leaf form of the `Return` record whose miss is `miss` (`returning_code(RETURN_KIND, leaf)`), which
/// completes its activation in the lane (`Frame::ret`); `None` for any other miss, a constant return's among them.
pub(crate) const fn return_form(miss: u16) -> Option<u8> {
    use super::super::protocol_misses::returns::{LEAF_FORMS, RETURN_KIND, returning_code};
    if protocol_family::of(miss) != protocol_family::RETURN {
        return None;
    }
    let parameters = protocol_family::parameters(miss);
    let leaf = parameters % LEAF_FORMS;
    if parameters == returning_code(RETURN_KIND, leaf) {
        Some(leaf)
    } else {
        None
    }
}

/// The static form of the call row whose miss is `miss` (`CallForm`): a plain script call of a
/// `script_call_prove_miss` instantiation (`protocol_misses::script_call`'s argument codes), or a leaf call
/// of a `script_call_leaf_prove_miss` one (`protocol_misses::leaf_call::leaf_of`); `None` for any other
/// miss, whose record the lane frame does not answer.
pub(crate) const fn call_form(miss: u16) -> Option<CallForm> {
    let parameters = protocol_family::parameters(miss);
    match protocol_family::of(miss) {
        protocol_family::SCRIPT_CALL => script_call_form(parameters),
        protocol_family::LEAF_CALL => leaf_call_form(parameters),
        _ => None,
    }
}

/// The form of a plain script call's argument codes `parameters` (`script_call_prove_miss`), if its count is
/// one the arms instantiate or any count.
const fn script_call_form(parameters: u8) -> Option<CallForm> {
    use super::super::protocol_misses::script_call as code;
    let returns = parameters & code::RETURNS != 0;
    if parameters & !code::RETURNS == code::FRAME {
        let (leaf, argc, plain, frame) = (NOT_LEAF, ANY_ARGC, false, true);
        return Some(CallForm {
            leaf,
            argc,
            plain,
            returns,
            frame,
        });
    }
    if parameters & !(code::PLAIN | code::RETURNS) > code::ARGC_ANY {
        return None;
    }
    let argc = parameters & !(code::PLAIN | code::RETURNS);
    let argc = if argc == code::ARGC_ANY {
        ANY_ARGC
    } else {
        argc as u16
    };
    Some(CallForm {
        leaf: NOT_LEAF,
        argc,
        plain: parameters & code::PLAIN != 0,
        returns,
        frame: false,
    })
}

/// The form of a leaf call's parameters `parameters` (`leaf_call::leaf_of`), for the leaves the arms
/// instantiate and the fixed argument counts.
const fn leaf_call_form(parameters: u8) -> Option<CallForm> {
    match super::super::protocol_misses::leaf_call::leaf_of(parameters) {
        Some((leaf, argc))
            if leaf >= PLAIN_LEAF && leaf <= THIS_LEAF && argc <= FIXED_ARGUMENT_COPIES =>
        {
            Some(CallForm {
                leaf,
                argc,
                plain: false,
                returns: false,
                frame: false,
            })
        }
        _ => None,
    }
}

/// The argument counts `call_activation` instantiates on their own arms, besides 0 and 1.
pub(super) const ARGC_TWO: u16 = 2;
pub(super) const ARGC_THREE: u16 = 3;
/// The last fixed argument count an arm instantiates: `FIXED_ARGUMENT_COPIES`, past which an activation takes `ANY_ARGC`.
pub(super) const LAST_FIXED_ARGC: u16 = 4;

/// The hand-off of the call row whose miss is `miss` (`call_form`): its leaf form's run at its
/// argument count (`leaf_call_activation`), else the plain activation at its argument count
/// (`plain_call_activation`), each an instantiation whose count and form are constants.
pub(super) const fn call_activation(miss: u16) -> CallActivation {
    let Some(form) = call_form(miss) else {
        return plain_call_activation::<ANY_ARGC>;
    };
    if form.frame {
        return super::super::frame_call_activation;
    }
    macro_rules! leaf {
        ($form:ident) => {
            match form.argc {
                0 => leaf_call_activation::<$form, 0> as CallActivation,
                1 => leaf_call_activation::<$form, 1>,
                ARGC_TWO => leaf_call_activation::<$form, ARGC_TWO>,
                ARGC_THREE => leaf_call_activation::<$form, ARGC_THREE>,
                _ => leaf_call_activation::<$form, LAST_FIXED_ARGC>,
            }
        };
    }
    match form.leaf {
        PLAIN_LEAF => leaf!(PLAIN_LEAF),
        CAPTURE_LEAF => leaf!(CAPTURE_LEAF),
        CONTEXT_LEAF => leaf!(CONTEXT_LEAF),
        THIS_LEAF => leaf!(THIS_LEAF),
        _ => plain_activation(form.argc),
    }
}

/// The plain activation at argument count `argc` (`plain_call_activation`), each count an instantiation.
const fn plain_activation(argc: u16) -> CallActivation {
    match argc {
        0 => plain_call_activation::<0> as CallActivation,
        1 => plain_call_activation::<1>,
        ARGC_TWO => plain_call_activation::<ARGC_TWO>,
        ARGC_THREE => plain_call_activation::<ARGC_THREE>,
        LAST_FIXED_ARGC => plain_call_activation::<LAST_FIXED_ARGC>,
        _ => plain_call_activation::<ANY_ARGC>,
    }
}

/// The plain activation of `target` past the lane frame's admission of the call record `record` at
/// `ip` (`CallActivation`): the proved arm of `plain_call_activation` from its window on, its
/// window filled from the record's (`fill_window_in_lane`) and its header pushed straight below it at
/// the admitted `depth` (`enter_plain_window`). A call that does not return its completion first runs
/// an entry cell's body (`enter_cell_body_in_lane`), as the proved arm does; a declined body re-reads
/// the depth, which it may have moved. `ARGC` is the record's argument count (`call_argument_count`).
///
/// # Safety
/// `context` is the running lane's context and `record` the call record at `ip` of the caller's
/// registers `r`; `target` is the entry the frame admitted for it (one admission compare, its
/// callee, its parameters taking the arguments, a plain activation's room at `depth`), of a proved
/// entry cell (`entered_body_of` enters a published body first), and `this` the receiver it binds.
#[inline(always)]
pub(super) unsafe fn plain_call_activation<const ARGC: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    record: *const LaneInstruction,
    target: *const ScriptCallTarget,
    depth: usize,
    this: Value,
) -> Resumed {
    // SAFETY: the function's contract.
    let (vm, i, target) = unsafe { (vm(cx), &*record, &*target) };
    debug_plain_target(target);
    let argc = call_argument_count::<ARGC>(i);
    let passed = call_window_of(r, i);
    // A callee whose entry cell holds a body that pays its entry runs it before any activation exists;
    // a returning call's completion is its caller's, which no body runs before.
    if let Some(method) = entered_body_of(target, i) {
        return unsafe {
            enter_cell_body_or_plain_cold(cx, r, ip, target, method, passed, argc, this)
        };
    }
    plain_window_entry(cx, vm, r, ip, target, passed, argc, depth, this)
}

/// Enters a published cell body out of line, falling back to a plain activation at fresh depth if declined.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
unsafe fn enter_cell_body_or_plain_cold(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    method: &crate::compiled::LaneMethod,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Resumed {
    if let Some(resumed) =
        super::super::enter_cell_body_in_lane(cx, r, ip, target, method, passed, argc, this)
    {
        return resumed;
    }
    let vm = unsafe { vm(cx) };
    let depth = declined_body_depth(vm);
    plain_window_entry(cx, vm, r, ip, target, passed, argc, depth, this)
}

/// The entry of a plain call's target activates and does not settle. Its view may have published a body
/// since the entry was proved again (`script_call_prove_miss`): `entered_body_of` enters that body first.
#[inline]
fn debug_plain_target(target: &ScriptCallTarget) {
    debug_assert!(target.entry.activates() && !target.settles());
}

/// The plain activation of `target` over its argument window `passed`: the callee's registers filled from it,
/// and its header pushed straight below them at `depth` (`enter_plain_window`).
#[inline(always)]
fn plain_window_entry(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    depth: usize,
    this: Value,
) -> Resumed {
    let callee_registers = fill_window_in_lane(vm, target, passed, argc);
    let (registers, base) = enter_plain_window(
        cx,
        vm,
        r,
        ip,
        target,
        callee_registers,
        depth,
        argc,
        this,
        true,
    );
    Resumed::At(registers, base, Carried::script(cx))
}

/// The argument window of the call record `i` in the caller's registers `r` (`call_window_base`).
#[inline(always)]
fn call_window_of(r: Registers, i: &LaneInstruction) -> *const Value {
    // SAFETY: the record's window of `r` holds its values.
    unsafe {
        r.0.add(usize::from(ImmediateLayout::call_window_base(i.imm())))
            .cast_const()
    }
}

/// The entered cell body of `target` that a plain call of record `i` runs first, if it is not a returning
/// call (`RETURN_REGISTER`), whose completion is its caller's.
#[inline(always)]
fn entered_body_of<'a>(
    target: &'a ScriptCallTarget,
    i: &LaneInstruction,
) -> Option<&'a crate::compiled::LaneMethod> {
    if i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 {
        return None;
    }
    // SAFETY: the target's view is kept alive with its program.
    unsafe { (*target.view).entered_cell_body() }
}

/// The depth a declined entered body left the plain activations at: a body that declines may have made the
/// plain records, so the push writes over the depth it left.
#[inline(always)]
fn declined_body_depth(vm: &mut Vm) -> usize {
    let depth = vm.lane_stack.plain.depth.get();
    if depth == 0 {
        vm.lane_stack
            .refresh_plain_bound(vm.lane_stack.values.top().addr());
    }
    depth
}

/// The leaf call of `target` of form `LEAF` past the lane frame's admission of the call record
/// `record` at `ip` (`CallActivation`): `script_call_leaf_prove_miss`'s proved arm from its run on
/// (`lane_run_leaf`). A leaf pushes no plain activation, so the depth is not read.
///
/// # Safety
/// As `plain_call_activation`, `target` an entry of leaf form `LEAF` whose parameters take `ARGC`
/// values.
#[inline(always)]
pub(super) unsafe fn leaf_call_activation<const LEAF: u8, const ARGC: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    record: *const LaneInstruction,
    target: *const ScriptCallTarget,
    _depth: usize,
    this: Value,
) -> Resumed {
    // SAFETY: the function's contract.
    let (registers, base) = unsafe {
        super::super::leaf_calls::lane_run_leaf::<LEAF>(cx, r, ip, &*record, &*target, this, ARGC)
    };
    Resumed::At(registers, base, Carried::script(cx))
}

/// The frame a call row of `MISS` steps over (`protocol_row`): the register file and the carried view,
/// and, for a plain or leaf script call (`call_form`), the call record its call hooks read
/// (`LaneCall`), whose form and hand-off are constants of the instantiation.
#[inline(always)]
pub(super) fn call_frame<const OP: u16, const ACC: u8, const MISS: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
    if let Some(form) = const { call_form(MISS) } {
        // SAFETY: the running lane's context; the addresses are taken, nothing is read.
        let vm = unsafe { vm(cx) };
        frame.call = Some(LaneCall {
            context: cx,
            stack: &raw const *vm.lane_stack,
            globals: &raw const vm.realm.globals,
            record: std::ptr::from_ref(i),
            ip,
            form,
            target: std::cell::Cell::new(std::ptr::null()),
            depth: 0,
            activate: const { call_activation(MISS) },
            base: Value::UNDEFINED,
        });
    }
    frame
}

/// The frame a getter's call steps over (`getters::invoke_getter`): the read's registers, and the call of
/// the entry `target` the read resolved on `base`, handed off to `activate`.
#[inline(always)]
pub(crate) fn getter_frame(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    base: Value,
    activate: CallActivation,
) -> LaneFrame<ACC_NONE> {
    let vm = unsafe { vm(cx) };
    let mut frame = LaneFrame::<ACC_NONE>::new(r, Carried::script(cx));
    frame.call = Some(LaneCall {
        context: cx,
        stack: &raw const *vm.lane_stack,
        globals: &raw const vm.realm.globals,
        record: ip,
        ip,
        form: CallForm {
            leaf: NOT_LEAF,
            argc: 0,
            plain: false,
            returns: false,
            frame: false,
        },
        target: std::cell::Cell::new(target),
        depth: 0,
        activate,
        base,
    });
    frame
}

sharded_handler! { script_handler, returning_row_shards, returning_row_handler, [OP];
    /// The lane handler of a returning record of opcode `OP` at leaf form `LEAF`, whose RETURN
    /// parameter is `MISS` (`protocol_misses::returning_code`). It is generated from its staged row as
    /// `protocol_row` is, but its value completes the activation (`lane_return_value!`) instead of
    /// writing a register. The record decodes with its result flags stripped (`decode_completed`), and
    /// only a record whose flags are exactly the return reaches its row. Any other record, and any step
    /// but a value, takes the record's protocol miss, which completes the returning value itself.
    pub(crate) fn returning_row<OP: u16, LEAF: u8, MISS: u16>(cx, r, ip, i, view) {
        // Only flags exactly the return reach the row; a generic `Binary` takes its miss (2x cheaper).
        if const { quench_runtime::staged::computes_binary(LaneFields::<OP>::OPCODE) }
            || i.a & !quench_runtime::bytecode::REGISTER_MASK != quench_runtime::bytecode::RETURN_REGISTER
        {
            sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        }
        let fields = LaneFields::<OP, FLAG_COMPLETING>(i);
        // A superinstruction's pair decodes from its parts in the program's table (`super_parts_in_lane`).
        let decoded = if const { quench_runtime::staged::super_const_array_family(LaneFields::<OP>::OPCODE) } {
            Operation::decode_literal_with(quench_runtime::staged::Fields::wide(fields), unsafe { crate::dispatch_fast::super_parts_in_lane(cx, i.imm() as usize) }, ())
        } else {
            Operation::decode(quench_runtime::staged::Fields::wide(fields), quench_runtime::staged::DecodeContext::EMPTY)
        };
        let Some(operation) = decoded else {
            sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
        match row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation) {
            Step::Value(value) => {
                lane_return_value!(cx, ip, Value::from_bits(value), LEAF)
            }
            Step::Control(_) | Step::Unresolved => sibling!(cx, const { protocol_miss(MISS) }.dispatch(), r, ip, view),
        }
    }
}
