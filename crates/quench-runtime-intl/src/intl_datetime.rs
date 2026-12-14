use crate::intl_prelude::*;
use quench_runtime::vm::collections::Brand;

mod fields;
mod format;
mod install;
mod options;
mod part_options;
mod range;
mod resolved;
mod temporal;
mod zone;

pub(crate) use fields::*;
pub(crate) use format::*;
pub(crate) use install::*;
pub(crate) use options::*;
pub(crate) use part_options::*;
pub(crate) use range::*;
pub(crate) use resolved::*;
pub(crate) use temporal::*;
pub(crate) use zone::*;

const DATE_TIME_FORMAT_OPTIONS_SLOT: &str = "\0quench:intl-datetime-options";
const DATE_TIME_FORMAT_RESOLVED_SLOT: &str = "\0quench:intl-datetime-resolved-options";
const DATE_TIME_FORMAT_DATE_SLOT: &str = "\0quench:intl-datetime-date";
const DATE_TIME_FORMAT_TIME_SLOT: &str = "\0quench:intl-datetime-time";
const DATE_TIME_FORMAT_BOUND_SLOT: &str = "\0quench:intl-datetime-bound-format";
const DATE_TIME_FORMAT_TEMPORAL_DEFAULTS_SLOT: &str = "\0quench:intl-datetime-temporal-defaults";
const INTL_LEGACY_CONSTRUCTED_SYMBOL: &str = "IntlLegacyConstructedSymbol";
const DEFAULT_TIME_ZONE_SHORT_NAME: &str = "GMT-5";
const DEFAULT_TIME_ZONE_LONG_NAME: &str = "Peru Standard Time";
const DEFAULT_TIME_ZONE_LONG_OFFSET: &str = "GMT-05:00";
const DEFAULT_TIME_ZONE: &str = "America/Lima";
const NANOSECONDS_PER_MILLISECOND: f64 = 1_000_000.0;
const MILLISECONDS_PER_SECOND: i64 = 1_000;
const SECONDS_PER_HOUR: i64 = 3_600;
const MILLISECONDS_PER_HOUR: i64 = SECONDS_PER_HOUR * MILLISECONDS_PER_SECOND;
const HOURS_PER_DAY_I64: i64 = 24;
const MILLISECONDS_PER_DAY: i64 = MILLISECONDS_PER_HOUR * HOURS_PER_DAY_I64;
const MINUTES_PER_HOUR: i32 = 60;
const DEFAULT_TIME_ZONE_OFFSET_MINUTES: i32 = -300;
const TIME_ZONE_SIGN_LENGTH: usize = 1;
const TIME_ZONE_HOUR_DIGITS: usize = 2;
const TIME_ZONE_MINUTE_DIGITS: usize = 2;
const TIME_ZONE_COMPACT_DIGITS: usize = TIME_ZONE_HOUR_DIGITS + TIME_ZONE_MINUTE_DIGITS;
const TIME_ZONE_COLON_DIGITS: usize = TIME_ZONE_COMPACT_DIGITS + 1;
const MAX_TIME_ZONE_HOUR: i32 = 23;
const MAX_TIME_ZONE_MINUTE: i32 = 59;
const DATE_TIME_OPTIONS: &[(&str, &[&str])] = &[
    ("localeMatcher", &["lookup", "best fit"]),
    ("calendar", &[]),
    ("numberingSystem", &[]),
    ("hour12", &[]),
    ("hourCycle", &["h11", "h12", "h23", "h24"]),
    ("timeZone", &[]),
    ("weekday", &["narrow", "short", "long"]),
    ("era", &["narrow", "short", "long"]),
    ("year", &["numeric", "2-digit"]),
    ("month", &["numeric", "2-digit", "narrow", "short", "long"]),
    ("day", &["numeric", "2-digit"]),
    ("dayPeriod", &["narrow", "short", "long"]),
    ("hour", &["numeric", "2-digit"]),
    ("minute", &["numeric", "2-digit"]),
    ("second", &["numeric", "2-digit"]),
    ("fractionalSecondDigits", &[]),
    (
        "timeZoneName",
        &[
            "short",
            "long",
            "shortOffset",
            "longOffset",
            "shortGeneric",
            "longGeneric",
        ],
    ),
    ("formatMatcher", &["basic", "best fit"]),
    ("dateStyle", &["full", "long", "medium", "short"]),
    ("timeStyle", &["full", "long", "medium", "short"]),
];

