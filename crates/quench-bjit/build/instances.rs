//! The generated rows: one macro invocation per row of each family, with its compile and unit weights (`Instance`).

use super::*;

/// One macro invocation per generated row, the unit `shards::units` cuts, with its
/// compile and unit weights.
/// The base tier's numeric, heap and supernode rows are x86-64's only; every other target builds the Wasm rows alone,
/// and its base tier falls back as a `--b-jit` without one does.
pub(super) fn instances(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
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
    base.into_iter().chain(wasm).chain(regexp).collect()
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

/// A composition costs the sum of its constituent rows to compile. Its holes
/// and places were selected by the same library that supplies single rows.
fn stencil(nodes: &[supernode_rules::Node]) -> Instance {
    use supernode_rules::{Node, constituent, name};
    let (weight, units, family) = nodes
        .iter()
        .map(|node| match node {
            Node::Number(code) => (number_weight(code.0), shards::UNIT_NUMBER, Family::Numeric),
            Node::Heap(code) => (heap_weight(code.0), heap_unit(code.0), Family::Heap),
        })
        .reduce(|(weight, units, family), (w, u, step)| (weight + w, units + u, family.join(step)))
        .expect("a stencil contains at least one step");
    let steps = nodes.iter().map(constituent).collect::<Vec<_>>().join(", ");
    (
        format!("stencil_row!({}, s, {steps});\n", name(nodes)),
        (weight, units),
        family,
    )
}

/// Preserve library order so sharding and patch identities stay stable.
pub(super) fn base_rows(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
    use supernode_rules::Node;
    if !matches!(arch, Arch::X86_64 | Arch::Aarch64) {
        return Vec::new();
    }
    library::library()
        .into_iter()
        .map(Node::Number)
        .chain(library::heap_library().into_iter().map(Node::Heap))
        .map(|row| stencil(&[row]))
        .chain(listed.iter().map(|nodes| stencil(nodes)))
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
pub(super) fn all_instances(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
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

#[test]
fn fusion_and_packing_require_the_same_sources() {
    use supernode_rules::Node;
    let number = Node::Number(library::library()[0]);
    let heap = Node::Heap(library::heap_library()[0]);
    for (pair, required) in [
        ([number, number], Family::Numeric),
        ([number, heap], Family::Js),
        ([heap, number], Family::Js),
        ([heap, heap], Family::Heap),
    ] {
        assert_eq!(stencil(&pair).2, required);
        let rows = pair.map(|node| stencil(&[node]));
        let parts = shard_parts(&rows);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, Family::Fixed);
        assert_eq!(parts[1].0, required);
    }
}
