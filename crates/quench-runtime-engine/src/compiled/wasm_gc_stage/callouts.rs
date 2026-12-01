//! The GC callouts compiled code calls: the heap primitives and the rules' rejections (`wasm_gc_stage`).

use super::*;

/// The VM of a callout's context. The compiled code that calls the callout suspends its VM in it.
///
/// # Safety
/// `context` is the live context of the call that runs the callout.
pub(in crate::compiled) unsafe fn machine<'a>(context: *const CallContext) -> &'a mut Vm {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    unsafe { &mut *(*context).head.vm.cast::<Vm>() }
}

/// The heap primitives of `WasmGc`, one callout each; every one returns a word, zero where the
/// primitive has none. The rules have checked each argument before the callout runs.
pub(in crate::compiled) unsafe extern "C" fn gc_is_object(
    context: *mut CallContext,
    reference: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .is_object(reference)
}

pub(in crate::compiled) unsafe extern "C" fn gc_field_slot(
    context: *mut CallContext,
    reference: u64,
    index: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .field_slot(reference, index)
}

pub(in crate::compiled) unsafe extern "C" fn gc_field_slot_for_write(
    context: *mut CallContext,
    reference: u64,
    index: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .field_slot_for_write(reference, index)
}

pub(in crate::compiled) unsafe extern "C" fn gc_field_count(
    context: *mut CallContext,
    reference: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .field_count(reference)
}

/// The machine cell of `field`'s storage (`GcField::size`): the lane a compiled access loads and
/// stores in place.
pub(in crate::compiled) fn field_lane(field: GcField) -> Lane {
    match field.size() {
        1 => Lane::I8,
        I16_SIZE => Lane::I16,
        I32_SIZE => Lane::I32,
        _ => Lane::I64,
    }
}

pub(in crate::compiled) unsafe extern "C" fn gc_array_mutable(
    context: *mut CallContext,
    reference: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .array_mutable(reference)
}

pub(in crate::compiled) unsafe extern "C" fn gc_storage_admits(
    context: *mut CallContext,
    source: u64,
    destination: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .storage_admits(source, destination)
}

pub(in crate::compiled) unsafe extern "C" fn gc_fields_exceed(
    context: *mut CallContext,
    reference: u64,
    index: u64,
    extent: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .fields_exceed(reference, index, extent)
}

/// Stores the Wasm bits `bits` in `extent` elements of the array; the element storage the array
/// holds gives the value's form.
pub(in crate::compiled) unsafe extern "C" fn gc_fill_fields(
    context: *mut CallContext,
    reference: u64,
    index: u64,
    extent: u64,
    bits: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .fill_field_bits(reference, index, extent, bits);
    0
}

pub(in crate::compiled) unsafe extern "C" fn gc_copy_fields(
    context: *mut CallContext,
    destination: u64,
    output: u64,
    source: u64,
    input: u64,
    extent: u64,
) -> u64 {
    HeapStage {
        vm: unsafe { machine(context) },
    }
    .copy_fields(destination, output, source, input, extent);
    0
}

/// Whether `reference` passes a cast to the target `target` (a `ReferenceTarget` tag), by the
/// declarations of the running program.
pub(in crate::compiled) unsafe extern "C" fn gc_admits(
    context: *mut CallContext,
    reference: u64,
    target: u64,
) -> u64 {
    let vm = unsafe { machine(context) };
    let program = unsafe { (*context).head.program };
    let Some(signatures) = vm.programs.wasm_signatures_shared(program) else {
        return 0;
    };
    let target = ReferenceTarget::validated(target as u32);
    HeapStage { vm }.admits(reference, target, &signatures.declarations)
}

/// Rejects with the validation message `reason` (static bytes): the error the rules raise for a
/// module validation proved impossible, which the status propagates.
pub(in crate::compiled) unsafe extern "C" fn gc_reject(
    context: *mut CallContext,
    reason: u64,
    length: u64,
) -> i64 {
    // SAFETY: the emitted code passes the address and length of a static message.
    let bytes =
        unsafe { std::slice::from_raw_parts(reason as usize as *const u8, length as usize) };
    let message = std::str::from_utf8(bytes).unwrap_or("invalid Wasm GC operation");
    // SAFETY: compiled code passes the context of its call.
    finish_callout(
        unsafe { &mut *context },
        Ok(Err(JsError::validation(message.into()))),
    )
}
