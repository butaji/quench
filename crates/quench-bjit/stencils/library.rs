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

/// Project either a single request or the generator's operand domains.
/// An unread place has one choice, the frame slot.
#[inline]
fn read_operands<T: Copy>(kind: u8, dst: T, a: T, b: T, mem: T) -> (T, T, T) {
    match kind {
        _ if is_copy(kind) => (dst, a, mem),
        _ if is_compare(kind) => (mem, a, b),
        JUMP | JUMP_POLL | JUMP_WATCH | POLL | POLL_COUNT | TAG_INIT | COUNTED_PREP => (mem, mem, mem),
        COUNTED_STEP => (dst, mem, mem),
        GUARD | UNBOX | UNBOX_INT | NOT | NOT_NF | NEG | EXACT_NEG
        | EXACT_SQRT | EXACT_FLOOR | EXACT_CEIL | EXACT_ABS | CLZ32 | MATH_FIRST..=MATH_LAST => {
            (dst, a, mem)
        }
        JUMP_TRUE | JUMP_FALSE | JUMP_TRUE_NF | JUMP_FALSE_NF | SPILL => (mem, a, mem),
        BIT_TEST => (mem, a, b),
        NULLISH_EQ..=BOOL_FALSE => (mem, a, mem),
        _ => (dst, a, b),
    }
}

/// Bitwise operations consume even a pinned double through ToInt32.
pub(crate) fn double_row(kind: u8, [d, a, b]: [u8; 3]) -> bool {
    kind <= NE && !is_bitwise(kind) && any_double(d, a, b)
}

/// Whether the row speculates: double rows and exact-float outputs never do; exact-value rows honor `spec`.
fn speculates(kind: u8, places: [u8; 3], spec: bool) -> bool {
    let exact_value = matches!(
        kind,
        EXACT_ADD..=EXACT_MUL | EXACT_NEG | EXACT_ABS | EXACT_MIN | EXACT_MAX
    );
    if double_row(kind, places)
        || matches!(kind, EXACT_DIV | EXACT_SQRT)
        || (exact_value && any_double(places[0], places[1], places[2]))
    {
        false
    } else if is_copy(kind) || (kind >= JUMP && !exact_value) {
        true
    } else {
        spec
    }
}

