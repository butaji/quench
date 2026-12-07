//! Native call misses: array and math callbacks and the construction slow paths.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;

#[quench_macros::ext(DispatchFastVm4)]
impl Vm {
    /// A native call's value where its common case completes in place, without guest code
    /// or a raised error: a dense `push` or `pop`, `charCodeAt`, an ASCII `charAt`, a
    /// collection lookup, `Array.isArray`, `JSON.stringify` of plain data (a new string).
    /// `None` leaves the call to the native itself, whose own steps begin with the same cases.
    #[inline(always)]
    fn steady_native_value(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        // A new attempt clears any flag a previous attempt left for its general native.
        self.call.declined_fast = None;
        let first = args.first().copied();
        match native {
            Native::ArrayPush => self.array_push_dense(receiver, args),
            Native::ArrayPop => self.array_pop_dense(receiver),
            Native::StringCharCodeAt => self.string_char_code_at_core(receiver, first?),
            Native::StringCharAt => self.string_char_at_core(receiver, first?),
            _ => self.steady_native_rest(native, receiver, args, first),
        }
    }

    /// `steady_native_value` of the natives its hot cases do not name: collection lookups and
    /// stores, then the rest (`steady_native_other`).
    #[inline]
    fn steady_native_rest(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
        first: Option<Value>,
    ) -> Option<Value> {
        match native {
            Native::MapGet | Native::MapHas => {
                let found = self.pure_collection_lookup(
                    native,
                    receiver,
                    first.unwrap_or(Value::UNDEFINED),
                );
                self.fast_declined(native, found)
            }
            Native::SetHas | Native::WeakMapGet | Native::WeakMapHas | Native::WeakSetHas => {
                self.pure_collection_lookup(native, receiver, first.unwrap_or(Value::UNDEFINED))
            }
            Native::MapSet if self.map_set(receiver, args) => Some(receiver),
            _ => self.steady_native_other(native, args, first),
        }
    }

    /// `steady_native_value` of `Array.isArray`, `JSON.stringify`, `Date.now` and the `BigInt` functions.
    #[inline]
    fn steady_native_other(
        &mut self,
        native: Native,
        args: &[Value],
        first: Option<Value>,
    ) -> Option<Value> {
        match native {
            Native::ArrayIsArray => self
                .steady_is_array(first.unwrap_or(Value::UNDEFINED))
                .map(Value::boolean),
            Native::JsonStringify => {
                let text = self.json_stringify_steady(args);
                self.fast_declined(native, text)
            }
            Native::DateNow => Some(self.date_now()),
            Native::BigIntAsIntN | Native::BigIntAsUintN => self.bigint_as_n_steady(
                first?,
                args.get(1).copied()?,
                native == Native::BigIntAsIntN,
            ),
            Native::BigInt => self.bigint_of_safe_integer(first?),
            _ => None,
        }
    }
}

script_handler! {
    /// A `Call` site whose callee was an array's callback method (`native_call_handler`,
    /// `Native::is_array_callback`), which no in-place shortcut of `native_value_in_lane` makes:
    /// the native's call out of the lane (`call_native_out_in_lane`), whose callback calls run in
    /// this lane (`Vm::native_callback_in_lane`). Any other callee takes `native_call_miss`.
    /// Where `DISCARDS`, nothing reads the call's result, so a `forEach` of one element is its
    /// callback's plain call (`call_for_each_once_in_lane`).
    #[inline(never)]
    pub(super) fn call_array_callback_miss<DISCARDS: bool>(cx, r, ip, i, view) {
        let callee = r.get(i.b);
        let native = match (unsafe { vm(cx) }).function_record(callee) {
            Some(FunctionRecord { kind: FunctionKind::Native(native), .. }) if native.is_array_callback() => *native,
            _ => sibling!(native_call_miss, r, ip, Carried::script_in(cx, view)),
        };
        // SAFETY: the call's window is registers of the running function, which the native
        // call copies before anything can move them, or reads in place where nothing does
        // (`call_native_out_in_lane`).
        let args = unsafe { call_window_in_lane(r, i) };
        // One element, tested inline: a longer array takes the iteration at no further cost.
        if DISCARDS
            && native == Native::ArrayForEach
            && array_object_in_lane(unsafe { vm(cx) }, r.get(i.c)).is_some_and(|object| object.elements().len() == 1)
            && let Some((registers, start)) = call_for_each_once_in_lane(cx, ip, r.get(i.c), args)
        {
            next!(cx, registers, start, Carried::script_in(cx, view))
        }
        if let Some(resumed) = begin_array_iteration_in_lane(cx, ip, native, r.get(i.c), args) {
            resume!(cx, resumed)
        }
        let value = call_native_out_in_lane(cx, ip, native, callee, r.get(i.c), args);
        resume!(cx, native_complete_in_lane(cx, ip, i, value))
    }
}

