//! The generated rows: one macro invocation per row of each family, with its compile and unit weights (`Instance`).

use super::*;
use std::fmt::Write;
use supernode_rules::Node;

/// Facts that compose the same way at a fusion edge and a shard boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Needs {
    pub(super) family: Family,
    pub(super) weight: usize,
    pub(super) units: usize,
}

impl Needs {
    pub(super) const FIXED: Self = Self {
        family: Family::Fixed,
        weight: 0,
        units: 0,
    };

    fn ordinary(family: Family) -> Self {
        Self {
            family,
            weight: shards::NUMBER_WEIGHT,
            units: shards::UNIT_NUMBER,
        }
    }

    pub(super) fn join(self, next: Self) -> Self {
        Self {
            family: self.family.join(next.family),
            weight: self.weight + next.weight,
            units: self.units + next.units,
        }
    }
}

/// An invocation owns its emitted text. A shard borrows the invocations in codegen order.
pub(super) struct Projection<T> {
    pub(super) body: T,
    pub(super) needs: Needs,
}

pub(super) type Instance = Projection<String>;
pub(super) type Part<'a> = Projection<Vec<&'a [Instance]>>;

/// One macro invocation per generated row, the unit `shards::units` cuts, with its
/// compile and unit weights.
/// The base tier's numeric, heap and supernode rows are x86-64's only; every other target builds the Wasm rows alone,
/// and its base tier falls back as a `--b-jit` without one does.
pub(super) fn instances(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
    let base = base_rows(listed, arch);
    let wasm = wasm_library::wasm_library().into_iter().map(|c| Instance {
        body: format!(
            "wasm_row!({}, {}, {}, {}, {});\n",
            wasm_library::wasm_name(c),
            c.0,
            c.1,
            c.2,
            c.3
        ),
        needs: Needs::ordinary(Family::Wasm),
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

impl Node {
    /// Bind a step once. Sources stay in the frame, and only the facts used by
    /// the selected operation become parameters of its residual Rust call.
    fn emit(self, body: &mut String) -> Needs {
        match self {
            Self::Number((kind, dst, a, b, spec)) => {
                let double = kind == library::DIV || library::double_row(kind, [dst, a, b]);
                write!(
                    body,
                    "numeric::run::<{kind}, {dst}, {double}, {spec}>(s, {a}, {b})"
                )
                .unwrap();
                Needs {
                    family: Family::number(kind),
                    weight: number_weight(kind),
                    units: shards::UNIT_NUMBER,
                }
            }
            Self::Heap((kind, entry, dst, a, b)) => {
                write!(
                    body,
                    "heap_rows::run::<{kind}, {entry}, {dst}, {a}, {b}>(s)"
                )
                .unwrap();
                Needs {
                    family: Family::heap(),
                    weight: heap_weight(kind),
                    units: heap_unit(kind),
                }
            }
        }
    }
}

fn stencil(nodes: &[Node]) -> Instance {
    let (first, rest) = nodes
        .split_first()
        .expect("a stencil contains at least one step");
    let mut body = format!("stencil_row!({}, s, ", supernode_rules::name(nodes));
    let mut needs = first.emit(&mut body);
    for node in rest {
        body.push_str(", ");
        needs = needs.join(node.emit(&mut body));
    }
    body.push_str(");\n");
    Instance { body, needs }
}

/// Preserve library order so sharding and patch identities stay stable.
pub(super) fn base_rows(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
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
        .map(|c| Instance {
            body: format!(
                "regexp_row!({}, {}, {}, {});\n",
                regexp_layout::regexp_name(c),
                c.0,
                c.1,
                c.2
            ),
            needs: Needs::ordinary(Family::Regexp),
        })
        .collect()
}

/// Every row's instance: the generated families and the call rows (`call_rows`).
pub(super) fn all_instances(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
    let mut instances = instances(listed, arch);
    instances.extend(call_rows::invocations().lines().map(|row| Instance {
        body: format!("{row}\n"),
        needs: Needs {
            family: Family::Call,
            weight: shards::call_weight(row),
            units: shards::call_unit_weight(row),
        },
    }));
    instances
}

#[test]
fn fusion_and_packing_require_the_same_sources() {
    let code = library::library()[0];
    let numeric = Family::number(code.0);
    let number = Node::Number(code);
    let heap = Node::Heap(library::heap_library()[0]);
    for (pair, required) in [
        ([number, number], numeric),
        ([number, heap], numeric.join(Family::heap())),
        ([heap, number], numeric.join(Family::heap())),
        ([heap, heap], Family::heap()),
    ] {
        let fused = stencil(&pair);
        assert_eq!(fused.needs.family, required);
        let rows = pair.map(|node| stencil(&[node]));
        let parts = shard_parts(&rows);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].needs.family, Family::Fixed);
        assert_eq!(parts[1].needs, fused.needs);
    }
}
