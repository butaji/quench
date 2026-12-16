//! The supernode rules: what a supernode pattern means, which rows it instantiates and which
//! stencil symbols they are named by. Std-free apart from `Vec`/`BTreeSet`, and included by
//! path both by `build.rs` (`build/supernodes.rs` generates the list from it) and by
//! `supernodes.rs` (the library the planner reads). The list itself is data: `supernodes.txt`.
//! The short dataflow trees of existing rows that one stencil computes, the value between them
//! never touching memory (`stencil_row!`).
//!
//! A supernode is named by the miner's own pattern text (`quench-stencil-mine`,
//! `Pattern::render`: opcode names with the binary operator symbol, then the producer>consumer
//! links, e.g. `NumericMultiply(*) ; NumericAdd(+) [0>1]`), so the miner's `recommended` entries
//! and this list are one format. The miner's pattern does not say which operand of the consumer
//! reads the producer nor which operand places to build; those are the two fields added here
//! (`feeds`, `places`), which the miner's output must also carry to be copied in verbatim.
//!
//! Selection rule. A supernode belongs in the list (`supernodes.txt`) when its exact pattern text
//! is in the miner's recommended set (greedy by marginal dispatches saved over the corpus, the
//! sites of an earlier pick no longer counting) and its variant count (`variants`, which the
//! miner's `PlaceTable::variants` estimates) fits the budgets below. The evidence of each entry is
//! its row in the miner's JSON (`pattern`, `static_sites`, `dynamic`, `dispatches_saved`); an entry
//! whose row is absent or ranked below the budget line is removed, never kept for its own sake.
//! The library checks opcode names and the pair each pattern instantiates
//! against the runtime catalogs.
//!
//! Variants. Only int32 speculating rows over pinned registers (and an immediate) are built;
//! the place sets are the data below. A variant exists only where the stitcher can use it:
//! the value between the rows is a pinned register that no other place of the tile names (the
//! register allocator never gives a pin to two webs live together), and the rows read disjoint
//! hole roles (`roles`). A tile with no variant is planned as single rows.

/// The library mounted beside the rules: the build script's own, the lib's `numeric::library` (through `supernodes.rs`).
use super::library;
use library::*;
pub use library::Node;
use std::collections::BTreeSet;

/// The runtime's Number operator families, mounted by `library` (`vm/operations/number_rows.rs`): each operation's enum
/// names the operator symbols that denote it, which `operator_kinds` reads, so the symbols and the kinds have one definition.
use library::number_rows::{NumberArithmetic, NumberBitwise, NumberRelation, number_row_kinds};

/// Rows a supernode fuses (a chain: each row feeds the next).
pub const NODES: usize = 2;
/// Most supernodes the library holds, and most stencils they instantiate together: what the
/// offline stencil build can carry (the library without them is ~26k rows).
pub const MAX_SUPERNODES: usize = 8;
pub const MAX_VARIANTS: usize = 2500;

/// The operand slots of a row, and the hole role each is read through: the destination is role
/// 0, the first operand 1, the second 2 (`numeric.rs`, `heap_rows.rs`).
const ROLES: usize = 3;
/// The hole roles as bits of a role mask: the destination, the first operand and the second.
const DESTINATION_ROLE: u8 = 1 << 0;
const FIRST_ROLE: u8 = 1 << 1;
const SECOND_ROLE: u8 = 1 << 2;
const ALL_ROLES: u8 = DESTINATION_ROLE | FIRST_ROLE | SECOND_ROLE;
/// The separator of a pattern's labels, and the mark before its links.
pub(crate) const LABEL_SEPARATOR: &str = " ; ";
pub(crate) const LINKS_OPEN: &str = " [";
const LINKS_CLOSE: char = ']';
const LINK_SEPARATOR: char = ',';
const LINK_ARROW: char = '>';

/// The row family an opcode's label decodes to (`base_region/decode.rs`), named in the list's
/// `opcode` lines: a value operation (`Binary`, `NumericAdd`, ... with a non-compare operator), a
/// compare-and-branch (with a compare operator) or a dense element read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Value,
    Branch,
    Index,
}

