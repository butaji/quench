use crate::intl_list_format::{ListStyle, ListType};
use crate::intl_namespace::OptionValue;
use crate::intl_number::{UnitDisplay, hidden_option, intl_slot_string};
use crate::intl_prelude::*;
use crate::temporal::DURATION_FIELDS;

/// Each duration unit's style and display slots, in `DURATION_FIELDS` order.
const DURATION_FIELD_SLOTS: [(HiddenSlot, HiddenSlot); 10] = [
    (HiddenSlot::DurationYears, HiddenSlot::DurationYearsDisplay),
    (HiddenSlot::DurationMonths, HiddenSlot::DurationMonthsDisplay),
    (HiddenSlot::DurationWeeks, HiddenSlot::DurationWeeksDisplay),
    (HiddenSlot::DurationDays, HiddenSlot::DurationDaysDisplay),
    (HiddenSlot::DurationHours, HiddenSlot::DurationHoursDisplay),
    (HiddenSlot::DurationMinutes, HiddenSlot::DurationMinutesDisplay),
    (HiddenSlot::DurationSeconds, HiddenSlot::DurationSecondsDisplay),
    (HiddenSlot::DurationMilliseconds, HiddenSlot::DurationMillisecondsDisplay),
    (HiddenSlot::DurationMicroseconds, HiddenSlot::DurationMicrosecondsDisplay),
    (HiddenSlot::DurationNanoseconds, HiddenSlot::DurationNanosecondsDisplay),
];
use quench_runtime::units::DECIMAL_RADIX;
use quench_temporal::{OptionEnum, option_enum};

mod options;
mod parts;

use options::IntlDurationFormatOptionsVm;

use parts::format_duration_parts;

option_enum! {
    /// The `style` option: unit labels, or the digital clock form.
    pub(crate) enum DurationStyle {
        Long = ["long"],
        Short = ["short"],
        Narrow = ["narrow"],
        Digital = ["digital"],
    }
}

impl DurationStyle {
    /// The list style that joins this style's unit groups. A digital style never joins groups.
    fn list_style(self) -> ListStyle {
        match self {
            Self::Long | Self::Digital => ListStyle::Long,
            Self::Short => ListStyle::Short,
            Self::Narrow => ListStyle::Narrow,
        }
    }
}

option_enum! {
    /// A unit's style: a label style, or a numeric style for the clock units.
    pub(crate) enum DurationUnitStyle {
        Long = ["long"],
        Short = ["short"],
        Narrow = ["narrow"],
        Numeric = ["numeric"],
        TwoDigit = ["2-digit"],
    }
}

impl DurationUnitStyle {
    /// Whether the unit shows as a number with no label.
    fn is_numeric(self) -> bool {
        matches!(self, Self::Numeric | Self::TwoDigit)
    }

    /// The label style of a unit. A numeric unit has no label of its own and takes the short one.
    fn label_display(self) -> UnitDisplay {
        match self {
            Self::Long => UnitDisplay::Long,
            Self::Narrow => UnitDisplay::Narrow,
            Self::Short | Self::Numeric | Self::TwoDigit => UnitDisplay::Short,
        }
    }
}

option_enum! {
    /// A unit's `*Display` option: whether a zero value is shown.
    pub(crate) enum DurationDisplay {
        Auto = ["auto"],
        Always = ["always"],
    }
}

const DAYS_INDEX: usize = 3;
const HOURS_INDEX: usize = 4;
const MINUTES_INDEX: usize = 5;
const SECONDS_INDEX: usize = 6;
const SUBSECOND_START_INDEX: usize = 7;
const FRACTIONAL_DIGITS_MAX: f64 = 9.0;
const FRACTION_DIGITS_SECONDS: usize = 9;
const FRACTION_DIGITS_MILLISECONDS: usize = 6;
const FRACTION_DIGITS_MICROSECONDS: usize = 3;

#[derive(Clone)]
struct DurationFormatOptions {
    locale: String,
    numbering_system: String,
    style: DurationStyle,
    units: Vec<DurationUnitStyle>,
    displays: Vec<DurationDisplay>,
    fractional_digits: Option<usize>,
}

