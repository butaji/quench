//! The `typeof` name a value's language set, family or kind decides, as its index in `bytecode::TYPEOF_NAMES`.
use super::super::Stage;
use super::language;
use super::{TYPEOF_NUMBER, TYPEOF_OBJECT, ValueLayout, typeof_name_index};

const TYPEOF_FUNCTION: u64 = typeof_name_index("function");
const TYPEOF_STRING: u64 = typeof_name_index("string");
const TYPEOF_SYMBOL: u64 = typeof_name_index("symbol");

/// The bits of one entry of `FAMILY_TYPEOF`: room for every index in `bytecode::TYPEOF_NAMES`.
const ENTRY_BITS: u32 = 4;
const ENTRY_MASK: u64 = (1 << ENTRY_BITS) - 1;
const _: () = assert!(ENTRY_BITS.is_power_of_two());
const _: () = assert!(TYPEOF_FUNCTION <= ENTRY_MASK && TYPEOF_STRING <= ENTRY_MASK);
const _: () = assert!(TYPEOF_SYMBOL <= ENTRY_MASK && TYPEOF_OBJECT <= ENTRY_MASK);
/// The lowest family bit of a heap word: the word shifted by this less `ENTRY_BITS.ilog2()` holds its
/// family code times `ENTRY_BITS`, its entry's offset in `FAMILY_TYPEOF`, above the index bits.
const FAMILY_LOW: u32 = ValueLayout::HEAP_REFERENCE_BITS.trailing_zeros();
const FAMILIES: u32 = 1 << ValueLayout::HEAP_REFERENCE_BITS.count_ones();
const _: () = assert!(ValueLayout::HEAP_REFERENCE_BITS >> FAMILY_LOW == FAMILIES as u64 - 1);
const _: () = assert!(FAMILIES * ENTRY_BITS <= u64::BITS);

/// The family code of the heap tag `tag` (a `ValueLayout::DIRECT_*_TAG`).
const fn family_code(tag: u64) -> u32 {
    ((tag & ValueLayout::HEAP_REFERENCE_BITS) >> FAMILY_LOW) as u32
}

/// The `typeof` index of every direct family, packed by family code: a direct function's is `function`
/// (no direct function is an IsHTMLDDA object, `may_be_undetectable`), a string's `string`, a symbol's
/// `symbol`, and every other family's (the object families, and internal records no program reads)
/// `object`. A legacy slot's entry is never read: its cell decides (`Frame::type_of`).
const FAMILY_TYPEOF: u64 = {
    let mut table = 0;
    let mut family = 0;
    while family < FAMILIES {
        table |= TYPEOF_OBJECT << (family * ENTRY_BITS);
        family += 1;
    }
    let named = [
        (ValueLayout::DIRECT_FUNCTION_TAG, TYPEOF_FUNCTION),
        (ValueLayout::DIRECT_STRING_TAG, TYPEOF_STRING),
        (ValueLayout::DIRECT_SYMBOL_TAG, TYPEOF_SYMBOL),
    ];
    let mut entry = 0;
    while entry < named.len() {
        let at = family_code(named[entry].0) * ENTRY_BITS;
        table = table & !(ENTRY_MASK << at) | named[entry].1 << at;
        entry += 1;
    }
    table
};

/// The `typeof` index of the heap word `bits` of a direct family (no legacy slot): its entry in
/// `FAMILY_TYPEOF`, by a shift of the word and one of the table, with no branch.
#[inline(always)]
pub(crate) fn direct_typeof_index<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    let offset = stage.shr_imm(bits, FAMILY_LOW - ENTRY_BITS.ilog2());
    let offset = stage.and_imm(offset, u64::from((FAMILIES - 1) * ENTRY_BITS));
    let table = stage.constant(FAMILY_TYPEOF);
    let entry = stage.shr(table, offset);
    stage.and_imm(entry, ENTRY_MASK)
}

/// The index in `bytecode::TYPEOF_NAMES` of the one name `typeof` yields for every value of the language
/// set `languages` (the `language` bits), where the set decides one: a set of functions is `function`, a
/// set of Numbers is `number`, and a set of direct objects and arrays (or none) is `object`. A set that
/// may name either (a generic object, or a mix of kinds) has none, so a fold built on it leaves at its test.
pub const fn language_typeof_index(languages: u16) -> Option<u64> {
    if languages == language::FUNCTION {
        Some(TYPEOF_FUNCTION)
    } else if languages == language::NUMBER {
        Some(TYPEOF_NUMBER)
    } else if languages & !(language::OBJECT_PLAIN | language::ARRAY) == 0 {
        Some(TYPEOF_OBJECT)
    } else {
        None
    }
}

/// The kind a heap value's `typeof` name follows from its cell (a string, a BigInt, a symbol, an
/// object or a function), as its index in `bytecode::TYPEOF_NAMES`: what `Frame::type_of` proves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TypeofKind(u64);

impl TypeofKind {
    /// The kind whose `typeof` name is `bytecode::TYPEOF_NAMES[index]`.
    pub const fn of_index(index: u64) -> Self {
        Self(index)
    }

    /// The index in `bytecode::TYPEOF_NAMES` of this kind's name.
    pub(crate) const fn index(self) -> u64 {
        self.0
    }
}
