//! The layout of a container's entries: `reduceToSingleString` chooses one line or one entry per
//! line, `isBelowBreakLength` measures, and `groupArrayElements` lines short array entries up
//! in columns.

use super::options::Compact;
use super::text::{js_length, pad};
use super::*;
use crate::modules::console_shared_vm::{SEPARATOR_SPACE, SINGLE_LINE_START};

/// `reduceToSingleString`: arrays with more output entries than this are grouped.
const GROUPING_MIN_ENTRIES: usize = 6;
/// `groupArrayElements`: a character is about this many times as high as wide.
const APPROXIMATE_CHARACTER_HEIGHT: f64 = 2.5;
/// `groupArrayElements`: at least this many columns must fit next to each other.
const MIN_GROUP_COLUMNS: usize = 3;
/// `groupArrayElements`: an entry longer than this share of the total prevents grouping.
const GROUP_LENGTH_SHARE: f64 = 5.0;
/// `groupArrayElements`: entries at most this long group whatever their share.
const GROUP_SHORT_ENTRY: usize = 6;
/// `groupArrayElements`: columns per `compact` level.
const COLUMNS_PER_COMPACT_LEVEL: f64 = 4.0;
/// `groupArrayElements`: the most columns of a grouped array.
const MAX_GROUP_COLUMNS: f64 = 15.0;

impl Inspector {
    /// `reduceToSingleString`. `numeric` says whether an array's entries are all numbers,
    /// which right-aligns grouped columns; `None` when there is no array.
    pub(super) fn reduce_to_single_string(
        &self,
        mut output: Vec<String>,
        base: &str,
        braces: &(String, String),
        extras: Extras,
        recurse_times: usize,
        numeric: Option<bool>,
    ) -> String {
        match self.options.compact {
            Compact::Single => self.reduce_compact_single(output, base, braces),
            Compact::Lines(levels) if levels >= 1.0 => {
                let entries = output.len();
                if extras == Extras::Array && entries > GROUPING_MIN_ENTRIES {
                    output = self.group_array_elements(output, numeric);
                }
                if ((self.current_depth - recurse_times) as f64) < levels && entries == output.len()
                {
                    if let Some(line) = self.joined_on_one_line(&output, base, braces) {
                        return line;
                    }
                }
                self.multi_line(output, base, braces)
            }
            Compact::Lines(_) | Compact::Never => self.multi_line(output, base, braces),
        }
    }

    /// The `compact: true` form: one line when the entries fit `breakLength`, otherwise one
    /// entry per line.
    fn reduce_compact_single(
        &self,
        output: Vec<String>,
        base: &str,
        braces: &(String, String),
    ) -> String {
        let spaced_base = if base.is_empty() {
            String::new()
        } else {
            format!(" {base}")
        };
        if self.is_below_break_length(&output, 0, base) {
            return format!(
                "{}{spaced_base} {} {}",
                braces.0,
                output.join(", "),
                braces.1
            );
        }
        let indentation = " ".repeat(self.indentation);
        let line = if base.is_empty() && js_length(&braces.0) == 1 {
            " ".to_owned()
        } else {
            format!("{spaced_base}\n{indentation}  ")
        };
        format!(
            "{}{line}{} {}",
            braces.0,
            output.join(&format!(",\n{indentation}  ")),
            braces.1
        )
    }

    /// The one-line form of `output` when its entries fit `breakLength` and hold no line
    /// break; `None` otherwise.
    fn joined_on_one_line(
        &self,
        output: &[String],
        base: &str,
        braces: &(String, String),
    ) -> Option<String> {
        let start = output.len()
            + self.indentation
            + js_length(&braces.0)
            + js_length(base)
            + SINGLE_LINE_START;
        if !self.is_below_break_length(output, start, base) {
            return None;
        }
        let joined = output.join(", ");
        if joined.contains('\n') {
            return None;
        }
        let base = if base.is_empty() {
            String::new()
        } else {
            format!("{base} ")
        };
        Some(format!("{base}{} {joined} {}", braces.0, braces.1))
    }

    /// One entry per line, indented under the braces.
    fn multi_line(&self, output: Vec<String>, base: &str, braces: &(String, String)) -> String {
        let indentation = format!("\n{}", " ".repeat(self.indentation));
        let base = if base.is_empty() {
            String::new()
        } else {
            format!("{base} ")
        };
        format!(
            "{base}{}{indentation}  {}{indentation}{}",
            braces.0,
            output.join(&format!(",{indentation}  ")),
            braces.1
        )
    }

