//! The generated rows: one macro invocation per row of each family, with its compile and unit weights (`Instance`).

use super::*;
use std::fmt::Write;
use supernode_rules::Node;
use family::HeapRoot;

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

    pub(super) const DIRECT_CALL: Self = Self {
        family: Family::Call,
        weight: shards::DIRECT_CALL_WEIGHT,
        units: shards::UNIT_DIRECT_CALL,
    };
    pub(super) const RELOAD: Self = Self::ordinary(Family::Call);

    const fn ordinary(family: Family) -> Self {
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

/// The same facts accompany a row, a packed shard and its compiler inputs.
pub(super) struct Projection<T> {
    pub(super) body: T,
    pub(super) needs: Needs,
}

pub(super) type Instance = Projection<Row>;
pub(super) type Part<'a> = Projection<Vec<&'a [Instance]>>;

/// Bind the operands before packing. Render the row only in its final codegen unit.
pub(super) enum Row {
    Step(Node),
    Sequence(supernodes::Variant),
    Wasm(wasm_library::WasmCode),
    Regexp(regexp_layout::RegexpCode),
    Call(call_rows::Call),
}

impl Row {
    fn bind(self) -> Instance {
        let needs = match &self {
            Self::Step(node) => node.needs(),
            Self::Sequence([left, right]) => left.needs().join(right.needs()),
            Self::Wasm(_) => Needs::ordinary(Family::Wasm),
            Self::Regexp(_) => Needs::ordinary(Family::Regexp),
            Self::Call(call_rows::Call::Direct { .. }) => Needs::DIRECT_CALL,
            Self::Call(call_rows::Call::Reload(_)) => Needs::RELOAD,
        };
        Instance { body: self, needs }
    }

    pub(super) fn emit(&self, out: &mut impl Write, aliases: &mut Aliases) {
        match self {
            Self::Step(node) => aliases.stencil(out, &[*node]),
            Self::Sequence(nodes) => aliases.stencil(out, nodes),
            Self::Wasm(c) => writeln!(
                out,
                "wasm_row!({}, {}, {}, {}, {});",
                wasm_library::wasm_name(*c),
                c.0,
                c.1,
                c.2,
                c.3
            )
            .unwrap(),
            Self::Regexp(c) => writeln!(
                out,
                "regexp_row!({}, {}, {}, {});",
                regexp_layout::regexp_name(*c),
                c.0,
                c.1,
                c.2
            )
            .unwrap(),
            Self::Call(call) => call.emit(out),
        }
    }
}

fn int_source(place: u8) -> bool {
    library::holds_int(place) || place == library::IMM
}

fn number_source(place: u8) -> bool {
    use library::{PINF, PLACE_CODE_COUNT};
    int_source(place) || (PINF..PLACE_CODE_COUNT).contains(&place)
}

/// Pinned Numbers have no operand holes or coercion effects. Reversing
/// a floating comparison preserves unordered results. Keep the instruction
/// order for distinct integer registers, where the native compare differs.
fn reversible_pins(a: u8, b: u8) -> bool {
    use library::{PIN, PINF};
    a >= PIN && b >= PIN && (a == b || a >= PINF || b >= PINF)
}

/// Bind the operand representations before emitting a numeric row.
fn number_residual(code: library::Code) -> library::Code {
    use library::*;
    let (kind, dst, a, b, spec) = code;
    // Move and copy use the same frame transfer. Each Int32 is exactly
    // representable in binary64 and is fixed by all three rounding modes.
    match kind {
        COPY => return (MOVE, dst, a, b, spec),
        CEIL | TRUNC if int_source(a) => return (FLOOR, dst, a, b, spec),
        // Numbers never match nullish or Boolean identity tests. Even zero
        // and NaN are truthy under NullishOrFalse.
        NULLISH_EQ..=NOT_NF if number_source(a) => return (kind, dst, PIN, b, spec),
        _ => {}
    }
    // A mixed pinned AND test has one fallible conversion. Its integer
    // operand needs no guard, so either order has the same miss edge.
    if kind == BIT_TEST && a >= PINF && (PIN..PINF).contains(&b) {
        return (kind, dst, b, a, spec);
    }
    // Bitwise dispatch ignores speculation. For comparisons and exact
    // arithmetic two Int32 sources prove the speculative guard.
    let guarded = spec || (int_source(a) && int_source(b));
    if is_bitwise(kind) {
        return (kind, dst, a, b, true);
    }
    if is_compare(kind) {
        return match kind {
            GT | GE if reversible_pins(a, b) => (if kind == GT { LT } else { LE }, dst, b, a, guarded),
            _ => (kind, dst, a, b, guarded),
        };
    }
    // Both Int32 modes exit on overflow and negative zero.
    let base = arithmetic_base(kind);
    if base != kind && !any_double(dst, a, b) && guarded {
        (base, dst, a, b, true)
    } else {
        code
    }
}

/// Entry already proved the array kind. Reading a byte ignores clamping,
/// and storing the low bits of an integer ignores signedness. Other rows
/// still need their original kind for the view guard and fallback.
fn entry_element(kind: u8) -> u8 {
    use library::typed_array_catalog::TypedArrayKind as K;
    use library::{TYPED_INDEX_ROW, TYPED_STORE_LAST, TYPED_STORE_ROW};
    if kind == TYPED_INDEX_ROW + K::Uint8Clamped as u8 {
        return TYPED_INDEX_ROW + K::Uint8 as u8;
    }
    if !(TYPED_STORE_ROW..=TYPED_STORE_LAST).contains(&kind) {
        return kind;
    }
    let element = K::ALL[usize::from(kind - TYPED_STORE_ROW)];
    let stored = match element {
        K::Int8 => K::Uint8,
        K::Int16 => K::Uint16,
        K::Int32 => K::Uint32,
        _ => element,
    };
    TYPED_STORE_ROW + stored as u8
}

/// Value comparisons share the same pinned ordering proof as jumps.
fn heap_residual(code: library::HeapCode) -> library::HeapCode {
    use library::*;
    let (kind, entry, dst, a, b) = code;
    if entry {
        return (entry_element(kind), entry, dst, a, b);
    }
    if matches!(kind, STAGED_RELVAL_GT | STAGED_RELVAL_GE) && reversible_pins(a, b) {
        let less = if kind == STAGED_RELVAL_GT { STAGED_RELVAL_LT } else { STAGED_RELVAL_LE };
        return (less, entry, dst, b, a);
    }
    let relation = match kind {
        STAGED_LOOSE_EQ | STAGED_STRICT_EQ => STAGED_RELVAL_EQ,
        STAGED_LOOSE_NE | STAGED_STRICT_NE => STAGED_RELVAL_NE,
        _ => return code,
    };
    if number_source(a) && number_source(b) {
        (relation, entry, dst, a, b)
    } else {
        code
    }
}

/// Preserve the original slots for packing. Only the residual needs a wrapper.
#[derive(Default)]
pub(super) struct Aliases(rustc_hash::FxHashMap<String, Vec<String>>);

impl Aliases {
    /// Project each step once. A fused row keeps its own symbol and inlines
    /// its residual steps. A single step can share the target's object code.
    fn stencil<const N: usize>(&mut self, out: &mut impl Write, nodes: &[Node; N]) {
        let steps = nodes.map(Node::residual);
        if N == 1 && *nodes != steps {
            self.0
                .entry(supernode_rules::name(&steps))
                .or_default()
                .push(supernode_rules::name(nodes));
            return;
        }
        out.write_str("stencil_row!(").unwrap();
        supernode_rules::write_name(out, nodes);
        out.write_str(", s").unwrap();
        for step in steps {
            step.emit(out);
        }
        out.write_str(");\n").unwrap();
    }

    /// Share the checked code and relocations before the usual unique-name merge.
    pub(super) fn expand(&self, built: &[(Rows, Counts)], arch: Arch, counts: &mut Counts) -> Rows {
        let mut aliases = Vec::new();
        for (name, row) in built.iter().flat_map(|(rows, _)| rows) {
            if let Some(names) = self.0.get(name) {
                if arch == Arch::X86_64 {
                    row.count(counts, names.len());
                }
                aliases.extend(names.iter().map(|alias| (alias.clone(), row.clone())));
            }
        }
        let expected: usize = self.0.values().map(Vec::len).sum();
        assert_eq!(aliases.len(), expected, "missing residual stencil");
        aliases
    }
}

/// The compile weight of a numeric row of kind `kind`.
fn number_weight(kind: u8) -> usize {
    match kind {
        _ if library::is_bitwise(kind) => shards::BITWISE_WEIGHT,
        _ if library::is_compare(kind) || kind == library::BIT_TEST => shards::COMPARE_WEIGHT,
        _ => shards::NUMBER_WEIGHT,
    }
}

impl Needs {
    fn heap(kind: u8) -> Self {
        use shards::*;
        let (weight, units) = match kind {
            library::FIELD_ROW
            | library::HELD_ROW
            | library::IC_GET_ROW
            | library::IC_GET_ARENA_ROW
            | library::IC_GET_PACKED_ROW
            | library::IC_GET_HOLDER_ROW => (FIELD_READ_WEIGHT, UNIT_HEAP),
            library::IC_SET_ROW | library::IC_SET_INT_ROW => (IC_SET_WEIGHT, UNIT_HEAP),
            library::SITE_STORE_ROW | library::THIS_STORE_ROW => (SITE_STORE_WEIGHT, UNIT_HEAP),
            library::INDEX_ROW | library::STORE_ROW => (INDEX_WEIGHT, UNIT_INDEX),
            library::TYPED_INDEX_ROW..=library::TYPED_INDEX_LAST
            | library::TYPED_STORE_ROW..=library::TYPED_STORE_LAST => {
                (ELEMENT_WEIGHT, UNIT_ELEMENT)
            }
            _ => (HEAP_WEIGHT, UNIT_HEAP),
        };
        Self {
            family: Family::heap(kind),
            weight,
            units,
        }
    }
}

impl Node {
    fn residual(self) -> Self {
        match self {
            Self::Number(code) => Self::Number(number_residual(code)),
            Self::Heap(code) => Self::Heap(heap_residual(code)),
        }
    }

    fn needs(self) -> Needs {
        match self {
            Self::Number((kind, ..)) => Needs {
                family: Family::number(kind),
                weight: number_weight(kind),
                units: shards::UNIT_NUMBER,
            },
            Self::Heap((kind, ..)) => Needs::heap(kind),
        }
    }

    fn emit(self, out: &mut impl Write) {
        match self {
            Self::Number((kind, dst, a, b, spec)) => {
                let double = kind == library::DIV || library::double_row(kind, [dst, a, b]);
                write!(
                    out,
                    ", numeric::run::<{kind}, {dst}, {double}, {spec}>(s, {a}, {b})"
                )
            }
            Self::Heap((kind, entry, dst, a, b)) => match HeapRoot::of(kind) {
                HeapRoot::Heap => write!(out, ", heap_rows::run::<{kind}, {entry}, {dst}, {a}, {b}>(s)"),
                HeapRoot::Read if kind == library::INDEX_ROW =>
                    write!(out, ", element_rows::index_row::<{entry}, {dst}, {b}>(s)"),
                HeapRoot::Read =>
                    write!(out, ", element_rows::typed_index_row::<{kind}, {entry}, {dst}, {b}>(s)"),
                HeapRoot::Store if kind == library::STORE_ROW =>
                    write!(out, ", element_store_rows::store_row::<{entry}, {a}, {b}>(s)"),
                HeapRoot::Store =>
                    write!(out, ", element_store_rows::typed_store_row::<{kind}, {entry}, {a}, {b}>(s)"),
                HeapRoot::Array => write!(out, ", array_rows::run::<{kind}, {dst}, {a}>(s)"),
                HeapRoot::Staged => write!(out, ", words::hop(staged_rows::run::<{kind}, {dst}, {a}, {b}>(s))"),
            },
        }
        .unwrap();
    }
}

/// Preserve library order so sharding and patch identities stay stable.
pub(super) fn all_instances(listed: &[supernodes::Variant], arch: Arch) -> Vec<Instance> {
    let mut rows = Vec::new();
    if matches!(arch, Arch::X86_64 | Arch::Aarch64) {
        rows.extend(
            library::library()
                .into_iter()
                .map(|c| Row::Step(Node::Number(c)).bind()),
        );
        rows.extend(
            library::heap_library()
                .into_iter()
                .map(|c| Row::Step(Node::Heap(c)).bind()),
        );
        rows.extend(listed.iter().map(|&nodes| Row::Sequence(nodes).bind()));
    }
    rows.extend(
        wasm_library::wasm_library()
            .into_iter()
            .map(|c| Row::Wasm(c).bind()),
    );
    if arch == Arch::X86_64 {
        rows.extend(
            regexp_layout::regexp_library()
                .into_iter()
                .map(|c| Row::Regexp(c).bind()),
        );
    }
    call_rows::each(|call| rows.push(Row::Call(call).bind()));
    rows
}

#[test]
fn fusion_and_packing_require_the_same_sources() {
    let code = library::library()[0];
    let numeric = Family::number(code.0);
    let number = Node::Number(code);
    use library::{FIELD_ROW, MEM, STAGED_FIRST, INDEX_ROW};
    let element = Node::Heap((INDEX_ROW, false, MEM, MEM, MEM));
    let arrays = Family::heap(INDEX_ROW);
    let heap = Node::Heap((FIELD_ROW, false, MEM, MEM, MEM));
    let staged = Node::Heap((STAGED_FIRST, false, MEM, MEM, MEM));
    let fields = Family::heap(FIELD_ROW);
    let values = Family::heap(STAGED_FIRST);
    for (pair, required) in [
        ([number, number], numeric),
        ([number, heap], numeric.join(fields)),
        ([heap, number], numeric.join(fields)),
        ([heap, heap], fields),
        ([element, heap], arrays.join(fields)),
        ([number, element], numeric.join(arrays)),
        ([staged, staged], values),
        ([heap, staged], fields.join(values)),
        ([staged, number], numeric.join(values)),
    ] {
        let fused = Row::Sequence(pair).bind();
        assert_eq!(fused.needs.family, required);
        let rows = pair.map(|node| Row::Step(node).bind());
        let parts = shard_parts(&rows);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].needs.family, Family::Fixed);
        assert_eq!(parts[1].needs, fused.needs);
    }
}

