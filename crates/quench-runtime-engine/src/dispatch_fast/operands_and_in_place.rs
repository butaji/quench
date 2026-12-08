//! dispatch_fast: operands and in place.
#![allow(unused_imports)]
use super::*;
use lane_exit_census::Departure;
use quench_runtime::bytecode::RETURN_REGISTER;
use quench_runtime::vm::call_out::CallSite;

#[path = "operands_and_in_place/window_closures.rs"]
mod window_closures;
pub(super) use window_closures::{window_closure_into, window_closure_value_in_lane};

/// The value of a register or constant operand; other operand kinds take
/// the general path.
#[inline(always)]
pub(super) fn operand_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    encoded: u16,
) -> Option<Value> {
    let operand = quench_runtime::bytecode::Operand(encoded);
    match operand.kind()? {
        quench_runtime::bytecode::OperandKind::Register => Some(r.get(operand.payload())),
        // SAFETY: the run's program keeps its constants (`LaneContext::constants`).
        quench_runtime::bytecode::OperandKind::Constant => unsafe { &*(*cx).constants }
            .get(usize::from(operand.payload()))
            .copied(),
        quench_runtime::bytecode::OperandKind::Local => plain_local_operand(cx, operand.payload()),
        _ => None,
    }
}

/// A call-out operand's value in the lane: a register's or a program constant's
/// (`operand_value_in_lane`); a call-out names only those two kinds.
#[inline(always)]
pub(super) fn call_operand_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    operand: quench_runtime::bytecode::Operand,
) -> Value {
    operand_value_in_lane(cx, r, operand.0).expect("a call-out operand is a register or a constant")
}

/// A lane run's registers as a host frame's (`Vm::call_out_row`), re-read from the run's context at
/// each access: guest code the VM runs may make the activations frames, whose registers the context
/// names from then on.
pub(super) struct LaneRegisters(pub(super) *mut LaneContext);

impl quench_runtime::vm::call_out::HostRegisters for LaneRegisters {
    fn read(&mut self, _: &mut Vm, _: VarOwner, register: Register) -> Value {
        unsafe { (*self.0).registers }.get(register)
    }

    fn write(&mut self, _: &mut Vm, _: VarOwner, register: Register, value: Value) {
        unsafe { (*self.0).registers }.set(register, value);
    }

    fn operand(&mut self, _: &mut Vm, _: VarOwner, operand: quench_runtime::bytecode::Operand) -> Value {
        call_operand_in_lane(self.0, unsafe { (*self.0).registers }, operand)
    }

    fn call_owner(
        &mut self,
        vm: &mut Vm,
        _: VarOwner,
        names_activation: bool,
    ) -> VarOwner {
        vm.call_out_owner(names_activation)
    }
}

/// A local operand of the running function that is a plain slot, which the general loop
/// reads as `LoadLocalPlain` does (`Vm::operand_value`): generators and other functions that
/// keep frame locals compare and compute with them in place, and an environment
/// activation reads its window's local (`row_frame`'s `FLAG_WINDOW`). Any other frameless
/// activation has no locals; any other local is the general path's.
#[inline(never)]
pub(super) fn plain_local_operand(cx: *mut LaneContext, slot: u16) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if let Some(activation) = vm.lane_stack.top_frame() {
        activation.script().filter(|script| script.environment)?;
        let body = code.function_get(activation.function() as usize)?;
        if !body.plain_local(code, usize::from(slot)) {
            return None;
        }
        // SAFETY: the running function's registers, which its window's locals follow.
        let value = unsafe { (*cx).registers }.get(body.registers + WINDOW_LOCALS + slot);
        return (!value.is_deleted()).then_some(value);
    }
    // SAFETY: its frame is the running one.
    let frame = unsafe { (*cx).frame() };
    let frame = vm.frames.get(frame)?;
    let slot = usize::from(slot);
    code.functions
        .get(frame.function as usize)?
        .plain_local(code, slot)
        .then(|| frame.locals.get(slot).copied())
        .flatten()
}

