view_handler! {
    /// The private and general reads of a field row, out of line: a private read's brand check throws,
    /// and a general read may run a getter, so neither runs in the row (`generated_row`). Its record's
    /// address is the one the row named; its miss is the row's property miss (`property_miss_of`).
    #[cold]
    #[inline(never)]
    pub(crate) fn field_read_slow_row<OP: u16, ACC: u8, FLAG: u8>(cx, r, ip, i, view) {
        let script: *mut LaneContext = view.memory.bytes.cast();
        // The base: `this` for a `this` site, else the register the record names.
        let receiver = if const { crate::dispatch_fast::own_site_this(FLAG) } { r.this() } else { r.get(i.b) };
        // A deleted `this` is no object for a private read; the general read takes it as before.
        if const { !crate::dispatch_fast::general_site(FLAG) } && receiver.is_deleted() {
            sibling!(cx, property_miss_of::<OP, ACC, FLAG>(reads_this::<FLAG>(i)).dispatch(), r, ip, Carried::script_in(script, view))
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*script).code };
        let read = if const { crate::dispatch_fast::private_field_site(FLAG) } {
            LaneFrame::<ACC>::private_value(script, ip.addr(), code, receiver, i.imm())
        } else {
            crate::dispatch_fast::general_field_read(script, ip.addr(), const { !crate::dispatch_fast::own_site_this(FLAG) }, receiver, i.imm(), i.c)
        };
        match read {
            Some(value) => {
                r.set(i.a, value);
                next!(script, r, following(ip), Carried::script_in(script, view))
            }
            // A general read its quick reads leave is the record's general step (`property_miss_of`'s
            // general arm); a private read's miss is the general private read.
            None if const { crate::dispatch_fast::general_site(FLAG) } => resume!(script, general_step(script, r, ip, Carried::script_in(script, view))),
            None => sibling!(cx, property_miss_of::<OP, ACC, FLAG>(reads_this::<FLAG>(i)).dispatch(), r, ip, Carried::script_in(script, view)),
        }
    }
}

/// Whether a `KeyRule::TypedValue` field store must fall back to the general step
/// (storing `undefined` deletes a key, or storing a meta-index atom updates metatable state).
#[inline(always)]
unsafe fn typed_key_store_misses(
    script: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    this_store: bool,
    is_add_site: bool,
) -> bool {
    unsafe {
        if (*(*script).code).key_rule != quench_runtime::bytecode::KeyRule::TypedValue {
            return false;
        }
        let receiver = if this_store { r.this() } else { r.get(i.b) };
        vm(script).typed_store_needs_general(receiver, i.imm(), r.get(i.a), is_add_site)
    }
}

/// Retires a formed own-field store row back to `FLAG_UNREAD` and returns its handler.
fn retire_plain_store<const OP: u16>(script: *mut LaneContext, ip: Ip) -> Handler {
    let plain = lane_row!(generated_row; OP, ACC_NONE, FLAG_UNREAD);
    requicken(script, ip, plain);
    plain.dispatch()
}

/// Checks whether storing `undefined`/`nil` is admitted on `script`'s key rule.
fn undefined_store_admitted(
    script: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    this_store: bool,
) -> bool {
    if unsafe { (*(*script).code).key_rule } != quench_runtime::bytecode::KeyRule::TypedValue {
        return true;
    }
    let receiver = if this_store { r.this() } else { r.get(i.b) };
    unsafe { vm(script) }.typed_undefined_store_admitted(receiver, i.imm())
}

view_handler! {
    /// Cold miss path for `store_formed_site`: non-undefined misses retire to `FLAG_UNREAD`;
    /// undefined (`nil`) stores check admission and run the staged own-field plan when possible.
    #[cold]
    #[inline(never)]
    pub(crate) fn store_formed_miss<OP: u16, FLAG: u8>(cx, r, ip, i, view) {
        let script: *mut LaneContext = view.memory.bytes.cast();
        if !r.get(i.a).is_undefined() {
            sibling!(script, retire_plain_store::<OP>(script, ip), r, ip, Carried::script_in(script, view))
        }
        let this_store = const { crate::dispatch_fast::this_store_op(OP) };
        if !undefined_store_admitted(script, r, i, this_store) {
            sibling!(cx, general_step_in_lane, r, ip, Carried::script_in(script, view))
        }
        let hint = i.field_hint();
        let records = unsafe { (*script).binding.object_base as u64 };
        let fields = LaneFields::<OP, FLAG>(i);
        let Some(operation) = row_step!(decode OP, FLAG, fields) else {
            sibling!(script, retire_plain_store::<OP>(script, ip), r, ip, Carried::script_in(script, view))
        };
        if hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER || records == 0 {
            sibling!(script, retire_plain_store::<OP>(script, ip), r, ip, Carried::script_in(script, view))
        }
        let mut stage = Concrete::storing_in(unsafe { vm(script) });
        let mut frame = row_frame::<OP, ACC_NONE, FLAG>(cx, r, ip, i, view);
        frame.trust_this = TRUSTS_THIS;
        if this_store { frame.this = r.this(); }
        frame.plan = Some(RecordPlan::own_store(hint.receiver, hint.slot, records));
        match row_step!(LaneFields::<OP, FLAG>::OPCODE, &mut stage, &mut frame, operation) {
            Step::Value(_) => next!(script, r, following(ip), Carried::script_in(script, view)),
            _ => sibling!(script, retire_plain_store::<OP>(script, ip), r, ip, Carried::script_in(script, view)),
        }
    }
}
