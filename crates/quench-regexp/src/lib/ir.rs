//! The regexp IR: the lowered pattern (`Expr`) and the facts read from it.
use super::*;

#[derive(Clone)]
pub(super) enum Expr {
    Sequence(Vec<Expr>),
    Alternation(Vec<Expr>),
    Literal(u32),
    Dot,
    Class(ClassExpr),
    Capture {
        index: usize,
        body: Box<Expr>,
    },
    Repeat {
        body: Box<Expr>,
        min: usize,
        max: Option<usize>,
        greedy: bool,
        /// `capture_indices(body)`: the captures each iteration resets.
        captures: Box<[usize]>,
    },
    Assertion(Assertion),
    Lookaround {
        kind: Lookaround,
        body: Box<Expr>,
    },
    Backreference(Backreference),
    Mode {
        body: Box<Expr>,
        flags: ModeFlags,
    },
}

#[derive(Clone, Copy)]
pub(super) enum Lookaround {
    Ahead,
    NegativeAhead,
    Behind,
    NegativeBehind,
}

#[derive(Clone)]
pub(super) enum Backreference {
    Index(usize),
    Named(Vec<usize>),
}

#[derive(Clone, Copy, Default)]
pub(super) struct ModeFlags {
    pub(super) ignore_case: Option<bool>,
    pub(super) multiline: Option<bool>,
    pub(super) dot_all: Option<bool>,
}

#[derive(Clone)]
pub(super) struct ClassExpr {
    pub(super) negative: bool,
    pub(super) kind: ClassKind,
    pub(super) items: Vec<ClassItem>,
}

#[derive(Clone, Copy)]
pub(super) enum ClassKind {
    Union,
    Intersection,
    Subtraction,
}

#[derive(Clone)]
pub(super) enum ClassItem {
    Character(u32),
    Range(u32, u32),
    Escape(ast::CharacterClassEscapeKind),
    Property {
        negative: bool,
        name: String,
        value: Option<String>,
        /// The ICU matcher `name`/`value` resolve to, looked up once at lowering.
        matcher: Option<PropertyMatcher>,
    },
    Nested(ClassExpr),
    String(Vec<u32>),
}

impl ClassItem {
    pub(super) fn property(property: &ast::UnicodePropertyEscape) -> Self {
        let name = property.name.to_string();
        let value = property.value.as_ref().map(ToString::to_string);
        Self::Property {
            negative: property.negative,
            matcher: compile_property_matcher(&name, value.as_deref()),
            name,
            value,
        }
    }
}

/// Whether `expr` holds a backreference, whose match reads the captures.
pub(super) fn has_backreference(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Dot | Expr::Class(_) | Expr::Assertion(_) => false,
        Expr::Sequence(parts) | Expr::Alternation(parts) => parts.iter().any(has_backreference),
        Expr::Capture { body, .. }
        | Expr::Mode { body, .. }
        | Expr::Repeat { body, .. }
        | Expr::Lookaround { body, .. } => has_backreference(body),
        Expr::Backreference(_) => true,
    }
}

/// `expr` with every capture group a plain group: the same matches, with no capture to
/// record or reset, for a pattern with no backreference.
pub(super) fn without_captures(expr: &Expr) -> Expr {
    match expr {
        Expr::Sequence(parts) => Expr::Sequence(parts.iter().map(without_captures).collect()),
        Expr::Alternation(parts) => Expr::Alternation(parts.iter().map(without_captures).collect()),
        Expr::Capture { body, .. } => without_captures(body),
        Expr::Repeat {
            body,
            min,
            max,
            greedy,
            ..
        } => Expr::Repeat {
            body: Box::new(without_captures(body)),
            min: *min,
            max: *max,
            greedy: *greedy,
            captures: Box::new([]),
        },
        Expr::Lookaround { kind, body } => Expr::Lookaround {
            kind: *kind,
            body: Box::new(without_captures(body)),
        },
        Expr::Mode { body, flags } => Expr::Mode {
            body: Box::new(without_captures(body)),
            flags: *flags,
        },
        other => other.clone(),
    }
}

/// Whether some path through `expr` matches empty whatever the subject and position: as
/// `nullable`, but an assertion, lookaround or backreference may fail, so it never counts.
pub(super) fn empty_everywhere(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Dot | Expr::Class(_) => false,
        Expr::Sequence(parts) => parts.iter().all(empty_everywhere),
        Expr::Alternation(alternatives) => alternatives.iter().any(empty_everywhere),
        Expr::Capture { body, .. } | Expr::Mode { body, .. } => empty_everywhere(body),
        Expr::Repeat { body, min, .. } => *min == 0 || empty_everywhere(body),
        Expr::Assertion(_) | Expr::Lookaround { .. } | Expr::Backreference(_) => false,
    }
}

