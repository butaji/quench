//! `node:v8` heap statistics, sizes and limits: Quench's heap reported as one V8 space.

use super::put_number;
use crate::modules::js::{Context, arg, is_undefined, node_state, put};
use quench_runtime::{RootId, RootedError};

/// V8's space names, in `kHeapSpaces` order; Quench's single heap reports as old space.
const HEAP_SPACES: [&str; 11] = [
    "read_only_space",
    "new_space",
    "old_space",
    "code_space",
    "shared_space",
    "trusted_space",
    "new_large_object_space",
    "large_object_space",
    "code_large_object_space",
    "shared_large_object_space",
    "trusted_large_object_space",
];

const HEAP_SPACE: &str = "old_space";

const MIB: u64 = 1024 * 1024;

const GIB: u64 = 1024 * MIB;

/// V8's heap sizing defaults for 64-bit hosts (src/heap/heap.cc): the old generation is
/// a quarter of physical memory times the pointer multiplier, between the minimum and a
/// maximum doubled on hosts with at least 15 GiB; three semi-space-sized young regions
/// sit beside it.
const HEAP_LIMIT_MULTIPLIER: u64 = (u64::BITS / 8 / 4) as u64;

const PHYSICAL_MEMORY_TO_OLD_GENERATION_RATIO: u64 = 4;

const DEFAULT_MAX_HEAP_SIZE: u64 = 1024 * MIB * HEAP_LIMIT_MULTIPLIER;

const DEFAULT_MIN_HEAP_SIZE: u64 = 128 * MIB * HEAP_LIMIT_MULTIPLIER;

const LARGE_HOST_MEMORY_GIB: u64 = 15;
/// The factor the maximum old generation doubles by on a large host.
const LARGE_HOST_MAXIMUM_FACTOR: u64 = 2;

const NORMAL_PAGE_SIZE: u64 = 256 * 1024;

const MAX_SEMI_SPACE_SIZE: u64 = 32 * MIB;

const YOUNG_GENERATION_SEMI_SPACES: u64 = 3;

const MAX_OLD_SPACE_SIZE_OPTION: &str = "--max-old-space-size=";

/// `heap_size_limit`: `--max-old-space-size` or V8's physical-memory default for the old
/// generation, plus the young generation's reservation.
fn heap_size_limit(exec_argv: &[String]) -> u64 {
    let configured = exec_argv
        .iter()
        .rev()
        .find_map(|argument| argument.strip_prefix(MAX_OLD_SPACE_SIZE_OPTION))
        .and_then(|megabytes| megabytes.parse::<u64>().ok())
        .map(|megabytes| megabytes * MIB);
    let old_generation = configured.unwrap_or_else(|| {
        let physical = crate::modules::os_facts::total_memory_bytes();
        let mut maximum = DEFAULT_MAX_HEAP_SIZE;
        if physical / GIB >= LARGE_HOST_MEMORY_GIB {
            maximum *= LARGE_HOST_MAXIMUM_FACTOR;
        }
        let proportional =
            physical / PHYSICAL_MEMORY_TO_OLD_GENERATION_RATIO * HEAP_LIMIT_MULTIPLIER;
        proportional
            .min(maximum)
            .max(DEFAULT_MIN_HEAP_SIZE)
            .div_ceil(NORMAL_PAGE_SIZE)
            * NORMAL_PAGE_SIZE
    });
    old_generation + YOUNG_GENERATION_SEMI_SPACES * MAX_SEMI_SPACE_SIZE
}

/// `[used, reserved, limit]` bytes.
fn heap_sizes(c: &mut Context<'_>) -> [f64; 3] {
    let composition = c.heap_memory_composition();
    let limit = heap_size_limit(&node_state(c).borrow().exec_argv);
    [
        composition.used_bytes() as f64,
        composition.reserved_bytes() as f64,
        limit as f64,
    ]
}

/// `getHeapStatistics()`'s members, in lib/v8.js order (`heap_statistics` values).
const HEAP_STATISTICS: [&str; 14] = [
    "total_heap_size",
    "total_heap_size_executable",
    "total_physical_size",
    "total_available_size",
    "used_heap_size",
    "heap_size_limit",
    "malloced_memory",
    "peak_malloced_memory",
    "does_zap_garbage",
    "number_of_native_contexts",
    "number_of_detached_contexts",
    "total_global_handles_size",
    "used_global_handles_size",
    "external_memory",
];

const HEAP_SPACE_STATISTICS: [&str; 4] = [
    "space_size",
    "space_used_size",
    "space_available_size",
    "physical_space_size",
];

