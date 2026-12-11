//! The host-operation catalog's compile-time projections: name order, ABI hash, the
//! bit set of operations that run beside activations, and name-to-identity resolution.

use super::catalog::OPERATION_DESCRIPTORS;
use quench_runtime::HostFunctionId;
use quench_runtime::property_names::same_text;

const ABI_HASH_OFFSET: u64 = 0xcbf29ce484222325;
const ABI_HASH_PRIME: u64 = 0x100000001b3;
const ABI_FIELD_END: u8 = u8::MAX;

pub(super) const fn operation_abi(scope: &str, name: &str, length: u64, callback: &str) -> u64 {
    let mut hash = ABI_HASH_OFFSET;
    let fields = [scope, name, callback];
    let mut field = 0;
    while field < fields.len() {
        let bytes = fields[field].as_bytes();
        let mut byte = 0;
        while byte < bytes.len() {
            hash = (hash ^ bytes[byte] as u64).wrapping_mul(ABI_HASH_PRIME);
            byte += 1;
        }
        hash = (hash ^ ABI_FIELD_END as u64).wrapping_mul(ABI_HASH_PRIME);
        field += 1;
    }
    (hash ^ length).wrapping_mul(ABI_HASH_PRIME)
}

pub(super) const fn bootstrap_abi(words: &[u64]) -> u64 {
    let mut hash = ABI_HASH_OFFSET;
    let mut word = 0;
    while word < words.len() {
        hash = (hash ^ words[word]).wrapping_mul(ABI_HASH_PRIME);
        word += 1;
    }
    hash
}

pub(super) const fn operation_bits<const WORDS: usize>(policies: &[bool]) -> [u64; WORDS] {
    let mut words = [0; WORDS];
    let mut index = 0;
    while index < policies.len() {
        if policies[index] {
            words[index / u64::BITS as usize] |= 1 << (index % u64::BITS as usize);
        }
        index += 1;
    }
    words
}

/// Resolve host-owned literal names at Rust binding time, before any VM exists.
pub(crate) const fn static_operation(name: &str) -> HostFunctionId {
    let mut position = 0;
    while position < OPERATION_DESCRIPTORS.len() {
        if same_text(OPERATION_DESCRIPTORS[position].name, name) {
            assert!(position <= u32::MAX as usize);
            return HostFunctionId(position as u32);
        }
        position += 1;
    }
    panic!("unregistered Node operation")
}

/// Every operation's identity in name order, catalog order among equal names: the index that
/// resolves a name found as the code runs (`commonjs::named_operation`) by binary search.
pub(in crate::host::shared_vm) fn name_order() -> &'static [u32] {
    static ORDER: std::sync::OnceLock<Box<[u32]>> = std::sync::OnceLock::new();
    ORDER.get_or_init(|| {
        let mut order: Vec<u32> = (0..OPERATION_DESCRIPTORS.len() as u32).collect();
        order.sort_by_key(|&index| OPERATION_DESCRIPTORS[index as usize].name);
        order.into_boxed_slice()
    })
}

/// The rows an operation declares in the binding table (`[row KIND(...)]`, `host_row!`), one
/// constructor per `HostRow` kind, naming operations by their literal names.
pub(super) mod host_rows {
    use quench_runtime::staged::host_rows::HostRow;

    /// `HostRow::PlainText`: past the first `bound` arguments, strings alone are first written
    /// by operation `plain`.
    pub(in crate::host::shared_vm) const fn plain_text(bound: u8, plain: &str) -> HostRow {
        HostRow::PlainText {
            bound,
            plain: super::static_operation(plain).0,
        }
    }
}
