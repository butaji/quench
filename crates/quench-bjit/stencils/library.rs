//! Which Number rows the library holds, as codes (the constants of `codes.rs`): the one
//! definition `build.rs` generates the stencils from and the runtime looks rows up by. A row
//! outside it has no stencil, and a region that needs one is declined like any other row the
//! library lacks.

#[path = "codes.rs"]
mod codes;
/// The heap rows' names (`row_names.rs`), mounted beside the library by the lib and the build script.
pub use super::row_names::*;
pub use codes::*;

/// The runtime's Number operator families, mounted once for the library and the rules beside it
/// (`supernode_rules.rs`): the families' kinds are the kinds the products are built from.
#[allow(unused_imports, dead_code)] // The lib and the build read the operator tables alone.
#[path = "../../quench-runtime/src/vm/operations/number_rows.rs"]
pub(crate) mod number_rows;
use number_rows::{NumberArithmetic, NumberBitwise, NumberRelation, number_row_kinds};

use std::collections::BTreeSet;
use std::fmt::Write;

/// The kinds of one Number operation family, in the table's order.
trait FamilyKinds {
    const KINDS: &'static [u8];
}

macro_rules! family_kinds {
    ($($operation:ident { $($variant:ident $code:ident),+ })+) => {
        $(impl FamilyKinds for $operation {
            const KINDS: &'static [u8] = &[$($code),+];
        })+
    };
}
number_row_kinds!(family_kinds);

/// A row as codes: kind, destination, operands, speculate.
pub type Code = (u8, u8, u8, u8, bool);

/// The operands a kind reads, the others fixed to `MEM`.
fn read_operands(kind: u8, dst: u8, a: u8, b: u8) -> (u8, u8, u8) {
    match kind {
        _ if is_copy(kind) => (dst, a, MEM),
        _ if is_compare(kind) => (MEM, a, b),
        JUMP | JUMP_POLL | JUMP_WATCH | POLL | POLL_COUNT | TAG_INIT => (MEM, MEM, MEM),
        COUNTED_STEP => (dst, MEM, MEM),
        GUARD | UNBOX | UNBOX_INT | NOT | NOT_NF | NEG | CLZ32 | MATH_FIRST..=MATH_LAST => (dst, a, MEM),
        JUMP_TRUE | JUMP_FALSE | JUMP_TRUE_NF | JUMP_FALSE_NF | SPILL => (MEM, a, MEM),
        BIT_TEST => (MEM, a, b),
        NULLISH_EQ | NULLISH_NE | BOOL_TRUE | BOOL_FALSE => (MEM, a, MEM),
        _ => (dst, a, b),
    }
}

/// Bitwise operations consume even a pinned double through ToInt32.
pub(crate) fn double_row(kind: u8, [d, a, b]: [u8; 3]) -> bool {
    kind <= NE && !is_bitwise(kind) && any_double(d, a, b)
}

/// Whether the row speculates: double rows never do (a bitwise row reading a pinned double
/// still speculates its int32 side), a copy or control row always does.
fn speculates(kind: u8, places: [u8; 3], spec: bool) -> bool {
    if double_row(kind, places) {
        false
    } else if is_copy(kind) || (kind >= JUMP && !matches!(kind, EXACT_ADD..=EXACT_MUL)) {
        true
    } else {
        spec
    }
}

/// The row whose stencil computes `code`: operands and speculation a row ignores are fixed.
pub fn canonical((kind, dst, a, b, spec): Code) -> Code {
    // The operands a kind ignores are fixed first, so the float test sees only the ones it reads.
    let (dst, a, b) = read_operands(kind, dst, a, b);
    let (a, b) = if commutes(kind) && a > b {
        (b, a)
    } else {
        (a, b)
    };
    (kind, dst, a, b, speculates(kind, [dst, a, b], spec))
}

/// A row as codes: the library's `Code` or `HeapCode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Number(Code),
    Heap(HeapCode),
}

impl Node {
    // One discriminator, four byte fields and a flag, separated by underscores.
    pub(super) const MAX_NAME: usize = "n_255_255_255_255_1".len();