#[cfg(test)]
fn expected_order<T>(original: T, flipped: T, a: u8, b: u8) -> T {
    use library::*;
    match (a, b) {
        (PIN..=LAST_INT_PIN, PIN..=LAST_INT_PIN) if a != b => original,
        (PIN.., PIN..) => flipped,
        _ => original,
    }
}

#[cfg(test)]
fn expected_heap_value(code: library::HeapCode) -> library::HeapCode {
    use library::*;
    let (kind, entry, dst, a, b) = code;
    if matches!(a, MEM | CONST) || matches!(b, MEM | CONST) {
        return code;
    }
    match kind {
        STAGED_LOOSE_EQ | STAGED_STRICT_EQ => (STAGED_RELVAL_EQ, entry, dst, a, b),
        STAGED_LOOSE_NE | STAGED_STRICT_NE => (STAGED_RELVAL_NE, entry, dst, a, b),
        STAGED_RELVAL_GT => expected_order(code, (STAGED_RELVAL_LT, entry, dst, b, a), a, b),
        STAGED_RELVAL_GE => expected_order(code, (STAGED_RELVAL_LE, entry, dst, b, a), a, b),
        _ => code,
    }
}

#[test]
fn heap_residuals_are_closed_and_idempotent() {
    use library::*;
    use std::collections::BTreeSet;
    use typed_array_catalog::TypedArrayKind as K;
    let catalog: BTreeSet<_> = heap_library().into_iter().collect();
    let mut aliases = BTreeSet::new();
    for &code @ (kind, entry, dst, a, b) in &catalog {
        let target = heap_residual(code);
        assert!(catalog.contains(&target));
        assert_eq!(heap_residual(target), target);
        if entry {
            assert_eq!(target, (target.0, entry, dst, a, b));
            if target != code {
                aliases.insert((kind, target.0));
            }
            continue;
        }
        assert_eq!(target, expected_heap_value(code));
    }
    let load = |k: K| TYPED_INDEX_ROW + k as u8;
    let store = |k: K| TYPED_STORE_ROW + k as u8;
    assert_eq!(aliases, BTreeSet::from([
        (load(K::Uint8Clamped), load(K::Uint8)),
        (store(K::Int8), store(K::Uint8)),
        (store(K::Int16), store(K::Uint16)),
        (store(K::Int32), store(K::Uint32)),
    ]));
}

