//! Miss handlers of the lane: the slow path a record takes when its fast form does not hold.

use super::*;
use quench_runtime::vm::OwnConstantProbe;

miss_projection! { @lane
    /// A Wasm view carries linear memory. Only the running lane owns the exit record.
    /// Not a lane instruction: the general path executes it.
    pub(super) fn exit_lane<>(cx, r, ip, i, view) => exit LaneExit::At((ip) as usize)
}

miss_projection! { @lane
    /// An instruction whose general step only continues or throws (`Op::steps_in_lane`): its
    /// staged row on `Concrete` (`general_step`).
    #[inline(never)]
    pub(super) fn general_step_in_lane<>(cx, r, ip, i, view) chain [
        resume general_step(cx, r, ip, view)
    ]
}

miss_projection! {
    /// A `Binary` row its words leave (an operator past the Number rows: `instanceof`, `in`, `**`, a
    /// string comparison): the lane's pure operation (`binary_values`) answers it in place, which
    /// runs no guest code, before the general step; the step beside activations would make them
    /// frames, and every return into them would leave the lane again. Operands the lane cannot
    /// read take the general step too, as the pure operation's refusal does.
    #[inline(never)]
    pub(crate) fn binary_miss_in_lane<>(cx, r, ip, i, view)
        let operands = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c));
        => let Some(value) = match operands {
            (Some(left), Some(right)) => {
                if unsafe { crate::dispatch_fast::operand_feedback::collects_feedback(cx) } {
                    unsafe { note_operands(cx, ip, left, right) };
                }
                unsafe { binary_values(cx, i.imm(), left, right) }
            }
            _ => None,
        }, carry, then { note_allocation(unsafe { vm(cx) }); }
}

miss_projection! {
    /// A `GetIndex` its row leaves (a hole, a key past the dense elements, a typed or string
    /// element): the lane's element read (`read_indexed_element`), which runs no guest code (a hole
    /// reads `undefined` under the prototypes' index proof), before the general step, which beside
    /// activations would make them frames, every return into them leaving the lane again.
    #[inline(never)]
    pub(crate) fn get_index_miss_in_lane<TYPED: bool>(cx, r, ip, i, view)
        let base = operand_value_in_lane(cx, r, i.b);
        let key = operand_value_in_lane(cx, r, i.c);
        => let Some(value) = base.zip(key).and_then(|(base, key)| indexed_rows::read_indexed_element::<TYPED>(cx, unsafe { vm(cx) }, ip, i, base, key)), carry
}

