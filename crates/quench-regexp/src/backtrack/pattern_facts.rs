//! Facts read from the pattern before a program runs: its start units, its nullability and its possessive plans.
use super::*;

/// Appends to `units` the ASCII units each next unit of every match of `expr` can be, one
/// set per position, for as many positions as every match is known to consume units at;
/// `None` where nothing is known of them (a non-ASCII literal under case folding, a
/// backreference). Zero-width parts are skipped: they consume nothing.
pub(super) fn lookahead_units(expr: &Expr, flags: Flags, units: &mut Vec<u128>) -> Option<Known> {
    if units.len() >= LOOKAHEAD_UNITS {
        return Some(Known::Partly);
    }
    match expr {
        Expr::Literal(_) | Expr::Dot | Expr::Class(_) => single_unit_units(expr, flags, units),
        Expr::Sequence(parts) => sequence_units(parts, flags, units),
        Expr::Alternation(alternatives) => alternation_units(alternatives, flags, units),
        Expr::Capture { body, .. } => lookahead_units(body, flags, units),
        Expr::Mode { body, flags: local } => {
            lookahead_units(body, merge_flags(flags, *local), units)
        }
        Expr::Repeat { body, min, max, .. } => repeat_units(body, (*min, *max), flags, units),
        Expr::Assertion(_) | Expr::Lookaround { .. } => Some(Known::Whole),
        Expr::Backreference(_) => Some(Known::Partly),
    }
}

/// `lookahead_units` for a one-unit expression: its ASCII set, unless a class is not one unit, or
/// a non-ASCII literal under case folding has no set at all.
pub(super) fn single_unit_units(expr: &Expr, flags: Flags, units: &mut Vec<u128>) -> Option<Known> {
    if let Expr::Literal(value) = expr {
        if flags.ignore_case && *value >= ASCII_UNITS {
            return None;
        }
    }
    if let Expr::Class(class) = expr {
        if !class_is_single_unit(class) {
            return Some(Known::Partly);
        }
    }
    units.push(consuming_starts(expr, flags)?.units.ascii);
    Some(Known::Whole)
}

/// `lookahead_units` for a sequence: its parts in turn, until one is not known whole.
pub(super) fn sequence_units(parts: &[Expr], flags: Flags, units: &mut Vec<u128>) -> Option<Known> {
    for part in parts {
        if lookahead_units(part, flags, units)? == Known::Partly {
            return Some(Known::Partly);
        }
    }
    Some(Known::Whole)
}

/// `lookahead_units` for an alternation: the sets every alternative shares, each position's
/// union over them, and whole only if every alternative is.
pub(super) fn alternation_units(
    alternatives: &[Expr],
    flags: Flags,
    units: &mut Vec<u128>,
) -> Option<Known> {
    let start = units.len();
    let mut common: Option<Vec<u128>> = None;
    let mut whole = true;
    for alternative in alternatives {
        let mut own = units[..start].to_vec();
        whole &= lookahead_units(alternative, flags, &mut own)? == Known::Whole;
        let own = own.split_off(start);
        common = Some(match common {
            None => own,
            Some(mut all) => {
                whole &= all.len() == own.len();
                all.truncate(own.len());
                for (set, more) in all.iter_mut().zip(own) {
                    *set |= more;
                }
                all
            }
        });
    }
    units.extend(common?);
    Some(if whole { Known::Whole } else { Known::Partly })
}

/// `lookahead_units` for a repeat of `body` between `bounds` (`min`, `max`): its `min` copies,
/// and whole only for a fixed count.
pub(super) fn repeat_units(
    body: &Expr,
    (min, max): (usize, Option<usize>),
    flags: Flags,
    units: &mut Vec<u128>,
) -> Option<Known> {
    for _ in 0..min {
        if lookahead_units(body, flags, units)? == Known::Partly {
            return Some(Known::Partly);
        }
    }
    Some(if max == Some(min) {
        Known::Whole
    } else {
        Known::Partly
    })
}

