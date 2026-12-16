use super::*;

#[path = "format/sign.rs"]
mod sign;

use sign::apply_sign_display;

#[path = "format/plan.rs"]
mod plan;

use plan::{digit_plan, rounded_text, special_number_text};

/// The factor that turns a fraction into a percentage.
const PERCENT_SCALE: f64 = 100.0;
/// The bound a fraction digit count is clamped to after scaling.
const FRACTION_DIGIT_CLAMP: i32 = 100;
/// The magnitude from which German compact notation groups an unscaled integer.
const GERMAN_UNSCALED_COMPACT_THRESHOLD: f64 = 10_000.0;


/// The formatter's hidden slots, read once for a format call.
struct FormatSettings {
    digits: DigitSettings,
    presentation: PresentationSettings,
}

/// The hidden slots that shape the digits of a number.
struct DigitSettings {
    minimum_fraction_digits: usize,
    maximum_fraction_digits: Option<usize>,
    rounding_mode: RoundingMode,
    maximum_significant_digits: Option<usize>,
    minimum_significant_digits: Option<usize>,
    rounding_increment: usize,
    minimum_integer_digits: usize,
    rounding_priority: RoundingPriority,
}

/// The hidden slots that choose a number's notation, grouping, numbering system and decorations.
struct PresentationSettings {
    notation: Notation,
    compact_display: CompactDisplay,
    numbering_system: String,
    grouping_mode: String,
    unit: Option<String>,
    unit_display: UnitDisplay,
    currency: Option<String>,
    currency_display: CurrencyDisplay,
    currency_sign: CurrencySign,
    sign_display: SignDisplay,
}


/// The unit, currency and percent decorations a number's text takes for its style.
fn decorate_number_text(
    text: String,
    style: NumberStyle,
    locale: &str,
    settings: &FormatSettings,
) -> String {
    match style {
        NumberStyle::Percent => format!("{text}%"),
        NumberStyle::Unit => format_number_unit_locale(
            &text,
            settings.presentation.unit.as_deref().unwrap_or("unit"),
            settings.presentation.unit_display,
            locale,
        ),
        NumberStyle::Currency => format_number_currency(
            &text,
            settings.presentation.currency.as_deref(),
            settings.presentation.currency_display,
            locale,
            settings.presentation.currency_sign,
        ),
        NumberStyle::Decimal => text,
    }
}

/// The exponent or compact suffix a number's text takes for its notation.
fn notation_text(
    text: String,
    exponent: Option<i32>,
    compact_scale: i32,
    locale: &str,
    compact_display: CompactDisplay,
) -> String {
    match exponent {
        Some(exponent) => exponent_text(text, exponent, locale),
        None if compact_scale != 0 => {
            format!(
                "{text}{}",
                compact_suffix(compact_scale, locale, compact_display)
            )
        }
        None => text,
    }
}

fn scientific_notation_exponent(notation: Notation, absolute: f64) -> Option<i32> {
    match notation {
        Notation::Scientific => Some(scientific_exponent(absolute, false)),
        Notation::Engineering => Some(scientific_exponent(absolute, true)),
        Notation::Standard | Notation::Compact => None,
    }
}

/// The number divided by the power of ten its notation names.
fn scaled_magnitude(absolute: f64, exponent: Option<i32>, compact_scale: i32) -> f64 {
    match exponent {
        Some(exponent) => absolute / DECIMAL_BASE.powi(exponent),
        None if compact_scale == 0 => absolute,
        None => absolute / DECIMAL_BASE.powi(compact_scale),
    }
}


/// Groups the integer digits of a number under its notation, as the locale does.
fn group_integer_for_notation(
    integer: String,
    absolute: f64,
    compact_scale: i32,
    locale: &str,
    settings: &FormatSettings,
) -> String {
    let compact_german_unscaled = settings.presentation.notation == Notation::Compact
        && locale.starts_with("de")
        && compact_scale == 0
        && absolute >= GERMAN_UNSCALED_COMPACT_THRESHOLD;
    if (settings.presentation.notation == Notation::Standard || compact_german_unscaled)
        && should_group_integer(&integer, &settings.presentation.grouping_mode)
    {
        group_decimal_integer_locale(&integer, locale)
    } else {
        integer
    }
}

/// The integer and fraction joined with the locale's decimal separator, and the sign.
fn signed_number_text(integer: &str, fraction: &str, negative: bool, locale: &str) -> String {
    let decimal = if uses_comma_decimal(locale) { "," } else { "." };
    let mut text = if fraction.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}{decimal}{fraction}")
    };
    if negative {
        text.insert(0, '-');
    }
    text
}

