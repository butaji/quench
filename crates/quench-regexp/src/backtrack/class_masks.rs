//! The ASCII units a class, a case-folded range or a class escape admits, as bit masks.
use super::*;

/// The ASCII units of `min..=max`, one bit per unit.
pub(super) fn range_ascii_mask(min: u32, max: u32) -> u128 {
    if min >= ASCII_UNITS || min > max {
        return 0;
    }
    let max = max.min(ASCII_UNITS - 1);
    (u128::MAX >> (ASCII_UNITS - 1 - max)) & (u128::MAX << min)
}

/// The ASCII units equal to `value` under case folding (`equal` ignoring case): those
/// folding to its canonical form, which are that form and its preimages.
pub(super) fn folded_ascii_mask(value: u32, unicode: bool) -> u128 {
    let form = canonical(value, unicode);
    std::iter::once(form)
        .chain(canonical_preimages_of(form, unicode))
        .filter(|unit| *unit < ASCII_UNITS && canonical(*unit, unicode) == form)
        .fold(0u128, |bits, unit| bits | 1 << unit)
}

/// The ASCII units `class` admits (`class_matches`), combined from each item's as its kind
/// combines their tests.
pub(super) fn class_ascii_mask(class: &ClassExpr, ignore_case: bool, unicode: bool) -> u128 {
    let mut items = class
        .items
        .iter()
        .map(|item| class_item_ascii_mask(item, ignore_case, unicode));
    let members = match class.kind {
        ClassKind::Union => items.fold(0, |bits, item| bits | item),
        ClassKind::Intersection => items.fold(u128::MAX, |bits, item| bits & item),
        ClassKind::Subtraction => {
            let first = items.next().unwrap_or(0);
            items.fold(first, |bits, item| bits & !item)
        }
    };
    if class.negative {
        !members
    } else {
        members
    }
}

/// The ASCII units one class item admits (`class_item_matches`): exact for a character and,
/// without case folding, a range; by testing each ASCII unit otherwise.
pub(super) fn class_item_ascii_mask(item: &ClassItem, ignore_case: bool, unicode: bool) -> u128 {
    match *item {
        ClassItem::Character(character) if !ignore_case => range_ascii_mask(character, character),
        ClassItem::Character(character) => folded_ascii_mask(character, unicode),
        ClassItem::Range(min, max) if !ignore_case => range_ascii_mask(min, max),
        ClassItem::Escape(escape) => escape_ascii_mask(escape, ignore_case, unicode),
        ClassItem::Range(min, max) => folded_range_ascii_mask(min, max, unicode),
        _ => (0..ASCII_UNITS)
            .filter(|value| class_item_matches(item, *value, ignore_case, unicode))
            .fold(0u128, |bits, value| bits | 1 << value),
    }
}

/// The ASCII units a case-folded range admits (`class_item_matches`), by testing each unit
/// once per range and folding: patterns repeat a few ranges (`[a-z]`, `[0-9a-f]`) across
/// all their classes, and a schema validator compiles dozens of such patterns. The memo
/// holds one entry per distinct range a run's case-insensitive patterns name.
pub(super) fn folded_range_ascii_mask(min: u32, max: u32, unicode: bool) -> u128 {
    thread_local! {
        static MASKS: RefCell<std::collections::HashMap<(u32, u32, bool), u128>> = RefCell::new(Default::default());
    }
    MASKS.with(|masks| {
        *masks
            .borrow_mut()
            .entry((min, max, unicode))
            .or_insert_with(|| {
                let range = ClassItem::Range(min, max);
                (0..ASCII_UNITS)
                    .filter(|unit| class_item_matches(&range, *unit, true, unicode))
                    .fold(0u128, |bits, unit| bits | 1 << unit)
            })
    })
}

/// The class escapes, in `escape_ascii_mask`'s table order.
pub(super) const CLASS_ESCAPES: [oxc::regular_expression::ast::CharacterClassEscapeKind; 6] = {
    use oxc::regular_expression::ast::CharacterClassEscapeKind as Escape;
    [
        Escape::D,
        Escape::NegativeD,
        Escape::S,
        Escape::NegativeS,
        Escape::W,
        Escape::NegativeW,
    ]
};

/// One mask per flag pair, indexed by `ignore_case` then `unicode`.
pub(super) type FlagMasks = [[u128; 2]; 2];

/// The ASCII units each class escape admits under each flag pair (`escape_matches`), derived
/// when the crate is compiled.
pub(super) const ESCAPE_ASCII_MASKS: [FlagMasks; CLASS_ESCAPES.len()] = {
    let mut masks = [[[0u128; 2]; 2]; CLASS_ESCAPES.len()];
    let mut escape = 0;
    while escape < CLASS_ESCAPES.len() {
        let mut flags = 0;
        while flags < 4 {
            let (ignore_case, unicode) = (flags & 2 != 0, flags & 1 != 0);
            let mut unit = 0;
            while unit < ASCII_UNITS {
                if escape_matches(CLASS_ESCAPES[escape], unit, ignore_case, unicode) {
                    masks[escape][ignore_case as usize][unicode as usize] |= 1 << unit;
                }
                unit += 1;
            }
            flags += 1;
        }
        escape += 1;
    }
    masks
};

/// The ASCII units a class escape admits under the flags (`ESCAPE_ASCII_MASKS`).
pub(super) fn escape_ascii_mask(
    escape: oxc::regular_expression::ast::CharacterClassEscapeKind,
    ignore_case: bool,
    unicode: bool,
) -> u128 {
    let index = CLASS_ESCAPES
        .iter()
        .position(|known| *known == escape)
        .expect("every class escape has a mask");
    ESCAPE_ASCII_MASKS[index][usize::from(ignore_case)][usize::from(unicode)]
}
