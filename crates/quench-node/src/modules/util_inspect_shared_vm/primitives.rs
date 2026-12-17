//! Primitive values' text and style (`formatPrimitive`, `formatNumber`, `formatBigInt`), the
//! `numericSeparator` digit groups, and `stylizeWithColor`.

use super::options::Compact;
use super::text::{plural, quote};
use super::*;
use crate::modules::console_shared_vm::{ENTRY_INDENTATION, STRING_LINE_RESERVE};
use crate::modules::js::number_option;

/// `kMinLineWidth`: strings at most this long are never split into lines.
const MIN_LINE_WIDTH: usize = 16;
/// `numericSeparator` writes an underscore between groups of this many digits.
const NUMERIC_SEPARATOR_GROUP: usize = 3;

impl Inspector {
    /// `formatPrimitive`: a long string is split at its line breaks; anything else is quoted.
    pub(super) fn format_primitive(
        &mut self,
        c: &mut Context<'_>,
        value: RootId,
    ) -> Result<String, RootedError> {
        if type_of(c, value) != ValueType::String {
            let (text, style) = primitive_text(c, value, self.options.numeric_separator)?;
            return self.stylize(c, &text, style);
        }
        let mut units = c.string_code_units(value)?.unwrap_or_default();
        let mut trailer = String::new();
        if units.len() as f64 > self.options.max_string_length {
            let keep = self.options.max_string_length.max(0.0) as usize;
            let remaining = units.len() - keep;
            units.truncate(keep);
            trailer = format!("... {remaining} more character{}", plural(remaining));
        }
        if self.options.compact != Compact::Single
            && units.len() > MIN_LINE_WIDTH
            && units.len() as f64
                > self.options.break_length - (self.indentation + STRING_LINE_RESERVE) as f64
        {
            let mut lines = Vec::new();
            for line in units.split_inclusive(|unit| *unit == u16::from(b'\n')) {
                lines.push(self.stylize(c, &quote(line), "string")?);
            }
            let separator = format!(" +\n{}", " ".repeat(self.indentation + ENTRY_INDENTATION));
            return Ok(lines.join(&separator) + &trailer);
        }
        Ok(self.stylize(c, &quote(&units), "string")? + &trailer)
    }
}

/// `formatNumber`, `formatBigInt` and the other primitives' text, with their style.
pub(super) fn primitive_text(
    c: &mut Context<'_>,
    value: RootId,
    numeric_separator: bool,
) -> Result<(String, &'static str), RootedError> {
    Ok(match type_of(c, value) {
        ValueType::Number => (number_text(c, value, numeric_separator)?, "number"),
        ValueType::BigInt => {
            let digits = c.to_string(value)?;
            (
                format!(
                    "{}n",
                    if numeric_separator {
                        add_numeric_separator(&digits)
                    } else {
                        digits
                    }
                ),
                "bigint",
            )
        }
        ValueType::Boolean => (c.to_string(value)?, "boolean"),
        ValueType::Undefined => ("undefined".to_owned(), "undefined"),
        ValueType::Null => ("null".to_owned(), "null"),
        ValueType::String => (c.to_string(value)?, "string"),
        _ => {
            let text = call_primordial(c, "symbolToString", value, &[])?;
            (c.to_string(text)?, "symbol")
        }
    })
}

/// `formatNumber` without its style.
pub(super) fn number_text(
    c: &mut Context<'_>,
    value: RootId,
    numeric_separator: bool,
) -> Result<String, RootedError> {
    let number = number_option(c, value).unwrap_or(f64::NAN);
    if !numeric_separator {
        return quench_runtime::inspect_number(
            number,
            |text| Ok(text.to_owned()),
            || c.to_string(value),
        );
    }
    let text = c.to_string(value)?;
    let integer = number.trunc();
    let integer_root = c.number(integer);
    let integer_text = c.to_string(integer_root)?;
    if integer == number {
        if !number.is_finite() || integer_text.contains('e') {
            return Ok(integer_text);
        }
        return Ok(add_numeric_separator(&integer_text));
    }
    if number.is_nan() {
        return Ok(integer_text);
    }
    let fraction = text.get(integer_text.len() + 1..).unwrap_or_default();
    Ok(format!(
        "{}.{}",
        add_numeric_separator(&integer_text),
        add_numeric_separator_end(fraction)
    ))
}

fn add_numeric_separator(integer: &str) -> String {
    let start = usize::from(integer.starts_with('-'));
    let mut result = String::new();
    let mut index = integer.len();
    while index > start + NUMERIC_SEPARATOR_GROUP {
        result = format!(
            "_{}{result}",
            &integer[index - NUMERIC_SEPARATOR_GROUP..index]
        );
        index -= NUMERIC_SEPARATOR_GROUP;
    }
    if index == integer.len() {
        integer.to_owned()
    } else {
        format!("{}{result}", &integer[..index])
    }
}

fn add_numeric_separator_end(fraction: &str) -> String {
    let mut result = String::new();
    let mut index = 0;
    while index + NUMERIC_SEPARATOR_GROUP < fraction.len() {
        result.push_str(&fraction[index..index + NUMERIC_SEPARATOR_GROUP]);
        result.push('_');
        index += NUMERIC_SEPARATOR_GROUP;
    }
    if index == 0 {
        fraction.to_owned()
    } else {
        format!("{result}{}", &fraction[index..])
    }
}

/// `stylizeWithColor`: reads the current `inspect.styles` and `inspect.colors`.
pub(super) fn stylize_with_color(
    c: &mut Context<'_>,
    text: &str,
    style: &str,
) -> Result<String, RootedError> {
    let styles = primordial(c, "styles")?;
    let style = get(c, styles, style)?;
    if type_of(c, style) == ValueType::Undefined {
        return Ok(text.to_owned());
    }
    let colors = primordial(c, "colors")?;
    let key = c.to_string(style)?;
    let color = get(c, colors, &key)?;
    if type_of(c, color) == ValueType::Undefined {
        return Ok(text.to_owned());
    }
    let open = get(c, color, "0")?;
    let close = get(c, color, "1")?;
    let open = c.to_string(open)?;
    let close = c.to_string(close)?;
    Ok(format!("\u{1b}[{open}m{text}\u{1b}[{close}m"))
}