    pub(super) fn write_symbol(self, out: &mut String) {
        match self {
            Self::Number((kind, dst, a, b, spec)) =>
                write!(out, "n_{kind}_{dst}_{a}_{b}_{}", u8::from(spec)),
            Self::Heap((heap, entry, dst, a, b)) =>
                write!(out, "h_{heap}_{}_{dst}_{a}_{b}", u8::from(entry)),
        }.unwrap();
    }

    fn symbol(self) -> String {
        let mut out = String::with_capacity(Self::MAX_NAME);
        self.write_symbol(&mut out);
        out
    }
}

/// The name of a row's stencil symbol.
pub fn name(code: Code) -> String {
    Node::Number(code).symbol()
}

/// The places an operand or destination may be in.
struct Places {
    ints_dst: Vec<u8>,
    ints_src: Vec<u8>,
    floats_dst: Vec<u8>,
    floats_src: Vec<u8>,
    floats_pins: Vec<u8>,
}

fn int_pins() -> impl Iterator<Item = u8> {
    PIN..PIN + INT_PINS
}

fn double_pins() -> impl Iterator<Item = u8> {
    PINF..PINF + DOUBLE_PINS
}

impl Places {
    fn all() -> Places {
        Places {
            ints_dst: [MEM, MEMINT].into_iter().chain(int_pins()).collect(),
            ints_src: [MEM, MEMINT, CONST, IMM]
                .into_iter()
                .chain(int_pins())
                .collect(),
            floats_dst: double_pins().chain([MEM]).collect(),
            floats_src: [MEM, CONST, MEMINT]
                .into_iter()
                .chain(int_pins())
                .chain(double_pins())
                .collect(),
            floats_pins: double_pins().collect(),
        }
    }
}

/// A bitwise row reads a pinned double as its ToInt32 (`x | 0`): either operand may be one.
fn bitwise_over_doubles(places: &Places, rows: &mut BTreeSet<Code>) {
    for &kind in NumberBitwise::KINDS {
        for &dst in &places.ints_dst {
            let sources = || places.ints_src.iter().chain(&places.floats_pins);
            for (a, b) in sources().flat_map(|&a| sources().map(move |&b| (a, b))) {
                if a >= PINF || b >= PINF {
                    rows.insert(canonical((kind, dst, a, b, true)));
                    // A general row (an int32 speculation that failed) writes a frame word.
                    rows.insert(canonical((kind, MEM, a, b, false)));
                }
            }
        }
    }
}

/// Every kind in `kinds` over every destination and operand pair from `dsts` and `srcs`.
fn product(rows: &mut BTreeSet<Code>, kinds: &[u8], dsts: &[u8], srcs: &[u8], specs: &[bool]) {
    for &kind in kinds {
        for &dst in dsts {
            for (&a, &b) in srcs.iter().flat_map(|a| srcs.iter().map(move |b| (a, b))) {
                rows.extend(specs.iter().map(|&spec| canonical((kind, dst, a, b, spec))));
            }
        }
    }
}

/// The arithmetic, bitwise, compare and copy rows over ints and over doubles. The arithmetic, bitwise and
/// compare kinds are the runtime's `number_row_kinds!` families; an int32 row never divides (`Divide`
/// has a double result), so the int arithmetic is the family but `DIV`.
fn products(places: &Places, rows: &mut BTreeSet<Code>) {
    let copy: Vec<u8> = (MOVE..=COPY).collect();
    int_products(places, rows, &copy);
    double_products(places, rows, &copy);
}

/// The int32 rows of [`products`]: arithmetic, bitwise, compare, copy, `REM` and `IMUL`.
fn int_products(places: &Places, rows: &mut BTreeSet<Code>, copy: &[u8]) {
    let int_arith: Vec<u8> = NumberArithmetic::KINDS
        .iter()
        .copied()
        .filter(|&kind| kind != DIV)
        .collect();
    let int_kinds: [&[u8]; 8] = [
        &int_arith,
        NumberBitwise::KINDS,
        NumberRelation::KINDS,
        copy,
        &[REM],
        &[IMUL],
        &[EXACT_ADD, EXACT_SUB, EXACT_MUL],
        &[FLOOR_REM],
    ];
    for kinds in int_kinds {
        product(
            rows,
            kinds,
            &places.ints_dst,
            &places.ints_src,
            &[true, false],
        );
    }
}

