//! Matching and widths of character classes over units.
use super::*;

pub(super) fn class_item_matches(
    item: &ClassItem,
    value: u32,
    ignore_case: bool,
    unicode: bool,
) -> bool {
    match item {
        ClassItem::Character(character) => equal(*character, value, ignore_case, unicode),
        ClassItem::Range(min, max) => range_matches((*min, *max), value, ignore_case, unicode),
        ClassItem::Escape(escape) => escape_matches(*escape, value, ignore_case, unicode),
        ClassItem::Property {
            negative,
            name,
            value: property,
            matcher,
        } => property_item_matches(
            (*negative, name.as_str(), property.as_deref(), *matcher),
            value,
            ignore_case,
        ),
        ClassItem::Nested(nested) => class_matches(nested, value, ignore_case, unicode),
        ClassItem::String(_) => false,
    }
}

/// Whether the range `min..=max` matches `value`. Under case folding, a member of the range
/// with `value`'s canonical form matches.
fn range_matches((min, max): (u32, u32), value: u32, ignore_case: bool, unicode: bool) -> bool {
    let in_range = |member: u32| min <= member && member <= max;
    if !ignore_case {
        return in_range(value);
    }
    let key = canonical(value, unicode);
    (canonical(key, unicode) == key && in_range(key))
        || canonical_preimages_of(key, unicode).any(in_range)
}

/// Whether a property item matches `value`: `(negative, name, value, matcher)` as the item
/// holds them. Under case folding, a negated letter-case property matches every letter, and a
/// property matches a character whose case form it matches.
fn property_item_matches(
    (negative, name, property, matcher): (bool, &str, Option<&str>, Option<PropertyMatcher>),
    value: u32,
    ignore_case: bool,
) -> bool {
    if ignore_case
        && negative
        && (matches!(name, "Lu" | "Ll" | "Uppercase_Letter" | "Lowercase_Letter")
            || matches!(
                property,
                Some("Lu" | "Ll" | "Uppercase_Letter" | "Lowercase_Letter")
            ))
    {
        return true;
    }
    let property_matches =
        |character| resolved_property_matches(matcher, name, property, character);
    let matches = property_matches(value)
        || (ignore_case
            && char::from_u32(value).is_some_and(|character| {
                character
                    .to_uppercase()
                    .chain(character.to_lowercase())
                    .map(u32::from)
                    .any(property_matches)
            }));
    matches != negative
}

pub(super) fn class_item_widths(
    item: &ClassItem,
    input: &[Unit],
    position: usize,
    ignore_case: bool,
    unicode: bool,
) -> Vec<usize> {
    match item {
        ClassItem::String(expected) => input
            .get(position..position.saturating_add(expected.len()))
            .filter(|actual| {
                actual.len() == expected.len()
                    && actual.iter().zip(expected).all(|(actual, expected)| {
                        equal(*expected, actual.value, ignore_case, unicode)
                    })
            })
            .map_or_else(Vec::new, |_| vec![expected.len()]),
        ClassItem::Property { name, .. } if name == "Emoji_Keycap_Sequence" => {
            keycap_sequence_widths(input, position)
        }
        ClassItem::Property { name, .. } if is_string_property(name) => {
            string_property_widths(name, input, position)
        }
        ClassItem::Nested(nested) => {
            class_match_widths(nested, input, position, ignore_case, unicode)
        }
        _ => input
            .get(position)
            .filter(|unit| class_item_matches(item, unit.value, ignore_case, unicode))
            .map_or_else(Vec::new, |_| vec![1]),
    }
}

pub(super) fn class_match_widths(
    class: &ClassExpr,
    input: &[Unit],
    position: usize,
    ignore_case: bool,
    unicode: bool,
) -> Vec<usize> {
    let widths_of =
        |item: &ClassItem| class_item_widths(item, input, position, ignore_case, unicode);
    let mut widths = combined_widths(class, &widths_of);
    if class.negative {
        if widths.is_empty() && input.get(position).is_some() {
            widths.push(1);
        } else {
            widths.clear();
        }
    }
    widths
}

/// The widths the class's items combine to under its kind, longest first and without repeats.
fn combined_widths(class: &ClassExpr, widths_of: &impl Fn(&ClassItem) -> Vec<usize>) -> Vec<usize> {
    let mut widths: Vec<usize> = match class.kind {
        ClassKind::Union => class.items.iter().flat_map(widths_of).collect(),
        ClassKind::Intersection => {
            let candidate = class.items.first().map_or_else(Vec::new, widths_of);
            candidate
                .into_iter()
                .filter(|width| {
                    class
                        .items
                        .iter()
                        .skip(1)
                        .all(|item| widths_of(item).contains(width))
                })
                .collect()
        }
        ClassKind::Subtraction => {
            let candidate = class.items.first().map_or_else(Vec::new, widths_of);
            candidate
                .into_iter()
                .filter(|width| {
                    !class
                        .items
                        .iter()
                        .skip(1)
                        .any(|item| widths_of(item).contains(width))
                })
                .collect()
        }
    };
    widths.sort_unstable_by(|left, right| right.cmp(left));
    widths.dedup();
    widths
}

pub(super) fn class_matches(
    class: &ClassExpr,
    value: u32,
    ignore_case: bool,
    unicode: bool,
) -> bool {
    let item_matches = |item: &ClassItem| class_item_matches(item, value, ignore_case, unicode);
    let matches = match class.kind {
        ClassKind::Union => class.items.iter().any(item_matches),
        ClassKind::Intersection => class.items.iter().all(item_matches),
        ClassKind::Subtraction => {
            class.items.first().is_some_and(item_matches)
                && !class.items.iter().skip(1).any(item_matches)
        }
    };
    if class.negative {
        !matches
    } else {
        matches
    }
}

pub(super) const fn escape_matches(
    escape: ast::CharacterClassEscapeKind,
    value: u32,
    ignore_case: bool,
    unicode: bool,
) -> bool {
    let whitespace = match char::from_u32(value) {
        Some(character) => is_ecma_whitespace(character),
        None => false,
    };
    let digit = value <= ASCII_MAX as u32 && (value as u8).is_ascii_digit();
    match escape {
        ast::CharacterClassEscapeKind::D => digit,
        ast::CharacterClassEscapeKind::NegativeD => !digit,
        ast::CharacterClassEscapeKind::S => whitespace,
        ast::CharacterClassEscapeKind::NegativeS => !whitespace,
        ast::CharacterClassEscapeKind::W => is_word_mode(value, ignore_case && unicode),
        ast::CharacterClassEscapeKind::NegativeW => !is_word_mode(value, ignore_case && unicode),
    }
}
