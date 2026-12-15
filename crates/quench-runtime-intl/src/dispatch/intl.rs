//! The Intl natives, grouped by the object family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use crate::intl_namespace::tags::{locale_base_name, unicode_locale_keyword};
use crate::intl_datetime::RangeOutput;
use quench_runtime::native_family;

// Intl.NumberFormat and the supported-locales lookups.
native_family! {
    pub(crate) NumberFormatNative {
        NumberFormat => IntlNumberFormat,
        NumberFormatSupportedLocalesOf => IntlNumberFormatSupportedLocalesOf,
        DisplayNamesSupportedLocalesOf => IntlDisplayNamesSupportedLocalesOf,
        NumberFormatFormatGetter => IntlNumberFormatFormatGetter,
        NumberFormatFormat => IntlNumberFormatFormat,
        NumberFormatFormatToParts => IntlNumberFormatFormatToParts,
        NumberFormatFormatRange => IntlNumberFormatFormatRange,
        NumberFormatFormatRangeToParts => IntlNumberFormatFormatRangeToParts,
        NumberFormatResolvedOptions => IntlNumberFormatResolvedOptions,
    }
}

// Intl.RelativeTimeFormat, Intl.Segmenter and Intl.Collator.
native_family! {
    pub(crate) IntlTextNative {
        RelativeTimeFormat => IntlRelativeTimeFormat,
        RelativeTimeFormatFormat => IntlRelativeTimeFormatFormat,
        RelativeTimeFormatFormatToParts => IntlRelativeTimeFormatFormatToParts,
        RelativeTimeFormatResolvedOptions => IntlRelativeTimeFormatResolvedOptions,
        RelativeTimeFormatSupportedLocalesOf => IntlRelativeTimeFormatSupportedLocalesOf,
        SegmenterSupportedLocalesOf => IntlSegmenterSupportedLocalesOf,
        SegmenterSegment => IntlSegmenterSegment,
        SegmenterResolvedOptions => IntlSegmenterResolvedOptions,
        SegmenterSegmentsIterator => IntlSegmenterSegmentsIterator,
        SegmenterSegmentsContaining => IntlSegmenterSegmentsContaining,
        SegmenterIteratorNext => IntlSegmenterIteratorNext,
        Collator => IntlCollator,
        CollatorSupportedLocalesOf => IntlCollatorSupportedLocalesOf,
        CollatorCompareGetter => IntlCollatorCompareGetter,
        CollatorCompare => IntlCollatorCompare,
        CollatorResolvedOptions => IntlCollatorResolvedOptions,
    }
}

// Intl.DisplayNames, Intl.DurationFormat and Intl.ListFormat.
native_family! {
    pub(crate) IntlTextMoreNative {
        DisplayNamesOf => IntlDisplayNamesOf,
        DisplayNamesResolvedOptions => IntlDisplayNamesResolvedOptions,
        DurationFormatSupportedLocalesOf => IntlDurationFormatSupportedLocalesOf,
        DurationFormatFormatGetter => IntlDurationFormatFormatGetter,
        DurationFormatFormat => IntlDurationFormatFormat,
        DurationFormatFormatToParts => IntlDurationFormatFormatToParts,
        DurationFormatResolvedOptions => IntlDurationFormatResolvedOptions,
        ListFormatFormatGetter => IntlListFormatFormatGetter,
        ListFormatFormat => IntlListFormatFormat,
        ListFormatFormatToParts => IntlListFormatFormatToParts,
        ListFormatResolvedOptions => IntlListFormatResolvedOptions,
        ListFormatSupportedLocalesOf => IntlListFormatSupportedLocalesOf,
    }
}

// Intl.PluralRules.
native_family! {
    pub(crate) PluralRulesNative {
        SupportedLocalesOf => IntlPluralRulesSupportedLocalesOf,
        Select => IntlPluralRulesSelect,
        SelectRange => IntlPluralRulesSelectRange,
        ResolvedOptions => IntlPluralRulesResolvedOptions,
    }
}

