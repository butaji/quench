//! A field store's in-place case in native code: an own data slot of its site's
//! cached exact shape in plain arena storage, for a value of the class the site's last
//! helper store proved its slot representation already holds (`record_store_class`). Slot
//! representations only widen (`ValueArena::note_slot_value`), and rewriting or invalidating
//! the entry clears the class, so the proof holds until then. Any other store takes the
//! helper (`field_set_in_lane`), which records the proof.
use super::Vm;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::Value;
use quench_runtime::typed_ir::SlotType;

/// The proof's place above the slot in its entry's slot word, whose low half the slot fills.
const STORE_CLASS_SHIFT: u32 = u16::BITS;

/// The store class of `value` that a proof names, or `None`: `SlotType::of(value)` filtered to
/// the four classes a proof records (an int32, a direct object, null, undefined). Those are the
/// value classes `ValueArena::note_slot_value` joins alike for every value of it, so one store
/// that widened nothing proves every later one. Objects join their own shape as the slot's
/// target, so theirs needs a settled target too.
fn store_class(value: Value) -> Option<SlotType> {
    match SlotType::of(value) {
        class @ (SlotType::Int32
        | SlotType::DirectObject
        | SlotType::Null
        | SlotType::Undefined) => Some(class),
        _ => None,
    }
}

/// Records on `site`'s entry the class of `value`, which a native-preserving helper store just
/// wrote through it without widening its slot's representation, where the class proves
/// every later store of it (`store_class`).
pub(crate) fn record_store_class(vm: &mut Vm, site: u16, value: Value) {
    let Some(class) = store_class(value) else {
        return;
    };
    // A native store writes the value's tagged word, which a slot of raw doubles does not hold.
    let entry = vm.field_cache_entry(site);
    if vm
        .heap_reads()
        .slot_holds_raw_doubles(entry.receiver, usize::from(entry.slot))
    {
        return;
    }
    let index = vm.field_cache_index(site);
    if !vm.field_cache_records(index) {
        return;
    }
    let word = &mut vm.field_caches.stored_mut(index).slot;
    let recorded = (*word & !(quench_runtime::vm::object::FIELD_BYTE << STORE_CLASS_SHIFT))
        | ((class as u32) << STORE_CLASS_SHIFT);
    if *word != recorded {
        *word = recorded;
        vm.note_field_cache_write(index);
    }
}
