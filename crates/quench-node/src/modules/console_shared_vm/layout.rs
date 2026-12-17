//! The layout of inspected containers: the line-fitting of `reduceToSingleString` and the
//! column grouping of `groupArrayElements` for long arrays.

/// `inspectDefaultOptions.breakLength`: the width a container's entries share one line within.
pub(super) const BREAK_LENGTH: usize = 80;
/// `reduceToSingleString`'s constant start, "next to all other factors that may reduce
/// `breakLength`".
pub(crate) const SINGLE_LINE_START: usize = 10;
/// Arrays of more entries are grouped into columns (`groupArrayElements`).
pub(super) const MAX_UNGROUPED_ARRAY_ENTRIES: usize = 6;
/// `groupArrayElements`: the comma and space after each entry.
pub(crate) const SEPARATOR_SPACE: usize = 2;
/// `groupArrayElements` groups only when this many entries fit next to each other...
pub(super) const MIN_GROUPED_COLUMNS: usize = 3;
/// ...and no entry is longer than this share of all of them, or every entry is at most
/// `SHORT_ENTRY_WIDTH` wide.
pub(super) const GROUPED_LENGTH_SHARE: f64 = 5.0;
pub(super) const SHORT_ENTRY_WIDTH: usize = 6;
/// `groupArrayElements`'s expected character height in widths, which makes its grid square.
pub(super) const APPROX_CHAR_HEIGHTS: f64 = 2.5;
/// `groupArrayElements`'s reduction of the widest entry before its bias.
pub(super) const BIASED_MAX_OFFSET: f64 = 3.0;
/// `groupArrayElements`'s columns per `compact` level, and its most columns.
pub(super) const GROUPED_COLUMNS_PER_COMPACT: usize = 4;
pub(super) const MAX_GROUPED_COLUMNS: usize = 15;
/// The indentation `formatProperty` adds for a container's entries.
pub(crate) const ENTRY_INDENTATION: usize = 2;
/// `inspectDefaultOptions.compact`: a container whose most recently inspected descendant is
/// fewer levels below it shares one line, when its entries fit.
pub(super) const COMPACT: usize = 3;

/// `reduceToSingleString`'s one line: `entries` between `open` and `close` when they fit within
/// `BREAK_LENGTH` past `indentation` and none spans lines.
pub(super) fn single_line(
    entries: &[String],
    open: &str,
    close: &str,
    indentation: usize,
) -> Option<String> {
    // `isBelowBreakLength` with no base.
    let start = entries.len() + indentation + open.len() + SINGLE_LINE_START;
    let below = entries.len() + start + entries.len() <= BREAK_LENGTH
        && entries.iter().map(String::len).sum::<usize>() + entries.len() + start <= BREAK_LENGTH;
    let joined = entries.join(", ");
    (below && !joined.contains('\n')).then(|| format!("{open} {joined} {close}"))
}

/// `reduceToSingleString`: `entries` on one line when `compact` and they fit, else one per line.
pub(super) fn reduce_to_string(
    entries: &[String],
    compact: bool,
    open: &str,
    close: &str,
    indentation: usize,
) -> String {
    compact
        .then(|| single_line(entries, open, close, indentation))
        .flatten()
        .unwrap_or_else(|| multi_line(entries, open, close, indentation))
}

/// `reduceToSingleString`'s several lines: each entry on its own line, indented past
/// `indentation` and `ENTRY_INDENTATION`.
pub(super) fn multi_line(
    entries: &[String],
    open: &str,
    close: &str,
    indentation: usize,
) -> String {
    let indentation = format!("\n{}", " ".repeat(indentation));
    let entry_indentation = " ".repeat(ENTRY_INDENTATION);
    format!(
        "{open}{indentation}{entry_indentation}{}{indentation}{close}",
        entries.join(&format!(",{indentation}{entry_indentation}"))
    )
}

/// `entries` of a container, grouped into columns when they are an array of more than
/// `MAX_UNGROUPED_ARRAY_ENTRIES`.
pub(super) fn group_members(
    entries: Vec<String>,
    array: bool,
    numeric: bool,
    indentation: usize,
) -> Vec<String> {
    if array && entries.len() > MAX_UNGROUPED_ARRAY_ENTRIES {
        group_array_elements(entries, numeric, indentation)
    } else {
        entries
    }
}

