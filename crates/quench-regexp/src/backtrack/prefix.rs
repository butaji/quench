use super::*;

/// The ASCII units every match of `expr` begins with (`PrefixUnit`), whether matched
/// exactly or without case. Every unit compiles to one `Inst::Unit`, so a run whose start
/// the prefix scan found may begin after them (`Program::entry`).
pub(super) fn literal_prefix(expr: &Expr, flags: Flags, prefix: &mut Vec<PrefixUnit>) -> bool {
    match expr {
        Expr::Literal(value) if !flags.ignore_case && *value < ASCII_UNITS => {
            prefix.push(PrefixUnit {
                folded: *value as u8,
                case_bit: 0,
            });
            true
        }
        Expr::Literal(value) if *value < ASCII_UNITS => {
            // An ASCII subject holds only the literal's ASCII forms (`Beyond::ascii_mask`).
            let forms = Beyond::Literal {
                value: *value,
                unicode: flags.unicode,
            }
            .ascii_mask();
            let Some(unit) = PrefixUnit::of(forms) else {
                return false;
            };
            prefix.push(unit);
            true
        }
        Expr::Sequence(parts) => {
            for part in parts {
                if !literal_prefix(part, flags, prefix) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}
/// The starts of a sequence's consuming matches: the union of each part's
/// (`consuming_starts`) up to its first part that cannot match empty, or up to an anchor
/// met after only empty parts, which adds its own position. Zero-width tests other than
/// anchors (word boundaries, lookarounds) leave the candidates to the parts that follow.
/// The flag tells whether the walk stopped there, rather than running past every part,
/// as a sequence that can match empty anywhere does.
pub(super) fn sequence_consuming_starts(
    parts: &[Expr],
    flags: Flags,
) -> Option<(Option<Starts>, bool)> {
    let mut found: Option<Starts> = None;
    let add = |found: &mut Option<Starts>, more: Starts| {
        *found = Some(match found.take() {
            Some(all) => all.union(more),
            None => more,
        });
    };
    for part in parts {
        if let Expr::Assertion(assertion) = part {
            if let Some(anchor) = Starts::of_anchor(*assertion, flags) {
                add(&mut found, anchor);
                return Some((found, true));
            }
            continue;
        }
        if matches!(part, Expr::Lookaround { .. }) {
            continue;
        }
        add(&mut found, consuming_starts(part, flags)?);
        if !nullable(part) {
            return Some((found, true));
        }
    }
    Some((found, false))
}