/// The double rows of [`products`]: arithmetic, compare, copy, `MIN` and `MAX`.
fn double_products(places: &Places, rows: &mut BTreeSet<Code>, copy: &[u8]) {
    let double_kinds: [&[u8]; 4] = [
        NumberArithmetic::KINDS,
        NumberRelation::KINDS,
        copy,
        &[MIN, MAX],
    ];
    for kinds in double_kinds {
        product(
            rows,
            kinds,
            &places.floats_dst,
            &places.floats_src,
            &[false],
        );
    }
}

/// The int32 `+` and `-` the planner proved exact (`ADD_NO_OVERFLOW`, `SUB_NO_OVERFLOW`): int operands and an int
/// destination only, always speculating, as no overflow leaves them.
fn exact_arithmetic(places: &Places, rows: &mut BTreeSet<Code>) {
    product(
        rows,
        &[ADD_NO_OVERFLOW, SUB_NO_OVERFLOW],
        &places.ints_dst,
        &places.ints_src,
        &[true],
    );
}

/// Jumps, entry tagging, guards and spills (of a pinned double to a canonical word, of a pinned
/// int32 back to a tagged int word).
fn control(places: &Places, rows: &mut BTreeSet<Code>) {
    for kind in [JUMP, JUMP_POLL, JUMP_WATCH, POLL, POLL_COUNT, TAG_INIT] {
        rows.insert(canonical((kind, MEM, MEM, MEM, true)));
    }
    for &dst in places.floats_dst.iter().chain(&places.ints_dst) {
        rows.insert(canonical((GUARD, dst, MEM, MEM, true)));
    }
    for dst in int_pins() {
        rows.insert(canonical((UNBOX_INT, dst, MEM, MEM, true)));
    }
    for dst in [MEM].into_iter().chain(int_pins()) {
        rows.insert(canonical((COUNTED_STEP, dst, MEM, MEM, true)));
    }
    for dst in double_pins() {
        rows.insert(canonical((UNBOX, dst, MEM, MEM, true)));
    }
    for a in int_pins().chain(double_pins()) {
        rows.insert(canonical((SPILL, MEM, a, MEM, true)));
    }
}

/// The jumps and logical negations over every operand a truthiness is read from.
fn truthiness_jumps(rows: &mut BTreeSet<Code>) {
    let tested: Vec<u8> = [MEM, MEMINT]
        .into_iter()
        .chain(int_pins())
        .chain(double_pins())
        .collect();
    for &a in &tested {
        for kind in [JUMP_TRUE, JUMP_FALSE, NOT, JUMP_TRUE_NF, JUMP_FALSE_NF, NOT_NF] {
            rows.insert(canonical((kind, MEM, a, MEM, true)));
        }
    }
}

/// The truthiness jumps over every operand a truthiness is read from, the logical negation into
/// a frame slot, and the Number negation over every destination.
fn truthiness(places: &Places, rows: &mut BTreeSet<Code>) {
    truthiness_jumps(rows);
    let dsts: Vec<u8> = places
        .ints_dst
        .iter()
        .chain(&places.floats_dst)
        .copied()
        .collect();
    let srcs: Vec<u8> = places
        .ints_src
        .iter()
        .copied()
        .chain(double_pins())
        .collect();
    product(
        rows,
        &[NEG, SQRT, FLOOR, CEIL, TRUNC, ABS, ROUND, FROUND, SIGN],
        &dsts,
        &srcs,
        &[true],
    );
    // `Math.clz32` writes an int32 (0..=32) to an int destination, from an int32 or a Number.
    for &dst in &places.ints_dst {
        rows.extend(srcs.iter().map(|&a| canonical((CLZ32, dst, a, MEM, true))));
    }
}

/// The jumps a staged compare names with no Number relation: `if (a & b)` over the int32 and Number operands a
/// bitwise row reads, and the nullish and identity tests over every operand a truthiness is read from.
fn tests(places: &Places, rows: &mut BTreeSet<Code>) {
    let bit_operands: Vec<u8> = places
        .ints_src
        .iter()
        .copied()
        .chain(double_pins())
        .collect();
    product(rows, &[BIT_TEST], &[MEM], &bit_operands, &[true]);
    let tested: Vec<u8> = [MEM, MEMINT]
        .into_iter()
        .chain(int_pins())
        .chain(double_pins())
        .collect();
    for &a in &tested {
        rows.extend(
            [NULLISH_EQ, NULLISH_NE, BOOL_TRUE, BOOL_FALSE]
                .map(|kind| canonical((kind, MEM, a, MEM, true))),
        );
    }
}