/// The row whose stencil computes `code`: operands and speculation a row ignores are fixed.
pub fn canonical((kind, dst, a, b, spec): Code) -> Code {
    // The operands a kind ignores are fixed first, so the float test sees only the ones it reads.
    let (dst, a, b) = read_operands(kind, dst, a, b, MEM);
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

    pub(super) fn write_symbol(self, out: &mut impl Write) {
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
    dst: Vec<u8>,
    src: Vec<u8>,
}

fn int_pins() -> impl Iterator<Item = u8> {
    PIN..PIN + INT_PINS
}

fn double_pins() -> impl Iterator<Item = u8> {
    PINF..PINF + DOUBLE_PINS
}

impl Places {
    fn all() -> Places {
        let ints_dst: Vec<_> = [MEM, MEMINT].into_iter().chain(int_pins()).collect();
        let ints_src: Vec<_> = [MEM, MEMINT, CONST, IMM].into_iter().chain(int_pins()).collect();
        Places {
            dst: ints_dst.iter().copied().chain(double_pins()).collect(),
            src: ints_src.iter().copied().chain(double_pins()).collect(),
            ints_dst,
            ints_src,
            floats_dst: [MEM].into_iter().chain(double_pins()).collect(),
            floats_src: [MEM, CONST, MEMINT]
                .into_iter()
                .chain(int_pins())
                .chain(double_pins())
                .collect(),
        }
    }
}

/// Products overlap. For each (kind, destination, left), a bit records
/// each (right, speculation) pair in the same order as the Code tuple.
const PLACES: usize = PLACE_CODE_COUNT as usize;
const FLAGS: u8 = 2;
const _: () = assert!(PLACES * FLAGS as usize <= u32::BITS as usize);

#[derive(Default)]
struct Rows(Vec<[[u32; PLACES]; PLACES]>);

impl Rows {
    fn insert(&mut self, (kind, dst, a, b, spec): Code) {
        let index = usize::from(kind);
        if index >= self.0.len() {
            self.0.resize(index + 1, [[0; PLACES]; PLACES]);
        }
        self.0[index][usize::from(dst)][usize::from(a)] |= 1 << (FLAGS * b + u8::from(spec));
    }

    fn codes(self) -> Vec<Code> {
        let mut rows = Vec::new();
        for (kind, destinations) in self.0.iter().enumerate() {
            for (dst, sources) in destinations.iter().enumerate() {
                for (a, &mask) in sources.iter().enumerate() {
                    let mut rest = mask;
                    while rest != 0 {
                        let bit = rest.trailing_zeros() as u8;
                        rows.push((kind as u8, dst as u8, a as u8, bit / FLAGS, bit % FLAGS != 0));
                        rest &= rest - 1;
                    }
                }
            }
        }
        rows
    }
}

/// Every kind in `kinds` over every destination and operand pair from `dsts` and `srcs`.
fn product(rows: &mut Rows, kinds: &[u8], dsts: &[u8], srcs: &[u8], specs: &[bool]) {
    for &kind in kinds {
        let symmetric = commutes(kind);
        let (destinations, left, right) = read_operands(kind, dsts, srcs, srcs, &[MEM]);
        for &dst in destinations {
            for &a in left {
                for &b in right {
                    if symmetric && a > b {
                        continue;
                    }
                    for &spec in specs {
                        rows.insert((kind, dst, a, b, speculates(kind, [dst, a, b], spec)));
                    }
                }
            }
        }
    }
}

/// The arithmetic, bitwise, compare and copy rows over ints and over doubles. The arithmetic, bitwise and
/// compare kinds are the runtime's `number_row_kinds!` families; an int32 row never divides (`Divide`
/// has a double result), so the int arithmetic is the family but `DIV`.
fn products(places: &Places, rows: &mut Rows) {
    let copy = [MOVE, COPY];
    int_products(places, rows, &copy);
    double_products(places, rows, &copy);
}

/// The int32 rows of [`products`]: arithmetic, bitwise, compare, copy, `REM` and `IMUL`.
fn int_products(places: &Places, rows: &mut Rows, copy: &[u8]) {
    let int_arith: Vec<u8> = NumberArithmetic::KINDS
        .iter()
        .copied()
        .filter(|&kind| kind != DIV)
        .collect();
    // Bitwise rows accept pinned doubles via ToInt32. A general row over
    // those operands always writes a frame word.
    let bitwise = NumberBitwise::KINDS;
    product(rows, bitwise, &places.ints_dst, &places.src, &[true]);
    product(rows, bitwise, &[MEM], &places.src, &[false]);
    product(rows, bitwise, &places.ints_dst, &places.ints_src, &[false]);
    product(rows, &[EXACT_AND, EXACT_OR, EXACT_XOR, EXACT_SHL, EXACT_SHR], &places.ints_dst, &places.ints_src, &[true]);
    let int_kinds: &[&[u8]] = &[
        &int_arith, NumberRelation::KINDS, copy, &[REM, IMUL],
        &[EXACT_ADD, EXACT_SUB, EXACT_MUL], &[FLOOR_REM],
    ];
    for &kinds in int_kinds { product(rows, kinds, &places.ints_dst, &places.ints_src, &[true, false]); }
    product(rows, &[EXACT_ADD, EXACT_SUB, EXACT_MUL, EXACT_DIV], &[MEM], &places.src, &[false]);
}

/// The double rows of [`products`]: arithmetic, compare, copy, `MIN` and `MAX`.
fn double_products(places: &Places, rows: &mut Rows, copy: &[u8]) {
    let double_kinds: &[&[u8]] = &[
        NumberArithmetic::KINDS,
        NumberRelation::KINDS,
        copy,
        &[MIN, MAX],
    ];
    for &kinds in double_kinds {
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
fn exact_arithmetic(places: &Places, rows: &mut Rows) {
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
fn control(places: &Places, rows: &mut Rows) {
    for kind in [JUMP, JUMP_POLL, JUMP_WATCH, POLL, POLL_COUNT, TAG_INIT, COUNTED_PREP] {
        rows.insert(canonical((kind, MEM, MEM, MEM, true)));
    }
    for &dst in &places.dst {
        rows.insert(canonical((GUARD, dst, MEM, MEM, true)));
    }
    for dst in int_pins() {
        rows.insert(canonical((UNBOX_INT, dst, MEM, MEM, true)));
    }
    for dst in [MEM, MEMINT].into_iter().chain(int_pins()) {
        rows.insert(canonical((COUNTED_STEP, dst, MEM, MEM, true)));
    }
    for dst in double_pins() {
        rows.insert(canonical((UNBOX, dst, MEM, MEM, true)));
    }
    for a in int_pins().chain(double_pins()) {
        rows.insert(canonical((SPILL, MEM, a, MEM, true)));
    }
}

/// The truthiness jumps over every operand a truthiness is read from, the logical negation into
/// a frame slot, and the Number negation over every destination.
fn truthiness(places: &Places, rows: &mut Rows) {
    product(
        rows,
        &[JUMP_TRUE, JUMP_FALSE, NOT, JUMP_TRUE_NF, JUMP_FALSE_NF, NOT_NF],
        &[MEM],
        &places.dst,
        &[true],
    );
    product(rows, &[NEG, SQRT, FLOOR, CEIL, TRUNC, ABS, ROUND, FROUND, SIGN], &places.dst, &places.src, &[true]);
    // `Math.clz32` writes an int32 (0..=32) to an int destination, from an int32 or a Number.
    product(rows, &[CLZ32], &places.ints_dst, &places.src, &[true]);
    product(rows, &[EXACT_NEG], &places.ints_dst, &places.ints_src, &[true]);
    product(rows, &[EXACT_NEG], &[MEM], &places.src, &[false]);
}

fn exact_math(places: &Places, rows: &mut Rows) {
    product(rows, &[EXACT_SQRT], &[MEM], &places.src, &[false]);
    product(rows, &[EXACT_FLOOR, EXACT_CEIL], &places.ints_dst, &places.src, &[true]);
    product(rows, &[EXACT_ABS, EXACT_MIN, EXACT_MAX], &places.ints_dst, &places.ints_src, &[true]);
    product(rows, &[EXACT_ABS, EXACT_MIN, EXACT_MAX], &[MEM], &places.src, &[false]);
}

/// Bitwise tests read either Number place. Identity tests read a truthiness operand.
fn tests(places: &Places, rows: &mut Rows) {
    product(rows, &[BIT_TEST], &[MEM], &places.src, &[true]);
    for kind in NULLISH_EQ..=BOOL_FALSE {
        product(rows, &[kind], &[MEM], &places.dst, &[true]);
    }
}

/// `switch`'s case slot (`INT_CASE`): an int destination and int operand, the minimum as the immediate.
fn int_case(places: &Places, rows: &mut Rows) {
    for &dst in &places.ints_dst {
        for &a in &places.ints_src {
            rows.insert(canonical((INT_CASE, dst, a, IMM, true)));
        }
    }
}

/// Every row the library holds, canonical, once.
pub fn library() -> Vec<Code> {
    let places = Places::all();
    let mut rows = Rows::default();
    products(&places, &mut rows);
    exact_arithmetic(&places, &mut rows);
    exact_math(&places, &mut rows);
    control(&places, &mut rows);
    int_case(&places, &mut rows);
    truthiness(&places, &mut rows);
    tests(&places, &mut rows);
    rows.codes()
}

/// A heap row as codes: the heap operation (`heap_rows.rs`), entry-record variant, destination
/// and the two operand places.
pub type HeapCode = (u8, bool, u8, u8, u8);

impl Slot {
    fn set(self, places: &Places) -> &[u8] {
        match self {
            Slot::Unread => &[MEM],
            Slot::Dst => &places.dst,
            Slot::Float => &places.floats_dst,
            Slot::Src => &places.src,
        }
    }
}

impl Entry {
    /// Select a site's flag or its set of possible flags by the same policy.
    #[inline]
    fn select<T>(self, never: T, kept: T, always: T) -> T {
        match self {
            Self::Never => never,
            Self::Kept => kept,
            Self::Always => always,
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
    let entry = row.entry.select(false, entry, true);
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

/// Catalog ranges, entry flags and place domains are already in code order.
/// Expand only the dimensions the row reads, so every tuple occurs once.
pub fn heap_library() -> Vec<HeapCode> {
    let places = Places::all();
    let mut rows = Vec::new();
    for table in HEAP_TABLES {
        for &(first, count, row) in table.iter() {
            let entries = row.entry.select::<&[bool]>(&[false], &[false, true], &[true]);
            for heap in (first..first + count).filter(|&heap| has_row(heap)) {
                for &entry in entries {
                    for &dst in row.dst.set(&places) {
                        for &a in row.a.set(&places) {
                            for &b in row.b.set(&places) {
                                rows.push((heap, entry, dst, a, b));
                            }
                        }
                    }
                }
            }
        }
    }
    rows
}

#[test]
fn generated_rows_are_ordered_unique_and_canonical() {
    let numbers = library();
    assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(numbers.iter().all(|&row| canonical(row) == row));
    let heap = heap_library();
    assert!(heap.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(heap.iter().all(|&row| heap_canonical(row) == row));
}

#[test]
fn projected_product_matches_canonical_requests() {
    let places = Places::all();
    let kinds = [ADD, SUB, EQ, COPY, BIT_TEST, CLZ32, EXACT_MUL];
    let mut rows = Rows::default();
    let mut expected = Vec::new();
    product(&mut rows, &kinds, &places.dst, &places.src, &[false, true]);
    for kind in kinds {
        for &dst in &places.dst {
            for &a in &places.src {
                for &b in &places.src {
                    for spec in [false, true] {
                        expected.push(canonical((kind, dst, a, b, spec)));
                    }
                }
            }
        }
    }
    expected.sort_unstable();
    expected.dedup();
    assert_eq!(rows.codes(), expected);
}
