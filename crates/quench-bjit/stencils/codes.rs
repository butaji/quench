//! The codes a Number or heap row is named by: the places of its operands, its kind and its heap
//! operation. The one definition `numeric.rs` (the semantics), `library.rs` (which rows exist) and
//! the runtime (which row it plans) all read.

/// The Number kinds' codes and the heap tables (`row_tables.rs`, the catalog's build-side half).
#[path = "row_tables.rs"]
mod row_tables;
/// The stencils read the site bits through this path (`site_bits.rs`); the lib and the runtime read `numeric::site_bits`.
#[cfg(stencil_build)]
pub use crate::site_bits::*;
pub use row_tables::*;

/// The heap rows' names: the stencils read them through here; the lib and the runtime through `numeric::row_names`.
#[cfg(stencil_build)]
pub use crate::row_names::*;

/// The pinned registers the row ABI fixes (`rows.rs`): the int32 pins are r14, r15, rdi and rsi (x22..x25 on
/// AArch64), the double pins xmm0..7 (d0..d7). These two counts are the only places codes the ABI gives; every
/// other place code below follows from them.
pub const INT_PINS: u8 = 4;
pub const DOUBLE_PINS: u8 = 4;

numbered_codes! {
    PLACE_CODE_COUNT:
    MEM,
    MEMINT,
    CONST,
    IMM,
    /// The first pinned int32 register; the `INT_PINS` pins follow it.
    PIN,
    reserve INT_PINS - 1,
    /// The first pinned double register; the `DOUBLE_PINS` pins follow it.
    PINF,
    reserve DOUBLE_PINS - 1,
}
pub const LAST_INT_PIN: u8 = PIN + INT_PINS - 1;

/// The first and last of the Math rows of one Number.
pub const MATH_FIRST: u8 = SQRT;
pub const MATH_LAST: u8 = SIGN;

/// The typed-array kinds, the runtime's own enum, mounted here once for every build (the stencils' `layout` re-exports it).
#[path = "../../quench-runtime/src/heap/cell/typed_array_catalog.rs"]
pub(crate) mod typed_array_catalog;
use typed_array_catalog::TypedArrayKind;

/// The planned typed array kinds: each typed row family (`TYPED_INDEX_ROW`, `TYPED_STORE_ROW`) has one row per kind.
pub const TYPED_KINDS: u8 = TypedArrayKind::COUNT as u8;
/// The discriminants of the kinds with no native element (BigInt64, BigUint64, Float16), which have no row.
pub const NON_NATIVE_KINDS: [u8; non_native_count()] = non_native_kinds();

const fn non_native_count() -> usize {
    let mut count = 0;
    let mut kind = 0;
    while kind < TypedArrayKind::COUNT {
        if !TypedArrayKind::ALL[kind].has_native_element() {
            count += 1;
        }
        kind += 1;
    }
    count
}

const fn non_native_kinds() -> [u8; non_native_count()] {
    let mut kinds = [0; non_native_count()];
    let mut kind = 0;
    let mut at = 0;
    while kind < TypedArrayKind::COUNT {
        if !TypedArrayKind::ALL[kind].has_native_element() {
            kinds[at] = kind as u8;
            at += 1;
        }
        kind += 1;
    }
    kinds
}

/// Whether one of a row's places is a pinned double, so the row computes in binary64.
pub const fn any_double(d: u8, a: u8, b: u8) -> bool {
    d >= PINF || a >= PINF || b >= PINF
}

/// The kind families the library is built from.
pub const fn is_copy(kind: u8) -> bool {
    kind <= COPY
}
/// The operation shared by exact and canonical arithmetic. Floor remainder
/// has different integer semantics and keeps its own code.
pub const fn arithmetic_base(kind: u8) -> u8 {
    match kind {
        EXACT_ADD => ADD,
        EXACT_SUB => SUB,
        EXACT_MUL => MUL,
        EXACT_DIV => DIV,
        EXACT_NEG => NEG,
        EXACT_AND => AND,
        EXACT_OR => OR,
        EXACT_XOR => XOR,
        EXACT_SHL => SHL,
        EXACT_SHR => SHR,
        EXACT_SQRT => SQRT,
        EXACT_FLOOR => FLOOR,
        EXACT_CEIL => CEIL,
        EXACT_ABS => ABS,
        EXACT_MIN => MIN,
        EXACT_MAX => MAX,
        _ => kind,
    }
}
/// The arithmetic mode a kind computes in: the exact (integer) kinds are Lua's, the rest canonical.
pub const fn is_exact(kind: u8) -> bool {
    kind == FLOOR_REM || arithmetic_base(kind) != kind
}
pub const fn is_bitwise(kind: u8) -> bool {
    (AND <= kind && kind <= USHR) || (EXACT_AND <= kind && kind <= EXACT_SHR)
}
pub const fn is_compare(kind: u8) -> bool {
    LT <= kind && kind <= NE
}
/// Whether a destination holds an int32 only: a pinned register or an int slot.
pub const fn holds_int(place: u8) -> bool {
    matches!(place, PIN..=LAST_INT_PIN | MEMINT)
}

/// Whether `kind` ignores the order of its two operands (its stencil for (a, b) serves (b, a) with the operands' holes swapped).
pub fn commutes(kind: u8) -> bool {
    matches!(
        kind,
        ADD | MUL
            | IMUL
            | AND
            | OR
            | XOR
            | MIN
            | MAX
            | ADD_NO_OVERFLOW
            | EXACT_ADD
            | EXACT_MUL
            | EXACT_AND
            | EXACT_OR
            | EXACT_XOR
            | EQ
            | NE
    )
}