#[derive(Clone, Copy)]
enum DateTimeDefaults {
    Format,
    Date,
    Time,
    DateAndTime,
    Temporal(&'static [(&'static str, &'static str)]),
    TemporalZonedDateTime(&'static [(&'static str, &'static str)]),
}

impl DateTimeDefaults {
    fn has_time_components(self) -> bool {
        match self {
            Self::Time | Self::DateAndTime => true,
            Self::Temporal(components) | Self::TemporalZonedDateTime(components) => components
                .iter()
                .any(|(name, _)| matches!(*name, "hour" | "minute" | "second")),
            Self::Format | Self::Date => false,
        }
    }
}

const NUMERIC: &str = "numeric";
const PLAIN_DATE_DEFAULTS: &[(&str, &str)] =
    &[("year", NUMERIC), ("month", NUMERIC), ("day", NUMERIC)];
const PLAIN_MONTH_DAY_DEFAULTS: &[(&str, &str)] = &[("month", NUMERIC), ("day", NUMERIC)];
const PLAIN_YEAR_MONTH_DEFAULTS: &[(&str, &str)] = &[("year", NUMERIC), ("month", NUMERIC)];
const PLAIN_TIME_DEFAULTS: &[(&str, &str)] =
    &[("hour", NUMERIC), ("minute", NUMERIC), ("second", NUMERIC)];
const DATE_TIME_DEFAULTS: &[(&str, &str)] = &[
    ("year", NUMERIC),
    ("month", NUMERIC),
    ("day", NUMERIC),
    ("hour", NUMERIC),
    ("minute", NUMERIC),
    ("second", NUMERIC),
];
const ZONED_DATE_TIME_DEFAULTS: &[(&str, &str)] = &[
    ("year", NUMERIC),
    ("month", NUMERIC),
    ("day", NUMERIC),
    ("hour", NUMERIC),
    ("minute", NUMERIC),
    ("second", NUMERIC),
];

#[quench_macros::ext(IntlDatetimeVm)]
impl Vm {
    pub(super) fn install_intl_date_time_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let (constructor, prototype) =
            self.install_datetime_intrinsics(global, object_prototype)?;
        self.install_datetime_prototype_members(global, prototype)?;
        self.install_datetime_static_members(intl, global, constructor)
    }

    pub(super) fn intl_date_time_format_call(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([this]), |vm| {
            let constructor = vm
                .realm
                .intrinsics
                .intl_datetime_format_constructors
                .get(&vm.realm.globals)
                .copied()
                .ok_or_else(|| JsError("Intl.DateTimeFormat intrinsic is not installed".into()))?;
            let formatter = vm.intl_date_time_format_construct(p, args, constructor)?;
            vm.chain_date_time_format(p, this, formatter)
        })
    }