// The Intl namespace functions, Intl.Locale and Intl.DateTimeFormat.
native_family! {
    pub(crate) LocaleNamespaceNative {
        GetCanonicalLocales => IntlGetCanonicalLocales,
        SupportedValuesOf => IntlSupportedValuesOf,
        Locale => IntlLocale,
        LocaleToString => IntlLocaleToString,
        LocaleMaximize => IntlLocaleMaximize,
        LocaleMinimize => IntlLocaleMinimize,
        LocaleGetCalendars => IntlLocaleGetCalendars,
        LocaleGetCollations => IntlLocaleGetCollations,
        LocaleGetHourCycles => IntlLocaleGetHourCycles,
        LocaleGetNumberingSystems => IntlLocaleGetNumberingSystems,
        LocaleGetTimeZones => IntlLocaleGetTimeZones,
        LocaleGetTextInfo => IntlLocaleGetTextInfo,
        LocaleGetWeekInfo => IntlLocaleGetWeekInfo,
        LocaleBaseNameGetter => IntlLocaleBaseNameGetter,
        LocaleLanguageGetter => IntlLocaleLanguageGetter,
        LocaleScriptGetter => IntlLocaleScriptGetter,
        LocaleRegionGetter => IntlLocaleRegionGetter,
        LocaleVariantsGetter => IntlLocaleVariantsGetter,
        LocaleCalendarGetter => IntlLocaleCalendarGetter,
        LocaleCollationGetter => IntlLocaleCollationGetter,
        LocaleHourCycleGetter => IntlLocaleHourCycleGetter,
        LocaleCaseFirstGetter => IntlLocaleCaseFirstGetter,
        LocaleFirstDayOfWeekGetter => IntlLocaleFirstDayOfWeekGetter,
        LocaleNumberingSystemGetter => IntlLocaleNumberingSystemGetter,
        LocaleNumericGetter => IntlLocaleNumericGetter,
        DateTimeFormat => IntlDateTimeFormat,
    }
}

