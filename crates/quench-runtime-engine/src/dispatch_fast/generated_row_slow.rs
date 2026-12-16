use super::*;

/// The read of a field row out of line: its value written and carried on, or `None` where the row's
/// property miss takes the record (a general site's miss is its general step, taken here).
/// The base a field row reads: `this` for a `this` site, else the register the record names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn field_read_base<const FLAG: u8>(r: Registers, i: &LaneInstruction) -> Value {
    if const { crate::dispatch_fast::own_site_this(FLAG) } {
        r.this()
    } else {
        r.get(Register::from_raw(i.b))
    }
}

/// The value a field row reads from `receiver`: a private site's hinted read, else the general read,
/// which `None` leaves to the record's miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn field_read_value<const FLAG: u8>(
    script: *mut LaneContext,
    ip: Ip,
    receiver: Value,
    i: &LaneInstruction,
) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*script).code };
    if const { crate::dispatch_fast::private_field_site(FLAG) } {
        crate::dispatch_fast::hinting_private_field(
            script,
            ip,
            code,
            receiver,
            Atom::from_raw(i.imm()),
        )
    } else {
        crate::dispatch_fast::general_field_read(
            script,
            ip.addr(),
            const { !crate::dispatch_fast::own_site_this(FLAG) },
            receiver,
            i.imm(),
            i.c,
        )
    }
}

fn field_read_slow_step<const OP: u16, const ACC: u8, const FLAG: u8>(
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<Resumed> {
    let script: *mut LaneContext = view.memory.bytes.cast();
    let receiver = field_read_base::<FLAG>(r, i);
    // A deleted `this` is no object for a private read; the general read takes it as before.
    if const { !crate::dispatch_fast::general_site(FLAG) } && receiver.is_deleted() {
        return None;
    }
    let read = field_read_value::<FLAG>(script, ip, receiver, i);
    match read {
        Some(value) => {
            r.set(Register::from_raw(i.a), value);
            Some(Resumed::At(
                r,
                following(ip),
                Carried::script_in(script, view),
            ))
        }
        // A general read its quick reads leave is the record's general step (`property_miss_of`'s
        // general arm); a private read's miss is the general private read.
        None if const { crate::dispatch_fast::general_site(FLAG) } => Some(general_step(
            script,
            r,
            ip,
            Carried::script_in(script, view),
        )),
        None => None,
    }
}

miss_projection! { @view
    /// The private and general reads of a field row, out of line: a private read's brand check throws,
    /// and a general read may run a getter, so neither runs in the row (`generated_row`). Its record's
    /// address is the one the row named; its miss is the row's property miss (`property_miss_dispatch`).
    #[cold]
    #[inline(never)]
    pub(crate) fn field_read_slow_row<OP: u16, ACC: u8, FLAG: u8>(cx, r, ip, i, view)
        chain [
            let Some(resumed) = field_read_slow_step::<OP, ACC, FLAG>(r, ip, i, view),
                else sibling!(property_miss_dispatch::<OP, ACC, FLAG>(i));
            resume resumed
        ]
}
/// Whether a store instance's (`store_formed_site`) `KeyRule::TypedValue` store stores `undefined`, the
/// one value whose store the VM decides (`typed_key_store_misses`: it may delete the key or retain the
/// nil). Every other store needs no question: the rest of `typed_key_store_misses` is a fact of the
/// instance: the plain row that formed it proved its atom no meta-hook atom (fixed per site) and no
/// `__newindex` installed, and an install clears every field record's hint (`Vm::clear_meta_assumptions`),
/// which the instance's layout guard reads, so the instance retires (`store_miss!`) before it could store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_nil_store<const TYPED: bool>(r: Registers, i: &LaneInstruction) -> bool {
    TYPED && r.get(Register::from_raw(i.a)).is_undefined()
}

/// Whether a `KeyRule::TypedValue` field store must fall back to the general step
/// (storing `undefined` deletes a key, or storing a meta-index atom updates metatable state).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_key_store_misses<const TYPED: bool>(
    script: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    this_store: bool,
    is_add_site: bool,
) -> bool {
    unsafe {
        if !TYPED {
            return false;
        }
        let receiver = if this_store { r.this() } else { r.get(Register::from_raw(i.b)) };
        vm(script).typed_store_needs_general(receiver, Atom::from_raw(i.imm()), r.get(Register::from_raw(i.a)), is_add_site)
    }
}