#[cfg(test)]
/// The integer `IncDec` of `value`, the update `dispatch::number_increment` makes of an
/// integer that does not overflow; `None` for any other value.
#[inline(always)]
pub(crate) fn integer_increment<const DECREMENT: bool>(value: Value) -> Option<i32> {
    // `Value::int_key_offset` is crate-private to quench-runtime; `as_int` is the public
    // int32 view and gives the same result for every value.
    let integer = value.as_int()?;
    if DECREMENT {
        integer.checked_sub(1)
    } else {
        integer.checked_add(1)
    }
}

/// The environment clone of plan `plan` a `CloneEnv` row makes in the lane context `cx` over its
/// register file `r` (`Vm::clone_frame_environment`, `Vm::iteration_environment`). `window` is the
/// register count of the environment window the record names, 0 where it names none. In a frame's own
/// run, nothing is copied while the frame holds no captured environment, else the frame's environment
/// is replaced by its copy (a `for (let ...)` iteration's, which a closure in the body captures), after
/// which the run's capture caches name the old environment and are dropped. In an environment
/// activation, nothing is copied while its window has made no environment; else the window's
/// environment is replaced by its iteration copy. Closures made earlier keep the old environment, whose
/// function-level slots the copy shares. Where the general path must make the clone (an error, or a
/// shape the lane does not take), it returns `false` and writes nothing.
///
/// # Safety
/// `cx` is the running lane's context and `r` its register file.
pub(super) unsafe fn clone_environment_of(
    cx: *mut (),
    r: Registers,
    window: u16,
    plan: u32,
) -> bool {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    let env_set = !unsafe { (*cx).registers }.env().is_deleted();
    if window == 0 || !env_set {
        return unsafe { clone_frame_environment_of(cx, vm, plan) };
    }
    // An environment activation's window, which starts `window` registers into the file.
    // SAFETY: the running environment activation's window starts at `r + window`.
    let entries = unsafe { r.0.add(usize::from(window)) };
    let source = unsafe { *entries.add(usize::from(WINDOW_ENVIRONMENT)) };
    if source.is_deleted() {
        return true;
    }
    unsafe { clone_window_environment(cx, vm, entries, source, plan) }
}

/// The frame clone of `clone_environment_of`: the frame's captured environment is copied, or
/// nothing is when it is not captured.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn clone_frame_environment_of(cx: *mut LaneContext, vm: &mut Vm, plan: u32) -> bool {
    // A frame's own clone; an activation's environment is its window's, so none is cloned here.
    if vm.lane_stack.has_frames() {
        return false;
    }
    let frame = unsafe { (*cx).frame() };
    if vm.frames[frame].captured {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let body = code.function(vm.frames[frame].function as usize);
        let Some(clone) = body.environment_clones.get(plan as usize) else {
            return false;
        };
        // It checks the environment before it allocates the copy, so an error leaves the frame
        // for the general path to raise it from.
        if vm
            .clone_frame_environment(frame, &clone.fresh, body.environment_clones.resets(clone))
            .is_err()
        {
            return false;
        }
        note_allocation(vm);
        handler_edges::drop_environment_caches(cx);
    }
    return true;
}

/// The iteration copy of `clone_environment_of`, written into the window at `entries`: the
/// window's environment `source` is replaced by its copy and the copy's slots are its storage.
///
/// # Safety
/// `cx` is the running lane's context and `entries` the window's first register.
unsafe fn clone_window_environment(
    cx: *mut LaneContext,
    vm: &mut Vm,
    entries: *mut Value,
    source: Value,
    plan: u32,
) -> bool {
    // SAFETY: `cx` is the running lane's context (this function's contract).
    let Some(environment) = (unsafe { iteration_copy(cx, vm, source, plan) }) else {
        return false;
    };
    note_allocation(vm);
    // SAFETY: `entries` is the window's first register (this function's contract).
    unsafe { write_iteration_window(vm, entries, environment) };
    true
}

