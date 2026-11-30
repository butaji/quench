use super::*;

/// Whether `handler` is opcode `OP`'s plain row in any direction: its value row with no
/// accumulator field, or its jump row.
pub(crate) fn plain_row<const OP: u16>(handler: *const ()) -> bool {
    if const { jumps_by_row(LaneFields::<OP>::OPCODE) } {
        return handler == jump_row::<OP>(false) as *const () || handler == jump_row::<OP>(true) as *const ();
    }
    is_row_flagged_plain::<OP>(handler)
}

/// Whether `handler` is opcode `OP`'s row with no accumulator field at any flag.
pub(super) fn is_row_flagged_plain<const OP: u16>(handler: *const ()) -> bool {
    [generated_row!(OP, ACC_NONE, FLAG_UNREAD) as Handler, generated_row!(OP, ACC_NONE, FLAG_CLEAR), generated_row!(OP, ACC_NONE, FLAG_SET)]
        .iter().any(|row| *row as *const () == handler)
}

/// Whether `handler` is opcode `OP`'s backward jump row.
pub(super) fn jump_row_backward<const OP: u16>(handler: *const ()) -> bool {
    if const { jumps_by_row(LaneFields::<OP>::OPCODE) } { handler == jump_row::<OP>(true) as *const () } else { false }
}

/// The value `allocation` makes in the lane context `cx` (a `*mut LaneContext`): it
/// allocates and runs no guest code, so a frame's own run makes it as the general loop does;
/// `None` where the general path must.
///
/// # Safety
/// `cx` is the running lane's context and `r` its register file. Called through
/// `LaneHost::allocate`, a constant function pointer in the inlined frame a row builds, so the
/// call inlines and each handler keeps only its allocation's arm.
#[inline(always)]
pub(crate) unsafe fn lane_allocation(cx: *mut (), r: Registers, allocation: Allocation) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    match allocation {
        Allocation::Empty => Some(new_object_in_lane(unsafe { vm(cx) })),
        Allocation::Array { length, numbers } => Some(new_hole_array_in_lane(unsafe { vm(cx) }, length as usize, numbers)),
        Allocation::ArrayOf { elements } => Some(literal_array_value_in_lane(unsafe { vm(cx) }, r, elements)),
        Allocation::RegExp { site, callee: None } => regexp_literal_value_in_lane(cx, site),
        Allocation::RegExp { site, callee: Some(callee) } => lane_regexp_argument_value(cx, r.get(callee), site),
        Allocation::ConstArray { constant, count } => const_array_value_in_lane(cx, constant, count),
        Allocation::ObjectPair { site, first, second } => Some(object_pair_in_lane(cx, r, site, [first, second])),
        Allocation::ObjectLiteral { site, window } => Some(object_literal_value_in_lane(cx, r, site, window)),
        Allocation::Closure { function } => closure_value_of_in_lane(cx, function),
        Allocation::Template { template } => template_value_in_lane(cx, template),
        Allocation::Concat { window } => concat_value_in_lane(cx, r, window),
    }
}

/// `DefineArrayElement` of `value` at `index` into the literal array `array` in the lane context `cx`'s
/// own run (`Vm::define_literal_element`); false where the general path must define it.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneHost::define`, a constant function pointer.
#[inline(always)]
pub(super) unsafe fn define_element_in_lane(cx: *mut (), array: u64, index: u32, value: u64) -> bool {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    vm.define_literal_element(Value::from_bits(array), index as usize, Value::from_bits(value))
}

/// The count of the values the running function kept and the first of them: a keeping
/// activation's, after its registers (`ScriptActivation::kept`), or a frame's
/// `original_arguments`, which a frame keeps whole; `None` in any other activation.
///
/// # Safety
/// `cx` is the running lane's context. The values stay put for the row's step.
#[inline(always)]
pub(super) unsafe fn kept_values(cx: *mut ()) -> Option<(u16, *const Value)> {
    let cx = cx.cast::<LaneContext>();
    // A running leaf's registers are neither its caller's frame's nor the innermost
    // activation's, which is its caller's.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let registers = unsafe { (*cx).registers };
    if registers.env().is_deleted() {
        // Only the frame's own registers: a body entered beside it runs with none of its own.
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        if !std::ptr::eq(frame.registers.as_ptr(), registers.0.cast_const()) {
            return None;
        }
        let kept = &frame.original_arguments;
        return Some((u16::try_from(kept.len()).ok()?, kept.as_ptr()));
    }
    let activation = vm.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| script.forwards)?;
    // SAFETY: the activation's window holds its registers, then its kept values.
    Some((script.argc, unsafe { activation.window_ptr().add(usize::from(script.kept)) }.cast_const()))
}