script_handler! {
    /// A `Call` site whose callee was a Math function of Numbers (`native_call_handler`): the
    /// call of Number arguments in place (`number::math_inline_call`). Any other callee or
    /// argument takes `native_call_miss`.
    pub(super) fn call_math_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let value = match vm.function_record(r.get(i.b)) {
            // SAFETY: the call's window is registers of the running function.
            Some(FunctionRecord { kind: FunctionKind::Native(native), .. }) => {
                quench_runtime::vm::number::math_inline_call(*native, unsafe { call_window_in_lane(r, i) })
            }
            _ => None,
        };
        let Some(value) = value else {
            sibling!(native_call_miss, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `new` of a frameless target that `Vm::inline_construct_target` would push: the
    /// receiver it allocates, then the activation `script_call_prove_miss` makes, whose
    /// completion substitutes the receiver for a non-object result. Any other
    /// construction takes the general path.
    pub(super) fn script_construct_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let callee = r.get(i.b);
        // Under a pending construction no cached target admits the construction
        // (`LaneStack::set_refused`), so the resolve-and-retry below would
        // never find one: it leaves the lane, as a refused call does.
        if !quench_runtime::staged::call_construct::concrete_admits_construct(unsafe { (*cx).script_calls }, unsafe { (*cx).script_constructs }, vm.lane_stack.refuses()) {
            return exit(ip);
        }
        // A construction inside a leaf is the activation its call would have pushed
        // (`materialize_running_leaf_in_lane`), which completes the caller as any construction
        // does; a leaf completes a planned returned one itself (`return_constructed_in_lane`).
        materialize_running_leaf_in_lane(cx);
        // The cached target in place, as a call reads it (`Vm::script_call_entry`); an
        // uncached callee resolves (`script_target_in_lane`), after which the construction
        // retries.
        let entry = if constructing_in_lane(vm, callee) {
            None
        } else {
            vm.script_call_entry(callee).or_else(|| vm.cross_call_entry(callee))
        };
        let Some(entry) = entry else {
            if script_target_in_lane(cx, callee).is_some_and(|target| target.constructs()) {
                sibling!(script_construct_miss, r, ip, Carried::script_in(cx, view))
            }
            sibling!(native_construct_miss, r, ip, Carried::script_in(cx, view))
        };
        // SAFETY: as `Vm::script_call_entry`; the planned construction below resolves no
        // target, and any other path copies the target first.
        let target = unsafe { &*entry };
        // A class constructor's target constructs with entry `Frame`, which its calls take.
        if !target.constructs() {
            sibling!(native_construct_miss, r, ip, Carried::script_in(cx, view))
        }
        // A planned construction, the common `new C(…)` or `return new C(…)`: the receiver
        // is the finished object, and the body completed with `undefined`.
        if target.initializes()
            && finishes_construction_in_lane(cx, i)
            && let Some(this) = planned_construction_in_lane(vm, callee, r, i)
        {
            // Allocating the receiver can make a collection due.
            note_allocation(vm);
            // Later runs of the site try the plan first. The site notes its callee, which a body
            // reads to keep the receiver as its field values (`scalar_construct_plan`).
            vm.note_site_callee(unsafe { &(*ip).call_link }, crate::compiled::CallTarget {
                callee: crate::compiled::CalleeBinding::Identity(callee), function: target.function });
            if i.a & quench_runtime::bytecode::RETURN_REGISTER == 0 {
                requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::PLANNED_CONSTRUCT as u16 }>());
                r.set(i.a, this);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::PLANNED_CONSTRUCT_RETURNED as u16 }>());
            if let Some(resumed) = complete_activation_in_lane(cx, ip, this) {
                resume!(cx, resumed)
            }
            return frame_return(vm, ip, this);
        }
        let target = *target;
        if target.forwards() {
            // The site constructs a forwarding target: later runs enter the keeping
            // construction directly, which moves the record back for any other target.
            requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT_KEEPING as u16 }>());
            sibling!(script_construct_keeping_miss, r, ip, Carried::script_in(cx, view))
        }
        let built = if target.initializes() {
            match planned_construction_in_lane(vm, callee, r, i) {
                Some(this) => Some((this, true)),
                // SAFETY: the context's program outlives the lane run.
                None => initialize_fields_in_lane(vm, unsafe { &*(*cx).code }, callee, callee, target.function, construct_argument_in_lane(r, i)),
            }
        } else {
            vm.inline_construct_receiver(callee).map(|this| (this, false))
        };
        let Some((this, initialized)) = built else {
            return exit(ip);
        };
        // Allocating the receiver can make a collection due.
        note_allocation(vm);
        if initialized {
            // The body completed with `undefined`, so [[Construct]] yields the receiver.
            if i.a & quench_runtime::bytecode::RETURN_REGISTER == 0 {
                r.set(i.a, this);
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            if let Some(resumed) = complete_activation_in_lane(cx, ip, this) {
                resume!(cx, resumed)
            }
            // The frame's own construct: the general loop returns the receiver from it, unless
            // proper tail calls send it to the activation below, which leaves for that loop.
            if returning_call_admitted(cx) {
                return frame_return(vm, ip, this);
            }
        }
        let activated = if target.entry == CallEntry::Environment {
            // SAFETY: the construction's arguments are a window of the running function's registers.
            step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LaneEnvironmentCall { cx, r, ip, target: &target, passed: unsafe { window_in_lane(r, i.c, i) }, this, constructs: true }, ())
        } else {
            step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LanePlainActivation::new(cx, r, ip, &target, i.c, (this, true)), ())
        };
        match activated {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `script_construct_miss` at a site into a register whose construction was planned
    /// (`planned_construction_in_lane`), which `script_construct_miss` moves it to: the plan of
    /// the callee alone, without resolving its call target. A plan exists only for a callee
    /// whose target constructs by its initializer stores, which its function fixes, and while
    /// it holds the finished object is what the activation would make. Any other construction
    /// moves the record back to `script_construct_miss`.
    pub(super) fn planned_construct_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !quench_runtime::staged::call_construct::concrete_admits_construct(unsafe { (*cx).script_calls }, unsafe { (*cx).script_constructs }, vm.call.construct_target.is_some()) {
            return exit(ip);
        }
        let Some(this) = planned_inline_quick_in_lane(vm, r.get(i.b), r, i) else {
            sibling!(planned_construct_full_in_lane, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, this);
        // Allocating the receiver can make a collection due.
        if vm.collection_due() {
            sibling!(construct_allocation_due_in_lane, r, ip, Carried::script_in(cx, view))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `planned_construct_miss` past its quick case (`planned_inline_quick_in_lane`): any plan, and
    /// the slow allocations, out of line so the quick case calls nothing.
    #[inline(never)]
    pub(super) fn planned_construct_full_in_lane<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let Some(this) = planned_construction_in_lane(vm, r.get(i.b), r, i) else {
            requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT as u16 }>());
            sibling!(script_construct_miss, r, ip, Carried::script_in(cx, view))
        };
        // Allocating the receiver can make a collection due.
        note_allocation(vm);
        r.set(i.a, this);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A construction whose receiver is already in its register and whose allocation made a
    /// collection due: notes it (`note_allocation`) and goes on, out of line.
    #[inline(never)]
    pub(super) fn construct_allocation_due_in_lane<>(cx, r, ip, i, view) {
        note_allocation(unsafe { vm(cx) });
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `planned_construct_miss` at a site whose construction is returned (`RETURN_REGISTER`),
    /// which `script_construct_miss` moves it to: the planned receiver completes the
    /// activation that returns it, or the frame's own returning construct where
    /// `finishes_construction_in_lane` admits it. Any other construction moves the record back
    /// to `script_construct_miss`.
    pub(super) fn planned_construct_returned_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        if !quench_runtime::staged::call_construct::concrete_admits_construct(unsafe { (*cx).script_calls }, unsafe { (*cx).script_constructs }, vm.call.construct_target.is_some()) {
            return exit(ip);
        }
        let planned = finishes_construction_in_lane(cx, i)
            .then(|| planned_construction_in_lane(vm, r.get(i.b), r, i))
            .flatten();
        let Some(this) = planned else {
            requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT as u16 }>());
            sibling!(script_construct_miss, r, ip, Carried::script_in(cx, view))
        };
        // Allocating the receiver can make a collection due.
        note_allocation(vm);
        resume!(cx, return_constructed_in_lane(cx, ip, this))
    }
}

