use super::*;

/// The hidden slots a formatted string's parts depend on.
struct PartsStyle {
    locale: String,
    style: String,
    unit: String,
    currency: String,
    currency_display: String,
}

/// The prefix label a unit style writes ahead of its number in some locales, and the text it
/// consumes from the prefix.
fn unit_prefix_label(locale: &str, rest: &str) -> Option<(&'static str, &'static str)> {
    if locale.starts_with("ja") && rest.starts_with("時速 ") {
        Some(("時速", "時速 "))
    } else if locale.starts_with("ko") && rest.starts_with("시속 ") {
        Some(("시속", "시속 "))
    } else if locale.starts_with("zh-TW") && rest.starts_with("每小時 ") {
        Some(("每小時", "每小時 "))
    } else {
        None
    }
}

#[quench_macros::ext(IntlNumberPartsVm)]
impl Vm {
    pub(super) fn intl_number_format_format_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let formatted = vm.intl_number_format_format(p, this, args)?;
            let Some(formatted) = vm.heap_reads().string(formatted) else {
                return Err(JsError("NumberFormat output is not a string".into()));
            };
            let text = formatted.to_string();
            let parts = vm.number_format_parts_for_text(this, &text)?;
            Ok(
                vm.allocate_array(quench_runtime::library_surface::ArrayObject::new(
                    Self::empty_object(vm.array_prototype_for_realm(vm.core.realm.globals)),
                    parts,
                )),
            )
        })
    }

    fn number_format_tag_parts(
        &mut self,
        p: &ResidualProgram,
        array: Value,
        source: &str,
    ) -> Result<Vec<Value>, JsError> {
        let length = self.array_like_length(p, array)?;
        (0..length)
            .map(|index| {
                let part = self.get_index(p, array, Value::number(index as f64))?;
                self.set_intl_string_property(part, "source", source)?;
                Ok(part)
            })
            .collect()
    }

    fn number_format_parts_text(
        &mut self,
        p: &ResidualProgram,
        array: Value,
    ) -> Result<String, JsError> {
        let length = self.array_like_length(p, array)?;
        let value_atom = self.atom_state.runtime_atoms.value;
        let mut text = String::new();
        for index in 0..length {
            let part = self.get_index(p, array, Value::number(index as f64))?;
            let value = self.get_property(p, part, value_atom)?;
            text.push_str(&self.to_string(p, value)?);
        }
        Ok(text)
    }

    fn number_format_part(
        &mut self,
        kind: &str,
        value: &str,
        unit: Option<&str>,
    ) -> Result<Value, JsError> {
        let object = self.allocate_object(Self::empty_object(
            self.realm_object_prototype(self.core.realm.globals),
        ));
        self.set_intl_string_property(object, "type", kind)?;
        self.set_intl_string_property(object, "value", value)?;
        if let Some(unit) = unit {
            self.set_intl_string_property(object, "unit", unit)?;
        }
        Ok(object)
    }

    /// Reads the hidden slots a formatted string's parts depend on.
    fn parts_style(&self, formatter: Value) -> PartsStyle {
        PartsStyle {
            locale: self
                .hidden_string(formatter, NUMBER_FORMAT_LOCALE_SLOT)
                .unwrap_or_default(),
            style: self
                .hidden_string(formatter, NUMBER_FORMAT_STYLE_SLOT)
                .unwrap_or_default(),
            unit: self
                .hidden_string(formatter, NUMBER_FORMAT_UNIT_SLOT)
                .unwrap_or_default(),
            currency: self
                .hidden_string(formatter, NUMBER_FORMAT_CURRENCY_SLOT)
                .unwrap_or_default(),
            currency_display: self
                .hidden_string(formatter, NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT)
                .unwrap_or_else(|| "symbol".into()),
        }
    }

    fn number_format_parts_for_text(
        &mut self,
        formatter: Value,
        text: &str,
    ) -> Result<Vec<Value>, JsError> {
        if text == "NaN" || text == "非數值" {
            return Ok(vec![self.number_format_part("nan", text, None)?]);
        }
        if let Some(nan) = text
            .strip_prefix('+')
            .filter(|value| matches!(*value, "NaN" | "非數值"))
        {
            return Ok(vec![
                self.number_format_part("plusSign", "+", None)?,
                self.number_format_part("nan", nan, None)?,
            ]);
        }
        let style = self.parts_style(formatter);
        let first_numeric = text
            .char_indices()
            .find(|(_, character)| character.is_numeric() || *character == '∞');
        let Some((number_start, first_character)) = first_numeric else {
            return Ok(vec![self.number_format_part("nan", text, None)?]);
        };
        if first_character == '∞' {
            let mut parts = self.number_format_prefix_parts(&style, &text[..number_start])?;
            parts.push(self.number_format_part("infinity", "∞", None)?);
            return Ok(parts);
        }
        let number_end = text
            .char_indices()
            .filter(|(_, character)| character.is_numeric())
            .map(|(index, character)| index + character.len_utf8())
            .next_back()
            .unwrap_or(number_start);
        let mut parts = self.number_format_prefix_parts(&style, &text[..number_start])?;
        self.number_format_numeric_parts(&style, &text[number_start..number_end], &mut parts)?;
        self.number_format_suffix_parts(&style, &text[number_end..], &mut parts)?;
        Ok(parts)
    }

    /// The integer, fraction and exponent parts of a formatted number's digits.
    fn number_format_numeric_parts(
        &mut self,
        style: &PartsStyle,
        number: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let decimal = if uses_comma_decimal(&style.locale) {
            ','
        } else {
            '.'
        };
        let grouping = if decimal == ',' { '.' } else { ',' };
        let (mantissa, exponent) = number.split_once('E').unwrap_or((number, ""));
        let (integer, fraction) = mantissa.split_once(decimal).unwrap_or((mantissa, ""));
        self.number_format_integer_parts(integer, grouping, parts)?;
        if !fraction.is_empty() {
            parts.push(self.number_format_part("decimal", &decimal.to_string(), None)?);
            parts.push(self.number_format_part("fraction", fraction, None)?);
        }
        if !exponent.is_empty() {
            self.number_format_exponent_parts(exponent, parts)?;
        }
        Ok(())
    }

    fn number_format_integer_parts(
        &mut self,
        integer: &str,
        grouping: char,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let mut digits = String::new();
        for character in integer.chars() {
            if character == grouping {
                if !digits.is_empty() {
                    parts.push(self.number_format_part("integer", &digits, None)?);
                    digits.clear();
                }
                parts.push(self.number_format_part("group", &grouping.to_string(), None)?);
            } else {
                digits.push(character);
            }
        }
        if !digits.is_empty() || integer.is_empty() {
            parts.push(self.number_format_part("integer", &digits, None)?);
        }
        Ok(())
    }

    fn number_format_exponent_parts(
        &mut self,
        exponent: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        parts.push(self.number_format_part("exponentSeparator", "E", None)?);
        let (sign, digits) = exponent
            .strip_prefix('-')
            .map_or_else(|| (None, exponent), |digits| (Some("-"), digits));
        if let Some(sign) = sign {
            parts.push(self.number_format_part("exponentMinusSign", sign, None)?);
        }
        parts.push(self.number_format_part("exponentInteger", digits, None)?);
        Ok(())
    }

    fn number_format_prefix_parts(
        &mut self,
        style: &PartsStyle,
        prefix: &str,
    ) -> Result<Vec<Value>, JsError> {
        let mut parts = Vec::new();
        let mut rest = prefix;
        if rest.starts_with('(') {
            parts.push(self.number_format_part("literal", "(", None)?);
            rest = &rest[1..];
        }
        if style.style == "unit" {
            if let Some((label, consumed)) = unit_prefix_label(&style.locale, rest) {
                parts.push(self.number_format_part("unit", label, Some(style.unit.as_str()))?);
                parts.push(self.number_format_part("literal", " ", None)?);
                rest = &rest[consumed.len()..];
            }
        }
        if rest.starts_with('-') || rest.starts_with('+') {
            let (kind, sign) = if rest.starts_with('-') {
                ("minusSign", "-")
            } else {
                ("plusSign", "+")
            };
            parts.push(self.number_format_part(kind, sign, None)?);
            rest = &rest[1..];
        }
        if style.style == "currency" && !rest.is_empty() {
            self.currency_prefix_parts(style, rest, &mut parts)?;
        }
        Ok(parts)
    }

    /// The currency symbol in a number's prefix, with the text around it.
    fn currency_prefix_parts(
        &mut self,
        style: &PartsStyle,
        rest: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let symbol =
            number_currency_symbol(&style.currency, &style.currency_display, &style.locale);
        let Some(index) = rest.find(&symbol) else {
            parts.push(self.number_format_part("currency", rest.trim(), None)?);
            return Ok(());
        };
        if index > 0 {
            parts.push(self.number_format_part("literal", &rest[..index], None)?);
        }
        parts.push(self.number_format_part("currency", &symbol, None)?);
        let after = index + symbol.len();
        if after < rest.len() {
            parts.push(self.number_format_part("literal", &rest[after..], None)?);
        }
        Ok(())
    }

    fn number_format_suffix_parts(
        &mut self,
        style: &PartsStyle,
        suffix: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let body = suffix.trim_end_matches(')');
        let closes = suffix.ends_with(')');
        if style.style == "percent" && body.starts_with('%') {
            parts.push(self.number_format_part("percentSign", "%", None)?);
        } else if style.style == "currency" {
            self.currency_suffix_parts(style, body, parts)?;
        } else if style.style == "unit" && !body.is_empty() {
            if style.unit == "percent" {
                parts.push(self.number_format_part("unit", "%", Some(style.unit.as_str()))?);
                if closes {
                    parts.push(self.number_format_part("literal", ")", None)?);
                }
                return Ok(());
            }
            self.unit_suffix_parts(style, body, parts)?;
        } else if !body.is_empty() {
            self.compact_suffix_parts(body, parts)?;
        }
        if closes {
            parts.push(self.number_format_part("literal", ")", None)?);
        }
        Ok(())
    }

    /// The compact label of a suffix, after the whitespace that separates it from the number.
    fn compact_suffix_parts(&mut self, body: &str, parts: &mut Vec<Value>) -> Result<(), JsError> {
        let label = body.trim_start();
        let whitespace = &body[..body.len() - label.len()];
        if !whitespace.is_empty() {
            parts.push(self.number_format_part("literal", whitespace, None)?);
        }
        parts.push(self.number_format_part("compact", label, None)?);
        Ok(())
    }

    /// The currency symbol in a number's suffix, after the text before it.
    fn currency_suffix_parts(
        &mut self,
        style: &PartsStyle,
        body: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let symbol =
            number_currency_symbol(&style.currency, &style.currency_display, &style.locale);
        if let Some(index) = body.find(&symbol) {
            if index > 0 {
                parts.push(self.number_format_part("literal", &body[..index], None)?);
            }
            parts.push(self.number_format_part("currency", &symbol, None)?);
        }
        Ok(())
    }

    /// The separator and unit label of a unit style's suffix.
    fn unit_suffix_parts(
        &mut self,
        style: &PartsStyle,
        body: &str,
        parts: &mut Vec<Value>,
    ) -> Result<(), JsError> {
        let separator = body
            .chars()
            .take_while(|character| character.is_whitespace())
            .collect::<String>();
        if !separator.is_empty() {
            parts.push(self.number_format_part("literal", &separator, None)?);
        }
        let label = body.trim();
        parts.push(self.number_format_part("unit", label, Some(style.unit.as_str()))?);
        Ok(())
    }
}