/// `switch`'s case slot (`INT_CASE`): an int destination and int operand, the minimum as the immediate.
fn int_case(places: &Places, rows: &mut BTreeSet<Code>) {
    for &dst in &places.ints_dst {
        for &a in &places.ints_src {
            rows.insert(canonical((INT_CASE, dst, a, IMM, true)));
        }
    }
}

/// Every row the library holds, canonical, once.
pub fn library() -> Vec<Code> {
    let places = Places::all();
    let mut rows = BTreeSet::new();
    bitwise_over_doubles(&places, &mut rows);
    products(&places, &mut rows);
    exact_arithmetic(&places, &mut rows);
    control(&places, &mut rows);
    int_case(&places, &mut rows);
    truthiness(&places, &mut rows);
    tests(&places, &mut rows);
    rows.into_iter().collect()
}

/// A heap row as codes: the heap operation (`heap_rows.rs`), entry-record variant, destination
/// and the two operand places.
pub type HeapCode = (u8, bool, u8, u8, u8);

impl Slot {
    /// The places the slot ranges over.
    fn set(self, places: &Places) -> Vec<u8> {
        match self {
            Slot::Unread => vec![MEM],
            Slot::Dst => places
                .ints_dst
                .iter()
                .copied()
                .chain(double_pins())
                .collect(),
            Slot::Float => places.floats_dst.clone(),
            Slot::Src => places
                .ints_src
                .iter()
                .copied()
                .chain(double_pins())
                .collect(),
        }
    }
}

/// Whether a heap code has a row: the typed kinds of `NON_NATIVE_KINDS` have none.
fn has_row(heap: u8) -> bool {
    let typed = |first: u8| heap.checked_sub(first).filter(|&kind| kind < TYPED_KINDS);
    match typed(TYPED_INDEX_ROW).or_else(|| typed(TYPED_STORE_ROW)) {
        Some(kind) => !NON_NATIVE_KINDS.contains(&kind),
        None => true,
    }
}

/// The uses of a heap code's row (`row_catalog.rs`): a code no catalog row names reads nothing.
fn heap_uses(heap: u8) -> Uses {
    let unread = Uses {
        entry: Entry::Never,
        dst: Slot::Unread,
        a: Slot::Unread,
        b: Slot::Unread,
    };
    HEAP_TABLES
        .iter()
        .flat_map(|table| table.iter())
        .find(|(first, count, _)| (*first..*first + *count).contains(&heap))
        .map_or(unread, |(_, _, row)| *row)
}

/// The heap row whose stencil computes `code`: the places a row ignores are fixed.
pub fn heap_canonical((heap, entry, dst, a, b): HeapCode) -> HeapCode {
    let row = heap_uses(heap);
    let entry = match row.entry {
        Entry::Never => false,
        Entry::Kept => entry,
        Entry::Always => true,
    };
    let read = |slot: Slot, place: u8| {
        if matches!(slot, Slot::Unread) {
            MEM
        } else {
            place
        }
    };
    (
        heap,
        entry,
        read(row.dst, dst),
        read(row.a, a),
        read(row.b, b),
    )
}

/// The name of a heap row's stencil symbol.
pub fn heap_name(code: HeapCode) -> String {
    Node::Heap(code).symbol()
}

/// Every heap row the library holds, canonical, once: each group's rows over both entry flags and every
/// combination of the places its operands range over (`heap_canonical` folds the ones a row ignores).
pub fn heap_library() -> Vec<HeapCode> {
    let places = Places::all();
    let mut rows = BTreeSet::new();
    for table in HEAP_TABLES {
        for &(first, count, row) in table.iter() {
            let (dst_set, a_set, b_set) =
                (row.dst.set(&places), row.a.set(&places), row.b.set(&places));
            for heap in (first..first + count).filter(|&heap| has_row(heap)) {
                for entry in [false, true] {
                    for &dst in &dst_set {
                        for &a in &a_set {
                            for &b in &b_set {
                                rows.insert(heap_canonical((heap, entry, dst, a, b)));
                            }
                        }
                    }
                }
            }
        }
    }
    rows.into_iter().collect()
}
