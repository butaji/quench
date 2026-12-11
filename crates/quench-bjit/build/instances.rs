//! The generated rows: one macro invocation per row of each family, with its compile and unit weights (`Instance`).

use super::*;

/// One macro invocation per generated row, the unit `shards::units` cuts, with its
/// compile and unit weights.
/// The base tier's numeric, heap and supernode rows are x86-64's only; every other target builds the Wasm rows alone,
/// and its base tier falls back as a `--b-jit` without one does.
pub(super) fn instances(listed: &supernodes::Listed, arch: Arch) -> Vec<Instance> {
    let base = base_rows(listed, arch);
    let wasm = wasm_library::wasm_library().into_iter().map(|c| {
        (
            format!(
                "wasm_row!({}, {}, {}, {}, {});\n",
                wasm_library::wasm_name(c),
                c.0,
                c.1,
                c.2,
                c.3
            ),
            (shards::NUMBER_WEIGHT, shards::UNIT_NUMBER),
            Family::Wasm,
        )
    });
    let regexp = regexp_rows(arch);
    base.into_iter()
        .map(|(row, weight)| (row, weight, Family::Js))
        .chain(wasm)
        .chain(regexp)
        .collect()
}

/// The compile weight of a numeric row of kind `kind`.
pub(super) fn number_weight(kind: u8) -> usize {
    match kind {
        _ if library::is_bitwise(kind) => shards::BITWISE_WEIGHT,
        _ if library::is_compare(kind) || kind == library::BIT_TEST => shards::COMPARE_WEIGHT,
        _ => shards::NUMBER_WEIGHT,
    }
}

/// The compile weight of a heap row of kind `kind`.
pub(super) fn heap_weight(kind: u8) -> usize {
    match kind {
        library::FIELD_ROW
        | library::HELD_ROW
        | library::IC_GET_ROW
        | library::IC_GET_HOLDER_ROW => shards::FIELD_READ_WEIGHT,
        library::IC_SET_ROW | library::IC_SET_INT_ROW => shards::IC_SET_WEIGHT,
        library::SITE_STORE_ROW | library::THIS_STORE_ROW => shards::SITE_STORE_WEIGHT,
        library::INDEX_ROW | library::STORE_ROW => shards::INDEX_WEIGHT,
        library::TYPED_INDEX_ROW..=library::TYPED_INDEX_LAST
        | library::TYPED_STORE_ROW..=library::TYPED_STORE_LAST => shards::ELEMENT_WEIGHT,
        _ => shards::HEAP_WEIGHT,
    }
}

/// The unit weight of a heap row of kind `kind`.
pub(super) fn heap_unit(kind: u8) -> usize {
    match kind {
        library::INDEX_ROW | library::STORE_ROW => shards::UNIT_INDEX,
        library::TYPED_INDEX_ROW..=library::TYPED_INDEX_LAST
        | library::TYPED_STORE_ROW..=library::TYPED_STORE_LAST => shards::UNIT_ELEMENT,
        _ => shards::UNIT_HEAP,
    }
}

/// The number rows of the library, each with its weight and unit.
fn number_row_entries() -> impl Iterator<Item = (String, (usize, usize))> {
    library::library().into_iter().map(|c| {
        (
            format!(
                "number_row!({}, {}, {}, {}, {}, {});\n",
                library::name(c),
                c.0,
                c.1,
                c.2,
                c.3,
                c.4
            ),
            (number_weight(c.0), shards::UNIT_NUMBER),
        )
    })
}

/// The heap rows of the library, each with its weight and unit.
fn heap_row_entries() -> impl Iterator<Item = (String, (usize, usize))> {
    library::heap_library().into_iter().map(|c| {
        (
            format!(
                "heap_row!({}, {}, {}, {}, {}, {});\n",
                library::heap_name(c),
                c.0,
                c.1,
                c.2,
                c.3,
                c.4
            ),
            (heap_weight(c.0), heap_unit(c.0)),
        )
    })
}

/// The supernode rows: each inlines its rows, so it weighs what they weigh together.
fn supernode_row_entries(
    listed: &supernodes::Listed,
) -> impl Iterator<Item = (String, (usize, usize))> {
    let node_weight = |node: &supernode_rules::Node| match node {
        supernode_rules::Node::Number(code) => (number_weight(code.0), shards::UNIT_NUMBER),
        supernode_rules::Node::Heap(code) => (heap_weight(code.0), heap_unit(code.0)),
    };
    supernodes::instances(listed).into_iter().map(move |nodes| {
        let weights = nodes
            .iter()
            .map(node_weight)
            .fold((0, 0), |(weight, unit), (w, u)| (weight + w, unit + u));
        (
            format!(
                "supernode_row!({}, {});\n",
                supernode_rules::name(&nodes),
                supernode_rules::macro_args(&nodes)
            ),
            weights,
        )
    })
}

/// The numeric, heap and supernode rows of the base tier, with their weights (`number_weight`, `heap_weight`).
pub(super) fn base_rows(listed: &supernodes::Listed, arch: Arch) -> Vec<(String, (usize, usize))> {
    // The base tier's rows are built for both hosted targets (an AOT image stencils them).
    if !matches!(arch, Arch::X86_64 | Arch::Aarch64) {
        return Vec::new();
    }
    number_row_entries()
        .chain(heap_row_entries())
        .chain(supernode_row_entries(listed))
        .collect()
}

/// The regexp rows, one per row code, with their routines' family (`stencils/regexp_rows.rs`).
pub(super) fn regexp_rows(arch: Arch) -> Vec<Instance> {
    // The regexp rows and their routines are x86-64's only; elsewhere a hot regexp keeps the u-jit.
    if arch != Arch::X86_64 {
        return Vec::new();
    }
    regexp_layout::regexp_library()
        .into_iter()
        .map(|c| {
            (
                format!(
                    "regexp_row!({}, {}, {}, {});\n",
                    regexp_layout::regexp_name(c),
                    c.0,
                    c.1,
                    c.2
                ),
                (shards::NUMBER_WEIGHT, shards::UNIT_NUMBER),
                Family::Regexp,
            )
        })
        .collect()
}

/// Every row's instance: the generated families and the call rows (`call_rows`).
pub(super) fn all_instances(listed: &supernodes::Listed, arch: Arch) -> Vec<Instance> {
    let mut instances = instances(listed, arch);
    instances.extend(call_rows::invocations().lines().map(|row| {
        (
            format!("{row}\n"),
            (shards::call_weight(row), shards::call_unit_weight(row)),
            Family::Call,
        )
    }));
    instances
}