impl Family {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "value" => Some(Family::Value),
            "branch" => Some(Family::Branch),
            "index" => Some(Family::Index),
            _ => None,
        }
    }
}

// Project the runtime's symbols directly to row codes, including aliases.
// Matching the operation keeps the mapping exhaustive when a family grows.
macro_rules! row_kinds {
    ($($operation:ident { $($variant:ident $code:ident),+ })+) => {
        fn kind_of(operator: &str) -> Option<u8> {
            $(for &op in $operation::ALL {
                if op.symbols().contains(&operator) {
                    return Some(match op { $($operation::$variant => $code),+ });
                }
            })+
            None
        }
    };
}
number_row_kinds!(row_kinds);

/// The kinds whose two operands may be exchanged without changing the result (`tile::oriented`).
pub const fn commutative(kind: u8) -> bool {
    matches!(kind, ADD | MUL | AND | OR | XOR | EQ | NE)
}

/// What a pattern node is: a Number row of a kind, or a heap row of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Number(u8),
    Heap(u8),
}

/// The operand of the consuming row that reads the producing row's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Operand {
    A,
    B,
}

impl Operand {
    /// The other operand of a two-operand row, which a commutative row exchanges.
    pub const fn other(self) -> Self {
        match self {
            Operand::A => Operand::B,
            Operand::B => Operand::A,
        }
    }
}

/// The places each operand of a row may take (library codes), and for a heap row whether its
/// array is the entry record's (`entry`: bit `false` and bit `true`, set where the row may be that).
#[derive(Clone, Copy)]
pub struct NodePlaces {
    pub dst: &'static [u8],
    pub a: &'static [u8],
    pub b: &'static [u8],
    pub entry: u8,
}

/// The generator owns the parsed feeds. Emitted rows borrow static slices.
pub struct Supernode<'a, F = &'a [Operand]> {
    /// The miner's pattern text.
    pub pattern: &'a str,
    /// Which operand of the second row the first row's result may feed. A commutative second
    /// row listing only `B` also serves a tile that feeds `A` (the stitcher exchanges them).
    pub feeds: F,
    /// Per row. The first row's destination is the value between the rows; the second row's
    /// place set for the fed operand is not used.
    pub places: [NodePlaces; NODES],
    /// The row of the miner's JSON this entry stands for.
    pub evidence: &'a str,
}

/// The int32 pins in order, from the one constant `INT_PINS` counts them by.
const fn int_pins<const N: usize>(with_imm: bool) -> [u8; N] {
    let mut list = [IMM; N];
    let mut i = 0;
    while i < INT_PINS as usize {
        list[i] = PIN + i as u8;
        i += 1;
    }
    if with_imm {
        list[INT_PINS as usize] = IMM;
    }
    list
}
const PINS: [u8; INT_PINS as usize] = int_pins::<{ INT_PINS as usize }>(false);
const PINS_OR_IMM: [u8; INT_PINS as usize + 1] = int_pins::<{ INT_PINS as usize + 1 }>(true);
const IGNORED: [u8; 1] = [MEM];
/// The `entry` bit of a row whose array is not (`0`) or is (`1`) the entry record's.
const fn entry_bit(entry: bool) -> u8 {
    1 << entry as u8
}
const NO_ENTRY: u8 = entry_bit(false);
const BOTH_ENTRIES: u8 = entry_bit(false) | entry_bit(true);

/// An int32 arithmetic or bitwise row over pins, its second operand maybe an immediate.
pub const VALUE_FIRST: NodePlaces = NodePlaces {
    dst: &PINS,
    a: &PINS,
    b: &PINS_OR_IMM,
    entry: NO_ENTRY,
};
/// A dense element read: the array's place is the library's, the index a pin.
pub const INDEX_FIRST: NodePlaces = NodePlaces {
    dst: &PINS,
    a: &IGNORED,
    b: &PINS,
    entry: BOTH_ENTRIES,
};
pub const VALUE_SECOND: NodePlaces = NodePlaces {
    dst: &PINS,
    a: &PINS,
    b: &PINS,
    entry: NO_ENTRY,
};
/// A compare-and-branch writes nothing.
pub const BRANCH_SECOND: NodePlaces = NodePlaces {
    dst: &IGNORED,
    a: &PINS,
    b: &PINS,
    entry: NO_ENTRY,
};