/// Whether `receiver` already holds its constructor's run of constant fields
/// (`Vm::constant_fields_held`): one cache entry of site `site` and the receiver's shape, read in
/// the lane context `cx`; it allocates nothing and runs no guest code.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneHost::constant_fields`, a constant
/// function pointer in the frame a names row builds (`row_frame`), so the call inlines.
#[inline(always)]
pub(super) unsafe fn constant_fields_value(cx: *mut (), receiver: Value, site: u16) -> bool {
    unsafe { vm(cx.cast::<LaneContext>()) }.constant_fields_held(receiver, site)
}

/// The value of `atom` under `read` in the lane context `cx`, which allocates nothing and runs
/// no guest code; `None` where the binding does not answer it (a native no first run recorded,
/// an intrinsic name the VM cannot evaluate, a hint the global object's shape no longer fits).
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneHost::read_name`, a constant
/// function pointer in the inlined frame `row_frame` builds for a by-name load, so the call inlines.
#[inline(always)]
pub(super) unsafe fn name_value_in_lane(cx: *mut (), read: NameRead, atom: u32) -> Option<Value> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    match read {
        NameRead::Native => {
            let native = vm.intrinsic_natives.get(atom as usize).copied().flatten()?;
            Some(vm.native_value(native))
        }
        NameRead::Intrinsic => vm.intrinsic_name_value(atom),
        NameRead::Field(hint) => vm.global_field_hint_hit(hint),
        NameRead::Lexical(hint) => vm.global_lexical_at(atom, hint.slot),
    }
}

/// The `true` of `delete base[key]` of a string key on an ordinary object, which runs no guest
/// code. A refused deletion (a non-configurable property) has changed nothing and, like any
/// other base or key, is the general path's: strict code makes it an error.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn delete_value_in_lane(cx: *mut (), base: Value, key: Value) -> Option<Value> {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let plain = base.direct_object_index().is_some()
        && vm.heap_reads().string(key).is_some()
        && vm.object_data(base).is_some_and(|data| !data.is_module_namespace() && !data.is_arguments_object());
    (plain && vm.object_delete_property(code, &[base, key]).is_ok_and(|deleted| deleted == Value::TRUE)).then_some(Value::TRUE)
}

/// The fast answer of a `Names` row's iteration or for-in call-out over its operands (`[first, second]`,
/// the registers the call names in order): the VM's fast arm of the step, which runs no guest code and
/// allocates at most what the general step would. `None` where the general step decides it.
///
/// # Safety
/// `cx` is the running lane's context. Called through `LaneFrame::names`, a constant function pointer
/// in the inlined frame `row_frame` builds, so the call inlines.
#[inline(always)]
pub(super) unsafe fn fast_names_step(cx: *mut (), call: CallOut, [first, second]: [Option<Value>; 2]) -> Option<Value> {
    use quench_runtime::staged::protocol_classes::ClassStep;
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    match call {
        // A built-in iterator whose chain lacks `return` closes with `undefined`.
        CallOut::Protocol { step: Protocol::IteratorClose, .. } => {
            vm.iterator_close_absent(second?).then_some(Value::UNDEFINED)
        }
        // The intrinsic values iterator of an array whose iteration is intact, made without looking
        // up or calling `@@iterator`.
        CallOut::Protocol { step: Protocol::GetIterator, .. } => {
            let source = second?;
            if !vm.array_iteration_intact(source) {
                return None;
            }
            let iterator = vm.array_iterator_of(quench_runtime::tier_surface::IteratorKind::ArrayValues, source);
            note_allocation(vm);
            Some(iterator)
        }
        // The loop's state over the snapshot of an object whose keys the for-in memo lists.
        CallOut::Protocol { step: Protocol::ForInStart, .. } => {
            let source = second?;
            let keys = vm.listed_for_in_keys(source)?;
            let state = vm.for_in_state_in_lane(source, keys);
            // A state may be allocated; a due collection runs at the lane's next safepoint.
            note_allocation(vm);
            Some(state)
        }
        // The next key of a listed snapshot, `Value::DELETED` once none is left (which takes the exit).
        CallOut::ForInNext { .. } => vm.for_in_step_listed(second?).map(|key| key.unwrap_or(Value::DELETED)),
        // ToPropertyKey of a primitive: the VM's conversion, which runs no guest code for one. An object's
        // conversion calls its `toString` or `valueOf`, so the general step makes it.
        CallOut::PropertyKey { .. } => {
            let source = second?;
            if vm.is_object_like(source) {
                return None;
            }
            // SAFETY: the context's program outlives the lane run.
            let program = unsafe { &*(*cx.cast::<LaneContext>()).code };
            let key = vm.to_property_key(program, source).ok()?;
            note_allocation(vm);
            Some(key)
        }
        // A template object's cache of the running frame (`Vm::cache_template_object`, `load_template_object`),
        // keyed as the VM keys it. A frameless activation beside the lane leaves the step to the general path.
        CallOut::Protocol { step: Protocol::Literal(quench_runtime::staged::protocol_literals::LiteralStep::CacheTemplate { site }), .. } => {
            let frame = unsafe { (*cx.cast::<LaneContext>()).frame() };
            if vm.lane_stack.has_frames() || frame >= vm.frames.len() {
                return None;
            }
            Some(vm.cache_template_object(frame, site, first?))
        }
        CallOut::Protocol { step: Protocol::Literal(quench_runtime::staged::protocol_literals::LiteralStep::LoadTemplate { site }), .. } => {
            let frame = unsafe { (*cx.cast::<LaneContext>()).frame() };
            if vm.lane_stack.has_frames() || frame >= vm.frames.len() {
                return None;
            }
            Some(vm.load_template_object(frame, site))
        }
        // `SetFunctionNameKey` (`Vm::set_function_name_key`): the function named by a key, which runs no guest
        // code (a string or symbol key names it; any other key names nothing, as the VM's helper does).
        CallOut::Protocol { step: Protocol::Class(ClassStep::SetFunctionNameKey { prefix }), .. } => {
            let (function, key) = (first?, second?);
            vm.set_function_name_key(function, key, prefix);
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        // `DefineComputedField` (`Vm::define_class_field` of the key's conversion): a primitive key converts
        // without guest code, and an object key's `toString` or `valueOf` runs guest code, so it takes the
        // general step. A proxy target's define runs its trap, and a keeping activation beside the lane
        // holds registers that are not the frame's, so both leave to the general step too.
        CallOut::Protocol { step: Protocol::Class(ClassStep::DefineComputedField { key: key_register }), .. } => {
            if vm.lane_stack.has_frames() {
                return None;
            }
            let (value, object) = (first?, second?);
            if vm.proxy_parts(object).is_some() {
                return None;
            }
            // SAFETY: the context's program outlives the lane run, and its registers are the running frame's.
            let (program, source) = unsafe {
                let context = cx.cast::<LaneContext>();
                (&*(*context).code, (*context).registers.get(key_register))
            };
            if vm.is_object_like(source) {
                return None;
            }
            let source = vm.to_property_key(program, source).ok()?;
            let key = if let Some(atom) = vm.string_key_atom(source) {
                quench_runtime::vm::PropertyKey::string(atom)
            } else if vm.heap_reads().is_symbol(source) {
                quench_runtime::vm::PropertyKey::symbol(source)
            } else {
                return None;
            };
            vm.define_class_field(program, object, key, value).ok()?;
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        // `CopyDataProperties` (`Vm::copy_plain_data_properties`): a plain copy runs no guest code and cannot
        // throw; a copy it declines leaves to the row's miss, which takes the general step. The exclusions are
        // the running frame's registers, so a keeping activation beside the lane leaves the copy to its miss.
        CallOut::Protocol { step: Protocol::Literal(quench_runtime::staged::protocol_literals::LiteralStep::CopyDataProperties { exclusions }), .. } => {
            if vm.lane_stack.has_frames() {
                return None;
            }
            let (target, source) = (first?, second?);
            // SAFETY: as for `DefineComputedField`.
            let exclusions = unsafe { (*cx.cast::<LaneContext>()).registers }.get(exclusions);
            if !vm.copy_plain_data_properties(target, source, exclusions) {
                return None;
            }
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        // A spread onto the literal's array with no elisions before it, from a source whose
        // iteration runs no guest code: the append defines no register, so its value is unused.
        CallOut::Protocol { step: Protocol::AppendArray { length: 0, spread: true }, .. } => {
            let (array, source) = (first?, second?);
            if !vm.spread_intact_in_place(array, source) {
                return None;
            }
            note_allocation(vm);
            Some(Value::UNDEFINED)
        }
        _ => None,
    }
}

/// The array of the `count` program constants from `constant` (`Vm::const_array_value`);
/// `None` where the range is outside the program's constants.
#[inline(never)]
pub(super) fn const_array_value_in_lane(cx: *mut LaneContext, constant: u32, count: u16) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let value = vm.const_array_value(unsafe { (*cx).program }, constant as usize, usize::from(count))?;
    note_allocation(vm);
    Some(value)
}

/// The value of literal template `template` in a frame's own lane run (`Vm::literal_template`);
/// `None` inside a lane activation, whose frame is not the context's, or where it fails.
#[inline(never)]
pub(super) fn template_value_in_lane(cx: *mut LaneContext, template: u32) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let (code, frame) = unsafe { (&*(*cx).code, (*cx).frame()) };
    let value = vm.literal_template(code, frame, template as usize).ok();
    note_allocation(vm);
    value
}

/// The string of the parts in `window`, each converted without guest code
/// (`Vm::pure_string_concat`); `None` where any part needs the general path.
#[inline(never)]
pub(super) fn concat_value_in_lane(cx: *mut LaneContext, r: Registers, window: RegisterWindow) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let base = usize::from(window.base);
    // SAFETY: the context's program outlives the lane run.
    let value = vm.pure_string_concat(unsafe { &*(*cx).code }, usize::from(window.count),
        |_: &Vm, part: usize| r.get((base + part) as Register))?;
    note_allocation(vm);
    Some(value)
}

/// `delete base[key]` into `destination` by the staged operation, in the lane context `cx`'s own
/// run; false, writing nothing, where the general path must make it.
#[inline(always)]
pub(crate) fn staged_delete(cx: *mut LaneContext, r: Registers, [destination, base, key]: [u16; 3], strict: bool) -> bool {
    let mut stage = Concrete::new(std::ptr::null());
    let mut frame = LaneFrame::<ACC_NONE>::hosted(r, Carried::script(cx), cx);
    matches!(quench_runtime::staged::step_of::<{ quench_runtime::staged::op_kind::DELETE }, _, _>(&mut stage, &mut frame, Operation::Delete { destination, base, key, strict }), Step::Value(_))
}

// The fusion handlers and their install passes (`fuse_rows`, `fuse_chains`), in their own module.

/// The lane context's string-case index for a `StringCaseIndex` row (`case_index_in_lane`): the record's
/// filter, null where the record has none.
#[derive(Clone, Copy)]
pub(super) struct StringCases {
    pub(super) context: *mut (),
    pub(super) filter: *const super::super::string_case_filter::StringCaseFilter,
    pub(super) index: unsafe fn(*mut (), *const super::super::string_case_filter::StringCaseFilter, Value, usize, usize) -> u32,
}

/// The `typeof` kind of the heap value `value`, as the VM's `typeof` names it (`Vm::typeof_kind`: an
/// IsHTMLDDA object reads as undefined): the index of its name in `TYPEOF_NAMES`.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn type_of_in_lane(cx: *mut (), value: Value) -> Option<quench_runtime::staged::value::TypeofKind> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    let index = quench_runtime::vm::coercion::typeof_name_index(vm.typeof_kind(value));
    Some(quench_runtime::staged::value::TypeofKind::of_index(index as u64))
}

/// The interned `typeof` result string of the name index `name` (`Vm::typeof_names`), which
/// `typeof` yields without allocating.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn typeof_string_in_lane(cx: *mut (), name: u64) -> Option<Value> {
    let vm = unsafe { vm(cx.cast::<LaneContext>()) };
    vm.typeof_names.get(usize::try_from(name).ok()?).copied()
}

/// SetFunctionName of `function` to the program atom `name` through cache `site`, by the VM's own naming
/// (`Vm::set_function_name`); `None` where it raises.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn set_function_name_in_lane(cx: *mut (), function: Value, name: u32, site: u16) -> Option<()> {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    vm.set_function_name(code, function, (name, site)).ok()
}

/// Whether `value` is an object of any kind the VM admits as an iterator result (`Vm::is_object_like`),
/// for `RequireIteratorResult`'s object arm (`LaneFrame::object_like`).
///
/// # Safety
/// `cx` is the running lane's context.
#[inline(always)]
pub(super) unsafe fn object_like_in_lane(cx: *mut (), value: Value) -> bool {
    unsafe { vm(cx.cast::<LaneContext>()) }.is_object_like(value)
}

/// `IteratorCleanupPush` in the running VM frame, as the general loop runs it: the iterator to close if
/// the loop exits abruptly. A frameless activation keeps it on the lane stack (`LaneStack::iterators`),
/// which its frame takes if it materializes.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn iterator_push_in_lane(cx: *mut (), iterator: Register, done: Register) {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    let iterator = quench_runtime::vm::ActiveIterator { iterator, done };
    if let Some(depth) = vm.lane_stack.activations().len().checked_sub(1) {
        vm.lane_stack.iterators.push((depth, iterator));
    } else {
        let frame = unsafe { (*cx).frame() };
        vm.frames[frame].active_iterators.push(iterator);
    }
}

/// `IteratorCleanupPop` in the running VM frame: the running activation's own entry, the last. `false`
/// where there is none, which the general path raises for.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn iterator_pop_in_lane(cx: *mut ()) -> bool {
    let cx = cx.cast::<LaneContext>();
    let vm = unsafe { vm(cx) };
    match vm.lane_stack.activations().len().checked_sub(1) {
        Some(depth) => vm.lane_stack.iterators.pop_if(|(owner, _)| *owner == depth).is_some(),
        None => {
            let frame = unsafe { (*cx).frame() };
            vm.frames[frame].active_iterators.pop().is_some()
        }
    }
}

// `generated_row`'s body, once per shard (`generated_row_shard`).
/// The generated rows of the `this` sites the lane trusts (`trusted_this_row`): the same body, whose frame
/// trusts the activation's `this` as a direct object, which every lane binding of `this` checked once
/// (`dispatch_fast::note_lane_this`). Any requicken or sibling it takes is an untrusted row's.

/// The Number step of a row whose binary operator `OPERATOR` is static: only the arm `binary_number_kind` names.
#[inline(always)]
pub(super) fn step_binary_number<const OPERATOR: u8, S: quench_runtime::staged::NumericStage, F: NumericFrame<S>>(stage: &mut S, frame: &mut F,
    number: NumberOperation) -> Step<S::Word, F::Control> {
    use quench_runtime::staged::numeric::{kind, step_of};
    if const { binary_number_kind(OPERATOR as u32) == kind::ARITHMETIC } {
        step_of::<{ kind::ARITHMETIC }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::REMAINDER } {
        step_of::<{ kind::REMAINDER }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::BITWISE } {
        step_of::<{ kind::BITWISE }, S, F>(stage, frame, number)
    } else if const { binary_number_kind(OPERATOR as u32) == kind::RELATION_VALUE } {
        step_of::<{ kind::RELATION_VALUE }, S, F>(stage, frame, number)
    } else {
        step_of::<{ kind::ANY }, S, F>(stage, frame, number)
    }
}
