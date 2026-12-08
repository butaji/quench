//! dispatch_fast: keyed misses. The protocol misses of `GetIndex`, `SetIndex` and a string primitive's
//! `GetField` (`protocol_misses::element`), and the element row's misses past its in-place arms: a
//! present element or an index getter is answered in the lane, anything else by the record's general
//! step (`general_step`), which runs its staged row.
use super::*;

script_handler! {
    /// A present element read by a keyed read whose record misses its row (`keyed_element_in_lane`);
    /// any other read takes the general step.
    pub(super) fn get_index_miss<>(cx, r, ip, i, view) {
        let (Some(base), Some(key)) =
            (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c))
        else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        // A register-operand read (the element row's form) that found a typed element switches to
        // the typed row of its kind (`row_typed_element`), so the next read makes no protocol miss.
        let registers = i.a <= quench_runtime::bytecode::REGISTER_MASK
            && i.b <= quench_runtime::bytecode::REGISTER_MASK
            && i.c <= quench_runtime::bytecode::REGISTER_MASK;
        let Some(value) = keyed_element_in_lane(cx, ip, base, key, registers) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), view)
    }
}

/// The element `base[key]` that a keyed read answers in the lane, in the order its reads are tried:
/// a hole, a BigInt or typed element (`row_typed_element` when `registers`, else `plain_typed_element`),
/// a string's element, an absent array element, a plain keyed read, the array's length.
#[inline(never)]
fn keyed_element_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    base: Value,
    key: Value,
    registers: bool,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let key = vm.canonical_index_key(key);
    vm.dense_array_element(base, key)
        // An array's hole (`new Array(n)` read where nothing was written): the typed and string
        // probes below only decline an array, so it is asked before them.
        .or_else(|| vm.array_hole_element(base, key))
        // A BigInt kind's element has no typed row, so its record misses here each read: asked first.
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::bigint_typed_element))
        .or_else(|| {
            if registers {
                row_typed_element(ip, vm, base, key)
            } else {
                vm.plain_typed_element(base, key)
            }
        })
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::string_element))
        .or_else(|| vm.absent_array_element(base, key))
        .or_else(|| vm.plain_keyed_get(base, key))
        .or_else(|| vm.keyed_array_length(base, key))
}

