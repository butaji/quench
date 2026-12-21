//! The content name mix gives a program point (a memoized function and its static values): the
//! same point, the same name, whatever order the points are reached in. A point is hashed by its
//! structure as integers, never written out as text: a string by its bytes, a two-level node or
//! function record by its `id` (mix-bta.qc's stamp), a Block node or a list by its items, any
//! other value by its word.

use super::primitives::Result1;
use crate::block::Ref;
use crate::hash::{hash_bytes64, mix};
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::Vm;

/// The field naming a two-level node or function record.
const ID: &[u8] = b"id";
/// The digits of a content name: base 36, so a name stays short.
const NAME_RADIX: u32 = 36;

fn hash(vm: &mut Vm, v: Value) -> u64 {
    if let Some(s) = vm.str_bytes(v) {
        return hash_bytes64(s);
    }
    match v.tag() {
        TAG_BLOCK if let Some(id) = v.record_id() => record_items(vm, id),
        TAG_BLOCK => vm.blocks.content_hash(Ref::node(v.payload() as u32)),
        TAG_TABLE => {
            let id = vm.string(ID);
            match vm.get(v, id) {
                id if id.is_nil() => items(vm, v),
                id => hash(vm, id),
            }
        }
        _ => mix(v.tag(), v.0),
    }
}

/// Scratch records can carry sparse integer and named fields alongside their positional prefix.
/// Include those entries in point names too, so distinct static records do not collide merely
/// because their dense prefixes match.
fn record_items(vm: &mut Vm, id: usize) -> u64 {
    let (items, fields) = {
        let records = vm.host.records.as_ref().expect("scratch record is live");
        (records.items(id).to_vec(), records.fields(id))
    };
    let mut h = mix(TAG_TABLE, items.len() as u64);
    for item in items {
        h = mix(h, hash(vm, item));
    }
    if fields.is(TAG_TABLE) {
        let mut at = Value::NIL;
        while let Some((key, value)) = vm.next(fields, at).expect("valid scratch field table") {
            h = mix(h, hash(vm, key));
            h = mix(h, hash(vm, value));
            at = key;
        }
    }
    h
}

/// A list by its length and items.
fn items(vm: &mut Vm, t: Value) -> u64 {
    let items = vm.items(t);
    items
        .iter()
        .fold(mix(TAG_TABLE, items.len() as u64), |h, &x| {
            let x = hash(vm, x);
            mix(h, x)
        })
}

/// `(hash36 v)`: the content name of `v`, its hash in base 36.
pub(crate) fn hash36(vm: &mut Vm, a: &[Value]) -> Result1 {
    // SAFETY: in-crate native callers pass this VM's active argument values.
    unsafe { hash36_unchecked(vm, a) }
}

/// Hashes a raw QuenchCode Value by content.
///
/// # Safety
/// Every heap pointer in `a` must be live and owned by `vm`.
pub unsafe fn hash36_unchecked(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = hash(vm, super::primitives::arg(a, 0));
    let mut h = (h ^ (h >> 44)) & ((1u64 << 44) - 1);
    let mut digits = Vec::new();
    loop {
        digits.push(
            char::from_digit((h % u64::from(NAME_RADIX)) as u32, NAME_RADIX).expect("a digit below the radix") as u8,
        );
        h /= u64::from(NAME_RADIX);
        if h == 0 {
            break;
        }
    }
    digits.reverse();
    Ok(vm.string(&digits))
}