/// The text of a number in scientific notation: the exponent after its mantissa.
fn exponent_text(text: String, exponent: i32, locale: &str) -> String {
    let text = if uses_comma_decimal(locale) {
        text.replace('.', ",")
    } else {
        text
    };
    format!("{text}E{exponent}")
}

/// The hidden option slot `key` of `object`, or `default` where the slot holds none.
fn hidden_option_or<T: OptionEnum>(vm: &Vm, object: Value, key: HiddenSlot, default: T) -> T {
    hidden_option(vm, object, key).unwrap_or(default)
}

#[quench_macros::ext(IntlNumberFormatVm)]
impl Vm {
    pub(super) fn intl_number_format_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let Some(locale) = vm.hidden_string(this, HiddenSlot::NumberFormatLocale) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let Some(style) = hidden_option::<NumberStyle>(vm, this, HiddenSlot::NumberFormatStyle)
            else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let settings = vm.format_settings(this);
            let value = vm.to_primitive(
                p,
                args.first().copied().unwrap_or(Value::UNDEFINED),
                "number",
            )?;
            let formatted = vm.format_numeric_value(p, value, &locale, style, &settings)?;
            let formatted = apply_sign_display(formatted, settings.presentation.sign_display);
            Ok(vm.allocate_string(formatted.into()))
        })
    }

    /// Reads the formatter's hidden slots, with their defaults.
    fn format_settings(&self, this: Value) -> FormatSettings {
        FormatSettings {
            digits: self.digit_settings(this),
            presentation: self.presentation_settings(this),
        }
    }

    /// Reads the hidden slots that shape the digits of a number, with their defaults.
    fn digit_settings(&self, this: Value) -> DigitSettings {
        DigitSettings {
            minimum_fraction_digits: self
                .slot_number(this, HiddenSlot::NumberFormatMinFraction)
                .unwrap_or_default() as usize,
            maximum_fraction_digits: self
                .slot_number(this, HiddenSlot::NumberFormatMaxFraction)
                .map(|digits| digits as usize),
            rounding_mode: self.rounding_mode_slot(this),
            maximum_significant_digits: self
                .slot_number(this, HiddenSlot::NumberFormatMaxSignificant)
                .map(|digits| digits as usize),
            minimum_significant_digits: self
                .slot_number(this, HiddenSlot::NumberFormatMinSignificant)
                .map(|digits| digits as usize),
            rounding_increment: self
                .slot_number(this, HiddenSlot::NumberFormatRoundingIncrement)
                .unwrap_or(1.0) as usize,
            minimum_integer_digits: self
                .slot_number(this, HiddenSlot::NumberFormatMinInteger)
                .unwrap_or(1.0) as usize,
            rounding_priority: hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatRoundingPriority,
                RoundingPriority::Auto,
            ),
        }
    }

    /// Reads the hidden slots that choose a number's notation, grouping, numbering system and
    /// decorations, with their defaults.
    fn presentation_settings(&self, this: Value) -> PresentationSettings {
        let (currency, currency_display, currency_sign) = self.currency_settings(this);
        PresentationSettings {
            notation: hidden_option_or(self, this, HiddenSlot::NumberFormatNotation, Notation::Standard),
            compact_display: hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatCompactDisplay,
                CompactDisplay::Short,
            ),
            numbering_system: self.slot_text(this, HiddenSlot::NumberFormatNumberingSystem, "latn"),
            grouping_mode: self.slot_text(this, HiddenSlot::NumberFormatGroupingMode, "auto"),
            unit: self.hidden_string(this, HiddenSlot::NumberFormatUnit),
            unit_display: hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatUnitDisplay,
                UnitDisplay::Short,
            ),
            currency,
            currency_display,
            currency_sign,
            sign_display: hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatSignDisplay,
                SignDisplay::Auto,
            ),
        }
    }

    /// The currency, its display and its sign, as the hidden slots hold them; an empty currency is none.
    fn currency_settings(&self, this: Value) -> (Option<String>, CurrencyDisplay, CurrencySign) {
        (
            self.hidden_string(this, HiddenSlot::NumberFormatCurrency)
                .filter(|currency| !currency.is_empty()),
            hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatCurrencyDisplay,
                CurrencyDisplay::Symbol,
            ),
            hidden_option_or(
                self,
                this,
                HiddenSlot::NumberFormatCurrencySign,
                CurrencySign::Standard,
            ),
        )
    }

    /// The string a hidden slot holds, or `fallback` when the slot is missing.
    fn slot_text(&self, this: Value, slot: HiddenSlot, fallback: &str) -> String {
        self.hidden_string(this, slot)
            .unwrap_or_else(|| fallback.into())
    }

    /// The rounding mode the formatter stored, `HalfExpand` when the slot is missing.
    fn rounding_mode_slot(&self, this: Value) -> RoundingMode {
        hidden_option_or(self, this, HiddenSlot::NumberFormatRoundingMode, RoundingMode::HalfExpand)
    }

    /// The number a hidden slot holds, if it holds one.
    fn slot_number(&self, this: Value, slot: HiddenSlot) -> Option<f64> {
        self.hidden_value(this, slot).and_then(Value::as_number)
    }

    /// Formats the value the call passed: a BigInt, a decimal string on the direct path, or any
    /// other number.
    fn format_numeric_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        locale: &str,
        style: NumberStyle,
        settings: &FormatSettings,
    ) -> Result<String, JsError> {
        if let Some(Cell::BigInt(value)) = self.heap_reads().get(value) {
            return Ok(quench_intl::format_bigint(
                &value.to_string(),
                &quench_intl::BigIntFormatOptions {
                    locale,
                    style,
                    minimum_fraction_digits: settings.digits.minimum_fraction_digits,
                    maximum_significant_digits: settings.digits.maximum_significant_digits,
                },
            ));
        }
        if let Some(formatted) = self.format_decimal_fast_path(value, locale, style, settings) {
            return Ok(formatted);
        }
        let number = self.to_number(p, value)?;
        Ok(self.format_number_value(number, style, locale, settings))
    }

    /// A decimal string takes the direct path when no option changes its digits.
    fn format_decimal_fast_path(
        &self,
        value: Value,
        locale: &str,
        style: NumberStyle,
        settings: &FormatSettings,
    ) -> Option<String> {
        if style != NumberStyle::Decimal
            || settings.presentation.notation != Notation::Standard
            || settings.digits.minimum_significant_digits.is_some()
            || settings.digits.maximum_significant_digits.is_some()
            || settings.digits.rounding_increment != 1
        {
            return None;
        }
        let raw = self.heap_reads().string(value)?;
        format_decimal_string(
            raw.host_string(),
            locale,
            &settings.presentation.numbering_system,
            &settings.presentation.grouping_mode,
            settings.digits.minimum_integer_digits,
            settings.digits.minimum_fraction_digits,
            settings
                .digits
                .maximum_fraction_digits
                .unwrap_or(DECIMAL_DEFAULT_FRACTION_DIGITS),
            settings.digits.rounding_mode,
        )
    }

    fn format_number_value(
        &self,
        value: f64,
        style: NumberStyle,
        locale: &str,
        settings: &FormatSettings,
    ) -> String {
        let number = if style == NumberStyle::Percent {
            value * PERCENT_SCALE
        } else {
            value
        };
        if let Some(text) = special_number_text(number, locale) {
            return text;
        }
        let negative = number.is_sign_negative();
        let absolute = number.abs();
        let compact_scale = if settings.presentation.notation == Notation::Compact {
            compact_scale(absolute, locale, settings.presentation.compact_display)
        } else {
            0
        };
        let exponent = scientific_notation_exponent(settings.presentation.notation, absolute);
        let scaled = scaled_magnitude(absolute, exponent, compact_scale);
        let plan = digit_plan(scaled, style, settings);
        let rounded = rounded_text(scaled, &plan, settings, negative);
        let (integer, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
        let integer = notation_integer(integer, absolute, compact_scale, locale, settings);
        let text = signed_number_text(&integer, fraction, negative, locale);
        let text = notation_text(
            text,
            exponent,
            compact_scale,
            locale,
            settings.presentation.compact_display,
        );
        let text = decorate_number_text(text, style, locale, settings);
        quench_intl::localize_digits(text, &settings.presentation.numbering_system)
    }
}

/// The integer digits of a rounded number, padded to the minimum and grouped for its notation.
fn notation_integer(
    integer: &str,
    absolute: f64,
    compact_scale: i32,
    locale: &str,
    settings: &FormatSettings,
) -> String {
    let padded = format!(
        "{integer:0>width$}",
        width = settings.digits.minimum_integer_digits
    );
    group_integer_for_notation(padded, absolute, compact_scale, locale, settings)
}
