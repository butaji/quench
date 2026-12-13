//! Miss handlers of the lane: the slow path a record takes when its fast form does not hold.

use super::*;

view_handler! {
    /// Not a lane instruction: the general path executes it.
    pub(super) fn exit_lane<>(cx, r, ip, i, view) {
        exit(ip)
    }
}

lane_handler! {
    /// An instruction whose general step only continues or throws (`Op::steps_in_lane`): its
    /// staged row on `Concrete` (`general_step`).
    #[inline(never)]
    pub(super) fn general_step_in_lane<>(cx, r, ip, i, view) {
        let _ = i;
        resume!(cx, general_step(cx, r, ip, view))
    }
}

script_handler! {
    /// A `Binary` row its words leave (an operator past the Number rows: `instanceof`, `in`, `**`, a
    /// string comparison): the lane's pure operation (`binary_values`) answers it in place, which
    /// runs no guest code, before the general step; the step beside activations would make them
    /// frames, and every return into them would leave the lane again.
    #[inline(never)]
    pub(crate) fn binary_miss_in_lane<>(cx, r, ip, i, view) {
        let (Some(left), Some(right)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: the record is an arithmetic record of the running view.
        if crate::dispatch_fast::operand_feedback::recorded(cx) {
            unsafe { note_operands(cx, ip, left, right) };
        }
        if let Some(value) = unsafe { binary_values(cx, i.imm(), left, right) } {
            note_allocation(unsafe { vm(cx) });
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried { acc: Slot::of(value), ..Carried::script_in(cx, view) })
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}

script_handler! {
    /// A `GetIndex` its row leaves (a hole, a key past the dense elements, a typed or string
    /// element): the lane's element read (`read_indexed_element`), which runs no guest code (a hole
    /// reads `undefined` under the prototypes' index proof), before the general step, which beside
    /// activations would make them frames, every return into them leaving the lane again.
    #[inline(never)]
    pub(crate) fn get_index_miss_in_lane<>(cx, r, ip, i, view) {
        let (Some(base), Some(key)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        if let Some(value) = indexed_rows::read_indexed_element(cx, unsafe { vm(cx) }, ip, i, base, key) {
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried { acc: Slot::of(value), ..Carried::script_in(cx, view) })
        }
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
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
        return step_beside_activations_in_lane(cx, ip);
    }
    let (code, frame, pc, instruction) = frame_record(cx, ip);
    // A return op itself (a raw return such as `WasmReturn64`) completes the frame, which the general path does.
    if instruction
        .op()
        .traits()
        .has(quench_runtime::bytecode::Traits::RETURN_FAMILY)
    {
        return Resumed::Exit(exit(ip));
    }
    let returns = instruction.result_flags() & quench_runtime::bytecode::RETURN_REGISTER != 0;
    let mut next = pc + 1;
    match vm.step(code, frame, instruction, &mut next, false) {
        Ok(StepResult::Continue) if !returns => {}
        // A record that returns its result (`RETURN_REGISTER`, a returning `a == b`): its value
        // completes the activation as a returning row's does, with no exit from the lane.
        Ok(StepResult::Return(value)) if returns => {
            if instruction.op().traits().has(Traits::MAY_ALLOCATE) {
                note_allocation(vm);
            }
            return return_value_general_in_lane(cx, ip, value);
        }
        Ok(_) => unreachable!("an in-place step only continues: {:?}", instruction.op()),
        Err(error) => {
            vm.lane.completion.raise(error);
            return Resumed::Exit(exit(ip));
        }
    }
    stepped_on(cx, r, view, instruction, pc, next)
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
/// A step that may allocate or call guest code can make a collection due. An opcode without
/// `Traits::MAY_ALLOCATE` allocates nothing, so no collection can have become due by it.
fn stepped_on(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    instruction: WideInstruction,
    pc: usize,
    next: usize,
) -> Resumed {
    if instruction.op().traits().has(Traits::MAY_ALLOCATE) {
        note_allocation(unsafe { vm(cx) });
    }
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
        Resumed::Exit(exit(target))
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

script_handler! {
    /// `lane_load_capture` before the running function's slots are known: the walk from
    /// the frame's cache, or from the activation's environment, which keeps them, completes the read
    /// with the binding it finds. A binding in its dead zone takes the general step, which throws.
    #[inline(never)]
    pub(super) fn load_capture_walk_miss<>(cx, r, ip, i, view) {
        let depth = ImmediateLayout::capture_depth(i.imm());
        let Some(value) = read_capture_value::<true>(cx, depth, ImmediateLayout::capture_slot(i.imm())) else {
            resume!(cx, general_step(cx, r, ip, view))
        };
        // A walk that settles on a root binding requickens the record to its root row (`FLAG_ROOT`),
        // which reads the binding through the same reads the walk takes.
        if capture_settles_on_root(cx, depth) {
            requicken(cx, ip, lane_row!(generated_row; quench_runtime::staged::LOAD_CAPTURE_ROW, ACC_NONE, FLAG_ROOT));
        }
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// the own-field row (`own_formed_handler`) past its record's hint: the site's primary own entry, whose hit
    /// becomes the hint; any other read goes through `row_get_field_miss`.
    #[inline(never)]  // AUDIT(TOD-2539 #66) open work order (do it, then delete this comment; never delete it unfixed): Express this row_get_field_* miss as a staged miss plan generated with generated_row!, not a hand-written handler.
    pub(super) fn row_get_field_own_refresh<THIS: bool, BOUND: bool>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        // A receiver outside the object records (a Lua table made empty, an array record) is the
        // miss's to place: the own-field rows address object records only, so a formed row would
        // miss it on every read.
        let Some((object, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, i.b) })
            .filter(|object| object.direct_object_index().is_some())
            .and_then(|object| own_entry_hit(vm, code, object, i.c).map(|value| (object, value)))
        else {
            sibling!(row_get_field_miss, r, ip, Carried::script_in(cx, view))
        };
        if !BOUND {
            // SAFETY: a successful direct-object lookup proves the range is reserved.
            unsafe { (*cx).binding.object_base = vm.heap_reads().object_record_base().unwrap_unchecked() };
        }
        // A register read probes for an own constant (an enum member, a namespace export): the
        // first object it meets stays unhinted, so the next read comes back here; the same
        // object again is held as the read's value under a watch on its values.
        if !THIS && !holds_loop_site(ip) && vm.probes_own_constant(ip.addr()) {
            let first = !vm.own_constant_probed(ip.addr());
            if let Some(index) = vm.probe_own_constant(ip.addr(), i.imm(), object, value, NO_CALL_LINK) {
                set_record_hint(ip, OWN_CONSTANT_HINT, index);
                requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, OWN_CONSTANT_REGISTER));
                resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
            }
            if first {
                resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
            }
        }
        if vm.heap_reads().record_object_value(object).is_none() {
            let general = if THIS {
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_THIS)
            } else {
                lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_REGISTER)
            };
            requicken(cx, ip, general);
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        // The hit proved the entry an own one of the receiver's shape.
        let hint = vm.form_hint(vm.field_cache_entry(i.c), object);
        // The formed row already holds this hint and missed this object (a storage form it does
        // not read, as a Lua table's array part): the hit is the read's value, with no step.
        if i.field_hint().receiver == hint.receiver {
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        // The hit is the read's value: the record only moves to the receiver's layout, with no
        // step (receivers of one shape under two prototypes alternate layouts at one site).
        set_field_hint(ip, hint);
        requicken(cx, ip, own_formed_handler::<THIS>(Some(hint.receiver)));
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
