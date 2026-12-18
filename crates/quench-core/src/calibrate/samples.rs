//! Sample arguments of each kernel row the calibrator measures. A row's word form is called on
//! them; `size` sets the operands a walking row scans (one item for the fixed part, more for the
//! slope). Rows without a sample are listed as unmeasured.

use crate::domain::Domain;
use crate::heap::Heap;
use crate::repr::word::Boxed;

/// The operand size of the second sample of a walking row: its slope is measured between one item
/// and this many.
pub const SLOPE_SIZE: usize = 32;
/// The operand size of the fixed-cost sample.
pub const FIXED_SIZE: usize = 1;
/// The sample operand of a float row.
const FLOAT_ARG: f64 = 2.5;
/// The sample integer of an integer row.
const INT_ARG: i64 = 7;
/// The first and last index of a slice sample.
const SLICE_START: i64 = 0;
/// The sample byte of a byte-to-bytes row (`A`).
const BYTE_ARG: i64 = 65;
/// The digits of a fixed or exponent float sample.
const DIGITS_ARG: i64 = 3;
/// The sample numeral and symbol of the conversion rows.
const NUMERAL: &[u8] = b"12345";
const SYMBOL: &[u8] = b"sample";
const SYMBOL_TEXT: &str = "sample";
/// The primitive a name-taking row (`prim-info`, ...) is asked about.
const PRIM_SAMPLE: &str = "+";

/// Rows whose cost grows with the size of an operand: the calibrator fits their slope.
pub const WALKS: [&str; 9] = ["list", "slice", "concat", "cell->list", "out!", "bytes-concat", "bytes-slice", "bytes<", "alloc"];

/// Whether `name`'s cost grows with its operands' size.
#[must_use]
pub fn walks(name: &str) -> bool {
    WALKS.contains(&name)
}

/// The arguments of the row `name` at `size`, built on `h`; `None` when the row has no sample.
pub fn args(name: &str, size: usize, h: &mut Heap) -> Option<Vec<Boxed>> {
    let v = match name {
        "+" | "-" | "*" | "/" | "rem" | "band" | "bor" | "bxor" | "shl" | "shr" | "<" | "<=" | "eq" => {
            vec![h.int(INT_ARG), h.int(3)]
        }
        "int?" | "fn?" | "f64?" | "sym?" | "list?" | "bytes?" | "term-id" => vec![sample_of_kind(name, h)],
        "list" => (0..size).map(|i| h.int(i as i64)).collect(),
        "len" | "item" | "slice" | "concat" | "cell->list" | "alloc" | "load" | "store!" | "cell-len" => list_args(name, size, h)?,

        "out!" | "bytes-len" | "byte-at" | "bytes-concat" | "bytes-slice" | "bytes<" => bytes_args(name, size, h)?,
        "byte->bytes" | "bytes->num" | "bytes->sym" | "sym->bytes" | "num->bytes" | "f64" | "int" | "fail!" => conversion_args(name, h)?,
        "floor" | "sqrt" | "sin" | "cos" | "pow" | "f64-fixed" | "f64-exp" => float_args(name, h)?,
        "prim-info" | "prim-cost" | "row-units" => vec![h.sym(PRIM_SAMPLE)],
        "call-units" => Vec::new(),
        _ => return table_args(name, h),
    };
    Some(v)
}

/// A value of the kind the `?` test of `name` checks, so the test returns its true branch.
fn sample_of_kind(name: &str, h: &mut Heap) -> Boxed {
    match name {
        "f64?" => h.f64(FLOAT_ARG),
        "sym?" => h.sym(SYMBOL_TEXT),
        "list?" => h.list(&[]),
        "bytes?" => h.bytes(SYMBOL),
        _ => h.int(INT_ARG),
    }
}

/// A list of `size` integers.
fn ints(h: &mut Heap, size: usize) -> Boxed {
    let items: Vec<Boxed> = (0..size).map(|i| h.int(i as i64)).collect();
    h.list(&items)
}