// Intl.DateTimeFormat instances.
native_family! {
    pub(crate) DateTimeFormatNative {
        FormatGetter => IntlDateTimeFormatFormatGetter,
        Format => IntlDateTimeFormatFormat,
        FormatToParts => IntlDateTimeFormatFormatToParts,
        FormatRange => IntlDateTimeFormatFormatRange,
        FormatRangeToParts => IntlDateTimeFormatFormatRangeToParts,
        SupportedLocalesOf => IntlDateTimeFormatSupportedLocalesOf,
        ResolvedOptions => IntlDateTimeFormatResolvedOptions,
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
            NumberFormatNative::NumberFormat => self.intl_number_format_call(p, this, args),
            NumberFormatNative::NumberFormatSupportedLocalesOf
            | NumberFormatNative::DisplayNamesSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            NumberFormatNative::NumberFormatFormatGetter => {
                self.intl_number_format_format_getter(p, this)
            }
            NumberFormatNative::NumberFormatFormat => {
                self.intl_number_format_format(p, this, args)
            }
            NumberFormatNative::NumberFormatFormatToParts => {
                self.intl_number_format_format_to_parts(p, this, args)
            }
            NumberFormatNative::NumberFormatFormatRange => {
                self.intl_number_format_format_range(p, this, args)
            }
            NumberFormatNative::NumberFormatFormatRangeToParts => {
                self.intl_number_format_format_range_to_parts(p, this, args)
            }
            NumberFormatNative::NumberFormatResolvedOptions => {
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
            IntlTextNative::RelativeTimeFormat => {
                Err(self.type_error(p, "RelativeTimeFormat requires 'new'".into()))
            }
            IntlTextNative::RelativeTimeFormatFormat => {
                self.intl_relative_time_format_format(p, this, args)
            }
            IntlTextNative::RelativeTimeFormatFormatToParts => {
                self.intl_relative_time_format_format_to_parts(p, this, args)
            }
            IntlTextNative::RelativeTimeFormatResolvedOptions => {
                self.intl_relative_time_format_resolved_options(p, this)
            }
            IntlTextNative::RelativeTimeFormatSupportedLocalesOf => self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale),
            IntlTextNative::SegmenterSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_segmenter::segmenter_locale_supported)
            }
            IntlTextNative::SegmenterSegment => self.intl_segmenter_segment(p, this, args),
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
            IntlTextNative::SegmenterResolvedOptions => {
                self.intl_segmenter_resolved_options(p, this)
            }
            IntlTextNative::SegmenterSegmentsIterator => {
                self.intl_segments_iterator(p, this)
            }
            IntlTextNative::SegmenterSegmentsContaining => {
                self.intl_segments_containing(p, this, args)
            }
            IntlTextNative::SegmenterIteratorNext => self.intl_segment_iterator_next(p, this),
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
            IntlTextNative::Collator => self.intl_collator_call(p, args),
            IntlTextNative::CollatorSupportedLocalesOf => self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale),
            IntlTextNative::CollatorCompareGetter => self.collator_compare_getter(p, this),
            IntlTextNative::CollatorCompare => self.collator_compare(p, this, args),
            IntlTextNative::CollatorResolvedOptions => self.collator_resolved_options(p, this),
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
            IntlTextMoreNative::DisplayNamesOf => self.intl_display_names_of(p, this, args),
            IntlTextMoreNative::DisplayNamesResolvedOptions => {
                self.intl_display_names_resolved_options(p, this)
            }
            IntlTextMoreNative::DurationFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            IntlTextMoreNative::DurationFormatFormatGetter => {
                self.intl_duration_format_format_getter(p, this)
            }
            IntlTextMoreNative::DurationFormatFormat => {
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
            IntlTextMoreNative::DurationFormatFormatToParts => {
                self.intl_duration_format_format_to_parts(p, this, args)
            }
            IntlTextMoreNative::DurationFormatResolvedOptions => {
                self.intl_duration_format_resolved_options(p, this)
            }
            IntlTextMoreNative::ListFormatFormat => self.intl_list_format_format(p, this, args),
            // No getter is installed for ListFormat.format; this member answers as formatToParts.
            IntlTextMoreNative::ListFormatFormatGetter
            | IntlTextMoreNative::ListFormatFormatToParts => {
                self.intl_list_format_format_to_parts(p, this, args)
            }
            IntlTextMoreNative::ListFormatResolvedOptions => {
                self.list_format_resolved_options(p, this)
            }
            IntlTextMoreNative::ListFormatSupportedLocalesOf => {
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
            PluralRulesNative::SupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            PluralRulesNative::Select => self.plural_rules_select(p, this, args),
            PluralRulesNative::SelectRange => {
                self.plural_rules_select_range(p, this, args)
            }
            PluralRulesNative::ResolvedOptions => {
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
            LocaleNamespaceNative::GetCanonicalLocales => {
                self.intl_get_canonical_locales(p, args)
            }
            LocaleNamespaceNative::SupportedValuesOf => self.intl_supported_values_of(p, args),
            LocaleNamespaceNative::Locale => {
                Err(self.type_error(p, "Intl.Locale requires 'new'".into()))
            }
            LocaleNamespaceNative::LocaleToString => self.intl_locale_to_string(p, this),
            LocaleNamespaceNative::LocaleMaximize => self.intl_locale_maximize(p, this),
            LocaleNamespaceNative::LocaleMinimize => self.intl_locale_minimize(p, this),
            LocaleNamespaceNative::LocaleGetCalendars => {
                self.intl_locale_keyword_list(p, this, "ca", CalendarId::Gregory.name())
            }
            LocaleNamespaceNative::LocaleGetCollations => {
                self.intl_locale_keyword_list(p, this, "co", "default")
            }
            LocaleNamespaceNative::LocaleGetHourCycles => {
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
            LocaleNamespaceNative::LocaleGetNumberingSystems => {
                self.intl_locale_keyword_list(p, this, "nu", "latn")
            }
            LocaleNamespaceNative::LocaleGetTimeZones => {
                self.intl_locale_get_time_zones(p, this)
            }
            LocaleNamespaceNative::LocaleGetTextInfo => self.intl_locale_get_text_info(p, this),
            LocaleNamespaceNative::LocaleGetWeekInfo => self.intl_locale_get_week_info(p, this),
            LocaleNamespaceNative::LocaleNumericGetter => self.intl_locale_numeric(p, this),
            LocaleNamespaceNative::DateTimeFormat => {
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
            LocaleNamespaceNative::LocaleBaseNameGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| Some(locale_base_name(locale)))
            }
            LocaleNamespaceNative::LocaleLanguageGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| Some(fields.language.to_owned()))
            }
            LocaleNamespaceNative::LocaleScriptGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| {
                    fields.script.map(str::to_owned)
                })
            }
            LocaleNamespaceNative::LocaleRegionGetter => {
                self.intl_locale_text_getter(p, this, |_, fields| {
                    fields.region.map(str::to_owned)
                })
            }
            LocaleNamespaceNative::LocaleVariantsGetter => {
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
            LocaleNamespaceNative::LocaleCalendarGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "ca")
                })
            }
            LocaleNamespaceNative::LocaleCollationGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "co")
                })
            }
            LocaleNamespaceNative::LocaleHourCycleGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "hc")
                })
            }
            LocaleNamespaceNative::LocaleCaseFirstGetter => {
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
            LocaleNamespaceNative::LocaleFirstDayOfWeekGetter => {
                self.intl_locale_text_getter(p, this, |locale, _| {
                    unicode_locale_keyword(locale, "fw")
                })
            }
            LocaleNamespaceNative::LocaleNumberingSystemGetter => {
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
            DateTimeFormatNative::SupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            DateTimeFormatNative::FormatGetter => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_getter(p, receiver)
            }
            DateTimeFormatNative::Format => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format(p, receiver, args)
            }
            DateTimeFormatNative::FormatToParts => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_to_parts(p, receiver, args)
            }
            DateTimeFormatNative::FormatRange => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_range(p, receiver, args, RangeOutput::Text)
            }
            DateTimeFormatNative::FormatRangeToParts => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_format_range(p, receiver, args, RangeOutput::Parts)
            }
            DateTimeFormatNative::ResolvedOptions => {
                let receiver = self.unwrap_date_time_format_receiver(p, this)?;
                self.date_time_resolved_options(p, receiver)
            }
        }
    }
}