#[test]
fn number_residuals_are_closed_and_idempotent() {
    use library::*;
    let catalog: std::collections::BTreeSet<_> = library().into_iter().collect();
    for &code @ (kind, dst, a, b, spec) in &catalog {
        let target = number_residual(code);
        assert!(catalog.contains(&target));
        assert_eq!(number_residual(target), target);
        if kind == COPY {
            assert_eq!(target, (MOVE, dst, a, b, spec));
        } else if matches!(kind, CEIL | TRUNC) && matches!(a, MEMINT | IMM | PIN..=LAST_INT_PIN) {
            assert_eq!(target, (FLOOR, dst, a, b, spec));
        } else if matches!(kind, NULLISH_EQ..=NOT_NF) && a != MEM {
            assert_eq!(target, (kind, dst, PIN, b, spec));
        } else if kind == BIT_TEST && a >= PINF && matches!(b, PIN..=LAST_INT_PIN) {
            assert_eq!(target, (kind, dst, b, a, spec));
        } else if is_bitwise(kind) {
            assert_eq!(target, (kind, dst, a, b, true));
        } else if matches!(kind, LT..=NE) {
            let int = |p| matches!(p, MEMINT | IMM | PIN..=LAST_INT_PIN);
            let bound = spec || (int(a) && int(b));
            let direct = (kind, dst, a, b, bound);
            let expected = match kind {
                GT => expected_order(direct, (LT, dst, b, a, bound), a, b),
                GE => expected_order(direct, (LE, dst, b, a, bound), a, b),
                _ => direct,
            };
            assert_eq!(target, expected);
        } else if !matches!(kind, EXACT_ADD | EXACT_SUB | EXACT_MUL)
            || (!spec && (matches!(a, MEM | CONST) || matches!(b, MEM | CONST)))
        {
            assert_eq!(target, code);
        } else {
            assert_eq!(target, (ADD + (kind - EXACT_ADD), dst, a, b, true));
        }
    }
}
