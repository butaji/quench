//! Miss handlers of the lane: the slow path a record takes when its fast form does not hold.

use super::*;

view_handler! {
    /// Not a lane instruction: the general path executes it.
    pub(super) fn exit_lane<>(cx, r, ip, i, view) {
        exit(ip)
    }
}

lane_handler! {
    /// An instruction whose general step only continues or throws (`Op::steps_in_lane`),
    /// run in place by that step when the lane runs the frame's own code: the frame's
    /// registers are the lane's, and its PC is published as the general loop publishes it.
    /// A throw is stashed in `Vm::lane_raised` for the general path to raise at this
    /// instruction. Within a frameless activation, which has no frame, the general path runs
    /// it.
    #[inline(never)]
    pub(super) fn general_step_in_lane<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        // A running leaf has no activation, and the frame is its caller's: it becomes the
        // activation its call would have pushed, whose step runs beside the activations.
        materialize_running_leaf_in_lane(cx);
        if vm.lanes.lane_stack.has_frames() {
            resume!(cx, step_beside_activations_in_lane(cx, r, ip));
        }
        // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
        // active view, which is the running frame's.
        let (code, frame, pc) = unsafe {
            (&*(*cx).code, (*cx).frame(), record_pc(cx, ip) as usize)
        };
        let function = code.function(vm.call_stack.frames[frame].function as usize);
        let instruction = function.widened(function.code[pc]);
        // A return op itself (a raw return such as `WasmReturn64`) completes the frame, which the general path does.
        if instruction.op().traits().has(quench_runtime::bytecode::Traits::RETURN_FAMILY) {
            return exit(ip);
        }
        let returns = instruction.result_flags() & quench_runtime::bytecode::RETURN_REGISTER != 0;
        vm.call_stack.frames[frame].pc = pc;
        vm.call_stack.frames[frame].pc_is_resume = false;
        let mut next = pc + 1;
        match vm.step(code, frame, instruction, &mut next, false) {
            Ok(StepResult::Continue) if !returns => {}
            // A record that returns its result (`RETURN_REGISTER`, a returning `a == b`): its value
            // completes the activation as a returning row's does, with no exit from the lane.
            Ok(StepResult::Return(value)) if returns => {
                if instruction.op().traits().has(Traits::MAY_ALLOCATE) {
                    note_allocation(vm);
                }
                resume!(cx, return_value_general_in_lane(cx, ip, value));
            }
            Ok(other) => unreachable!("an in-place step only continues: {:?} gave {}", instruction.op(), match other { StepResult::Return(_) => "Return", _ => "another result" }),
            Err(error) => {
                vm.lanes.lane_completion.raise(error);
                return exit(ip);
            }
        }
        // A step that may allocate or call guest code can make a collection due. An opcode without
        // `Traits::MAY_ALLOCATE` allocates nothing, so no collection can have become due by it.
        if instruction.op().traits().has(Traits::MAY_ALLOCATE) {
            note_allocation(vm);
        }
        // SAFETY: the step continues at a record of the running frame's view.
        let target = unsafe { (*cx).base.add(next) };
        if next > pc { next!(cx, r, target, Carried { memory: memory_after_step(cx, view.memory), ..Carried::stepped(cx, view, r, instruction) }) } else { exit(target) }
    }
}

