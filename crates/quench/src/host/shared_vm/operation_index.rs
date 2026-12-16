//! Compile-time projections of host operations into name order, ABI hash and name lookup.

use super::catalog::OPERATION_DESCRIPTORS;
use quench_runtime::HostFunctionId;
use quench_runtime::fnv::{FNV_OFFSET_BASIS, FNV_PRIME, fnv_bytes};

const ABI_FIELD_END: u8 = u8::MAX;

pub(super) const fn operation_abi(scope: &str, name: &str, length: u64, callback: &str) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    let fields = [scope, name, callback];
    let mut field = 0;
    while field < fields.len() {
        hash = fnv_bytes(hash, fields[field].as_bytes());
        hash = (hash ^ ABI_FIELD_END as u64).wrapping_mul(FNV_PRIME);
        field += 1;
    }
    (hash ^ length).wrapping_mul(FNV_PRIME)
}

pub(super) const fn bootstrap_abi(words: &[u64]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    let mut word = 0;
    while word < words.len() {
        hash = (hash ^ words[word]).wrapping_mul(FNV_PRIME);
        word += 1;
    }
    hash
}

/// Resolve host-owned literal names at Rust binding time, before any VM exists.
pub(crate) const fn static_operation(name: &str) -> HostFunctionId {
    // Lower bound, as in commonjs::named_operation. The stable merge keeps
    // the first catalog id when several entries share the spelling.
    let mut start = 0;
    let mut end = NAME_ORDER.len();
    while start < end {
        let mid = start + (end - start) / 2;
        if name_before(NAME_ORDER[mid], name) {
            start = mid + 1;
        } else {
            end = mid;
        }
    }
    assert!(start < NAME_ORDER.len(), "unregistered host operation");
    let id = NAME_ORDER[start];
    assert!(
        quench_runtime::property_names::same_text(OPERATION_DESCRIPTORS[id as usize].name, name),
        "unregistered host operation"
    );
    HostFunctionId(id)
}

/// The single name index for literal and dynamic lookups. Equal names retain catalog order.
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
            || (right < end && name_before(from[right], OPERATION_DESCRIPTORS[from[left] as usize].name));
        into[out] = if take_right { from[right] } else { from[left] };
        if take_right {
            right += 1;
        } else {
            left += 1;
        }
        out += 1;
    }
}

/// Whether operation `a`'s name sorts strictly before `name`, bytewise as `str`'s order.
const fn name_before(a: u32, name: &str) -> bool {
    let a = OPERATION_DESCRIPTORS[a as usize].name.as_bytes();
    let b = name.as_bytes();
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
