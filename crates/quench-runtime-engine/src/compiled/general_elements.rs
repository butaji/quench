//! Array element accesses in native code past a present dense element, answered
//! by the interpreter's own element steps without the exact step: a read the array and its
//! prototypes do not hold (`Vm::absent_array_element`) and a plain store
//! (`Vm::store_plain_element`). Anything else takes the step at the same PC.
use super::Vm;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::Value;

/// `Vm::absent_array_element` of `base` and `key`, else `Value::DELETED`.
///
/// # Safety
/// `vm` is the running VM, live and unborrowed for the call.
pub(crate) unsafe extern "C" fn general_element_get(
    vm: u64,
    _residual: u64,
    base: Value,
    key: Value,
) -> u64 {
    // SAFETY: as the caller promises; the read allocates nothing.
    let vm = unsafe { &*(vm as *const Vm) };
    vm.absent_array_element(base, key)
        .unwrap_or(Value::DELETED)
        .to_bits()
}
