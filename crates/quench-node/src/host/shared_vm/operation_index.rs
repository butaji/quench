//! Compile-time projections of host operations into name order, ABI hash and name lookup.

use super::catalog::OPERATION_DESCRIPTORS;
use quench_runtime::fnv::{fnv_bytes, FNV_OFFSET_BASIS, FNV_PRIME};
use quench_runtime::HostFunctionId;

const ABI_FIELD_END: u8 = u8::MAX;

const fn abi_word(hash: u64, word: u64) -> u64 {
    (hash ^ word).wrapping_mul(FNV_PRIME)
}

const fn abi_field(hash: u64, field: &str) -> u64 {
    abi_word(fnv_bytes(hash, field.as_bytes()), ABI_FIELD_END as u64)
}

/// Preserve the snapshot format's scope tags. The descriptor projection maps
/// a global to Some(name) and a method to None.
const fn operation_abi(desc: &quench_runtime::HostFunctionDescriptor, callback: &str) -> u64 {
    let scope = match desc.global {
        Some(_) => const { abi_field(FNV_OFFSET_BASIS, "global") },
        None => const { abi_field(FNV_OFFSET_BASIS, "method") },
    };
    let name = abi_field(scope, desc.name);
    abi_word(abi_field(name, callback), desc.length as u64)
}

pub(super) const fn bootstrap_abi(schema: u64, paths: &[&str; OPERATION_DESCRIPTORS.len()]) -> u64 {
    let mut hash = abi_word(FNV_OFFSET_BASIS, schema);
    hash = abi_word(hash, cfg!(quench_icu) as u64);
    hash = abi_word(hash, cfg!(quench_openssl_provider) as u64);
    let mut index = 0;
    while index < paths.len() {
        let word = operation_abi(&OPERATION_DESCRIPTORS[index], paths[index]);
        hash = abi_word(hash, word);
        index += 1;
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
        if name_before(NAME_ORDER[mid], name, 0) {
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

/// Temporary sort keys. Big-endian words preserve byte order, with ties
/// resolved from the original names. Only the sorted IDs survive evaluation.
struct NamePrefixes([u128; OPERATION_DESCRIPTORS.len()]);

impl NamePrefixes {
    const WIDTH: usize = size_of::<u128>();

    const fn key(name: &str) -> u128 {
        let bytes = name.as_bytes();
        if let Some(word) = bytes.first_chunk() {
            return u128::from_be_bytes(*word);
        }
        let mut key = [0; Self::WIDTH];
        key.split_at_mut(bytes.len()).0.copy_from_slice(bytes);
        u128::from_be_bytes(key)
    }

    const fn before(&self, a: u32, b: u32) -> bool {
        let left = self.0[a as usize];
        let right = self.0[b as usize];
        left < right
            || (left == right
                && name_before(a, OPERATION_DESCRIPTORS[b as usize].name, Self::WIDTH))
    }
}

/// The runs one merge joins.
const MERGED_RUNS: usize = 2;

/// `NAME_ORDER`: a stable bottom-up merge of runs that double in length, between two buffers.
const fn name_order() -> [u32; OPERATION_DESCRIPTORS.len()] {
    let count = OPERATION_DESCRIPTORS.len();
    let mut keys = NamePrefixes([0; OPERATION_DESCRIPTORS.len()]);
    let mut from = [0u32; OPERATION_DESCRIPTORS.len()];
    let mut into = [0u32; OPERATION_DESCRIPTORS.len()];
    let mut index = 0;
    while index < count {
        keys.0[index] = NamePrefixes::key(OPERATION_DESCRIPTORS[index].name);
        from[index] = index as u32;
        index += 1;
    }
    let mut run = 1;
    while run < count {
        let mut start = 0;
        while start < count {
            let middle = min(start + run, count);
            merge(
                &keys,
                &from,
                &mut into,
                (start, middle, min(middle + run, count)),
            );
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
    keys: &NamePrefixes,
    from: &[u32; OPERATION_DESCRIPTORS.len()],
    into: &mut [u32; OPERATION_DESCRIPTORS.len()],
    (start, middle, end): (usize, usize, usize),
) {
    let (mut left, mut right, mut out) = (start, middle, start);
    while out < end {
        let take_right = left == middle || (right < end && keys.before(from[right], from[left]));
        into[out] = if take_right { from[right] } else { from[left] };
        if take_right {
            right += 1;
        } else {
            left += 1;
        }
        out += 1;
    }
}

/// Compare from the first byte not already covered by a matching prefix.
const fn name_before(a: u32, name: &str, mut byte: usize) -> bool {
    let a = OPERATION_DESCRIPTORS[a as usize].name.as_bytes();
    let b = name.as_bytes();
    while byte < a.len() && byte < b.len() {
        if a[byte] != b[byte] {
            return a[byte] < b[byte];
        }
        byte += 1;
    }
    a.len() < b.len()
}

const fn min(a: usize, b: usize) -> usize {
    if a < b {
        a
    } else {
        b
    }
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

#[test]
fn projected_order_matches_stable_name_sort() {
    let mut ids: Vec<_> = (0..OPERATION_DESCRIPTORS.len() as u32).collect();
    ids.sort_by_key(|&id| OPERATION_DESCRIPTORS[id as usize].name);
    assert_eq!(NAME_ORDER.as_slice(), ids);
}