/// The iteration copy of `source` under the running activation's environment clone `plan`, or
/// `None` when the activation has no such clone or its environment fails the check.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn iteration_copy(
    cx: *mut LaneContext,
    vm: &mut Vm,
    source: Value,
    plan: u32,
) -> Option<Value> {
    let function = vm.lane_stack.top_frame()?.function();
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let body = code.function(function as usize);
    let clone = body.environment_clones.get(plan as usize)?;
    // It checks the environment before it allocates the copy, so an error leaves the activation for
    // the general path to raise it from.
    vm.iteration_environment(
        source,
        unsafe { (*cx).program },
        function,
        &clone.fresh,
        body.environment_clones.resets(clone),
    )
    .ok()
}

/// Writes the iteration copy `environment` into the window at `entries`, with the copy's slot storage
/// as the window's slots (`clone_window_environment`).
///
/// # Safety
/// `entries` is the window's first register, and the window's slots are writable.
unsafe fn write_iteration_window(vm: &Vm, entries: *mut Value, environment: Value) {
    let Some(quench_runtime::tier_surface::EnvironmentRecord { slots, .. }) =
        vm.heap_reads().environment(environment)
    else {
        unreachable!("an iteration copy is an environment");
    };
    let storage = std::ptr::from_ref(slots);
    // SAFETY: as above; the copy's slot storage never moves while it lives.
    unsafe {
        entries
            .add(usize::from(WINDOW_ENVIRONMENT))
            .write(environment);
        entries
            .add(usize::from(WINDOW_SLOTS))
            .write(std::mem::transmute::<u64, Value>(storage as u64));
    }
}

/// The memory view the record after a general step carries: a Wasm run's frame memory, read again
/// as a call's return reads it (`complete_call`: the step may have grown it), never the script
/// view `Carried::stepped` makes. A Wasm record addressing through the script view wrote and read
/// the lane context's own bytes as linear memory (JetStream argon2-wasm: `argon2_hash` stored its
/// costs after a `v128.store`, which a general step makes, past the context, so validation read
/// zeros). `incoming` is the view the step's record ran with; one that is not the run's resolved
/// memory is none, whose accesses take the general path.
#[inline(always)]
pub(super) fn memory_after_step(cx: *mut LaneContext, incoming: MemoryView) -> MemoryView {
    // SAFETY: the context's program outlives the lane run.
    if unsafe { (*(*cx).code).kind } != quench_runtime::bytecode::ProgramKind::Wasm {
        return MemoryView::script(cx);
    }
    let (binding, resolved) = unsafe { (*cx).resolved };
    let memory = if incoming.bytes == resolved.bytes {
        let fresh = memory_view(unsafe { vm(cx) }, binding);
        unsafe { (*cx).resolved = (binding, fresh) };
        fresh
    } else {
        MemoryView::NONE
    };
    unsafe { (*cx).memory = memory };
    memory
}

/// `general_step_in_lane` within a frameless activation: a call-out row (`Vm::call_out_row`) of
/// the activation's registers, made beside the activations as a native runs beside them
/// (`DeferredLaneCall`), so guest code it reaches makes them frames first; its result lands
/// in the running function's registers then. Any other step takes the general path.
#[cold]
#[inline(never)]
pub(super) fn step_beside_activations_in_lane(cx: *mut LaneContext, ip: Ip) -> Resumed {
    let vm = unsafe { vm(cx) };
    let Some(function) = vm
        .lane_stack
        .top_frame()
        .map(|activation| activation.function())
    else {
        return Resumed::Exit(exit(ip));
    };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // innermost activation's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip) as usize) };
    let body = code.function(function as usize);
    let instruction = body.widened(body.code[pc]);
    lane_exit_census::note(Departure::Step, instruction.op(), function, pc);
    let r = match beside_call_out(cx, code, ip, (function, pc), instruction) {
        Ok(r) => r,
        Err(next) => return Resumed::Exit(next),
    };
    let memory = memory_after_step(cx, unsafe { (*cx).memory });
    Resumed::At(
        r,
        following(ip),
        Carried {
            memory,
            ..Carried::stepped(cx, Carried::script(cx), r, instruction)
        },
    )
}

