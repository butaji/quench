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

/// A repeated pin denotes the same value. Equal memory or immediate
/// place codes still refer to independent holes. Only Int32 pins cancel
/// unconditionally, since doubles may be NaN or infinite.
fn repeated_pin((kind, dst, pin, other, _): library::Code) -> Option<library::Code> {
    use library::*;
    if pin != other || pin < PIN {
        return None;
    }
    match kind {
        SUB | EXACT_SUB | SUB_NO_OVERFLOW if pin < PINF => Some(canonical((SUB, dst, PIN, PIN, true))),
        XOR if pin < PINF => Some((XOR, dst, PIN, PIN, true)),
        OR => Some((AND, dst, pin, pin, true)),
        MAX if pin >= PINF => Some((MIN, dst, pin, pin, true)),
        _ => None,
    }
}

/// Bind the operand representations before emitting a numeric row.
fn number_residual(code: library::Code) -> library::Code {
    use library::*;
    let (kind, dst, a, b, spec) = code;
    // Move and copy use the same frame transfer. Each Int32 is exactly
    // representable in binary64 and is fixed by all three rounding modes.
    match kind {
        COPY => (MOVE, dst, a, b, spec),
        CEIL | TRUNC if int_source(a) => (FLOOR, dst, a, b, spec),
        // Numbers never match nullish or Boolean identity tests. Even zero
        // and NaN are truthy under NullishOrFalse.
        NULLISH_EQ..=NOT_NF if number_source(a) => (kind, dst, PIN, b, spec),
        _ => binary_residual(code),
    }
}

fn binary_residual(code: library::Code) -> library::Code {
    use library::*;
    let (kind, dst, a, b, spec) = code;
    if let Some(row) = repeated_pin(code) {
        return row;
    }
    // A mixed pinned AND test has one fallible conversion. Its integer
    // operand needs no guard, so either order has the same miss edge.
    if kind == BIT_TEST && a >= PINF && (PIN..PINF).contains(&b) {
        return (kind, dst, b, a, spec);
    }
    if is_bitwise(kind) {
        return (kind, dst, a, b, true);
    }
    guarded_residual(code)
}

