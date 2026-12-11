//! ProgramStore: per-function JsEntryFacts tables.

use super::*;

type FactCells =
    std::cell::OnceCell<Box<[std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>]>>;

/// A program's `JsEntryFacts` by function, the table made on the tier's first entry of one.
#[derive(Default)]
pub(in crate::vm) struct JsEntryFactsTable(pub(super) FactCells);

// An empty cell is zero bits, which the zeroed table relies on.
const _: () = assert!(
    // SAFETY: a cell is one pointer-sized `Option<Rc<_>>`, whose `None` this reads.
    unsafe {
        std::mem::transmute::<std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>, usize>(
            std::cell::OnceCell::new(),
        )
    } == 0
);

/// `len` empty entry-fact cells on zero pages: a program's table takes a cell for each function
/// it may append, and a filled table would touch every page of them at the first JavaScript
/// tier entry of any function. Only the pages of functions that enter the tier become resident.
pub(super) fn zeroed_entry_facts(
    len: usize,
) -> Box<[std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>]> {
    let zeros: Box<[usize]> = vec![0; len].into_boxed_slice();
    let cells = Box::into_raw(zeros)
        as *mut [std::cell::OnceCell<Rc<crate::vm::engine_types::JsEntryFacts>>];
    // SAFETY: the allocation is `len` words, the layout of `len` cells of one pointer each
    // (asserted above), zeroed, so every cell is empty; the box alone owns it.
    unsafe { Box::from_raw(cells) }
}

/// Counts a comparison in the guard census: strict (in)equality in its third column, an
/// order (`<`, `<=`, `>`, `>=`) in its fourth.
pub(super) fn count_comparison_guard(census: &mut (u32, u32, u32, u32), operator: u32) {
    use oxc_ast::ast::BinaryOperator;
    const STRICT: [BinaryOperator; 2] = [
        BinaryOperator::StrictEquality,
        BinaryOperator::StrictInequality,
    ];
    const ORDER: [BinaryOperator; 4] = [
        BinaryOperator::LessThan,
        BinaryOperator::LessEqualThan,
        BinaryOperator::GreaterThan,
        BinaryOperator::GreaterEqualThan,
    ];
    let named =
        |operators: &[BinaryOperator]| operators.iter().any(|&named| named as u32 == operator);
    if named(&STRICT) {
        census.2 = census.2.saturating_add(1);
    } else if named(&ORDER) {
        census.3 = census.3.saturating_add(1);
    }
}

/// `len` zero counts on zero pages: a program's per-function counts take a slot for each
/// function it may append, which a filled table would touch at its load.
pub(in crate::vm) fn zeroed_counts(len: usize) -> Vec<std::cell::Cell<u8>> {
    let mut zeros = std::mem::ManuallyDrop::new(vec![0u8; len]);
    // SAFETY: `Cell<u8>` has the layout of `u8`, so the zeroed buffer is `len` counts of 0,
    // owned by the new vector alone.
    unsafe {
        Vec::from_raw_parts(
            zeros.as_mut_ptr().cast::<std::cell::Cell<u8>>(),
            zeros.len(),
            zeros.capacity(),
        )
    }
}