/// The call-out record `instruction` at `ip` of `function`'s record `pc`, run beside the activations
/// (`step_beside_activations_in_lane`): its result is written to the running registers.
fn beside_call_out(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    ip: Ip,
    (function, pc): (u32, usize),
    instruction: WideInstruction,
) -> Result<Registers, Ip> {
    // A record that returns its result completes its activation (`general_step_in_lane`).
    if !instruction.op().steps_with_result() || instruction.result_flags() & RETURN_REGISTER != 0 {
        return Err(exit(ip));
    }
    let step = quench_runtime::staged::Operation::<(), ()>::decode(
        instruction,
        quench_runtime::staged::DecodeContext::of(code),
    )
    .and_then(|row| row.host_step())
    .expect("a result step is a host step");
    // A step of the activation's own names has its owner only beside a native's deferred call
    // (`Vm::running_owner`'s window); beside any other frameless activation, such as a resumed
    // job's, the general path makes the activations frames first.
    if step.names_activation && unsafe { vm(cx) }.lane.deferred.is_none() {
        return Err(exit(ip));
    }
    unwound_in_place(cx, ip, |vm, code| {
        vm.call_out_row(code, (function, pc + 1), instruction, LaneRegisters(cx))
    })?;
    // Guest code the step ran made the activations frames, whose registers these are.
    Ok(unsafe { (*cx).registers })
}

/// Make `operation` of the record at `ip` from the lane, as its general step would: in a
/// frame's own run with the frame's PC published (`general_step_in_lane`), or beside frameless
/// activations as a native beside them runs (`DeferredLaneCall`), so guest code it reaches
/// makes them frames first. A throw is stashed in `Vm::lane_raised`, raised from those
/// frames, and `None` is returned for the general path to raise it. The running function's
/// registers are `(*cx).registers` afterwards.
#[inline(always)]
pub(crate) fn in_place_in_lane<T>(
    cx: *mut LaneContext,
    ip: Ip,
    operation: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<T, JsError>,
) -> Option<T> {
    made_in_place(cx, ip, operation)
        .map_err(|(error, made)| raised_in_place(cx, ip, error, made, false))
        .ok()
}

/// `in_place_in_lane` whose raise stays in the lane where the lane can unwind it
/// (frame-switches.md §5.3): `Err` carries the record the run goes on at, for the caller to
/// return as its handler's result (`Resumed::Exit` of it). The error was made as the
/// operation runs, with the record's pc published in a frame run, or deferred at the record
/// beside frameless activations (`DeferredLaneCall`), whose stack capture then read the frame
/// walk (`Vm::stack_sites_in_lane`); so it is the error the general path raises, and it is raised
/// and unwound at the record (`handler_edges::unwind_raised`): a handler of the running
/// function or of a plain caller takes it, else it leaves as a body's raise leaves
/// (`raised_exit_in_lane`). Where guest code or a declined walk made the activations frames
/// (`InPlaceMade::Materialized`), or the error is one the lane never unwinds
/// (`handler_edges::unwinds_in_lane`), it is raised from frames on the general path, exactly as
/// `in_place_in_lane` raises it.
#[inline(always)]
pub(super) fn unwound_in_place<T>(
    cx: *mut LaneContext,
    ip: Ip,
    operation: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<T, JsError>,
) -> Result<T, Ip> {
    made_in_place(cx, ip, operation)
        .map_err(|(error, made)| raised_in_place(cx, ip, error, made, true))
}

