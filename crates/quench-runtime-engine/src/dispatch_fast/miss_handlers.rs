//! Miss handlers of the lane: the slow path a record takes when its fast form does not hold.

use super::*;

miss_projection! { @view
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
            // SAFETY: the record is an arithmetic record of the running view.
            (Some(left), Some(right)) => {
                unsafe { note_operands(cx, ip, left, right) };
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
        return step_beside_activations_in_lane(cx, ip);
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
    match vm.step(code, frame, instruction, &mut next, false) {
        Ok(StepResult::Continue) if !returns => {}
        // A record that returns its result (`RETURN_REGISTER`, a returning `a == b`): its value
        // completes the activation as a returning row's does, with no exit from the lane.
        Ok(StepResult::Return(value)) if returns => {
            if instruction.op().may_allocate() {
                note_allocation(vm);
            }
            return return_value_general_in_lane(cx, ip, value);
        }
        Ok(_) => unreachable!("an in-place step only continues: {:?}", instruction.op()),
        Err(error) => {
            vm.lane.completion.raise(error);
            return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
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
/// `Op::may_allocate` allocates nothing, so no collection can have become due by it.
fn stepped_on(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
    instruction: WideInstruction,
    pc: usize,
    next: usize,
) -> Resumed {
    if instruction.op().may_allocate() {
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
    requicken(cx, ip, own_formed_handler::<THIS>(Some(hint.receiver)), crate::dispatch_fast::rewrite::Why::INSTALL);
    general_step(cx, r, ip, Carried::script_in(cx, view))
}

/// The own-field row past its hit (`row_get_field_own_refresh`): the probe's own constant row, the general
/// row for a receiver with no object record, or the hint the hit proves.
fn own_refresh_resumed<const THIS: bool>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, hit: (Value, u32, Value)) -> Resumed {
    let (object, id, value) = hit;
    let vm = unsafe { vm(cx) };
    // The own hit already produced the value. The probe selects only the next row.
    if !THIS && !holds_loop_site(ip) {
        use quench_runtime::vm::OwnConstantProbe;
        let probe = vm.probe_own_constant(i.c, i.imm(), id, value, NO_CALL_LINK);
        if !matches!(probe, OwnConstantProbe::Ordinary) {
            if let Some((index, proof)) = crate::dispatch_fast::proof::sites::prove_own_constant(probe) {
                if let Some(dependency) = vm.own_constant_dependency(index) {
                    set_target_hint(cx, ip, OWN_CONSTANT_HINT, index, dependency);
                }
                requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, OWN_CONSTANT_REGISTER, false), crate::dispatch_fast::rewrite::Why::quicken(proof));
            }
            r.set(Register::from_raw(i.a), value);
            return Resumed::At(r, following(ip), Carried::script_in(cx, view));
        }
    }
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
    pub(super) fn row_get_field_own_refresh<THIS: bool, BOUND: bool>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let vm = unsafe { vm(cx) };
        // A receiver outside the object records (a Lua table made empty, an array record) is the
        // miss's to place: the own-field rows address object records only, so a formed row would
        // miss it on every read.
        let Some((object, id, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, i.b) })
            .and_then(|object| {
                let id = object.direct_object_index()?;
                Some((object, id, own_entry_hit(vm, code, object, i.c)?))
            })
        else {
            sibling!(row_get_field_miss, r, ip, Carried::script_in(cx, view))
        };
        if !BOUND {
            // SAFETY: a successful direct-object lookup proves the range is reserved.
            unsafe { (*cx).binding.object_base = vm.heap_reads().object_record_base().unwrap_unchecked() };
        }
        // The own hit already produced the value. The probe selects only the next row.
        if !THIS && !holds_loop_site(ip) {
            use quench_runtime::vm::OwnConstantProbe;
            let probe = vm.probe_own_constant(i.c, i.imm(), id, value, NO_CALL_LINK);
            if !matches!(probe, OwnConstantProbe::Ordinary) {
                if let OwnConstantProbe::Constant(index) = probe {
                    set_record_hint(cx, ip, OWN_CONSTANT_HINT, index);
                    requicken(cx, ip, lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, OWN_CONSTANT_REGISTER));
                }
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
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
        set_field_hint(cx, ip, hint);
        requicken(cx, ip, own_formed_handler::<THIS>(Some(hint.receiver)));
        resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
    }
}