/// Operands of the list and cell rows.
fn list_args(name: &str, size: usize, h: &mut Heap) -> Option<Vec<Boxed>> {
    Some(match name {
        "len" => vec![ints(h, size)],
        "item" => vec![ints(h, size), h.int(SLICE_START)],
        "slice" => vec![ints(h, size), h.int(SLICE_START), h.int(size as i64)],
        "concat" => vec![ints(h, size), ints(h, size)],
        "alloc" => vec![h.int(size as i64)],
        "load" => {
            let cell = h.cell_new(FIXED_SIZE + 1);
            vec![cell, h.int(SLICE_START)]
        }
        "store!" => {
            let cell = h.cell_new(FIXED_SIZE + 1);
            vec![cell, h.int(SLICE_START), h.int(INT_ARG)]
        }
        "cell-len" => vec![h.cell_new(FIXED_SIZE + 1)],
        "cell->list" => {
            let cell = h.cell_new(size);
            vec![cell, h.int(SLICE_START), h.int(size as i64)]
        }
        _ => return None,
    })
}

/// Operands of the table rows: a hash cell for `hash-find`, a table header for `table-get`, and for
/// `site-get` a header and a cache entry that hits (guard and storage both in slot 0).
fn table_args(name: &str, h: &mut Heap) -> Option<Vec<Boxed>> {
    Some(match name {
        "hash-find" => vec![h.cell_new(2 * FIXED_SIZE), h.int(SLICE_START)],
        "table-get" => {
            let header = table_header(h);
            vec![header, h.int(SLICE_START)]
        }
        "table-set" => {
            let header = table_header(h);
            vec![header, h.int(SLICE_START), h.int(ARRAY_LEN)]
        }
        "site-get" => {
            let header = table_header(h);
            let addr = h.cell_addr(header).expect("a cell");
            let array = h.cell_items(addr).expect("a cell")[ARRAY_SLOT];
            let cache = h.cell_new(2);
            let cache_addr = h.cell_addr(cache).expect("a cell");
            let zero = h.int(SLICE_START);
            h.cell_store(cache_addr, 0, array);
            h.cell_store(cache_addr, 1, zero);
            vec![header, cache, zero, zero]
        }
        _ => return None,
    })
}

/// A table header of three words: an array cell, the array length 1, and no hash part.
fn table_header(h: &mut Heap) -> Boxed {
    let array = h.cell_new(FIXED_SIZE);
    let header = h.cell_new(TABLE_HEADER_WORDS);
    let addr = h.cell_addr(header).expect("a cell");
    let one = h.int(ARRAY_LEN);
    h.cell_store(addr, ARRAY_SLOT, array);
    h.cell_store(addr, LEN_SLOT, one);
    header
}

const TABLE_HEADER_WORDS: usize = 3;
const ARRAY_SLOT: usize = 0;
const LEN_SLOT: usize = 1;
const ARRAY_LEN: i64 = 1;

/// Operands of the bytes rows: `size` bytes.
fn bytes_args(name: &str, size: usize, h: &mut Heap) -> Option<Vec<Boxed>> {
    let body = vec![b'a'; size];
    let b = h.bytes(&body);
    Some(match name {
        "out!" => vec![b],
        "bytes-len" => vec![b],
        "byte-at" => vec![b, h.int(SLICE_START)],
        "bytes-concat" => vec![b, h.bytes(&body)],
        "bytes-slice" => vec![b, h.int(SLICE_START), h.int(size as i64)],
        "bytes<" => vec![b, h.bytes(&body)],
        _ => return None,
    })
}

/// Operands of the conversion rows.
fn conversion_args(name: &str, h: &mut Heap) -> Option<Vec<Boxed>> {
    Some(match name {
        "byte->bytes" => vec![h.int(BYTE_ARG)],
        "bytes->num" => vec![h.bytes(NUMERAL)],
        "bytes->sym" => vec![h.bytes(SYMBOL)],
        "sym->bytes" => vec![h.sym(SYMBOL_TEXT)],
        "num->bytes" | "f64" | "int" | "fail!" => vec![h.int(INT_ARG)],
        _ => return None,
    })
}

/// Operands of the float rows.
fn float_args(name: &str, h: &mut Heap) -> Option<Vec<Boxed>> {
    Some(match name {
        "floor" | "sqrt" | "sin" | "cos" => vec![h.f64(FLOAT_ARG)],
        "pow" => vec![h.f64(FLOAT_ARG), h.f64(FLOAT_ARG)],
        "f64-fixed" | "f64-exp" => vec![h.f64(FLOAT_ARG), h.int(DIGITS_ARG)],
        _ => return None,
    })
}