    pub(super) fn intl_date_time_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype =
                vm.intl_instance_prototype(p, new_target, Native::IntlDateTimeFormat)?;
            vm.with_call_roots([prototype], |vm| {
                let locale = vm.collator_locale(p, args.first().copied())?;
                let options = vm.date_time_options(
                    p,
                    args.get(1).copied(),
                    DateTimeDefaults::Format,
                    &locale,
                )?;
                vm.with_call_roots([options.2], |vm| {
                    let locale = vm
                        .date_time_option(options.2, "\0locale")
                        .and_then(|value| vm.string_value(value))
                        .unwrap_or(locale);
                    let formatter = vm.allocate_object(Self::empty_object(prototype));
                    let locale_value = vm.allocate_string(locale.into());
                    vm.set_date_time_slot(formatter, DATE_TIME_FORMAT_OPTIONS_SLOT, locale_value)?;
                    vm.store_formatter_flags(formatter, options)?;
                    Ok(formatter)
                })
            })
        })
    }

    pub(super) fn date_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Date, "Date method")?;
        if matches!(self.heap_reads().get(this), Some(Cell::Date { milliseconds, .. }) if !milliseconds.is_finite())
        {
            return Ok(self.allocate_string("Invalid Date".into()));
        }
        let constructor = self.date_time_constructor(p)?;
        let defaults = match native {
            Native::DateToLocaleDateString => DateTimeDefaults::Date,
            Native::DateToLocaleTimeString => DateTimeDefaults::Time,
            _ => DateTimeDefaults::DateAndTime,
        };
        let locale_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let locale = self.collator_locale(p, Some(locale_value))?;
        let options = self.date_time_options(p, args.get(1).copied(), defaults, &locale)?;
        let formatter = self.date_time_formatter(p, constructor, locale, options)?;
        self.date_time_format(p, formatter, &[this])
    }

    pub(super) fn temporal_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (defaults, zoned) = self.temporal_locale_defaults(p, this)?;
        let constructor = self.date_time_constructor(p)?;
        let locale = self.collator_locale(p, args.first().copied())?;
        let options = self.date_time_options(p, args.get(1).copied(), defaults, &locale)?;
        let formatter = self.date_time_formatter(p, constructor, locale, options)?;
        match zoned {
            Some(zoned) => self.format_zoned_instant(p, formatter, zoned),
            None => self.date_time_format(p, formatter, &[this]),
        }
    }

    pub(super) fn intl_date_time_format_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::IntlDateTimeFormatSupportedLocalesOf {
            return self.intl_supported_locales_of(
                p,
                args,
                crate::intl_number::is_supported_locale,
            );
        }
        let receiver = self.unwrap_date_time_format_receiver(p, this)?;
        match native {
            Native::IntlDateTimeFormatFormatGetter => self.date_time_format_getter(p, receiver),
            Native::IntlDateTimeFormatFormat => self.date_time_format(p, receiver, args),
            Native::IntlDateTimeFormatFormatToParts => {
                self.date_time_format_to_parts(p, receiver, args)
            }
            Native::IntlDateTimeFormatFormatRange
            | Native::IntlDateTimeFormatFormatRangeToParts => {
                self.date_time_format_range(p, native, receiver, args)
            }
            Native::IntlDateTimeFormatResolvedOptions => {
                self.date_time_resolved_options(p, receiver)
            }
            _ => Err(JsError("invalid Intl.DateTimeFormat method".into())),
        }
    }

    fn has_option(&self, options: Value, name: &str) -> bool {
        self.date_time_option(options, name).is_some()
    }

    fn date_time_option(&self, options: Value, name: &str) -> Option<Value> {
        self.lookup_atom(name)
            .and_then(|atom| self.own_property(options, atom))
    }

    fn set_date_time_property(
        &mut self,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property(object, atom, value)
    }

    fn set_date_time_slot(
        &mut self,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_date_time_property(object, name, value)
    }

    fn date_time_slot(&self, object: Value, name: &str) -> Option<Value> {
        self.lookup_atom(name)
            .and_then(|atom| self.own_property(object, atom))
    }

    fn date_time_locale(&self, object: Value) -> Option<String> {
        self.date_time_slot(object, DATE_TIME_FORMAT_OPTIONS_SLOT)
            .and_then(|value| self.heap_reads().string(value).map(|string| string.to_string()))
    }

    fn string_value(&self, value: Value) -> Option<String> {
        self.heap_reads().string(value).map(|string| string.to_string())
    }
}