script_handler! {
    /// `script_call_prove_miss` of a target that keeps its passed values
    /// (`ScriptCallTarget::forwards`): the forwarding activation (`keeping_binding_in_lane`).
    /// Out of line, so ordinary calls keep their code.
    #[inline(never)]
    pub(super) fn script_call_keeping_miss<>(cx, r, ip, i, view) {
        let mut slot = None;
        let call = match keeping_binding_in_lane(cx, (r, ip), i, &mut slot) {
            Ok(call) => call,
            Err(Some(next)) => return next,
            // A site this form serves since `script_call_prove_miss` saw a keeping target calls
            // the full form once its callee keeps nothing.
            Err(None) => {
                requicken(ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>());
                sibling!(script_call_full_miss, r, ip, Carried::script_in(cx, view))
            }
        };
        let stage = &mut Concrete::new(std::ptr::null());
        let activated = match call {
            ForwardingCall::Window(mut call) => step_activation_of(stage, &mut call, ()),
            ForwardingCall::Keeping(mut call) => step_activation_of(stage, &mut call, ()),
        };
        match activated {
            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
            Err(next) => next,
        }
    }
}

script_handler! {
    /// `script_construct_miss` of a target that keeps its passed values
    /// (`ScriptCallTarget::forwards`), which `script_construct_miss` moves a site to: the
    /// keeping activation (`construct_keeping_binding_in_lane`). Any other construction moves
    /// the record back to `script_construct_miss`. Out of line, so ordinary constructions
    /// keep their code.
    #[inline(never)]
    pub(super) fn script_construct_keeping_miss<>(cx, r, ip, i, view) {
        // As `script_construct_miss`: a leaf's construction materializes the leaf's activation
        // before anything completes, which a site reaches directly once it is keeping.
        materialize_running_leaf_in_lane(cx);
        let (mut own, mut forwarded) = (None, None);
        let finished = match construct_planned_fields_in_lane(cx, r, i) {
            Some(this) => Ok(KeepingConstruction::Finished(this)),
            None => construct_keeping_binding_in_lane(cx, (r, ip), i, (&mut own, &mut forwarded)),
        };
        match finished {
            Ok(KeepingConstruction::Activate(mut call)) => match step_activation_of(&mut Concrete::new(std::ptr::null()), &mut call, ()) {
                Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                Err(next) => next,
            },
            Ok(KeepingConstruction::Finished(this)) => {
                if i.a & quench_runtime::bytecode::RETURN_REGISTER == 0 {
                    r.set(i.a, this);
                    next!(cx, r, following(ip), Carried::script_in(cx, view))
                }
                if let Some(resumed) = complete_activation_in_lane(cx, ip, this) {
                    resume!(cx, resumed)
                }
                // The frame's own construct, which `finishes_construction_in_lane` admitted: the
                // general loop returns the receiver from it.
                frame_return(unsafe { vm(cx) }, ip, this)
            }
            Err(Some(next)) => next,
            Err(None) => {
                requicken(ip, protocol_handler::<{ quench_runtime::bytecode::CONSTRUCT_ROW as u16 }, ACC_NONE, { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT as u16 }>());
                sibling!(script_construct_miss, r, ip, Carried::script_in(cx, view))
            }
        }
    }
}
