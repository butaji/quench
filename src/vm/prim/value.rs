//! Value prims: the option a guard over an option already holds (the rest are generated: src/vm/prims_gen.rs).

use crate::value::{TAG_BIGINT, TAG_BLOCK, TAG_CONST, TAG_FUNC, TAG_INT, TAG_MIN, TAG_STR, TAG_TABLE, Value};
use crate::vm::{Name, Vm};

/// An option as it is: the guard over a value that is already an option.
#[inline(always)]
pub(crate) fn some<T>(o: Option<T>) -> Option<T> {
    o
}

/// `(kind v)`: the value's QuenchCode kind name, as its interned string value.
/// The tag match is the inverse of `vm_heap::kind`, without the enum-to-name indirection or a
/// bounds check: kind names live at contiguous slots of the VM's permanent name table.
#[inline(always)]
pub(crate) extern "rust-preserve-none" fn kind_of(vm: &mut Vm, v: Value) -> Value {
    let t = v.tag();
    let i = if t < TAG_MIN {
        1
    } else {
        match t {
            TAG_INT | TAG_BIGINT => 0,
            TAG_STR => 2,
            TAG_TABLE | TAG_BLOCK => 3,
            TAG_FUNC => 4,
            TAG_CONST => match v.payload() {
                0 => 5,
                1 | 2 => 6,
                _ => 7,
            },
            _ => 7,
        }
    };
    // SAFETY: `Name::KindInt..=Name::KindOther` are contiguous and `i` is in 0..8; `vm.names` is
    // rebuilt in the same order when a VM is duplicated.
    let n = Name::KindInt as usize + i;
    let p = unsafe { *vm.names_ptr().add(n) };
    Value::ptr(TAG_STR, p)
}