/// Whether `lookahead_units` knew every unit of an expression's matches (a fixed number of
/// them), so the units after it follow at known positions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Known {
    Whole,
    Partly,
}

/// A superset of the positions where a match of `expr` can start, or `None` where any
/// position may start one, as for an expression that can match empty anywhere.
pub(super) fn starts(expr: &Expr, flags: Flags) -> Option<Starts> {
    match expr {
        Expr::Sequence(parts) => sequence_starts(parts, flags),
        Expr::Alternation(alternatives) => {
            let mut alternatives = alternatives.iter();
            let first = starts(alternatives.next()?, flags)?;
            alternatives.try_fold(first, |all, alternative| {
                Some(all.union(starts(alternative, flags)?))
            })
        }
        Expr::Capture { body, .. } => starts(body, flags),
        Expr::Mode { body, flags: local } => starts(body, merge_flags(flags, *local)),
        Expr::Assertion(assertion) => Starts::of_anchor(*assertion, flags),
        expr if !nullable(expr) => consuming_starts(expr, flags),
        _ => None,
    }
}

/// A superset of the positions where a match of `expr` that consumes a unit can start, or
/// `None` where any position may; an expression that never consumes starts nowhere.
/// `consuming_starts` of a literal unit matched without case folding.
pub(super) fn literal_starts(value: u32, flags: Flags) -> Starts {
    Starts::new(
        false,
        false,
        UnitSet::of(
            if value < ASCII_UNITS { 1 << value } else { 0 },
            if value < ASCII_UNITS {
                Beyond::Never
            } else {
                Beyond::Literal {
                    value,
                    unicode: flags.unicode,
                }
            },
        ),
    )
}

pub(super) fn consuming_starts(expr: &Expr, flags: Flags) -> Option<Starts> {
    let units = |beyond| Some(Starts::new(false, false, UnitSet::new(beyond)));
    match expr {
        Expr::Literal(value) if !flags.ignore_case => Some(literal_starts(*value, flags)),
        Expr::Literal(value) => units(Beyond::Literal {
            value: *value,
            unicode: flags.unicode,
        }),
        Expr::Dot => units(Beyond::Dot {
            dot_all: flags.dot_all,
        }),
        Expr::Class(class) if class_is_single_unit(class) => {
            units(Beyond::class(class, flags.ignore_case, flags.unicode))
        }
        Expr::Sequence(parts) => sequence_consuming_starts(parts, flags)
            .map(|(found, _)| found.unwrap_or_else(Starts::none)),
        Expr::Alternation(alternatives) => alternatives
            .iter()
            .try_fold(Starts::none(), |all, alternative| {
                Some(all.union(consuming_starts(alternative, flags)?))
            }),
        Expr::Capture { body, .. } | Expr::Repeat { body, .. } => consuming_starts(body, flags),
        Expr::Mode { body, flags: local } => consuming_starts(body, merge_flags(flags, *local)),
        Expr::Assertion(_) | Expr::Lookaround { .. } => Some(Starts::none()),
        _ => None,
    }
}

/// `starts` of a sequence: a match starts where its first part that consumes a unit does,
/// or where an anchor met after only empty parts holds; one whose parts can all match
/// empty without an anchor can start anywhere.
pub(super) fn sequence_starts(parts: &[Expr], flags: Flags) -> Option<Starts> {
    match sequence_consuming_starts(parts, flags)? {
        (found, true) => found,
        (_, false) => None,
    }
}

/// The units a match of a pattern anchored at the subject's start can consume first: the
/// starts (`sequence_consuming_starts`) of the parts after its leading anchor, when they
/// stop at a part that must consume a unit and admit neither end of the subject.
pub(super) fn anchored_first_units(expr: &Expr, flags: Flags) -> Option<UnitSet> {
    let Expr::Sequence(parts) = expr else {
        return None;
    };
    let (Expr::Assertion(anchor), rest) = parts.split_first()? else {
        return None;
    };
    if !Starts::of_anchor(*anchor, flags).is_some_and(|starts| starts.at_start) {
        return None;
    }
    match sequence_consuming_starts(rest, flags)? {
        (Some(starts), true) if !starts.at_start && !starts.at_end => Some(starts.units),
        _ => None,
    }
}