/// `getHeapCodeStatistics()`'s members; Quench keeps no code outside its heap, so each is 0.
const HEAP_CODE_STATISTICS: [&str; 4] = [
    "code_and_metadata_size",
    "bytecode_and_metadata_size",
    "external_script_source_size",
    "cpu_profiler_metadata_size",
];

/// `getCppHeapStatistics()`: Quench has no C++ heap, so every size is 0.
const CPP_HEAP_SIZES: [&str; 3] = [
    "committed_size_bytes",
    "resident_size_bytes",
    "used_size_bytes",
];

const CPP_DETAIL_LEVELS: [&str; 2] = ["brief", "detailed"];

const DEFAULT_CPP_DETAIL_LEVEL: &str = "detailed";

/// `getHeapStatistics()`.
pub(crate) fn get_heap_statistics(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let values = heap_statistics(c);
    let result = c.object_rooted()?;
    for (name, value) in HEAP_STATISTICS.iter().zip(values) {
        put_number(c, result, name, value)?;
    }
    Ok(result)
}

/// `getHeapSpaceStatistics()`: one record per V8 space.
pub(crate) fn get_heap_space_statistics(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let mut spaces = Vec::with_capacity(HEAP_SPACES.len());
    for name in HEAP_SPACES {
        let values = heap_space_statistics(c, name);
        let space = c.object_rooted()?;
        let name = c.string_rooted(name);
        put(c, space, "space_name", name)?;
        for (field, value) in HEAP_SPACE_STATISTICS.iter().zip(values) {
            put_number(c, space, field, value)?;
        }
        spaces.push(space);
    }
    c.array_rooted(&spaces)
}

/// `getHeapCodeStatistics()`.
pub(crate) fn get_heap_code_statistics(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let result = c.object_rooted()?;
    for name in HEAP_CODE_STATISTICS {
        put_number(c, result, name, 0.0)?;
    }
    Ok(result)
}

/// `getCppHeapStatistics(type = 'detailed')`.
pub(crate) fn get_cpp_heap_statistics(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let level = arg(c, args, 0);
    let level = if is_undefined(c, level) {
        c.string_rooted(DEFAULT_CPP_DETAIL_LEVEL)
    } else {
        level
    };
    let text = c.string_text(level)?;
    let Some(level) = text.as_deref().and_then(|text| {
        CPP_DETAIL_LEVELS
            .iter()
            .find(|candidate| **candidate == text)
    }) else {
        let listed = CPP_DETAIL_LEVELS
            .map(|level| format!("'{level}'"))
            .join(", ");
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            level,
            "type",
            &format!("must be one of: {listed}"),
        )?);
    };
    let result = c.object_rooted()?;
    for name in CPP_HEAP_SIZES {
        put_number(c, result, name, 0.0)?;
    }
    for name in ["space_statistics", "type_names"] {
        let empty = c.array_rooted(&[])?;
        put(c, result, name, empty)?;
    }
    let level = c.string_rooted(level);
    put(c, result, "detail_level", level)?;
    Ok(result)
}

/// `getHeapStatistics()`'s values, in `HEAP_STATISTICS` order.
fn heap_statistics(c: &mut Context<'_>) -> [f64; HEAP_STATISTICS.len()] {
    const NATIVE_CONTEXTS: f64 = 1.0;
    let [used, reserved, limit] = heap_sizes(c);
    [
        reserved,
        0.0,
        reserved,
        (limit - reserved).max(0.0),
        used,
        limit,
        0.0,
        0.0,
        0.0,
        NATIVE_CONTEXTS,
        0.0,
        0.0,
        0.0,
        0.0,
    ]
}

/// One space's statistics, in `HEAP_SPACE_STATISTICS` order: Quench's heap is `HEAP_SPACE`.
fn heap_space_statistics(c: &mut Context<'_>, name: &str) -> [f64; HEAP_SPACE_STATISTICS.len()] {
    if name != HEAP_SPACE {
        return [0.0; HEAP_SPACE_STATISTICS.len()];
    }
    let [used, reserved, limit] = heap_sizes(c);
    [reserved, used, (limit - reserved).max(0.0), reserved]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_old_space_size_sets_the_old_generation() {
        let limit = heap_size_limit(&["--max-old-space-size=512".to_owned()]);
        assert_eq!(
            limit,
            512 * MIB + YOUNG_GENERATION_SEMI_SPACES * MAX_SEMI_SPACE_SIZE
        );
    }
}