script_handler! {
    /// A `Binary` row its words leave (an operator past the Number rows: `instanceof`, `in`, `**`, a
    /// string comparison): the lane's pure operation (`binary_values`) answers it in place, which
    /// runs no guest code, before the general step; the step beside activations would make them
    /// frames, and every return into them would leave the lane again.
    #[inline(never)]
    pub(super) fn binary_miss_in_lane<>(cx, r, ip, i, view) {
        let (Some(left), Some(right)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: the record is an arithmetic record of the running view.
        unsafe { note_operands(cx, ip, left, right) };
        if let Some(value) = unsafe { binary_values(cx, i.imm(), left, right) } {
            note_allocation(unsafe { vm(cx) });
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried { acc: Slot::of(value), ..Carried::script_in(cx, view) })
        }
        sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `binary_miss_in_lane` of a record whose operator is `OPERATOR`, a constant of the instance: where
    /// its operator row's Number form refused an operand pair (a string's `+`, a Boolean among Numbers),
    /// the pure operation (`binary_values`) folds to that operator's arms, with no generic row decoding
    /// the record and stepping the Number arms again first. What it leaves takes the general step.
    #[inline(never)]
    pub(crate) fn binary_operator_miss<OPERATOR: u8>(cx, r, ip, i, view) {
        debug_assert_eq!(i.imm(), u32::from(OPERATOR), "an operator row's record names its operator");
        let (Some(left), Some(right)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: the record is an arithmetic record of the running view.
        unsafe { note_operands(cx, ip, left, right) };
        if let Some(value) = unsafe { binary_values(cx, u32::from(OPERATOR), left, right) } {
            note_allocation(unsafe { vm(cx) });
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried { acc: Slot::of(value), ..Carried::script_in(cx, view) })
        }
        sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A plain `Binary` of `===` (`!==` where `NEGATE`): equal words are one value but a NaN, and two
    /// unequal int32 words two Numbers; any other pair is the strict equality's pure answer
    /// (`binary_values`), else the general step. No generic row decodes the operator first.
    #[inline(never)]
    pub(crate) fn strict_equality_row<NEGATE: bool>(cx, r, ip, i, view) {
        let operator = if NEGATE { oxc_ast::ast::BinaryOperator::StrictInequality } else { oxc_ast::ast::BinaryOperator::StrictEquality } as u32;
        let (Some(left), Some(right)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        let equal = if left.to_bits() == right.to_bits() {
            (!left.as_number().is_some_and(f64::is_nan)).then_some(true)
        } else if left.as_int().is_some() && right.as_int().is_some() {
            Some(false)
        } else if !left.is_heap() && !right.is_heap() && !left.is_internal_marker() && !right.is_internal_marker() {
            // Two unequal words outside the heap (`v === undefined` of a Number, `x === null` of a
            // Boolean): only two Numbers may still be equal (an int32 and its double, `0` and `-0`);
            // any other pair differs in type or value, so no heap cell need decide it.
            Some(left.as_number().zip(right.as_number()).is_some_and(|(left, right)| left == right))
        } else {
            None
        };
        let value = match equal {
            Some(equal) => Value::boolean(equal != NEGATE),
            None => match unsafe { binary_values(cx, operator, left, right) } {
                Some(value) => value,
                None => sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view)),
            },
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried { acc: Slot::of(value), ..Carried::script_in(cx, view) })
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
    /// A present dense array element; any other read takes the general path.
    pub(super) fn get_index_miss<>(cx, r, ip, i, view) {
        let (Some(base), Some(key)) =
            (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c))
        else {
            return exit(ip);
        };
        let vm = unsafe { vm(cx) };
        let key = vm.canonical_index_key(key);
        // A register-operand read (the element row's form) that found a typed element switches to
        // the typed row of its kind (`row_typed_element`), so the next read makes no protocol miss.
        let registers = i.a <= quench_runtime::bytecode::REGISTER_MASK
            && i.b <= quench_runtime::bytecode::REGISTER_MASK
            && i.c <= quench_runtime::bytecode::REGISTER_MASK;
        let Some(value) = vm
            .dense_array_element(base, key)
            // An array's hole (`new Array(n)` read where nothing was written): the typed and string
            // probes below only decline an array, so it is asked before them.
            .or_else(|| vm.array_hole_element(base, key))
            // A BigInt kind's element has no typed row, so its record misses here each read: asked first.
            .or_else(|| allocated_element_in_lane(vm, base, key, Vm::bigint_typed_element))
            .or_else(|| if registers { row_typed_element(ip, vm, base, key) } else { vm.plain_typed_element(base, key) })
            .or_else(|| allocated_element_in_lane(vm, base, key, Vm::string_element))
            .or_else(|| vm.absent_array_element(base, key))
            .or_else(|| vm.plain_keyed_get(base, key))
            .or_else(|| vm.keyed_array_length(base, key))
        else {
            return exit(ip);
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), view)
    }
}