/// The record at `ip` run by its staged row on `Concrete` (`Vm::step`) in the frame's own run
/// (`frame_record`), or beside frameless activations; a throw is stashed in `Vm::lane_raised`
/// for the general path to raise at it. A cache miss its own row does not answer continues here.
#[inline(never)]
pub(crate) fn general_step(cx: *mut LaneContext, r: Registers, ip: Ip, view: Carried) -> Resumed {
    let vm = unsafe { vm(cx) };
    // A running leaf becomes the activation its call would have pushed.
    materialize_running_leaf_in_lane(cx);
    if vm.lane_stack.has_frames() {
        return step_beside_as_activation(cx, r, ip, view)
            .unwrap_or_else(|| step_beside_activations_in_lane(cx, ip));
    }
    let (code, frame, pc, instruction) = frame_record(cx, ip);
    // A return op itself (a raw return such as `WasmReturn64`) completes the frame, which the general path does.
    if instruction
        .op()
        .traits()
        .has(quench_runtime::bytecode::Traits::RETURN_FAMILY)
    {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    let returns = instruction.result_flags() & quench_runtime::bytecode::RETURN_REGISTER != 0;
    let mut next = pc + 1;
    let result = match vm.step(code, frame, instruction, &mut next, false) {
        Ok(result) => result,
        Err(error) => {
            vm.lane.completion.raise(error);
            return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
        }
    };
    // The concrete step has already charged the heap. Poll its debt once,
    // without interpreting the opcode again to predict whether it could allocate.
    note_allocation(vm);
    match result {
        StepResult::Continue if !returns => stepped_on(cx, r, view, instruction, pc, next),
        // A record that returns its result (`RETURN_REGISTER`, a returning `a == b`): its value
        // completes the activation as a returning row's does, with no exit from the lane.
        StepResult::Return(value) if returns => return_value_general_in_lane(cx, ip, value),
        _ => unreachable!("an in-place step only continues: {:?}", instruction.op()),
    }
}

/// The general step beside frameless activations as the activation's own step
/// (`vm_steps::activation_general_step`, the step a compiled body's call makes): a local, capture
/// or name step over its window, a value, field, element or literal step over its registers, made
/// in place with no activation made a frame; a step only frames make (`frames_step_in`) makes them.
/// `None` leaves the record to the call-out step (`step_beside_activations_in_lane`): a result
/// step, a record that returns or writes `this`, or a suspendable body's window, which carries its
/// own view across the step.
fn step_beside_as_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    view: Carried,
) -> Option<Resumed> {
    use crate::compiled::{LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_LEFT};
    let vm = unsafe { vm(cx) };
    // SAFETY: the running lane's context.
    if !std::ptr::eq(unsafe { (*cx).registers }.0, r.0) {
        return None;
    }
    let top = vm.lane_stack.top_frame()?;
    if !matches!(
        top.completion(),
        None | Some(
            Completion::Plain
                | Completion::Cross
                | Completion::Constructs
                | Completion::CrossConstructs
                | Completion::SuperConstructs
                | Completion::InitializesThis
                | Completion::ReturnsToNative
                | Completion::Forwarder
        )
    ) {
        return None;
    }
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // innermost activation's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip)) };
    let body = code.function(top.function() as usize);
    let instruction = body.widened(body.code[pc]);
    // A call record's general step pushes its callee's frame, which the general loop runs.
    if instruction.result_flags() != 0
        || instruction.op().steps_with_result()
        || instruction.op().makes_script_call()
    {
        return None;
    }
    // SAFETY: `pc` is a record of the innermost activation's function.
    let status = unsafe { super::vm_steps::activation_general_step(cx, pc as u64) };
    // Guest code the step ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    let carried = |cx: *mut LaneContext, at: Registers| Carried {
        memory: memory_after_step(cx, unsafe { (*cx).memory }),
        ..Carried::stepped(cx, Carried::script_in(cx, view), at, instruction)
    };
    match status {
        LANE_CALL_COMPLETED => Some(Resumed::At(after, following(ip), carried(cx, after))),
        LANE_CALL_BRANCHED => {
            let target = instruction.jump_target() as usize;
            // SAFETY: the jump's target is a record of the same view.
            let at = unsafe { (*cx).base.add(target) };
            Some(if target > pc {
                Resumed::At(after, at, carried(cx, after))
            } else {
                Resumed::Exit(exit(cx, LaneExit::At((at) as usize)))
            })
        }
        LANE_CALL_LEFT => {
            // SAFETY: `left_at` recorded where the run goes on.
            let resume = unsafe { (*cx).callee.callee_resume };
            Some(if exited(cx, resume).1 {
                Resumed::Exit(resume)
            } else {
                Resumed::At(after, resume, carried(cx, after))
            })
        }
        // A missed step (an operand no register holds, a raise the general path makes) is the
        // call-out step's, which exits where it cannot make it.
        _ => None,
    }
}

/// The running frame's record at `ip`: the program, the frame, its PC, published as the general
/// loop publishes it (the frame's registers are the lane's), and the instruction.
fn frame_record(
    cx: *mut LaneContext,
    ip: Ip,
) -> (&'static ResidualProgram, usize, usize, WideInstruction) {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // active view, which is the running frame's.
    let (code, frame, pc) = unsafe { (&*(*cx).code, (*cx).frame(), record_pc(cx, ip)) };
    let function = code.function(vm.frames[frame].function as usize);
    vm.frames[frame].pc = pc;
    vm.frames[frame].pc_is_resume = false;
    (code, frame, pc, function.widened(function.code[pc]))
}