/// The place set a list line names (`supernodes.txt`), or `None` for a name the rules do not define.
pub fn place_class(name: &str) -> Option<NodePlaces> {
    match name {
        "VALUE_FIRST" => Some(VALUE_FIRST),
        "INDEX_FIRST" => Some(INDEX_FIRST),
        "VALUE_SECOND" => Some(VALUE_SECOND),
        "BRANCH_SECOND" => Some(BRANCH_SECOND),
        _ => None,
    }
}

/// The operands a list line's `feeds` field names (`A`, `B` or `A,B`), `None` if it names none or another.
pub fn feeds_of(text: &str) -> Option<Vec<Operand>> {
    let feeds = text
        .split(',')
        .map(|name| match name.trim() {
            "A" => Some(Operand::A),
            "B" => Some(Operand::B),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!feeds.is_empty()).then_some(feeds)
}

/// A validated chain. Its links are implicit in row order.
pub type Shape = [Key; NODES];

/// The opcode name of one rendered label: `Name` or `Name(operator)`.
pub fn opcode_of_label(label: &str) -> &str {
    label.split_once('(').map_or(label, |(name, _)| name)
}

/// Resolve each label once. The generator retains its row, the runtime needs only the key.
pub(crate) fn parse_with<R>(
    pattern: &str,
    resolve: impl Fn(&str) -> Option<(Family, R)>,
) -> Option<(Shape, [R; NODES])> {
    let (labels, links) = pattern.rsplit_once(LINKS_OPEN)?;
    let mut links = links.strip_suffix(LINKS_CLOSE)?.split(LINK_SEPARATOR).filter(|s| !s.is_empty());
    if link_of(links.next()?)? != (0, 1) || links.next().is_some() {
        return None;
    }
    let mut labels = labels.split(LABEL_SEPARATOR).map(|label| {
        let name = opcode_of_label(label);
        let operator = match &label[name.len()..] {
            "" => None,
            suffix => Some(suffix[1..].strip_suffix(')')?),
        };
        let (family, row) = resolve(name)?;
        let key = match (family, operator) {
            (Family::Index, None) => Key::Heap(INDEX_ROW),
            (Family::Branch, Some(op)) => Key::Number(kind_of(op).filter(|&kind| is_compare(kind))?),
            (Family::Value, Some(op)) => Key::Number(kind_of(op).filter(|&kind| !is_compare(kind))?),
            _ => return None,
        };
        Some((key, row))
    });
    let (a, first) = labels.next()??;
    let (b, second) = labels.next()??;
    labels.next().is_none().then_some(([a, b], [first, second]))
}

fn link_of(text: &str) -> Option<(usize, usize)> {
    let (producer, consumer) = text.split_once(LINK_ARROW)?;
    Some((producer.parse().ok()?, consumer.parse().ok()?))
}

/// The shape of a miner pattern text under the opcode `families`; `None` for a pattern the library
/// cannot build (an opcode with no family, an op or operator it has no row for, or not a chain of
/// `NODES` rows).
pub fn parse(pattern: &str, families: &[(&str, Family)]) -> Option<Shape> {
    parse_with(pattern, |name| {
        families.iter().find(|(opcode, _)| *opcode == name).map(|&(_, family)| (family, ()))
    }).map(|(shape, _)| shape)
}

/// The hole roles a row reads through, as a bit mask: a place below `PIN` is a frame slot, an
/// immediate or a constant, which its hole supplies.
pub fn roles(node: &Node) -> u8 {
    let (used, places) = match *node {
        Node::Number((kind, dst, a, b, _)) => (read_roles(kind), [dst, a, b]),
        Node::Heap((_, _, dst, a, b)) => (ALL_ROLES, [dst, a, b]),
    };
    (0..ROLES)
        .filter(|&role| used >> role & 1 != 0 && places[role] < PIN)
        .fold(0, |mask, role| mask | 1 << role)
}

/// Which of (destination, first, second) a Number kind reads or writes, as a role mask.
fn read_roles(kind: u8) -> u8 {
    match kind {
        _ if is_compare(kind) || kind == BIT_TEST => FIRST_ROLE | SECOND_ROLE,
        NULLISH_EQ | NULLISH_NE | BOOL_TRUE | BOOL_FALSE => FIRST_ROLE,
        _ if is_copy(kind) => DESTINATION_ROLE | FIRST_ROLE,
        _ => ALL_ROLES,
    }
}

/// Places available to operands other than the pin joining the rows.
fn available(places: &[u8], pin: u8) -> impl Iterator<Item = u8> {
    places.iter().copied().filter(move |&place| place != pin)
}

/// Canonicalize each producer once for all consumers of its result.
fn producers(head: Key, first: NodePlaces, pin: u8, rows: &mut Vec<(Node, u8)>) {
    rows.clear();
    for entry in [false, true] {
        if first.entry & entry_bit(entry) == 0 {
            continue;
        }
        for a in available(first.a, pin) {
            for b in available(first.b, pin) {
                let row = match head {
                    Key::Number(op) => Node::Number(canonical((op, pin, a, b, true))),
                    Key::Heap(op) => Node::Heap(heap_canonical((op, entry, pin, a, b))),
                };
                rows.push((row, roles(&row)));
            }
        }
    }
}

/// Bind the shared pin before choosing places. The two rows can then
/// compose exactly when their hole roles are disjoint.
fn compose(
    found: &mut BTreeSet<[Node; NODES]>,
    node: &Supernode<'_, impl AsRef<[Operand]>>,
    [head, tail]: Shape,
) {
    let Key::Number(kind) = tail else { return };
    let [first, second] = node.places;
    let mut rows = Vec::new();
    for &pin in first.dst {
        producers(head, first, pin, &mut rows);
        for &feed in node.feeds.as_ref() {
            let others = if feed == Operand::A { second.b } else { second.a };
            for other in available(others, pin) {
                let (a, b) = match feed {
                    Operand::A => (pin, other),
                    Operand::B => (other, pin),
                };
                for dst in available(second.dst, pin) {
                    let consumer = Node::Number(canonical((kind, dst, a, b, true)));
                    let used = roles(&consumer);
                    for &(producer, occupied) in &rows {
                        if occupied & used == 0 {
                            found.insert([producer, consumer]);
                        }
                    }
                }
            }
        }
    }
}

/// Every row pair a supernode instantiates.
pub fn variants(supernode: &Supernode<'_, impl AsRef<[Operand]>>, shape: &Shape) -> BTreeSet<[Node; NODES]> {
    let mut found = BTreeSet::new();
    compose(&mut found, supernode, *shape);
    found
}

/// Every supernode stencil the list holds, once.
pub fn instances(entries: &[(Supernode<'_, impl AsRef<[Operand]>>, Shape)]) -> Vec<[Node; NODES]> {
    let mut found = BTreeSet::new();
    for (node, shape) in entries {
        compose(&mut found, node, *shape);
    }
    found.into_iter().collect()
}

/// Single rows keep their library symbol. Compositions name the ordered rows.
pub fn write_name(out: &mut impl std::fmt::Write, nodes: &[Node]) {
    if nodes.len() != 1 {
        out.write_str("s__").unwrap();
    }
    for (index, node) in nodes.iter().enumerate() {
        if index != 0 {
            out.write_str("__").unwrap();
        }
        node.write_symbol(out);
    }
}

pub fn name(nodes: &[Node]) -> String {
    let mut out = String::with_capacity("s__".len() + nodes.len() * (Node::MAX_NAME + "__".len()));
    write_name(&mut out, nodes);
    out
}