script_handler! {
    /// The element row's read past its in-place arms (a hole, a string or symbol key, a typed or
    /// string element): the VM's read at the site (`row_index_read`), else the getter's
    /// activation (`row_index_getter_miss`). Apart, so the row's fast path makes no call.
    #[inline(never)]
    pub(super) fn row_index_read_miss<>(cx, r, ip, i, view) {
        let Some(value) = row_index_read(cx.cast(), ip, r.get(i.b), r.get(i.c)) else {
            sibling!(row_index_getter_miss, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The element row's refused read (`row_index_read` found nothing): an index getter's
    /// activation (`index_getter_activation_in_lane`), else the general path. Apart, since the
    /// activation's result is a stack temporary of the handler that makes it.
    #[inline(never)]
    pub(super) fn row_index_getter_miss<>(cx, r, ip, i, view) {
        let (base, key) = (r.get(i.b), r.get(i.c));
        match AccessorCall::of(cx).keyed_get_trap(r, ip, base, key) {
            Some(Ok((registers, base))) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Some(Err(next)) => return next,
            None => {}
        }
        let vm = unsafe { vm(cx) };
        if vm.lanes.lane_stack.has_frames() && vm.proved_symbol_getter(base, key).is_none() {
            resume!(cx, get_index_beside_activations_in_lane(cx, ip, i, base, key));
        }
        match index_getter_activation_in_lane(cx, r, ip, base, key) {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `delete base[key]` by the staged row: a string key on an ordinary object runs no guest
    /// code (`delete_value_in_lane`); any other deletion takes the general path.
    #[inline(never)]
    pub(super) fn delete_miss<>(cx, r, ip, i, view) {
        if !lane_frame::staged_delete(cx, r, [i.a, i.b, i.c], i.imm() != 0) {
            return exit(ip);
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// Replacing a present dense element; any other write takes the general path.
    /// An array whose object is a record runs here, saving no registers; any other object
    /// takes `set_index_slot_miss`.
    pub(super) fn set_index_miss<>(cx, r, ip, i, view) {
        let (object, key) = (r.get(i.b), r.get(i.c));
        if !(unsafe { vm(cx) }).try_replace_record_element(object, key, r.get(i.a)) {
            sibling!(set_index_slot_miss, r, ip, Carried::script_in(cx, view))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `set_index_miss` past a record array, appending to a dense array at its length,
    /// filling one of its holes, a Number stored into a typed array
    /// (`Vm::typed_array_set_number`), or a plain symbol-, string- or integer-keyed write. A
    /// symbol write repeats the step its site recorded for the receiver's shape first
    /// (`Vm::site_symbol_set`).
    #[inline(never)]
    pub(super) fn set_index_slot_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !vm.lanes.lane_stack.has_frames() {
            return exit(ip);
        }
        resume!(cx, row_set_index_activation(cx, r, ip, i));
    }
}

script_handler! {
    /// `lane_load_capture` before the running function's slots are known: the walk from
    /// the frame's cache, or from the activation's environment, which keeps them.
    #[inline(never)]
    pub(super) fn load_capture_walk_miss<>(cx, r, ip, i, view) {
        let imm = i.imm();
        let depth = ImmediateLayout::capture_depth(imm);
        let slot = ImmediateLayout::capture_slot(imm);
        // The root reads' fast paths (a global var's hint, a global lexical's index, a root
        // binding slot read in place) are gone: every read takes the walk, which answers the same
        // value through `read_capture_value`. Their record requickening went with them.
        let value = read_capture_value::<true>(cx, depth, slot);
        if let Some(value) = value {
            r.set(i.a, value);
            // A walk that settled on a root binding requickens the record to its root row (`FLAG_ROOT`),
            // which reads the binding through the same reads this walk takes.
            if capture_settles_on_root(cx, depth) {
                requicken(ip, generated_row!(quench_runtime::staged::LOAD_CAPTURE_ROW, ACC_NONE, FLAG_ROOT) as Handler);
            }
            next!(cx, r, following(ip), view)
        }
        // A capture of a root environment's global var or lexical: the staged row's root read.
        if !lane_frame::staged_load_capture(cx, r, view, i.a, (depth, slot), true) {
            return exit(ip);
        }
        next!(cx, r, following(ip), view)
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
        let Some((object, value)) = (unsafe { known_field_base_in_lane::<THIS>(cx, r, i.b) })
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
                requicken(ip, generated_row!(FIELD_LEAF_READ, ACC_NONE, OWN_CONSTANT_REGISTER));
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            if first {
                r.set(i.a, value);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
        }
        // The hit proved the entry an own one of the receiver's shape.
        let hint = vm.form_hint(vm.field_cache_entry(i.c), object);
        set_field_hint(ip, hint);
        requicken(ip, own_formed_handler::<THIS>(Some(hint.receiver)));
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
