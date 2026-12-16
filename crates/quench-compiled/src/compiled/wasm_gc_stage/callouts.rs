//! The GC callouts compiled code calls: the heap primitives and the rules' rejections (`wasm_gc_stage`).

use super::super::wasm_callouts::vm_of;
use super::*;

/// The heap callouts: each runs one `HeapStage` method on the VM of its context and returns its
/// word. The `unit` rows run a method with no result, and return zero. The rules have checked each
/// argument before the callout runs.
macro_rules! heap_callouts {
    (unit $($name:ident($($arg:ident: $ty:ty),*) => $method:ident;)*) => {$(
        pub(in super::super) unsafe extern "C" fn $name(context: *mut CallContext, $($arg: $ty),*) -> u64 {
            HeapStage { vm: unsafe { vm_of(context) } }.$method($($arg),*);
            0
        }
    )*};
    ($($name:ident($($arg:ident: $ty:ty),*) => $method:ident;)*) => {$(
        pub(in super::super) unsafe extern "C" fn $name(context: *mut CallContext, $($arg: $ty),*) -> u64 {
            HeapStage { vm: unsafe { vm_of(context) } }.$method($($arg),*)
        }
    )*};
}

heap_callouts! {
    gc_is_object(reference: u64) => is_object;
    gc_field_slot(reference: u64, index: u64) => field_slot;
    gc_field_slot_for_write(reference: u64, index: u64) => field_slot_for_write;
    gc_field_count(reference: u64) => field_count;
    gc_array_mutable(reference: u64) => array_mutable;
    gc_storage_admits(source: u64, destination: u64) => storage_admits;
    gc_fields_exceed(reference: u64, index: u64, extent: u64) => fields_exceed;
}

heap_callouts! {
    unit gc_fill_fields(reference: u64, index: u64, extent: u64, bits: u64) => fill_field_bits;
    unit gc_copy_fields(destination: u64, output: u64, source: u64, input: u64, extent: u64) => copy_fields;
}

/// The machine cell of `field`'s storage (`GcField::size`): the lane a compiled access loads and
/// stores in place.
pub(in super::super) fn field_lane(field: GcField) -> Lane {
    match field.size() {
        1 => Lane::I8,
        I16_SIZE => Lane::I16,
        I32_SIZE => Lane::I32,
        _ => Lane::I64,
    }
}

/// Whether `reference` passes a cast to the target `target` (a `ReferenceTarget` tag), by the
/// declarations of the running program.
pub(in super::super) unsafe extern "C" fn gc_admits(
    context: *mut CallContext,
    reference: u64,
    target: u64,
) -> u64 {
    let vm = unsafe { vm_of(context) };
    let program = unsafe { (*context).head.program };
    let Some(signatures) = vm.programs.wasm_signatures_shared(program) else {
        return 0;
    };
    let target = ReferenceTarget::validated(target as u32);
    HeapStage { vm }.admits(reference, target, &signatures.declarations)
}

/// Rejects with the validation message `reason` (static bytes): the error the rules raise for a
/// module validation proved impossible, which the status propagates.
pub(in super::super) unsafe extern "C" fn gc_reject(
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
