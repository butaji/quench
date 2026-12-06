use crate::intl_prelude::*;
use quench_runtime::units::DECIMAL_RADIX;

mod options;
mod parts;

use options::IntlDurationFormatOptionsVm;

use parts::format_duration_parts;

const DURATION_FORMAT_LOCALE_SLOT: &str = "\0quench:intl-duration-format-locale";
const DURATION_FORMAT_NUMBERING_SLOT: &str = "\0quench:intl-duration-format-numbering";
const DURATION_FORMAT_STYLE_SLOT: &str = "\0quench:intl-duration-format-style";
const DURATION_FORMAT_BOUND_SLOT: &str = "\0quench:intl-duration-format-bound";
const DURATION_FORMAT_FRACTIONAL_DIGITS_SLOT: &str =
    "\0quench:intl-duration-format-fractional-digits";
const DURATION_UNITS: &[&str] = &[
    "years",
    "months",
    "weeks",
    "days",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "microseconds",
    "nanoseconds",
];
const DURATION_OPTION_ORDER: &[&str] = &[
    "localeMatcher",
    "numberingSystem",
    "style",
    "years",
    "yearsDisplay",
    "months",
    "monthsDisplay",
    "weeks",
    "weeksDisplay",
    "days",
    "daysDisplay",
    "hours",
    "hoursDisplay",
    "minutes",
    "minutesDisplay",
    "seconds",
    "secondsDisplay",
    "milliseconds",
    "millisecondsDisplay",
    "microseconds",
    "microsecondsDisplay",
    "nanoseconds",
    "nanosecondsDisplay",
    "fractionalDigits",
];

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
    style: String,
    units: Vec<String>,
    displays: Vec<String>,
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
        let constructor = self.native_with_realm(Native::IntlDurationFormat, global, global);
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .intl_duration_format_constructors
            .insert(global, constructor);
        self.core
            .realm
            .intrinsics
            .intl_duration_format_prototypes
            .insert(global, prototype);
        self.set_builtin_function_name(constructor, "DurationFormat")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            immutable_duration_property(),
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.DurationFormat")?;
        self.install_duration_format_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, "DurationFormat", constructor)
    }

    fn install_duration_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let format = self.native_with_realm(Native::IntlDurationFormatFormat, global, global);
        self.set_builtin_function_name(format, "format")?;
        self.set_builtin_value_named(prototype, "format", format)?;
        for (name, native) in [
            ("formatToParts", Native::IntlDurationFormatFormatToParts),
            ("resolvedOptions", Native::IntlDurationFormatResolvedOptions),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported =
            self.native_with_realm(Native::IntlDurationFormatSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)?;
        Ok(())
    }

    pub(super) fn intl_duration_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype =
                vm.intl_instance_prototype(p, new_target, Native::IntlDurationFormat)?;
            vm.with_call_roots([prototype], |vm| {
                let locales = vm.canonical_locale_list(p, args.first().copied())?;
                let requested_locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
                let options =
                    vm.duration_format_options(p, args.get(1).copied(), &requested_locale)?;
                let instance = vm.allocate_object(Self::empty_object(prototype));
                vm.write_duration_format_slots(instance, &options)?;
                Ok(instance)
            })
        })
    }

    fn duration_format_options(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
        locale: &str,
    ) -> Result<DurationFormatOptions, JsError> {
        let options = self.get_options_object(p, value)?;
        let mut raw = FxHashMap::default();
        for name in DURATION_OPTION_ORDER {
            let atom = self.intern_atom(name);
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                continue;
            }
            let value = if *name == "fractionalDigits" {
                let number = self.to_number(p, value)?;
                if !number.is_finite()
                    || number.fract() != 0.0
                    || !(0.0..=FRACTIONAL_DIGITS_MAX).contains(&number)
                {
                    return Err(self.range_error(p, "invalid fractionalDigits".into()));
                }
                number.to_string()
            } else {
                self.to_string(p, value)?
            };
            raw.insert(*name, value);
        }
        self.resolve_duration_format_options(p, raw, locale)
    }

    fn write_duration_format_slots(
        &mut self,
        instance: Value,
        options: &DurationFormatOptions,
    ) -> Result<(), JsError> {
        for (slot, value) in [
            (DURATION_FORMAT_LOCALE_SLOT, options.locale.as_str()),
            (
                DURATION_FORMAT_NUMBERING_SLOT,
                options.numbering_system.as_str(),
            ),
            (DURATION_FORMAT_STYLE_SLOT, options.style.as_str()),
        ] {
            self.set_hidden_string(instance, slot, value)?;
        }
        for ((unit, style), display) in DURATION_UNITS
            .iter()
            .zip(options.units.iter())
            .zip(options.displays.iter())
        {
            self.set_hidden_string(instance, &unit_slot(unit), style)?;
            self.set_hidden_string(instance, &display_slot(unit), display)?;
        }
        if let Some(digits) = options.fractional_digits {
            self.set_hidden_value(
                instance,
                DURATION_FORMAT_FRACTIONAL_DIGITS_SLOT,
                Value::number(digits as f64),
            )?;
        }
        Ok(())
    }

    pub(super) fn intl_duration_format_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native != Native::IntlDurationFormatFormatGetter {
            self.duration_format_locale(p, this)?;
        }
        match native {
            Native::IntlDurationFormatFormatGetter => self.duration_format_getter(p, this),
            Native::IntlDurationFormatFormat => self.duration_format_format(p, this, args),
            Native::IntlDurationFormatFormatToParts => self.duration_format_to_parts(p, this, args),
            Native::IntlDurationFormatResolvedOptions => {
                self.duration_format_resolved_options(p, this)
            }
            _ => Err(JsError("invalid Intl.DurationFormat method".into())),
        }
    }

    fn duration_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if let Some(bound) = self.hidden_value(this, DURATION_FORMAT_BOUND_SLOT) {
            return Ok(bound);
        }
        let function = self.native_with_realm(
            Native::IntlDurationFormatFormat,
            Value::NULL,
            self.core.realm.globals,
        );
        if self.duration_format_locale(p, this).is_err() {
            return Ok(function);
        }
        let bound = self.bind_function(p, function, &[this])?;
        self.set_hidden_value(this, DURATION_FORMAT_BOUND_SLOT, bound)?;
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
        let mut values = Vec::with_capacity(parts.len());
        for part in parts {
            let object = self.object();
            let kind_atom = self.intern_atom("type");
            let kind = self.allocate_string(part.kind.into());
            self.set_property(object, kind_atom, kind)?;
            let value_atom = self.atom_state.runtime_atoms.value;
            let value = self.allocate_string(part.value.into());
            self.set_property(object, value_atom, value)?;
            if let Some(unit) = part.unit {
                let unit_atom = self.intern_atom("unit");
                let unit = self.allocate_string(unit.into());
                self.set_property(object, unit_atom, unit)?;
            }
            values.push(object);
        }
        Ok(
            self.allocate_array(quench_runtime::library_surface::ArrayObject::new(
                Self::empty_object(self.prototypes.array_proto),
                values,
            )),
        )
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

    fn duration_format_read_options(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
    ) -> Result<DurationFormatOptions, JsError> {
        let locale = self.duration_format_locale(p, formatter)?;
        let numbering_system = self
            .hidden_string(formatter, DURATION_FORMAT_NUMBERING_SLOT)
            .unwrap_or_else(|| "latn".into());
        let style = self
            .hidden_string(formatter, DURATION_FORMAT_STYLE_SLOT)
            .unwrap_or_else(|| "short".into());
        let units = DURATION_UNITS
            .iter()
            .map(|unit| {
                self.hidden_string(formatter, &unit_slot(unit))
                    .unwrap_or_else(|| "short".into())
            })
            .collect();
        let displays = DURATION_UNITS
            .iter()
            .map(|unit| {
                self.hidden_string(formatter, &display_slot(unit))
                    .unwrap_or_else(|| "auto".into())
            })
            .collect();
        let fractional_digits = self
            .hidden_value(formatter, DURATION_FORMAT_FRACTIONAL_DIGITS_SLOT)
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

    fn duration_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
    ) -> Result<Value, JsError> {
        let options = self.duration_format_read_options(p, formatter)?;
        let result = self.object();
        for (key, value) in [
            ("locale", options.locale),
            ("numberingSystem", options.numbering_system),
            ("style", options.style),
        ] {
            self.set_intl_string_property(result, key, &value)?;
        }
        for ((unit, style), display) in DURATION_UNITS
            .iter()
            .zip(options.units.iter())
            .zip(options.displays.iter())
        {
            self.set_intl_string_property(result, unit, style)?;
            self.set_intl_string_property(result, &format!("{unit}Display"), display)?;
        }
        if let Some(digits) = options.fractional_digits {
            let atom = self.intern_atom("fractionalDigits");
            self.set_property(result, atom, Value::number(digits as f64))?;
        }
        Ok(result)
    }

    fn duration_format_locale(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
    ) -> Result<String, JsError> {
        self.hidden_string(formatter, DURATION_FORMAT_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "not a DurationFormat object".into()))
    }
}

fn immutable_duration_property() -> PropertyAttributes {
    PropertyAttributes {
        writable: false,
        enumerable: false,
        configurable: false,
        accessor: false,
        getter: None,
        setter: None,
    }
}

fn unit_slot(unit: &str) -> String {
    format!("\0quench:intl-duration-format:{unit}")
}

fn display_slot(unit: &str) -> String {
    format!("\0quench:intl-duration-format:{unit}Display")
}
