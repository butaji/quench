//! `util.diff`: Node's Myers line diff (internal/assert/myers_diff.js) over the code units of
//! strings or the strings of arrays.
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// `util.diff`'s operations: an item only in `actual`, in both, or only in `expected`.
const INSERTED: f64 = 1.0;
const UNCHANGED: f64 = 0.0;
const DELETED: f64 = -1.0;

/// The step between the diagonals Myers' search visits on one level.
const DIAGONAL_STRIDE: isize = 2;

/// `validateInput`: a string's code units, or an array of strings, as diff items.
fn diff_items(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<Vec<Vec<u16>>, RootedError> {
    if let Some(units) = c.string_code_units(value)? {
        return Ok(units.into_iter().map(|unit| vec![unit]).collect());
    }
    ensure_built(c.is_array_rooted(value)?, || {
        crate::modules::util_shared_vm::argument_type_error(c, value, name, "string")
    })?;
    let mut items = Vec::new();
    for (index, item) in c.array_like_values_rooted(value)?.into_iter().enumerate() {
        match c.string_code_units(item)? {
            Some(units) => items.push(units),
            None => {
                return Err(crate::modules::util_shared_vm::argument_type_error(
                    c,
                    item,
                    &format!("{name}[{index}]"),
                    "string",
                )?);
            }
        }
    }
    Ok(items)
}

/// The diagonal `diagonal` lives at in the `v` array, which spans `-max..=max`.
fn diagonal_index(diagonal: isize, max: usize) -> usize {
    (diagonal + max as isize) as usize
}

/// Whether Myers' search reaches diagonal `diagonal` at `level` from the next diagonal (a
/// step down) rather than from the previous one (a step across).
fn comes_from_next(v: &[usize], index: usize, diagonal: isize, level: isize) -> bool {
    diagonal == -level || (diagonal != level && v[index - 1] < v[index + 1])
}

/// Extends every diagonal of `level` as far as the common items reach; `true` once the end of
/// both sequences is reached.
fn advance_level(
    v: &mut [usize],
    actual: &[Vec<u16>],
    expected: &[Vec<u16>],
    level: isize,
    max: usize,
) -> bool {
    let mut diagonal = -level;
    while diagonal <= level {
        let index = diagonal_index(diagonal, max);
        let mut x = if comes_from_next(v, index, diagonal, level) {
            v[index + 1]
        } else {
            v[index - 1] + 1
        };
        let mut y = (x as isize - diagonal) as usize;
        while x < actual.len() && y < expected.len() && actual[x] == expected[y] {
            x += 1;
            y += 1;
        }
        v[index] = x;
        if x >= actual.len() && y >= expected.len() {
            return true;
        }
        diagonal += DIAGONAL_STRIDE;
    }
    false
}

/// Myers' forward search: the `v` array as it stood before each level, up to the level that
/// reaches the end.
fn myers_trace(actual: &[Vec<u16>], expected: &[Vec<u16>], max: usize) -> Vec<Vec<usize>> {
    let mut v = vec![0usize; SIDES * max + 1];
    let mut trace = Vec::new();
    for level in 0..=max as isize {
        trace.push(v.clone());
        if advance_level(&mut v, actual, expected, level, max) {
            break;
        }
    }
    trace
}

/// Myers' backtrack over the trace: the operations, last first and then reversed.
fn myers_backtrack<'a>(
    actual: &'a [Vec<u16>],
    expected: &'a [Vec<u16>],
    trace: &[Vec<usize>],
    max: usize,
) -> Vec<(f64, &'a [u16])> {
    let (mut x, mut y) = (actual.len(), expected.len());
    let mut result = Vec::new();
    for (level, v) in trace.iter().enumerate().rev() {
        let level = level as isize;
        let diagonal = x as isize - y as isize;
        let index = diagonal_index(diagonal, max);
        let previous = if comes_from_next(v, index, diagonal, level) {
            diagonal + 1
        } else {
            diagonal - 1
        };
        let previous_x = v[diagonal_index(previous, max)];
        let previous_y = previous_x as isize - previous;
        while x > previous_x && y as isize > previous_y {
            result.push((UNCHANGED, actual[x - 1].as_slice()));
            x -= 1;
            y -= 1;
        }
        if level > 0 {
            if x > previous_x {
                result.push((INSERTED, actual[x - 1].as_slice()));
                x -= 1;
            } else {
                result.push((DELETED, expected[y - 1].as_slice()));
                y -= 1;
            }
        }
    }
    result.reverse();
    result
}

/// Node's `myersDiff` (internal/assert/myers_diff.js), as (operation, item).
fn myers_diff<'a>(actual: &'a [Vec<u16>], expected: &'a [Vec<u16>]) -> Vec<(f64, &'a [u16])> {
    let max = actual.len() + expected.len();
    let trace = myers_trace(actual, expected, max);
    myers_backtrack(actual, expected, &trace, max)
}

/// `util.diff(actual, expected)`.
pub(crate) fn diff(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let actual = args.first().copied().unwrap_or(undefined);
    let expected = args.get(1).copied().unwrap_or(undefined);
    let actual_items = diff_items(c, actual, "actual")?;
    let expected_items = diff_items(c, expected, "expected")?;
    if c.strict_equal_rooted(actual, expected)?
        || (actual_items.is_empty() && expected_items.is_empty())
    {
        return c.array_rooted(&[]);
    }
    let mut entries = Vec::new();
    for (operation, item) in myers_diff(&actual_items, &expected_items) {
        let operation = c.number(operation);
        let item = c.string_units_rooted(item);
        entries.push(c.array_rooted(&[operation, item])?);
    }
    c.array_rooted(&entries)
}