/// The lane's continuation past a record its general step ran at `pc` and continued at `next`.
fn stepped_on(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    instruction: WideInstruction,
    pc: usize,
    next: usize,
) -> Resumed {
    // SAFETY: the step continues at a record of the running frame's view.
    let target = unsafe { (*cx).base.add(next) };
    if next > pc {
        Resumed::At(
            r,
            target,
            Carried {
                memory: memory_after_step(cx, view.memory),
                ..Carried::stepped(cx, view, r, instruction)
            },
        )
    } else {
        Resumed::Exit(exit(cx, LaneExit::At((target) as usize)))
    }
}

/// Where an operation made in place (`made_in_place`) ran, as its raise needs to know.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InPlaceMade {
    /// In the frame's own run, its pc published at the record.
    Frame,
    /// Beside frameless activations, which nothing observed: they are still the lane's.
    Beside,
    /// Beside activations that guest code or a stack capture made frames.
    Materialized,
}

/// The requicken of a capture load whose walk settles on a root binding: its record takes the root row
/// (`FLAG_ROOT`), which reads the binding through the same reads the walk takes.
fn requicken_capture_root(cx: *mut LaneContext, ip: Ip, depth: u16) {
    if let Some(proof) = crate::dispatch_fast::proof::sites::prove_capture_root(cx, depth) {
        requicken(cx, ip, lane_row!(generated_row; quench_runtime::bytecode::index::LOAD_CAPTURE, ACC_NONE, FLAG_ROOT, false), crate::dispatch_fast::rewrite::Why::quicken(proof));
    }
}

miss_projection! { @raw
    /// A capture load before the running function's slots are known: the walk from
    /// the frame's cache, or from the activation's environment, which keeps them, completes the read
    /// with the binding it finds. A binding in its dead zone takes the general step, which throws.
    #[inline(never)]
    pub(super) fn load_capture_walk_miss<>(cx, r, ip, i, view) chain [
        let depth = ImmediateLayout::capture_depth(i.imm());
        let Some(value) = read_capture_value::<true>(cx, depth, ImmediateLayout::capture_slot(i.imm())), else general;
        step requicken_capture_root(cx, ip, depth);
        step r.set(Register::from_raw(i.a), value);
        resume Resumed::At(r, following(ip), Carried::script_in(cx, view))
    ]
}

/// The own entry a `GetField` past its record's hint reads from its receiver, as its record's object,
/// the object's record id and the entry's value; `None` where the read is no own hit.
fn own_hit<const THIS: bool>(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Option<(Value, u32, Value)> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    // A receiver outside the object records (a Lua table made empty, an array record) is the
    // miss's to place: the own-field rows address object records only, so a formed row would
    // miss it on every read.
    (unsafe { known_field_base_in_lane::<THIS>(cx, r, FieldBase(i.b)) }).and_then(|object| {
        let id = object.direct_object_index()?;
        Some((object, id, own_entry_hit(vm, code, object, i.c)?))
    })
}