/// Whether `expr` can match the empty string.
pub(super) fn nullable(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Dot | Expr::Class(_) => false,
        Expr::Sequence(parts) => parts.iter().all(nullable),
        Expr::Alternation(alternatives) => alternatives.iter().any(nullable),
        Expr::Capture { body, .. } | Expr::Mode { body, .. } => nullable(body),
        Expr::Repeat { body, min, .. } => *min == 0 || nullable(body),
        Expr::Assertion(_) | Expr::Lookaround { .. } | Expr::Backreference(_) => true,
    }
}

/// `sets` with a byte table for each set a unit repeat scans (`Program::run_end`).
pub(super) fn scanned_sets(mut sets: Vec<MatchSet>, instructions: &[Inst]) -> Box<[MatchSet]> {
    for instruction in instructions {
        if let Inst::UnitRepeat {
            test: UnitTest::Set(set),
            ..
        }
        | Inst::UnitRepeatBack {
            test: UnitTest::Set(set),
            ..
        } = *instruction
        {
            let set = &mut sets[set as usize];
            let ascii = set.table;
            set.bytes.get_or_insert_with(|| {
                Box::new(std::array::from_fn(|unit| {
                    unit < ASCII_UNITS as usize && ascii.contains(unit as u8)
                }))
            });
        }
    }
    sets.into_boxed_slice()
}

/// The entry a search starts at past its literal prefix: the prefix's length when it is unanchored,
/// non-empty and its first instructions are all units.
pub(super) fn prefix_entry(
    prefix_length: usize,
    anchored: bool,
    instructions: &[Inst],
) -> Option<u32> {
    u32::try_from(prefix_length).ok().filter(|length| {
        !anchored
            && *length > 0
            && instructions[..prefix_length]
                .iter()
                .all(|instruction| matches!(instruction, Inst::Unit(_)))
    })
}

/// The code of `expr` compiled for a program with `capture_count` captures, or `None` when it
/// does not compile or its registers overflow.
pub(super) fn code_of(expr: &Expr, flags: Flags, capture_count: usize) -> Option<Compiler> {
    let mut compiler = Compiler {
        registers: u32::try_from(REGISTERS_PER_CAPTURE * capture_count).ok()?,
        ..Compiler::default()
    };
    compiler.compile(expr, flags).ok()?;
    compiler.emit(Inst::Match);
    Some(compiler)
}

/// The starts of `expr`, whether a match can only start at the subject's start, and the ASCII
/// scan its starts allow.
pub(super) fn start_facts(expr: &Expr, flags: Flags) -> (Option<Starts>, bool, AsciiScan) {
    let starts = starts(expr, flags);
    let anchored = starts.as_ref().is_some_and(|starts| starts.only_at_start);
    let scan = starts.as_ref().map_or(AsciiScan::Nothing, |starts| {
        AsciiScan::of(starts.units.ascii)
    });
    (starts, anchored, scan)
}

/// The possessive marks of `compiler`'s code, then the restart skip and the inner literal a run
/// of the program uses, given whether the match is `scanned` (anchored or with a prefix).
pub(super) fn possessive_plan(
    compiler: &mut Compiler,
    scanned: bool,
) -> (Option<UnitTest>, Option<(UnitTest, u8)>) {
    possessive::mark(&mut compiler.instructions, &compiler.sets);
    let restart_skip = possessive::restart_skip(&compiler.instructions, scanned);
    let inner_literal =
        possessive::run_then_literal(&compiler.instructions, &compiler.sets, scanned);
    (restart_skip, inner_literal)
}

/// The set of the first unit of an anchored program, when `anchored` and `expr` has one.
pub(super) fn anchored_first_set(
    expr: &Expr,
    flags: Flags,
    anchored: bool,
) -> Option<Box<MatchSet>> {
    anchored
        .then(|| anchored_first_units(expr, flags))
        .flatten()
        .map(|units| Box::new(MatchSet::from(units)))
}
