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
            sibling!(property_miss_of::<OP, ACC, FLAG>(reads_this::<FLAG>(i)), r, ip, Carried::script_in(script, view))
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*script).code };
        let read = if const { crate::dispatch_fast::private_field_site(FLAG) } {
            LaneFrame::<ACC>::private_value(script, ip.addr(), code, receiver, i.imm())
        } else {
            crate::dispatch_fast::general_field_read(script.cast(), ip.addr(), const { !crate::dispatch_fast::own_site_this(FLAG) }, receiver, i.imm(), i.c)
        };
        match read {
            Some(value) => {
                // The general read's word decodes as the staged row decodes its value (`own_site_decodes`).
                let value = if const { crate::dispatch_fast::own_site_decodes(FLAG) } { crate::dispatch_fast::own_site_decode(FLAG, value.to_bits()) } else { value };
                r.set(i.a, value);
                next!(script, r, following(ip), Carried::script_in(script, view))
            }
            // A general read its quick reads leave is the record's general step (`property_miss_of`'s
            // general arm); a private read's miss is the general private read.
            None if const { crate::dispatch_fast::general_site(FLAG) } => resume!(script, general_step(script, r, ip, Carried::script_in(script, view))),
            None => sibling!(property_miss_of::<OP, ACC, FLAG>(reads_this::<FLAG>(i)), r, ip, Carried::script_in(script, view)),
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