/// `groupArrayElements` for an array's `entries`, every one ASCII, when their widths allow:
/// rows of columns, numbers right-aligned (`numeric`) and other values left-aligned.
pub(super) fn group_array_elements(
    entries: Vec<String>,
    numeric: bool,
    indentation: usize,
) -> Vec<String> {
    let widths = entry_widths(&entries);
    let Some(columns) = grouped_columns(&widths, indentation) else {
        return entries;
    };
    let column_widths = grouped_column_widths(&widths, columns);
    grouped_rows(&entries, &widths, &column_widths, numeric)
}

/// `getStringWidth` of each ASCII entry: every character from the space up.
fn entry_widths(entries: &[String]) -> Vec<usize> {
    entries
        .iter()
        .map(|entry| entry.bytes().filter(|&byte| byte >= b' ').count())
        .collect()
}

/// The number of columns `groupArrayElements` groups `widths` into, or `None` when they stay
/// one entry per row.
fn grouped_columns(widths: &[usize], indentation: usize) -> Option<usize> {
    let count = widths.len();
    let total = widths
        .iter()
        .map(|width| width + SEPARATOR_SPACE)
        .sum::<usize>();
    let max_width = widths.iter().copied().max().unwrap_or(0);
    let actual_max = max_width + SEPARATOR_SPACE;
    if actual_max * MIN_GROUPED_COLUMNS + indentation >= BREAK_LENGTH
        || !(total as f64 / actual_max as f64 > GROUPED_LENGTH_SHARE
            || max_width <= SHORT_ENTRY_WIDTH)
    {
        return None;
    }
    let average_bias = (actual_max as f64 - total as f64 / count as f64).sqrt();
    let biased_max = (actual_max as f64 - BIASED_MAX_OFFSET - average_bias).max(1.0);
    let columns =
        ((APPROX_CHAR_HEIGHTS * biased_max * count as f64).sqrt() / biased_max).round() as usize;
    let columns = columns
        .min((BREAK_LENGTH - indentation) / actual_max)
        .min(COMPACT * GROUPED_COLUMNS_PER_COMPACT)
        .min(MAX_GROUPED_COLUMNS);
    (columns > 1).then_some(columns)
}

/// The width of each of `columns` grouped columns: its widest entry, and the separator.
fn grouped_column_widths(widths: &[usize], columns: usize) -> Vec<usize> {
    (0..columns)
        .map(|column| {
            widths
                .iter()
                .skip(column)
                .step_by(columns)
                .copied()
                .max()
                .unwrap_or(0)
                + SEPARATOR_SPACE
        })
        .collect()
}

/// `text` padded to `width`: on the left when `numeric`, else on the right.
fn pad_entry(text: String, width: usize, numeric: bool) -> String {
    let fill = " ".repeat(width.saturating_sub(text.len()));
    if numeric {
        fill + &text
    } else {
        text + &fill
    }
}

/// The rows of `entries` in the columns `column_widths` gives, each entry padded to its column.
fn grouped_rows(
    entries: &[String],
    widths: &[usize],
    column_widths: &[usize],
    numeric: bool,
) -> Vec<String> {
    let count = entries.len();
    let columns = column_widths.len();
    let mut rows = Vec::with_capacity(count.div_ceil(columns));
    for start in (0..count).step_by(columns) {
        let end = (start + columns).min(count);
        let mut row = String::new();
        for index in start..end - 1 {
            let width = column_widths[index - start] + entries[index].len() - widths[index];
            row += &pad_entry(format!("{}, ", entries[index]), width, numeric);
        }
        let last = end - 1;
        row += &if numeric {
            let width =
                column_widths[last - start] + entries[last].len() - widths[last] - SEPARATOR_SPACE;
            pad_entry(entries[last].clone(), width, numeric)
        } else {
            entries[last].clone()
        };
        rows.push(row);
    }
    rows
}