#[derive(Clone)]
struct DurationPart {
    kind: &'static str,
    value: String,
    unit: Option<&'static str>,
}

#[quench_macros::ext(IntlDurationFormatVm)]
impl Vm {
    pub(super) fn install_intl_duration_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_in(Native::IntlDurationFormat, global, Some(global));
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::DurationFormatConstructor,
            constructor,
        );
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::DurationFormatPrototype, prototype);
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("DurationFormat"))?;
        self.link_frozen_constructor(constructor, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.DurationFormat")?;
        self.install_duration_format_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("DurationFormat"), constructor)
    }

    fn install_duration_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let format = self.native_in(Native::IntlDurationFormatFormat, global, Some(global));
        self.set_builtin_function_name(format, quench_runtime::static_atom!("format"))?;
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("format"), format)?;
        for (name, native) in [
            (quench_runtime::static_atom!("formatToParts"), Native::IntlDurationFormatFormatToParts),
            (quench_runtime::static_atom!("resolvedOptions"), Native::IntlDurationFormatResolvedOptions),
        ] {
            let method = self.native_in(native, global, Some(global));
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported =
            self.native_in(Native::IntlDurationFormatSupportedLocalesOf, global, Some(global));
        self.set_builtin_function_name(supported, quench_runtime::static_atom!("supportedLocalesOf"))?;
        self.set_builtin_value_named(constructor, quench_runtime::static_atom!("supportedLocalesOf"), supported)?;
        Ok(())
    }

    pub(super) fn intl_duration_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.construct_intl_instance(
            p,
            args,
            new_target,
            Native::IntlDurationFormat,
            |vm, prototype| {
                let locales = vm.canonical_locale_list(p, args.first().copied())?;
                let requested_locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
                let options =
                    vm.duration_format_options(p, args.get(1).copied(), &requested_locale)?;
                let instance = vm.allocate_object(Self::empty_object(prototype));
                vm.write_duration_format_slots(instance, &options)?;
                Ok(instance)
            },
        )
    }

    fn write_duration_format_slots(
        &mut self,
        instance: Value,
        options: &DurationFormatOptions,
    ) -> Result<(), JsError> {
        for (slot, value) in [
            (HiddenSlot::DurationFormatLocale, options.locale.as_str()),
            (
                HiddenSlot::DurationFormatNumbering,
                options.numbering_system.as_str(),
            ),
            (HiddenSlot::DurationFormatStyle, options.style.name()),
        ] {
            self.set_hidden_string(instance, slot, value)?;
        }
        for ((&(style_slot, display_slot), style), display) in DURATION_FIELD_SLOTS
            .iter()
            .zip(options.units.iter())
            .zip(options.displays.iter())
        {
            self.set_hidden_string(instance, style_slot, style.name())?;
            self.set_hidden_string(instance, display_slot, display.name())?;
        }
        if let Some(digits) = options.fractional_digits {
            self.set_hidden_value(
                instance,
                HiddenSlot::DurationFormatFractionalDigits,
                Value::number(digits as f64),
            )?;
        }
        Ok(())
    }

    pub(super) fn intl_duration_format_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.duration_format_getter(p, this)
    }

    pub(super) fn intl_duration_format_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_slots_checked(
            p,
            this,
            (HiddenSlot::DurationFormatLocale, "DurationFormat"),
            |vm, _| vm.duration_format_format(p, this, args),
        )
    }

    pub(super) fn intl_duration_format_format_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_slots_checked(
            p,
            this,
            (HiddenSlot::DurationFormatLocale, "DurationFormat"),
            |vm, _| vm.duration_format_to_parts(p, this, args),
        )
    }

    pub(super) fn intl_duration_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_slots_checked(
            p,
            this,
            (HiddenSlot::DurationFormatLocale, "DurationFormat"),
            |vm, _| {
                let options = vm.duration_format_read_options(p, this)?;
                let display_keys = DURATION_FIELDS.map(|unit| format!("{unit}Display"));
                let rows = resolved_option_rows(options, &display_keys);
                vm.plain_object_from_rows(&rows)
            },
        )
    }

    fn duration_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if let Some(bound) = self.hidden_value(this, HiddenSlot::DurationFormatBound) {
            return Ok(bound);
        }
        let function = self.native_in(Native::IntlDurationFormatFormat, Value::NULL, Some(self.realm.globals));
        if intl_slot_string(self, p, this, HiddenSlot::DurationFormatLocale, "DurationFormat").is_err() {
            return Ok(function);
        }
        let bound = self.bind_function(p, function, &[this])?;
        self.set_hidden_value(this, HiddenSlot::DurationFormatBound, bound)?;
        Ok(bound)
    }

    fn duration_format_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let parts = self.duration_format_parts(p, this, args.first().copied())?;
        let text = parts
            .iter()
            .map(|part| part.value.as_str())
            .collect::<String>();
        Ok(self.allocate_string(text.into()))
    }

    fn duration_format_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let parts = self.duration_format_parts(p, this, args.first().copied())?;
        self.format_parts_array(parts.into_iter().map(|part| {
            (
                part.kind,
                part.value,
                part.unit.map(|unit| ("unit", unit.to_string())),
            )
        }))
    }

    fn duration_format_parts(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        value: Option<Value>,
    ) -> Result<Vec<DurationPart>, JsError> {
        let input = value.unwrap_or(Value::UNDEFINED);
        let values = self.duration_record(p, input)?;
        self.validate_duration_fields(p, &values)?;
        let options = self.duration_format_read_options(p, formatter)?;
        Ok(format_duration_parts(&options, values))
    }

    /// The style and display of each duration unit, in `DURATION_FIELDS` order.
    fn duration_unit_options(
        &mut self,
        formatter: Value,
    ) -> (Vec<DurationUnitStyle>, Vec<DurationDisplay>) {
        let units = DURATION_FIELD_SLOTS
            .iter()
            .map(|&(style_slot, _)| {
                hidden_option(self, formatter, style_slot).unwrap_or(DurationUnitStyle::Short)
            })
            .collect();
        let displays = DURATION_FIELD_SLOTS
            .iter()
            .map(|&(_, display_slot)| {
                hidden_option(self, formatter, display_slot).unwrap_or(DurationDisplay::Auto)
            })
            .collect();
        (units, displays)
    }

    fn duration_format_read_options(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
    ) -> Result<DurationFormatOptions, JsError> {
        let locale = intl_slot_string(
            self,
            p,
            formatter,
            HiddenSlot::DurationFormatLocale,
            "DurationFormat",
        )?;
        let numbering_system = self
            .hidden_string(formatter, HiddenSlot::DurationFormatNumbering)
            .unwrap_or_else(|| "latn".into());
        let style = hidden_option(self, formatter, HiddenSlot::DurationFormatStyle)
            .unwrap_or(DurationStyle::Short);
        let (units, displays) = self.duration_unit_options(formatter);
        let fractional_digits = self
            .hidden_value(formatter, HiddenSlot::DurationFormatFractionalDigits)
            .and_then(Value::as_number)
            .map(|value| value as usize);
        Ok(DurationFormatOptions {
            locale,
            numbering_system,
            style,
            units,
            displays,
            fractional_digits,
        })
    }
}

/// The resolved options of a DurationFormat as the rows its `resolvedOptions` object holds, in order.
fn resolved_option_rows(
    options: DurationFormatOptions,
    display_keys: &[String],
) -> Vec<(&str, OptionValue)> {
    let mut rows = vec![
        ("locale", OptionValue::Str(options.locale)),
        (
            "numberingSystem",
            OptionValue::Str(options.numbering_system),
        ),
        ("style", OptionValue::Str(options.style.name().into())),
    ];
    for (((unit, style), display), display_key) in DURATION_FIELDS
        .iter()
        .zip(options.units.iter())
        .zip(options.displays.iter())
        .zip(display_keys.iter())
    {
        rows.push((*unit, OptionValue::Str(style.name().into())));
        rows.push((
            display_key.as_str(),
            OptionValue::Str(display.name().into()),
        ));
    }
    rows.push((
        "fractionalDigits",
        options
            .fractional_digits
            .map_or(OptionValue::Absent, |digits| {
                OptionValue::Num(digits as f64)
            }),
    ));
    rows
}

