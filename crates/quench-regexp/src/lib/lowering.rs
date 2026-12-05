//! Lowering OXC's regular-expression syntax tree to the IR, and decoding its escapes.
use super::*;

pub(super) struct Lowering<'a> {
    pub(super) source: &'a str,
    pub(super) names: Vec<String>,
    pub(super) next_capture: usize,
}

/// Lowers a parsed pattern whose capture names are `names` to the expression the VM compiles.
pub(super) fn lower_tree(pattern: &ast::Pattern<'_>, source: &str, names: &[String]) -> Expr {
    let mut lowering = Lowering {
        source,
        names: names.to_vec(),
        next_capture: 0,
    };
    lower_disjunction(&pattern.body, &mut lowering)
}

pub(super) fn lower_disjunction(
    disjunction: &ast::Disjunction<'_>,
    lowering: &mut Lowering,
) -> Expr {
    let alternatives = disjunction
        .body
        .iter()
        .map(|alternative| {
            Expr::Sequence(
                alternative
                    .body
                    .iter()
                    .map(|term| lower_term(term, lowering))
                    .collect(),
            )
        })
        .collect::<Vec<_>>();
    if alternatives.len() == 1 {
        alternatives
            .into_iter()
            .next()
            .unwrap_or(Expr::Sequence(Vec::new()))
    } else {
        Expr::Alternation(alternatives)
    }
}

/// The expression of a term: a group or repetition here, each atom by `lower_atom`.
pub(super) fn lower_term(term: &ast::Term<'_>, lowering: &mut Lowering) -> Expr {
    match term {
        ast::Term::LookAroundAssertion(assertion) => Expr::Lookaround {
            kind: lookaround_kind(&assertion.kind),
            body: Box::new(lower_disjunction(&assertion.body, lowering)),
        },
        ast::Term::Quantifier(quantifier) => lower_quantifier(
            quantifier.min,
            quantifier.max,
            quantifier.greedy,
            &quantifier.body,
            lowering,
        ),
        ast::Term::CapturingGroup(group) => capture_group(&group.body, lowering),
        ast::Term::IgnoreGroup(group) => Expr::Mode {
            body: Box::new(lower_disjunction(&group.body, lowering)),
            flags: group
                .modifiers
                .as_ref()
                .map_or_else(ModeFlags::default, |modifiers| {
                    mode_flags(modifiers.enabling, modifiers.disabling)
                }),
        },
        _ => lower_atom(term, lowering),
    }
}

/// The expression of a term that is neither a group nor a repetition: an assertion, a
/// character, a class or a reference.
fn lower_atom(term: &ast::Term<'_>, lowering: &Lowering) -> Expr {
    match term {
        ast::Term::BoundaryAssertion(assertion) => {
            Expr::Assertion(boundary_assertion(&assertion.kind))
        }
        ast::Term::Character(character) => lower_character(character, lowering.source),
        ast::Term::Dot(_) => Expr::Dot,
        ast::Term::CharacterClassEscape(escape) => class_term(ClassItem::Escape(escape.kind)),
        ast::Term::UnicodePropertyEscape(property) => class_term(ClassItem::property(property)),
        ast::Term::CharacterClass(class) => Expr::Class(lower_class(class, lowering.source)),
        ast::Term::IndexedReference(reference) => {
            Expr::Backreference(Backreference::Index(reference.index as usize))
        }
        ast::Term::NamedReference(reference) => Expr::Backreference(Backreference::Named(
            named_indices(reference.name.as_str(), &lowering.names),
        )),
        _ => unreachable!("`lower_term` hands over only atoms"),
    }
}

fn boundary_assertion(kind: &ast::BoundaryAssertionKind) -> Assertion {
    match kind {
        ast::BoundaryAssertionKind::Start => Assertion::Start,
        ast::BoundaryAssertionKind::End => Assertion::End,
        ast::BoundaryAssertionKind::StartBuffer => Assertion::StartBuffer,
        ast::BoundaryAssertionKind::EndBuffer => Assertion::EndBuffer,
        ast::BoundaryAssertionKind::EndBufferOptionalNewline => Assertion::EndBufferOptionalNewline,
        ast::BoundaryAssertionKind::Boundary => Assertion::Boundary,
        ast::BoundaryAssertionKind::NegativeBoundary => Assertion::NonBoundary,
    }
}

fn lookaround_kind(kind: &ast::LookAroundAssertionKind) -> Lookaround {
    match kind {
        ast::LookAroundAssertionKind::Lookahead => Lookaround::Ahead,
        ast::LookAroundAssertionKind::NegativeLookahead => Lookaround::NegativeAhead,
        ast::LookAroundAssertionKind::Lookbehind => Lookaround::Behind,
        ast::LookAroundAssertionKind::NegativeLookbehind => Lookaround::NegativeBehind,
    }
}