/// The hint an own hit proves for its record, which the record moves to, or the hit's value where the
/// record already holds that hint.
fn own_hint_resumed<const THIS: bool>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, object: Value, value: Value) -> Resumed {
    let vm = unsafe { vm(cx) };
    // The hit proved the entry an own one of the receiver's shape.
    let hint = vm.form_hint(vm.field_cache_entry(i.c), object);
    // The formed row already holds this hint and missed this object (a storage form it does
    // not read, as a Lua table's array part): the hit is the read's value, with no step.
    if i.field_hint().receiver == hint.receiver {
        r.set(Register::from_raw(i.a), value);
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    // The hit is the read's value: the record only moves to the receiver's layout, with no
    // step (receivers of one shape under two prototypes alternate layouts at one site).
    crate::dispatch_fast::proof::sites::bind_field_hint(cx, ip, hint);
    let layout = quench_edge::LayoutId::from_raw(hint.receiver);
    let row = own_formed_handler::<THIS>(Some((layout, i)));
    requicken(cx, ip, row, crate::dispatch_fast::rewrite::Why::INSTALL);
    // A record that returns its read completes its activation, which the general step does.
    if i.returns_from_frame() {
        return general_step(cx, r, ip, Carried::script_in(cx, view));
    }
    r.set(Register::from_raw(i.a), value);
    Resumed::At(r, following(ip), Carried::script_in(cx, view))
}

/// The own-constant probe of a read that is not a `this` (`own_refresh_resumed`): a probe that finds an ordinary
/// read leaves it to the caller (`None`); any other constant requickens the site and takes the read's value.
fn own_constant_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    id: u32,
    value: Value,
) -> Option<Resumed> {
    if crate::dispatch_fast::quickening::field_site_at(cx, ip)
        .view()
        .is_none()
    {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let probe = vm.probe_own_constant(i.c, quench_runtime::bytecode::Atom::from_raw(i.imm()), id, value, NO_CALL_LINK);
    if matches!(probe, OwnConstantProbe::Ordinary) {
        return None;
    }
    bind_own_constant(cx, ip, probe);
    r.set(Register::from_raw(i.a), value);
    Some(Resumed::At(r, following(ip), Carried::script_in(cx, view)))
}

/// Binds a non-ordinary own-constant probe to its site: the dependency hint it names, and the row the site requickens
/// to under the probe's proof. A probe with no proof leaves the site as it was.
fn bind_own_constant(cx: *mut LaneContext, ip: Ip, probe: OwnConstantProbe) {
    let vm = unsafe { vm(cx) };
    if let Some((index, proof)) = crate::dispatch_fast::proof::sites::prove_own_constant(probe) {
        if let Some(dependency) = vm.own_constant_dependency(index) {
            set_target_hint(cx, ip, quench_edge::ShapeId::from_raw(OWN_CONSTANT_HINT), index, dependency);
        }
        requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, OWN_CONSTANT_REGISTER, false), crate::dispatch_fast::rewrite::Why::quicken(proof));
    }
}

/// The own-field row past its hit (`row_get_field_own_refresh`): the probe's own constant row, the general
/// row for a receiver with no object record, or the hint the hit proves.
fn own_refresh_resumed<const THIS: bool>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, hit: (Value, u32, Value)) -> Resumed {
    let (object, id, value) = hit;
    // The own hit already produced the value. The probe selects only the next row.
    if !THIS
        && let Some(resumed) = own_constant_resumed(cx, r, ip, i, view, id, value)
    {
        return resumed;
    }
    let vm = unsafe { vm(cx) };
    if vm.heap_reads().record_object_value(object).is_none() {
        let general = if THIS {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_THIS, false)
        } else {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_REGISTER, false)
        };
        requicken(cx, ip, general, crate::dispatch_fast::rewrite::Why::WIDEN);
        r.set(Register::from_raw(i.a), value);
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    own_hint_resumed::<THIS>(cx, r, ip, i, view, object, value)
}

miss_projection! {
    /// the own-field row (`own_formed_handler`) past its record's hint: the site's primary own entry, whose hit
    /// becomes the hint; any other read goes through `row_get_field_miss`.
    #[inline(never)]  // AUDIT(TOD-2539 #66) open work order (do it, then delete this comment; never delete it unfixed): Express this row_get_field_* miss as a staged miss plan generated with generated_row!, not a hand-written handler.
    pub(super) fn row_get_field_own_refresh<THIS: bool>(cx, r, ip, i, view) chain [
        let Some(hit) = own_hit::<THIS>(cx, r, i), else sibling!(row_get_field_miss);
        resume own_refresh_resumed::<THIS>(cx, r, ip, i, view, hit)
    ]
}