script_handler! {
    /// Replacing a present dense element; any other write takes `set_index_slot_in_lane`.
    pub(super) fn set_index_miss<>(cx, r, ip, i, view) {
        let (object, key) = (r.get(i.b), r.get(i.c));
        if !(unsafe { vm(cx) }).try_replace_record_element(object, key, r.get(i.a)) {
            resume!(cx, set_index_slot_in_lane(cx, r, ip, i, Carried::script_in(cx, view)))
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// `set_index_miss` past a record array, a store the frameless or framed activations make
    /// (`set_index_slot_in_lane`).
    #[inline(never)]
    pub(super) fn set_index_slot_miss<>(cx, r, ip, i, view) {
        resume!(cx, set_index_slot_in_lane(cx, r, ip, i, Carried::script_in(cx, view)))
    }
}

/// A store `set_index_miss` leaves: the general store as an activation of the lane's frames
/// (`row_set_index_activation`) when the lane has frames, else the general step.
#[inline(never)]
fn set_index_slot_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    if !unsafe { vm(cx) }.lane_stack.has_frames() {
        return general_step(cx, r, ip, view);
    }
    row_set_index_activation(cx, r, ip, i)
}

/// `row_set_index_activation` past the lane's stores within the frames: the general store made in
/// place (`unwound_in_place`), strict as its record or function is.
fn row_set_index_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Resumed {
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
    if !quench_runtime::staged::writes_element(instruction.op()) {
        return Resumed::Exit(exit(ip));
    }
    let strict = body.strict || instruction.boolean_flag().unwrap_or(false);
    let (object, key, value) = (r.get(i.b), r.get(i.c), r.get(i.a));
    if let Err(next) = unwound_in_place(cx, ip, |vm, code| {
        vm.set_index_mode(code, object, key, value, strict)
    }) {
        return Resumed::Exit(next);
    }
    // Guest code the store ran made the activations frames, whose registers these are.
    let r = unsafe { (*cx).registers };
    Resumed::At(r, following(ip), Carried::script(cx))
}

script_handler! {
    /// `GetField` of a string primitive, which `String.prototype` answers through the
    /// site's cache (`Vm::string_prototype_field_hit`), a method read as `s.substring`, or
    /// its chain's data walk for an absent name, at a site `Vm::string_field_site_cacheable`
    /// admits. Any other read takes the general step.
    pub(super) fn get_field_string_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        // The site checks (`Vm::string_field_site_cacheable`) ran when the handler was
        // installed, so a hit reads the site's `String.prototype` entry directly; any other
        // read is `Vm::cached_string_field_hit`'s, whose miss records the site's entry.
        let Some(value) = (unsafe { single_field_base_in_lane(cx, r, i.b) })
            .filter(|object| vm.heap_reads().is_string(*object))
            .and_then(|object| {
                vm.string_prototype_field_hit(i.c)
                    .or_else(|| vm.cached_string_field_hit(unsafe { &*(*cx).code }, object, i.imm(), i.c))
            })
        else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// The element row's read past its in-place arms (a hole, a string or symbol key, a typed or
    /// string element): the VM's read at the site (`row_index_read`), else the index getter's
    /// path (`index_getter_resumed`).
    #[inline(never)]
    pub(super) fn row_index_read_miss<>(cx, r, ip, i, view) {
        let Some(value) = row_index_read(cx.cast(), ip, r.get(i.b), r.get(i.c)) else {
            resume!(cx, index_getter_resumed(cx, r, ip, i, Carried::script_in(cx, view)))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// The element row's refused read (`row_index_read` found nothing): a proxy's `get` trap
/// (`AccessorCall::keyed_get_trap`), an index getter's activation (`index_getter_activation_in_lane`,
/// or beside frameless activations `get_index_beside_activations_in_lane`), else the general step.
#[inline(never)]
fn index_getter_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    let (base, key) = (r.get(i.b), r.get(i.c));
    match AccessorCall::of(cx).keyed_get_trap(r, ip, base, key) {
        Some(Ok((registers, next))) => {
            return Resumed::At(registers, next, Carried::script_in(cx, view));
        }
        Some(Err(next)) => return Resumed::Exit(next),
        None => {}
    }
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() && vm.proved_symbol_getter(base, key).is_none() {
        return get_index_beside_activations_in_lane(cx, ip, i, base, key);
    }
    match index_getter_activation_in_lane(cx, r, ip, base, key) {
        Ok((registers, next)) => Resumed::At(registers, next, Carried::script_in(cx, view)),
        Err(_) => general_step(cx, r, ip, view),
    }
}

/// A `GetIndex` of `base[key]` past the lane's reads within a frameless activation: the general
/// read made in place (`unwound_in_place`), as `row_get_field_beside_activations` makes a field's.
#[cold]
#[inline(never)]
fn get_index_beside_activations_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    base: Value,
    key: Value,
) -> Resumed {
    let value = match unwound_in_place(cx, ip, |vm, code| vm.get_index(code, base, key)) {
        Ok(value) => value,
        Err(next) => return Resumed::Exit(next),
    };
    // Guest code the read ran made the activations frames, whose registers these are.
    let r = unsafe { (*cx).registers };
    r.set(i.a, value);
    Resumed::At(r, following(ip), Carried::script(cx))
}

/// A lane `GetIndex` of a symbol key whose proof records an inherited getter
/// (`Vm::proved_symbol_getter`): the getter runs as a frameless activation of the read's record.
/// `Err` carries the record to continue at: the general path for any other read.
#[inline(never)]
fn index_getter_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    base: Value,
    key: Value,
) -> Result<(Registers, Ip), Ip> {
    // The getter's activation asks the admission word (`lane_activate_getter`).
    let vm = unsafe { vm(cx) };
    let Some(getter) = vm.proved_symbol_getter(base, key) else {
        return Err(exit(ip));
    };
    activate_getter_in_lane(cx, r, ip, getter, base, None)
}