    fn is_below_break_length(&self, output: &[String], start: usize, base: &str) -> bool {
        let mut total = output.len() + start;
        if (total + output.len()) as f64 > self.options.break_length {
            return false;
        }
        for entry in output {
            total += self.visible_length(entry);
            if total as f64 > self.options.break_length {
                return false;
            }
        }
        base.is_empty() || !base.contains('\n')
    }

    /// `groupArrayElements`: lines short entries up in columns.
    fn group_array_elements(&self, output: Vec<String>, numeric: Option<bool>) -> Vec<String> {
        let mut output_length = output.len();
        if self.options.max_array_length < output.len() as f64 {
            output_length -= 1;
        }
        let data_length: Vec<usize> = output[..output_length]
            .iter()
            .map(|entry| self.visible_length(entry))
            .collect();
        let Some(columns) = self.grouped_columns(&data_length, output.len()) else {
            return output;
        };
        let max_line_length = column_widths(&data_length, columns);
        let mut grouped = join_grouped_rows(
            &output,
            &data_length,
            &max_line_length,
            columns,
            numeric.unwrap_or(true),
        );
        if self.options.max_array_length < output.len() as f64 {
            grouped.push(output[output_length].clone());
        }
        grouped
    }

    /// The number of columns `groupArrayElements` lays `data_length`'s entries in, `None`
    /// when they stay one per line. `entries` is the whole output's length, which the average
    /// bias divides by.
    fn grouped_columns(&self, data_length: &[usize], entries: usize) -> Option<usize> {
        let total_length: usize = data_length
            .iter()
            .map(|length| length + SEPARATOR_SPACE)
            .sum();
        let max_length = data_length.iter().copied().max().unwrap_or_default();
        let actual_max = max_length + SEPARATOR_SPACE;
        let fits = ((actual_max * MIN_GROUP_COLUMNS + self.indentation) as f64)
            < self.options.break_length;
        if !fits
            || !(total_length as f64 / actual_max as f64 > GROUP_LENGTH_SHARE
                || max_length <= GROUP_SHORT_ENTRY)
        {
            return None;
        }
        let average_bias = (actual_max as f64 - total_length as f64 / entries as f64).sqrt();
        let biased_max = (actual_max as f64 - MIN_GROUP_COLUMNS as f64 - average_bias).max(1.0);
        let levels = match self.options.compact {
            Compact::Lines(levels) => levels,
            Compact::Single | Compact::Never => 0.0,
        };
        let columns = ((APPROXIMATE_CHARACTER_HEIGHT * biased_max * data_length.len() as f64)
            .sqrt()
            / biased_max)
            .round()
            .min(
                ((self.options.break_length - self.indentation as f64) / actual_max as f64).floor(),
            )
            .min(levels * COLUMNS_PER_COMPACT_LEVEL)
            .min(MAX_GROUP_COLUMNS);
        (columns > 1.0 && !columns.is_nan()).then_some(columns as usize)
    }
}

/// The width of each grouped column: its widest entry and the separator after it.
fn column_widths(data_length: &[usize], columns: usize) -> Vec<usize> {
    (0..columns)
        .map(|column| {
            data_length
                .iter()
                .skip(column)
                .step_by(columns)
                .copied()
                .max()
                .unwrap_or_default()
                + SEPARATOR_SPACE
        })
        .collect()
}

/// The grouped rows: each row's entries padded to their column widths, the last one unpadded
/// unless numbers align on the right.
fn join_grouped_rows(
    output: &[String],
    data_length: &[usize],
    max_line_length: &[usize],
    columns: usize,
    pad_start: bool,
) -> Vec<String> {
    let output_length = data_length.len();
    let mut grouped = Vec::new();
    for row in (0..output_length).step_by(columns) {
        let end = (row + columns).min(output_length);
        let mut line = String::new();
        for index in row..end - 1 {
            let padding =
                max_line_length[index - row] + js_length(&output[index]) - data_length[index];
            line.push_str(&pad(&format!("{}, ", output[index]), padding, pad_start));
        }
        let last = end - 1;
        if pad_start {
            let padding = max_line_length[last - row] + js_length(&output[last])
                - data_length[last]
                - SEPARATOR_SPACE;
            line.push_str(&pad(&output[last], padding, true));
        } else {
            line.push_str(&output[last]);
        }
        grouped.push(line);
    }
    grouped
}
