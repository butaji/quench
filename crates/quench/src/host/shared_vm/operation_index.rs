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
/// resolves a name found as the code runs (`commonjs::named_operation`) by binary search. Sorted
/// when the catalog compiles, so no run pays for it.
pub(in crate::host::shared_vm) static NAME_ORDER: [u32; OPERATION_DESCRIPTORS.len()] = name_order();

/// The runs one merge joins.
const MERGED_RUNS: usize = 2;

/// `NAME_ORDER`: a stable bottom-up merge of runs that double in length, between two buffers.
const fn name_order() -> [u32; OPERATION_DESCRIPTORS.len()] {
    let count = OPERATION_DESCRIPTORS.len();
    let mut from = [0u32; OPERATION_DESCRIPTORS.len()];
    let mut into = [0u32; OPERATION_DESCRIPTORS.len()];
    let mut index = 0;
    while index < count {
        from[index] = index as u32;
        index += 1;
    }
    let mut run = 1;
    while run < count {
        let mut start = 0;
        while start < count {
            let middle = min(start + run, count);
            merge(&from, &mut into, (start, middle, min(middle + run, count)));
            start += MERGED_RUNS * run;
        }
        (from, into) = (into, from);
        run *= MERGED_RUNS;
    }
    from
}

/// Merges `from[start..middle]` and `from[middle..end]` into `into[start..end]`, the left run's
/// identity first among equal names.
const fn merge(
    from: &[u32; OPERATION_DESCRIPTORS.len()],
    into: &mut [u32; OPERATION_DESCRIPTORS.len()],
    (start, middle, end): (usize, usize, usize),
) {
    let (mut left, mut right, mut out) = (start, middle, start);
    while out < end {
        let take_right = left == middle
            || (right < end && name_before(from[right] as usize, from[left] as usize));
        into[out] = if take_right { from[right] } else { from[left] };
        if take_right {
            right += 1;
        } else {
            left += 1;
        }
        out += 1;
    }
}

/// Whether operation `a`'s name sorts strictly before operation `b`'s, bytewise as `str`'s order.
const fn name_before(a: usize, b: usize) -> bool {
    let (a, b) = (
        OPERATION_DESCRIPTORS[a].name.as_bytes(),
        OPERATION_DESCRIPTORS[b].name.as_bytes(),
    );
    let mut byte = 0;
    while byte < a.len() && byte < b.len() {
        if a[byte] != b[byte] {
            return a[byte] < b[byte];
        }
        byte += 1;
    }
    a.len() < b.len()
}

const fn min(a: usize, b: usize) -> usize {
    if a < b { a } else { b }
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