/// Two Int32 sources prove the speculative guard of comparisons and exact arithmetic.
fn guarded_residual(code: library::Code) -> library::Code {
    use library::*;
    let (kind, dst, a, b, spec) = code;
    let guarded = spec || (int_source(a) && int_source(b));
    if is_compare(kind) {
        return match kind {
            GT | GE if reversible_pins(a, b) => (if kind == GT { LT } else { LE }, dst, b, a, guarded),
            _ => (kind, dst, a, b, guarded),
        };
    }
    // Both Int32 modes exit on overflow and negative zero.
    if matches!(kind, EXACT_ADD | EXACT_SUB | EXACT_MUL) && !any_double(dst, a, b) && guarded {
        (arithmetic_base(kind), dst, a, b, true)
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

/// Bind the destination and source representations before emitting a heap operation.
fn heap_residual(code: library::HeapCode) -> library::HeapCode {
    use library::*;
    let (kind, entry, dst, a, b) = code;
    if entry {
        return (entry_element(kind), entry, dst, a, b);
    }
    match kind {
        // A reference cannot land in a numeric place. Both allocations
        // leave before touching the cursor or any operand.
        EMPTY_ARRAY_ROW | EMPTY_OBJECT_ROW | EMPTY_ONE_BASED_ARRAY_ROW if number_source(dst) =>
            (EMPTY_OBJECT_ROW, entry, MEMINT, a, b),
        // An Int32 is neither null nor undefined.
        STAGED_COERCIBLE if int_source(a) => (kind, entry, dst, PIN, b),
        _ => relation_residual(code),
    }
}

fn relation_residual(code: library::HeapCode) -> library::HeapCode {
    use library::*;
    let (kind, entry, dst, a, b) = code;
    if matches!(kind, STAGED_RELVAL_GT | STAGED_RELVAL_GE) && reversible_pins(a, b) {
        let less = if kind == STAGED_RELVAL_GT { STAGED_RELVAL_LT } else { STAGED_RELVAL_LE };
        return (less, entry, dst, b, a);
    }
    let relation = match kind {
        STAGED_LOOSE_EQ | STAGED_STRICT_EQ | STAGED_VALUE_EQ => STAGED_RELVAL_EQ,
        STAGED_LOOSE_NE | STAGED_STRICT_NE | STAGED_VALUE_NE => STAGED_RELVAL_NE,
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
pub(super) struct Aliases {
    names: rustc_hash::FxHashMap<String, Vec<String>>,
    edges: fnv::Fnv128,
}

impl Aliases {
    /// Alias names have no object symbols. Bind the edges in emission order.
    fn insert(&mut self, body: String, alias: String) {
        self.edges.field(body.as_bytes());
        self.edges.field(alias.as_bytes());
        self.names.entry(body).or_default().push(alias);
    }

    pub(super) fn digest(&self) -> [u8; 16] {
        self.edges.0.to_le_bytes()
    }

    /// Project each step once. A fused row keeps its own symbol and inlines
    /// its residual steps. A single step can share the target's object code.
    fn stencil<const N: usize>(&mut self, out: &mut impl Write, nodes: &[Node; N]) {
        if let [Node::Heap(code)] = nodes.as_slice()
            && guaranteed_exit(*code)
        {
            self.insert("exit_here".into(), supernode_rules::name(nodes));
            return;
        }
        let steps = nodes.map(Node::residual);
        if N == 1 && *nodes != steps {
            self.insert(supernode_rules::name(&steps), supernode_rules::name(nodes));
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

    /// Every name borrows one checked body, including its relocation list.
    pub(super) fn expand<'a>(&'a self, built: &'a [(Rows, Counts)], arch: Arch) -> (Vec<NamedRow<'a>>, Counts) {
        let expected = built.iter().map(|(rows, _)| rows.len()).sum::<usize>()
            + self.names.values().map(Vec::len).sum::<usize>();
        let mut rows = Vec::with_capacity(expected);
        let mut counts = Counts::default();
        for (shard, checked) in built {
            counts.framed += checked.framed;
            counts.unchained += checked.unchained;
            for (name, row) in shard {
                rows.push((name.as_str(), row));
                if let Some(names) = self.names.get(name) {
                    if arch == Arch::X86_64 {
                        row.count(&mut counts, names.len());
                    }
                    rows.extend(names.iter().map(|alias| (alias.as_str(), row)));
                }
            }
        }
        assert_eq!(rows.len(), expected, "missing residual stencil");
        shards::sort_unique(&mut rows);
        (rows, counts)
    }
}

fn guaranteed_exit((kind, entry, dst, a, b): library::HeapCode) -> bool {
    use library::{STAGED_REMAINDER, STORE_ROW};
    // Entry stores lack a Places proved_view for replacement and sentinel 0 is no direct array/object for addition.
    // Remainder's fast path admits only integer places, so a double operand always exits.
    (kind == STORE_ROW && entry) || (kind == STAGED_REMAINDER && library::any_double(dst, a, b))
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
                let number_fallback = kind == library::USHR && !library::holds_int(dst);
                write!(
                    out,
                    ", numeric::run::<{kind}, {double}, {spec}, {number_fallback}>(s, {dst}, {a}, {b})"
                )
            }
            Self::Heap(code) => emit_heap(out, code),
        }
        .unwrap();
    }
}

fn emit_heap(out: &mut impl Write, (kind, entry, dst, a, b): library::HeapCode) -> std::fmt::Result {
    match HeapRoot::of(kind) {
        HeapRoot::Heap => write!(out, ", heap_rows::run::<{kind}, {entry}, {dst}, {a}, {b}>(s)"),
        HeapRoot::IcRead => write!(out, ", ic_rows::run::<{kind}, {entry}, {dst}>(s)"),
        HeapRoot::IcStore => {
            let int = kind == library::IC_SET_INT_ROW;
            write!(out, ", ic_store_rows::run::<{int}, {entry}, {a}>(s)")
        }
        HeapRoot::Known => write!(out, ", known_rows::run::<{kind}, {entry}, {dst}, {a}>(s)"),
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

#[cfg(test)]
#[path = "instances/tests.rs"]
mod tests;