/// Defers the record at `pc` of the running function beside frameless activations (`DeferredLaneCall`): the
/// operation a native runs beside them makes its frames first.
#[cold]
#[inline(never)]
fn defer_beside_record(cx: *mut LaneContext, vm: &mut Vm, pc: usize) {
    vm.lane.deferred = Some(DeferredLaneCall {
        cx: cx.cast(),
        call_pc: pc,
        frames: vm.frames.len(),
    });
}

/// The raise of an operation made in place at the record `ip`, out of line: the record the run
/// goes on at. Where `unwind` asks and the lane can (`unwound_in_place`), the raise is unwound
/// in the lane (`handler_edges::unwind_raised`); else frameless activations nothing observed
/// are made frames, deferred at the record as the operation was, and the general path raises
/// from them (`exit`).
#[cold]
#[inline(never)]
pub(super) fn raised_in_place(
    cx: *mut LaneContext,
    ip: Ip,
    error: JsError,
    made: InPlaceMade,
    unwind: bool,
) -> Ip {
    let vm = unsafe { vm(cx) };
    let unwinds =
        unwind && made != InPlaceMade::Materialized && handler_edges::unwinds_in_lane(&error);
    if made == InPlaceMade::Beside && !unwinds {
        // SAFETY: `ip` is a record of the running function's view.
        let pc = unsafe { record_pc(cx, ip) as usize };
        defer_beside_record(cx, vm, pc);
        vm.materialize_deferred_lane();
    }
    vm.lane.completion.raise(error);
    if unwinds {
        handler_edges::unwind_raised(cx, ip)
    } else {
        exit(ip)
    }
}

/// The operation of `in_place_in_lane`, made with its record published (frame) or deferred
/// (beside activations); its error with where it ran.
#[inline(always)]
pub(super) fn made_in_place<T>(
    cx: *mut LaneContext,
    ip: Ip,
    operation: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<T, JsError>,
) -> Result<T, (JsError, InPlaceMade)> {
    materialize_running_leaf_in_lane(cx);
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // running function's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip) as usize) };
    // A Wasm activation the operation runs beside is at `pc` while it runs (`extend_wasm_roots`).
    vm.lane_stack.note_wasm_pc(pc);
    let beside = vm.lane_stack.has_frames();
    if beside {
        defer_beside_record(cx, vm, pc);
    } else {
        let frame = unsafe { (*cx).frame() };
        vm.frames[frame].pc = pc;
        vm.frames[frame].pc_is_resume = false;
    }
    let generation_key = (vm.cache_epochs.gc, vm.realm.globals);
    let result = operation(vm, code);
    // The operation may allocate, which can make a collection due.
    note_allocation(vm);
    if (vm.cache_epochs.gc, vm.realm.globals) != generation_key {
        after_nested_collection_in_lane(cx);
    }
    let made = if !beside {
        InPlaceMade::Frame
    } else if vm.lane.deferred.take().is_some() {
        InPlaceMade::Beside
    } else {
        InPlaceMade::Materialized
    };
    result.map_err(|error| (error, made))
}

/// A lane run continues past guest code an operation made in place (`in_place_in_lane`), and
/// that code collected or switched realms: everything the run resolved under its generation (call targets, read
/// memos, capture and frame-storage pointers) assumed no collection runs in the lane, so it
/// names cells the collection may have swept. The run takes a new generation, which retires
/// every cached target, and drops its storage pointers, as a fresh run would start.
#[cold]
#[inline(never)]
pub(super) fn after_nested_collection_in_lane(cx: *mut LaneContext) {
    let vm = unsafe { vm(cx) };
    vm.lane_stack
        .enter_generation((vm.cache_epochs.gc, vm.realm.globals));
    // SAFETY: `cx` is the running context, of this Host.
    unsafe { retire_lane_binding(cx.cast()) };
}