/// The longest run of literal units that every match consumes contiguously: consecutive
/// literals of the top-level sequence, read through captures, which a match always enters.
/// Empty for case-insensitive patterns, whose literals match more than their own value.
/// The fewest code points a match of `expr` consumes. Assertions, lookarounds and
/// backreferences may consume none; a class consumes one code point unless it has string
/// alternatives (`v`-mode `\q{…}`), which may be empty.
pub(super) fn min_length(expr: &Expr) -> usize {
    match expr {
        Expr::Sequence(parts) => parts
            .iter()
            .fold(0, |total, part| total.saturating_add(min_length(part))),
        Expr::Alternation(branches) => branches.iter().map(min_length).min().unwrap_or(0),
        Expr::Literal(_) | Expr::Dot => 1,
        Expr::Class(class) => usize::from(!class_has_strings(class)),
        Expr::Capture { body, .. } | Expr::Mode { body, .. } => min_length(body),
        Expr::Repeat { body, min, .. } => min.saturating_mul(min_length(body)),
        Expr::Assertion(_) | Expr::Lookaround { .. } | Expr::Backreference(_) => 0,
    }
}

/// Whether a class has string alternatives (`v`-mode `\q{…}`), whose length varies.
pub(super) fn class_has_strings(class: &ClassExpr) -> bool {
    class.items.iter().any(|item| match item {
        ClassItem::String(_) => true,
        ClassItem::Nested(nested) => class_has_strings(nested),
        _ => false,
    })
}

/// The most code points any match of `expr` consumes, `None` where that is unbounded: an
/// unbounded repeat of a consuming body, a backreference, or a class with string alternatives.
pub(super) fn max_length(expr: &Expr) -> Option<usize> {
    match expr {
        Expr::Sequence(parts) => parts
            .iter()
            .try_fold(0, |total: usize, part| total.checked_add(max_length(part)?)),
        Expr::Alternation(branches) => branches
            .iter()
            .try_fold(0, |most: usize, branch| Some(most.max(max_length(branch)?))),
        Expr::Literal(_) | Expr::Dot => Some(1),
        Expr::Class(class) => (!class_has_strings(class)).then_some(1),
        Expr::Capture { body, .. } | Expr::Mode { body, .. } => max_length(body),
        Expr::Repeat { body, max, .. } => {
            let width = max_length(body)?;
            match max {
                Some(max) => width.checked_mul(*max),
                None => (width == 0).then_some(0),
            }
        }
        Expr::Assertion(_) | Expr::Lookaround { .. } => Some(0),
        Expr::Backreference(_) => None,
    }
}

pub(super) fn capture_indices(expr: &Expr) -> Vec<usize> {
    let mut indices = Vec::new();
    fn visit(expr: &Expr, indices: &mut Vec<usize>) {
        match expr {
            Expr::Capture { index, body } => {
                indices.push(*index);
                visit(body, indices);
            }
            Expr::Sequence(parts) | Expr::Alternation(parts) => {
                parts.iter().for_each(|part| visit(part, indices))
            }
            Expr::Repeat { body, .. } | Expr::Lookaround { body, .. } | Expr::Mode { body, .. } => {
                visit(body, indices)
            }
            _ => {}
        }
    }
    visit(expr, &mut indices);
    indices.sort_unstable();
    indices.dedup();
    indices
}

pub(super) fn merge_flags(flags: RegExpFlags, local: ModeFlags) -> RegExpFlags {
    [
        (local.ignore_case, RegExpFlags::IGNORE_CASE),
        (local.multiline, RegExpFlags::MULTILINE),
        (local.dot_all, RegExpFlags::DOT_ALL),
    ]
    .into_iter()
    .fold(flags, |merged, (set, flag)| match set {
        Some(true) => merged | flag,
        Some(false) => RegExpFlags(merged.0 & !flag.0),
        None => merged,
    })
}

/// Whether every item of `class` matches exactly one unit, so its widths at any position are
/// `[1]` or none.
/// The most units one match of `class` takes: its longest string, a property of strings'
/// bound, one for a class of single units.
pub(super) fn class_max_width(class: &ClassExpr) -> usize {
    class
        .items
        .iter()
        .map(|item| match item {
            ClassItem::String(units) => units.len(),
            ClassItem::Property { name, .. } if name == "Emoji_Keycap_Sequence" => {
                KEYCAP_SEQUENCE_UNITS
            }
            ClassItem::Property { name, .. } if is_string_property(name) => {
                STRING_PROPERTY_MAX_UNITS
            }
            ClassItem::Nested(nested) => class_max_width(nested),
            _ => 1,
        })
        .max()
        .unwrap_or(1)
        .max(1)
}

pub(super) fn class_is_single_unit(class: &ClassExpr) -> bool {
    class.items.iter().all(|item| match item {
        ClassItem::String(_) => false,
        ClassItem::Property { name, .. } => {
            name != "Emoji_Keycap_Sequence" && !is_string_property(name)
        }
        ClassItem::Nested(nested) => class_is_single_unit(nested),
        _ => true,
    })
}
