//! The Intl natives, grouped by the object family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use crate::intl_namespace::tags::{locale_base_name, unicode_locale_keyword};
use crate::intl_datetime::RangeOutput;
use quench_runtime::native_family;

// Intl.NumberFormat and the supported-locales lookups.
native_family! {
    pub(crate) NumberFormatNative {
        IntlNumberFormat => IntlNumberFormat,
        IntlNumberFormatSupportedLocalesOf => IntlNumberFormatSupportedLocalesOf,
        IntlDisplayNamesSupportedLocalesOf => IntlDisplayNamesSupportedLocalesOf,
        IntlNumberFormatFormatGetter => IntlNumberFormatFormatGetter,
        IntlNumberFormatFormat => IntlNumberFormatFormat,
        IntlNumberFormatFormatToParts => IntlNumberFormatFormatToParts,
        IntlNumberFormatFormatRange => IntlNumberFormatFormatRange,
        IntlNumberFormatFormatRangeToParts => IntlNumberFormatFormatRangeToParts,
        IntlNumberFormatResolvedOptions => IntlNumberFormatResolvedOptions,
    }
}

// Intl.RelativeTimeFormat, Intl.Segmenter and Intl.Collator.
native_family! {
    pub(crate) IntlTextNative {
        IntlRelativeTimeFormat => IntlRelativeTimeFormat,
        IntlRelativeTimeFormatFormat => IntlRelativeTimeFormatFormat,
        IntlRelativeTimeFormatFormatToParts => IntlRelativeTimeFormatFormatToParts,
        IntlRelativeTimeFormatResolvedOptions => IntlRelativeTimeFormatResolvedOptions,
        IntlRelativeTimeFormatSupportedLocalesOf => IntlRelativeTimeFormatSupportedLocalesOf,
        IntlSegmenterSupportedLocalesOf => IntlSegmenterSupportedLocalesOf,
        IntlSegmenterSegment => IntlSegmenterSegment,
        IntlSegmenterResolvedOptions => IntlSegmenterResolvedOptions,
        IntlSegmenterSegmentsIterator => IntlSegmenterSegmentsIterator,
        IntlSegmenterSegmentsContaining => IntlSegmenterSegmentsContaining,
        IntlSegmenterIteratorNext => IntlSegmenterIteratorNext,
        IntlCollator => IntlCollator,
        IntlCollatorSupportedLocalesOf => IntlCollatorSupportedLocalesOf,
        IntlCollatorCompareGetter => IntlCollatorCompareGetter,
        IntlCollatorCompare => IntlCollatorCompare,
        IntlCollatorResolvedOptions => IntlCollatorResolvedOptions,
    }
}

// Intl.DisplayNames, Intl.DurationFormat and Intl.ListFormat.
native_family! {
    pub(crate) IntlTextMoreNative {
        IntlDisplayNamesOf => IntlDisplayNamesOf,
        IntlDisplayNamesResolvedOptions => IntlDisplayNamesResolvedOptions,
        IntlDurationFormatSupportedLocalesOf => IntlDurationFormatSupportedLocalesOf,
        IntlDurationFormatFormatGetter => IntlDurationFormatFormatGetter,
        IntlDurationFormatFormat => IntlDurationFormatFormat,
        IntlDurationFormatFormatToParts => IntlDurationFormatFormatToParts,
        IntlDurationFormatResolvedOptions => IntlDurationFormatResolvedOptions,
        IntlListFormatFormatGetter => IntlListFormatFormatGetter,
        IntlListFormatFormat => IntlListFormatFormat,
        IntlListFormatFormatToParts => IntlListFormatFormatToParts,
        IntlListFormatResolvedOptions => IntlListFormatResolvedOptions,
        IntlListFormatSupportedLocalesOf => IntlListFormatSupportedLocalesOf,
    }
}

// Intl.PluralRules.
native_family! {
    pub(crate) PluralRulesNative {
        IntlPluralRulesSupportedLocalesOf => IntlPluralRulesSupportedLocalesOf,
        IntlPluralRulesSelect => IntlPluralRulesSelect,
        IntlPluralRulesSelectRange => IntlPluralRulesSelectRange,
        IntlPluralRulesResolvedOptions => IntlPluralRulesResolvedOptions,
    }
}