/// A repetition of `body`, its bounds clamped to what a subject can hold.
fn lower_quantifier(
    min: u64,
    max: Option<u64>,
    greedy: bool,
    body: &ast::Term<'_>,
    lowering: &mut Lowering,
) -> Expr {
    let body = lower_term(body, lowering);
    Expr::Repeat {
        captures: capture_indices(&body).into(),
        body: Box::new(body),
        min: min.min(usize::MAX as u64) as usize,
        max: max.map(|max| max.min(usize::MAX as u64) as usize),
        greedy,
    }
}

/// The next capture's group around `body`: its index is numbered in source order.
fn capture_group(body: &ast::Disjunction<'_>, lowering: &mut Lowering) -> Expr {
    let index = lowering.next_capture;
    lowering.next_capture += 1;
    Expr::Capture {
        index,
        body: Box::new(lower_disjunction(body, lowering)),
    }
}

fn mode_flags(enabling: ast::Modifier, disabling: ast::Modifier) -> ModeFlags {
    ModeFlags {
        ignore_case: modifier_mode(enabling, disabling, ast::Modifier::I),
        multiline: modifier_mode(enabling, disabling, ast::Modifier::M),
        dot_all: modifier_mode(enabling, disabling, ast::Modifier::S),
    }
}

/// A class of the single `item`, as a term.
fn class_term(item: ClassItem) -> Expr {
    Expr::Class(ClassExpr {
        negative: false,
        kind: ClassKind::Union,
        items: vec![item],
    })
}

/// The 1-based indices of the captures named `name`, a reference's name as written.
fn named_indices(name: &str, names: &[String]) -> Vec<usize> {
    let Some(decoded) = decode_identifier_escapes(name) else {
        return Vec::new();
    };
    names
        .iter()
        .enumerate()
        .filter(|(_, group)| **group == decoded)
        .map(|(index, _)| index + 1)
        .collect()
}

pub(super) fn collect_names(disjunction: &ast::Disjunction<'_>, names: &mut Vec<String>) {
    for alternative in &disjunction.body {
        for term in &alternative.body {
            match term {
                ast::Term::CapturingGroup(group) => {
                    names.push(
                        group
                            .name
                            .as_ref()
                            .and_then(|name| decode_identifier_escapes(name.as_str()))
                            .unwrap_or_default(),
                    );
                    collect_names(&group.body, names);
                }
                ast::Term::LookAroundAssertion(assertion) => collect_names(&assertion.body, names),
                ast::Term::Quantifier(quantifier) => collect_term_names(&quantifier.body, names),
                ast::Term::IgnoreGroup(group) => collect_names(&group.body, names),
                _ => {}
            }
        }
    }
}

pub(super) fn collect_term_names(term: &ast::Term<'_>, names: &mut Vec<String>) {
    match term {
        ast::Term::CapturingGroup(group) => {
            names.push(
                group
                    .name
                    .as_ref()
                    .and_then(|name| decode_identifier_escapes(name.as_str()))
                    .unwrap_or_default(),
            );
            collect_names(&group.body, names);
        }
        ast::Term::IgnoreGroup(group) => collect_names(&group.body, names),
        ast::Term::LookAroundAssertion(assertion) => collect_names(&assertion.body, names),
        ast::Term::Quantifier(quantifier) => collect_term_names(&quantifier.body, names),
        _ => {}
    }
}

/// A group name with its `\uXXXX` and `\u{...}` escapes decoded; `None` when an escape is malformed.
pub fn decode_identifier_escapes(name: &str) -> Option<String> {
    let mut units = Vec::new();
    let mut chars = name.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            let mut encoded = [0; MAX_UTF16_UNITS];
            units.extend(character.encode_utf16(&mut encoded).iter().copied());
            continue;
        }
        push_escaped_units(&mut units, unicode_escape_value(&mut chars)?)?;
    }
    String::from_utf16(&units).ok()
}

/// The value of the `\u` escape whose `u` is next in `chars`: braced, or four hex digits.
fn unicode_escape_value(chars: &mut std::str::Chars<'_>) -> Option<u32> {
    if chars.next()? != 'u' {
        return None;
    }
    let first = chars.next()?;
    if first == '{' {
        braced_escape_value(chars)
    } else {
        hex_escape_value(first, chars)
    }
}

/// The value of a braced escape's digits, whose `{` was read.
fn braced_escape_value(chars: &mut std::str::Chars<'_>) -> Option<u32> {
    let mut digits = String::new();
    loop {
        let digit = chars.next()?;
        if digit == '}' {
            break;
        }
        if !digit.is_ascii_hexdigit() {
            return None;
        }
        digits.push(digit);
    }
    u32::from_str_radix(&digits, UNICODE_ESCAPE_RADIX).ok()
}

/// The value of an unbraced escape's digits, whose first digit is `first`.
fn hex_escape_value(first: char, chars: &mut std::str::Chars<'_>) -> Option<u32> {
    let mut digits = String::from(first);
    digits.extend(chars.by_ref().take(UNICODE_ESCAPE_DIGITS - 1));
    if digits.len() != UNICODE_ESCAPE_DIGITS
        || !digits.chars().all(|digit| digit.is_ascii_hexdigit())
    {
        return None;
    }
    u32::from_str_radix(&digits, UNICODE_ESCAPE_RADIX).ok()
}

