//! Recognizers for forwarding bodies: super construction and forwarded `this.method.apply` calls.

use super::*;

/// Removes the window copy a forwarding call's parent makes: the `Move` right before the
/// call, returning its source and its window register.
pub(super) fn take_window_copy(
    records: &mut SmallVec<[WideInstruction; 16]>,
) -> Option<(Register, Register)> {
    records
        .iter()
        .position(|record| record.op().traits().has(Traits::PLAIN_CALL))
        .and_then(|call| {
            let moved = *records.get(call.checked_sub(1)?)?;
            (moved.op().copies_register() && moved.result_flags() == 0).then(|| {
                records.remove(call - 1);
                (moved.register_b(), moved.result_register())
            })
        })
}

/// The check that a forwarding body's `super` construction is the parent's base call, its
/// window as the window copy `copied` leaves it.
pub(super) fn parent_construction_check<'a>(
    atoms: &'a AtomTable,
    constants: &'a [Constant],
    copied: Option<(Register, Register)>,
) -> impl Fn(&WideInstruction, &WideInstruction, &WideInstruction, &WideInstruction) -> bool + 'a {
    move |active, base, receiver, call| {
        // `active`'s result register is read once its opcode is proved a capture load.
        if !active.op().traits().has(Traits::CAPTURE_LOAD) {
            return false;
        }
        let window = match copied {
            None => Some(active.result_register()),
            Some((source, window)) => (source == active.result_register()).then_some(window),
        };
        super_initializer::calls_super_base(
            atoms,
            constants,
            [active, base, receiver, call],
            window,
        )
    }
}

/// Whether `record` addresses local `slot` as one of its operands.
#[inline]
pub(super) fn addresses_local_slot(record: &WideInstruction, slot: u16) -> bool {
    record
        .addressed_local_slots()
        .any(|addressed| addressed == slot)
}

#[inline]
pub(super) fn has_plain_result(record: &WideInstruction) -> bool {
    record.result_flags() == 0
}

/// The records a parameter-forwarding constructor's head holds before its parameter loads.
pub(super) const PARAMETER_FORWARDING_HEAD_RECORDS: usize = 5;

/// The `super(...)` of a rest-forwarding constructor: a construct of the call's result spreading
/// the rest list, with no flags.
pub(super) fn rest_super_construct(
    construct: &WideInstruction,
    list: &WideInstruction,
    call: &WideInstruction,
) -> bool {
    construct.op().traits().has(Traits::CONSTRUCTION)
        && construct.is_super_construct()
        && construct.result_flags() == 0
        && construct.register_b() == call.result_register()
        && matches!(
            construct.construct_arguments(),
            crate::bytecode::ConstructArguments::Array(spread) if spread == list.result_register()
        )
}

/// Whether `binds` binds `this` to the result of `construct`.
#[inline]
pub(super) fn binds_this(binds: &WideInstruction, construct: &WideInstruction) -> bool {
    binds.op().traits().has(Traits::BINDS_THIS) && binds.register_a() == construct.result_register()
}

/// Whether `load` loads `undefined` from the constant pool, with no result flags.
#[inline]
pub(super) fn undefined_const_load(load: &WideInstruction, constants: &[Constant]) -> bool {
    load.op().traits().has(Traits::CONSTANT_LOAD)
        && load.result_flags() == 0
        && matches!(
            constants.get(load.constant_index()),
            Some(Constant::Undefined)
        )
}

/// The register window of a parameter form's `super(...)` construct, when it is a construct.
pub(super) fn parameter_forwarding_window(
    construct: &WideInstruction,
) -> Option<crate::bytecode::RegisterWindow> {
    if !construct.op().traits().has(Traits::CONSTRUCTION) {
        return None;
    }
    let crate::bytecode::ConstructArguments::Registers(window) = construct.construct_arguments()
    else {
        return None;
    };
    Some(window)
}

/// Whether `loads` are exactly `count` plain local loads of the parameter slots, in order, into
/// the registers of `window`.
pub(super) fn parameter_loads_forward(
    loads: &[WideInstruction],
    window: crate::bytecode::RegisterWindow,
    count: usize,
) -> bool {
    usize::from(window.count) == count
        && loads.iter().enumerate().all(|(index, load)| {
            load.op().traits().has(Traits::PLAIN_LOCAL_LOAD)
                && load.result_flags() == 0
                && load.local_slot() == index
                && load.result_register().index() == window.base.index() + index
        })
}

/// The two named reads and call of `this.method.apply(this, arguments)`.
pub(super) fn forwards_this_method(
    method: &WideInstruction,
    apply: &WideInstruction,
    this: &WideInstruction,
    arguments: &WideInstruction,
    call: &WideInstruction,
    arguments_slot: u16,
) -> Option<ForwardedThisMethod> {
    let (method_base, method_name) = named_read(method)?;
    let (apply_base, apply_name) = named_read(apply)?;
    (method_base == FieldBase::THIS
        && apply_base.register_index() == Some(method.result_register())
        && call.op() == Op::CallForwardingArguments
        && loads_this_and_arguments(this, arguments, call, arguments_slot)
        && call.register_b() == apply.result_register()
        && call.register_c() == method.result_register()
        && ImmediateLayout::argument_count(call.imm()) == FORWARDED_APPLY_ARGUMENTS
        && has_plain_result(call))
    .then(|| ForwardedThisMethod {
        method: method_name,
        apply: apply_name,
        call_pc: FORWARDED_THIS_METHOD_CALL,
        call_result: call.a(),
    })
}

/// A nested field site has no single name to forward.
fn named_read(read: &WideInstruction) -> Option<(FieldBase, (Atom, u16))> {
    if read.op() != Op::GetField || !has_plain_result(read) {
        return None;
    }
    match read.field_lookup()? {
        FieldLookup::Atom {
            atom,
            base,
            cache_site,
        } => Some((base, (atom, cache_site))),
        FieldLookup::Site(_) => None,
    }
}

/// Whether the records `this` and `arguments` load `this` and the `arguments` binding in
/// `arguments_slot` into the window of the call `call` makes.
pub(super) fn loads_this_and_arguments(
    this: &WideInstruction,
    arguments: &WideInstruction,
    call: &WideInstruction,
    arguments_slot: u16,
) -> bool {
    let window = ImmediateLayout::call_window_base(call.imm());
    this.op() == Op::LoadThis
        && has_plain_result(this)
        && this.result_register() == window
        && arguments.op() == Op::LoadLocalPlain
        && has_plain_result(arguments)
        && arguments.result_register() == window.offset(1)
        && arguments.local_slot() == usize::from(arguments_slot)
}

/// Whether the records `undefined` and `completion` load `undefined` and return it.
#[inline]
pub(super) fn returns_undefined(
    undefined: &WideInstruction,
    completion: &WideInstruction,
    constants: &[Constant],
) -> bool {
    undefined_const_load(undefined, constants)
        && completion.op().traits().has(Traits::RETURN_VALUE)
        && !completion.returns_no_values()
        && completion.register_a() == undefined.result_register()
}