// The Intl namespace functions, Intl.Locale and Intl.DateTimeFormat.
native_family! {
    pub(crate) LocaleNamespaceNative {
        IntlGetCanonicalLocales => IntlGetCanonicalLocales,
        IntlSupportedValuesOf => IntlSupportedValuesOf,
        IntlLocale => IntlLocale,
        IntlLocaleToString => IntlLocaleToString,
        IntlLocaleMaximize => IntlLocaleMaximize,
        IntlLocaleMinimize => IntlLocaleMinimize,
        IntlLocaleGetCalendars => IntlLocaleGetCalendars,
        IntlLocaleGetCollations => IntlLocaleGetCollations,
        IntlLocaleGetHourCycles => IntlLocaleGetHourCycles,
        IntlLocaleGetNumberingSystems => IntlLocaleGetNumberingSystems,
        IntlLocaleGetTimeZones => IntlLocaleGetTimeZones,
        IntlLocaleGetTextInfo => IntlLocaleGetTextInfo,
        IntlLocaleGetWeekInfo => IntlLocaleGetWeekInfo,
        IntlLocaleBaseNameGetter => IntlLocaleBaseNameGetter,
        IntlLocaleLanguageGetter => IntlLocaleLanguageGetter,
        IntlLocaleScriptGetter => IntlLocaleScriptGetter,
        IntlLocaleRegionGetter => IntlLocaleRegionGetter,
        IntlLocaleVariantsGetter => IntlLocaleVariantsGetter,
        IntlLocaleCalendarGetter => IntlLocaleCalendarGetter,
        IntlLocaleCollationGetter => IntlLocaleCollationGetter,
        IntlLocaleHourCycleGetter => IntlLocaleHourCycleGetter,
        IntlLocaleCaseFirstGetter => IntlLocaleCaseFirstGetter,
        IntlLocaleFirstDayOfWeekGetter => IntlLocaleFirstDayOfWeekGetter,
        IntlLocaleNumberingSystemGetter => IntlLocaleNumberingSystemGetter,
        IntlLocaleNumericGetter => IntlLocaleNumericGetter,
        IntlDateTimeFormat => IntlDateTimeFormat,
    }
}

// Intl.DateTimeFormat instances.
native_family! {
    pub(crate) DateTimeFormatNative {
        IntlDateTimeFormatFormatGetter => IntlDateTimeFormatFormatGetter,
        IntlDateTimeFormatFormat => IntlDateTimeFormatFormat,
        IntlDateTimeFormatFormatToParts => IntlDateTimeFormatFormatToParts,
        IntlDateTimeFormatFormatRange => IntlDateTimeFormatFormatRange,
        IntlDateTimeFormatFormatRangeToParts => IntlDateTimeFormatFormatRangeToParts,
        IntlDateTimeFormatSupportedLocalesOf => IntlDateTimeFormatSupportedLocalesOf,
        IntlDateTimeFormatResolvedOptions => IntlDateTimeFormatResolvedOptions,
    }
}