/// Appends the UTF-16 units of the code point `value` that an escape names.
fn push_escaped_units(units: &mut Vec<u16>, value: u32) -> Option<()> {
    if value > u32::from(u16::MAX) {
        let mut encoded = [0; MAX_UTF16_UNITS];
        units.extend(
            char::from_u32(value)?
                .encode_utf16(&mut encoded)
                .iter()
                .copied(),
        );
    } else {
        units.push(u16::try_from(value).ok()?);
    }
    Some(())
}

pub(super) fn modifier_mode(
    enabling: ast::Modifier,
    disabling: ast::Modifier,
    flag: ast::Modifier,
) -> Option<bool> {
    if enabling.contains(flag) {
        Some(true)
    } else if disabling.contains(flag) {
        Some(false)
    } else {
        None
    }
}

pub(super) const CONTROL_CODE_MASK: u32 = 0x1F;

pub(super) const CONTROL_ESCAPE_PARTS: usize = 3;

/// The radix of a `\u` escape's hex digits.
const UNICODE_ESCAPE_RADIX: u32 = 16;
/// The hex digits of a `\u` escape without braces.
pub const UNICODE_ESCAPE_DIGITS: usize = 4;

pub(super) fn lower_character(character: &ast::Character, source: &str) -> Expr {
    let legacy_octal_tail = (character.kind == ast::CharacterKind::Octal3)
        .then(|| source.get(character.span.start as usize..character.span.end as usize))
        .flatten()
        .and_then(|escape| {
            let mut digits = escape.chars().skip(1);
            let first = digits.next()?;
            let second = digits.next()?;
            let third = digits.next()?;
            (matches!(first, '4'..='7')
                && second.is_ascii_digit()
                && second <= '7'
                && third.is_ascii_digit()
                && third <= '7')
                .then_some(u32::from(third))
        });
    if let Some(tail) = legacy_octal_tail {
        Expr::Sequence(vec![Expr::Literal(character.value), Expr::Literal(tail)])
    } else {
        Expr::Literal(character.value)
    }
}

pub(super) fn lower_class(class: &ast::CharacterClass<'_>, source: &str) -> ClassExpr {
    let mut items = Vec::new();
    let mut index = 0;
    while let Some(item) = class.body.get(index) {
        if let Some(control) = legacy_class_control(&class.body[index..], source) {
            items.push(ClassItem::Character(control));
            index += CONTROL_ESCAPE_PARTS;
            continue;
        }
        items.push(lower_class_item(item, source));
        index += 1;
    }
    ClassExpr {
        negative: class.negative,
        kind: match class.kind {
            ast::CharacterClassContentsKind::Union => ClassKind::Union,
            ast::CharacterClassContentsKind::Intersection => ClassKind::Intersection,
            ast::CharacterClassContentsKind::Subtraction => ClassKind::Subtraction,
        },
        items,
    }
}

/// The item one class member lowers to.
fn lower_class_item(item: &ast::CharacterClassContents<'_>, source: &str) -> ClassItem {
    match item {
        ast::CharacterClassContents::CharacterClassRange(range) => {
            ClassItem::Range(range.min.value, range.max.value)
        }
        ast::CharacterClassContents::CharacterClassEscape(escape) => ClassItem::Escape(escape.kind),
        ast::CharacterClassContents::UnicodePropertyEscape(property) => {
            ClassItem::property(property)
        }
        ast::CharacterClassContents::Character(character) => {
            ClassItem::Character(class_character_value(character))
        }
        ast::CharacterClassContents::NestedCharacterClass(nested) => {
            ClassItem::Nested(lower_class(nested, source))
        }
        ast::CharacterClassContents::ClassStringDisjunction(strings) => {
            ClassItem::Nested(ClassExpr {
                negative: false,
                kind: ClassKind::Union,
                items: strings
                    .body
                    .iter()
                    .map(|string| {
                        ClassItem::String(
                            string
                                .body
                                .iter()
                                .map(|character| character.value)
                                .collect(),
                        )
                    })
                    .collect(),
            })
        }
    }
}

/// The code point of a class character: a control letter's is its low bits.
fn class_character_value(character: &ast::Character) -> u32 {
    if character.kind == ast::CharacterKind::ControlLetter {
        character.value & CONTROL_CODE_MASK
    } else {
        character.value
    }
}

pub(super) fn legacy_class_control(
    contents: &[ast::CharacterClassContents<'_>],
    source: &str,
) -> Option<u32> {
    let [
        ast::CharacterClassContents::Character(backslash),
        ast::CharacterClassContents::Character(control),
        ast::CharacterClassContents::Character(letter),
        ..,
    ] = contents
    else {
        return None;
    };
    let spelling = |character: &ast::Character| {
        source.get(character.span.start as usize..character.span.end as usize)
    };
    if spelling(backslash) != Some("\\")
        || spelling(control) != Some("c")
        || !char::from_u32(letter.value).is_some_and(|value| value.is_ascii_digit() || value == '_')
    {
        return None;
    }
    Some(letter.value & CONTROL_CODE_MASK)
}
