use super::*;

#[quench_macros::ext(IntlNumberRangeVm)]
impl Vm {
    pub(super) fn intl_number_format_format_range(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let locale = vm.number_format_locale_from_receiver(p, this)?;
            let (start_value, end_value, start, end) = vm.number_format_range_values(p, args)?;
            vm.with_call_roots([start_value, end_value], |vm| {
                let first = vm.intl_number_format_format(p, this, &[start_value])?;
                let first = vm.to_string(p, first)?;
                let second = vm.intl_number_format_format(p, this, &[end_value])?;
                let second = vm.to_string(p, second)?;
                let range = if first == second {
                    if start == end {
                        first
                    } else {
                        format!("~{first}")
                    }
                } else {
                    vm.number_range_text(this, &locale, &first, &second)
                };
                Ok(vm.allocate_string(range.into()))
            })
        })
    }

    /// The text of a range whose two ends format differently, joined by the locale's separator.
    fn number_range_text(&self, this: Value, locale: &str, first: &str, second: &str) -> String {
        let style = self
            .hidden_string(this, NUMBER_FORMAT_STYLE_SLOT)
            .unwrap_or_default();
        let separator = if locale.starts_with("pt") {
            " - "
        } else if style == "currency" {
            " – "
        } else {
            "–"
        };
        if style != "currency" {
            return format!("{first}{separator}{second}");
        }
        let collapsed_separator = if locale.starts_with("pt") {
            " - "
        } else {
            "–"
        };
        let sign_display = self
            .hidden_string(this, NUMBER_FORMAT_SIGN_DISPLAY_SLOT)
            .unwrap_or_else(|| "auto".into());
        let currency = self
            .hidden_string(this, NUMBER_FORMAT_CURRENCY_SLOT)
            .unwrap_or_default();
        let display = self
            .hidden_string(this, NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT)
            .unwrap_or_else(|| "symbol".into());
        let symbol = number_currency_symbol(&currency, &display, locale);
        let prefix = shared_prefix_before_number(first, second);
        if sign_display == "always" && prefix.contains(&symbol) {
            format!("{first}{collapsed_separator}{}", &second[prefix.len()..])
        } else if first.ends_with(&symbol) && second.ends_with(&symbol) {
            collapse_currency_range(&sign_display, first, second, &symbol, collapsed_separator)
        } else {
            format!("{first}{separator}{second}")
        }
    }

    pub(super) fn intl_number_format_format_range_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            vm.number_format_locale_from_receiver(p, this)?;
            let (start_value, end_value, _, _) = vm.number_format_range_values(p, args)?;
            vm.with_call_roots([start_value, end_value], |vm| {
                let first = vm.intl_number_format_format_to_parts(p, this, &[start_value])?;
                vm.with_call_roots([first], |vm| {
                    let second = vm.intl_number_format_format_to_parts(p, this, &[end_value])?;
                    let mut parts = Vec::new();
                    let first_text = vm.number_format_parts_text(p, first)?;
                    let second_text = vm.number_format_parts_text(p, second)?;
                    if first_text == second_text {
                        let approximate = vm.number_format_part("approximatelySign", "~", None)?;
                        vm.set_intl_string_property(approximate, "source", "shared")?;
                        parts.push(approximate);
                        parts.extend(vm.number_format_tag_parts(p, first, "shared")?);
                    } else {
                        parts.extend(vm.number_format_tag_parts(p, first, "startRange")?);
                        let literal = vm.number_format_part("literal", " – ", None)?;
                        vm.set_intl_string_property(literal, "source", "shared")?;
                        parts.push(literal);
                        parts.extend(vm.number_format_tag_parts(p, second, "endRange")?);
                    }
                    Ok(
                        vm.allocate_array(quench_runtime::library_surface::ArrayObject::new(
                            Self::empty_object(vm.array_prototype_for_realm(vm.core.realm.globals)),
                            parts,
                        )),
                    )
                })
            })
        })
    }

    fn number_format_locale_from_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<String, JsError> {
        self.hidden_string(this, NUMBER_FORMAT_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible NumberFormat receiver".into()))
    }

    fn number_format_range_values(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<(Value, Value, f64, f64), JsError> {
        let Some(start) = args.first().copied().filter(|value| !value.is_undefined()) else {
            return Err(self.type_error(p, "range start is required".into()));
        };
        let Some(end) = args.get(1).copied().filter(|value| !value.is_undefined()) else {
            return Err(self.type_error(p, "range end is required".into()));
        };
        let start = self.to_primitive(p, start, "number")?;
        self.with_call_roots([start], |vm| {
            let start_number = vm.number_format_range_value(p, start)?;
            let end = vm.to_primitive(p, end, "number")?;
            let end_number = vm.number_format_range_value(p, end)?;
            if start_number.is_nan() || end_number.is_nan() {
                return Err(vm.range_error(p, "invalid number range".into()));
            }
            Ok((start, end, start_number, end_number))
        })
    }

    fn number_format_range_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<f64, JsError> {
        if let Some(Cell::BigInt(value)) = self.heap_reads().get(value) {
            return Ok(value.to_f64());
        }
        self.to_number(p, value)
    }
}

/// A currency range whose two ends share the currency symbol, which is written once.
fn collapse_currency_range(
    sign_display: &str,
    first: &str,
    second: &str,
    symbol: &str,
    collapsed_separator: &str,
) -> String {
    let suffix = shared_currency_suffix(first, second, symbol);
    let mut second = second[..second.len() - suffix.len()].to_owned();
    if sign_display == "always" && first.starts_with('+') && second.starts_with('+') {
        second.remove(0);
    }
    format!(
        "{}{collapsed_separator}{second}{suffix}",
        &first[..first.len() - suffix.len()]
    )
}