#[quench_macros::ext(IntlNativeVm)]
impl Vm {
    fn intl_number_route(
        &mut self,
        p: &ResidualProgram,
        call: NumberFormatNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NumberFormatNative::IntlNumberFormat => self.intl_number_format_call(p, this, args),
            NumberFormatNative::IntlNumberFormatSupportedLocalesOf
            | NumberFormatNative::IntlDisplayNamesSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            NumberFormatNative::IntlNumberFormatFormatGetter => {
                self.intl_number_format_format_getter(p, this)
            }
            NumberFormatNative::IntlNumberFormatFormat => {
                self.intl_number_format_format(p, this, args)
            }
            NumberFormatNative::IntlNumberFormatFormatToParts => {
                self.intl_number_format_format_to_parts(p, this, args)
            }
            NumberFormatNative::IntlNumberFormatFormatRange => {
                self.intl_number_format_format_range(p, this, args)
            }
            NumberFormatNative::IntlNumberFormatFormatRangeToParts => {
                self.intl_number_format_format_range_to_parts(p, this, args)
            }
            NumberFormatNative::IntlNumberFormatResolvedOptions => {
                self.intl_number_format_resolved_options(p, this)
            }
        }
    }

    fn intl_text_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlTextNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlTextNative::IntlRelativeTimeFormat => {
                Err(self.type_error(p, "RelativeTimeFormat requires 'new'".into()))
            }
            IntlTextNative::IntlRelativeTimeFormatFormat => {
                self.intl_relative_time_format_format(p, this, args)
            }
            IntlTextNative::IntlRelativeTimeFormatFormatToParts => {
                self.intl_relative_time_format_format_to_parts(p, this, args)
            }
            IntlTextNative::IntlRelativeTimeFormatResolvedOptions => {
                self.intl_relative_time_format_resolved_options(p, this)
            }
            IntlTextNative::IntlRelativeTimeFormatSupportedLocalesOf => self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale),
            IntlTextNative::IntlSegmenterSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_segmenter::segmenter_locale_supported)
            }
            IntlTextNative::IntlSegmenterSegment => self.intl_segmenter_segment(p, this, args),
            _ => self.intl_text_segmenter_route(p, call, this, args),
        }
    }

    /// The Segmenter natives past `Segment`, and the Collator ones after them.
    fn intl_text_segmenter_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlTextNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlTextNative::IntlSegmenterResolvedOptions => {
                self.intl_segmenter_resolved_options(p, this)
            }
            IntlTextNative::IntlSegmenterSegmentsIterator => {
                self.intl_segments_iterator(p, this)
            }
            IntlTextNative::IntlSegmenterSegmentsContaining => {
                self.intl_segments_containing(p, this, args)
            }
            IntlTextNative::IntlSegmenterIteratorNext => self.intl_segment_iterator_next(p, this),
            _ => self.intl_collator_route(p, call, this, args),
        }
    }

    /// The Collator natives.
    fn intl_collator_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlTextNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlTextNative::IntlCollator => self.intl_collator_call(p, args),
            IntlTextNative::IntlCollatorSupportedLocalesOf => self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale),
            IntlTextNative::IntlCollatorCompareGetter => self.collator_compare_getter(p, this),
            IntlTextNative::IntlCollatorCompare => self.collator_compare(p, this, args),
            IntlTextNative::IntlCollatorResolvedOptions => self.collator_resolved_options(p, this),
            _ => unreachable!("the Intl text families before this one route their natives"),
        }
    }

    fn intl_text_more_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlTextMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlTextMoreNative::IntlDisplayNamesOf => self.intl_display_names_of(p, this, args),
            IntlTextMoreNative::IntlDisplayNamesResolvedOptions => {
                self.intl_display_names_resolved_options(p, this)
            }
            IntlTextMoreNative::IntlDurationFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            IntlTextMoreNative::IntlDurationFormatFormatGetter => {
                self.intl_duration_format_format_getter(p, this)
            }
            IntlTextMoreNative::IntlDurationFormatFormat => {
                self.intl_duration_format_format(p, this, args)
            }
            _ => self.intl_text_list_route(p, call, this, args),
        }
    }

    /// The DurationFormat natives past `format`, and the ListFormat ones.
    fn intl_text_list_route(
        &mut self,
        p: &ResidualProgram,
        call: IntlTextMoreNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            IntlTextMoreNative::IntlDurationFormatFormatToParts => {
                self.intl_duration_format_format_to_parts(p, this, args)
            }
            IntlTextMoreNative::IntlDurationFormatResolvedOptions => {
                self.intl_duration_format_resolved_options(p, this)
            }
            IntlTextMoreNative::IntlListFormatFormat => self.intl_list_format_format(p, this, args),
            // No getter is installed for ListFormat.format; this member answers as formatToParts.
            IntlTextMoreNative::IntlListFormatFormatGetter
            | IntlTextMoreNative::IntlListFormatFormatToParts => {
                self.intl_list_format_format_to_parts(p, this, args)
            }
            IntlTextMoreNative::IntlListFormatResolvedOptions => {
                self.list_format_resolved_options(p, this)
            }
            IntlTextMoreNative::IntlListFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            _ => unreachable!("the Intl text families before this one route their natives"),
        }
    }

    fn intl_plural_rules_route(
        &mut self,
        p: &ResidualProgram,
        call: PluralRulesNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            PluralRulesNative::IntlPluralRulesSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            PluralRulesNative::IntlPluralRulesSelect => self.plural_rules_select(p, this, args),
            PluralRulesNative::IntlPluralRulesSelectRange => {
                self.plural_rules_select_range(p, this, args)
            }
            PluralRulesNative::IntlPluralRulesResolvedOptions => {
                self.plural_rules_resolved_options(p, this)
            }
        }
    }

    fn intl_locale_namespace_route(
        &mut self,
        p: &ResidualProgram,
        call: LocaleNamespaceNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            LocaleNamespaceNative::IntlGetCanonicalLocales => {
                self.intl_get_canonical_locales(p, args)
            }
            LocaleNamespaceNative::IntlSupportedValuesOf => self.intl_supported_values_of(p, args),
            LocaleNamespaceNative::IntlLocale => {
                Err(self.type_error(p, "Intl.Locale requires 'new'".into()))
            }
            LocaleNamespaceNative::IntlLocaleToString => self.intl_locale_to_string(p, this),
            LocaleNamespaceNative::IntlLocaleMaximize => self.intl_locale_maximize(p, this),
            LocaleNamespaceNative::IntlLocaleMinimize => self.intl_locale_minimize(p, this),
            LocaleNamespaceNative::IntlLocaleGetCalendars => {
                self.intl_locale_keyword_list(p, this, "ca", CalendarId::Gregory.name())
            }
            LocaleNamespaceNative::IntlLocaleGetCollations => {
                self.intl_locale_keyword_list(p, this, "co", "default")
            }
            LocaleNamespaceNative::IntlLocaleGetHourCycles => {
                self.intl_locale_keyword_list(p, this, "hc", "h12")
            }
            _ => self.intl_locale_info_route(p, call, this, args),
        }
    }

    /// The locale's numbering systems, time zones, text and week information, numeric flag and
    /// its `DateTimeFormat` entry.
    fn intl_locale_info_route(
        &mut self,
        p: &ResidualProgram,
        call: LocaleNamespaceNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            LocaleNamespaceNative::IntlLocaleGetNumberingSystems => {
                self.intl_locale_keyword_list(p, this, "nu", "latn")
            }
            LocaleNamespaceNative::IntlLocaleGetTimeZones => {
                self.intl_locale_get_time_zones(p, this)
            }
            LocaleNamespaceNative::IntlLocaleGetTextInfo => self.intl_locale_get_text_info(p, this),
            LocaleNamespaceNative::IntlLocaleGetWeekInfo => self.intl_locale_get_week_info(p, this),
            LocaleNamespaceNative::IntlLocaleNumericGetter => self.intl_locale_numeric(p, this),
            LocaleNamespaceNative::IntlDateTimeFormat => {
                self.intl_date_time_format_call(p, this, args)
            }
            _ => self.intl_locale_getter_route(p, call, this),
        }
    }

    /// The locale's base name, language, script, region and variants, from the text getters.
    fn intl_locale_getter_route(
        &mut self,
        p: &ResidualProgram,
        call: LocaleNamespaceNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            LocaleNamespaceNative::IntlLocaleBaseNameGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| Some(locale_base_name(locale)))
            }
            LocaleNamespaceNative::IntlLocaleLanguageGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| Some(fields.language.to_owned()))
            }
            LocaleNamespaceNative::IntlLocaleScriptGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| {
                    fields.script.map(str::to_owned)
                })
            }
            LocaleNamespaceNative::IntlLocaleRegionGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| {
                    fields.region.map(str::to_owned)
                })
            }
            LocaleNamespaceNative::IntlLocaleVariantsGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| {
                    (!fields.variants.is_empty()).then(|| fields.variants.join("-"))
                })
            }
            _ => self.intl_locale_keyword_getter_route(p, call, this),
        }
    }

    /// The locale's calendar, collation, hour-cycle and case-first getters.
    fn intl_locale_keyword_getter_route(
        &mut self,
        p: &ResidualProgram,
        call: LocaleNamespaceNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            LocaleNamespaceNative::IntlLocaleCalendarGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "ca")
                })
            }
            LocaleNamespaceNative::IntlLocaleCollationGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "co")
                })
            }
            LocaleNamespaceNative::IntlLocaleHourCycleGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "hc")
                })
            }
            LocaleNamespaceNative::IntlLocaleCaseFirstGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "kf").map(|value| {
                        if value == "true" {
                            String::new()
                        } else {
                            value
                        }
                    })
                })
            }
            _ => self.intl_locale_week_getter_route(p, call, this),
        }
    }

    /// The locale's first-day-of-week and numbering-system getters.
    fn intl_locale_week_getter_route(
        &mut self,
        p: &ResidualProgram,
        call: LocaleNamespaceNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            LocaleNamespaceNative::IntlLocaleFirstDayOfWeekGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "fw")
                })
            }
            LocaleNamespaceNative::IntlLocaleNumberingSystemGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "nu")
                })
            }
            _ => unreachable!("the locale families before this one route their natives"),
        }
    }

    fn intl_date_time_format_route(
        &mut self,
        p: &ResidualProgram,
        call: DateTimeFormatNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            DateTimeFormatNative::IntlDateTimeFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            DateTimeFormatNative::IntlDateTimeFormatFormatGetter => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_getter(p, receiver)
            }
            DateTimeFormatNative::IntlDateTimeFormatFormat => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format(p, receiver, args)
            }
            DateTimeFormatNative::IntlDateTimeFormatFormatToParts => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_to_parts(p, receiver, args)
            }
            DateTimeFormatNative::IntlDateTimeFormatFormatRange => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_range(p, receiver, args, RangeOutput::Text)
            }
            DateTimeFormatNative::IntlDateTimeFormatFormatRangeToParts => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_range(p, receiver, args, RangeOutput::Parts)
            }
            DateTimeFormatNative::IntlDateTimeFormatResolvedOptions => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_resolved_options(p, receiver)
            }
        }
    }
}
