//! The Intl natives, grouped by the object family each one serves. Each family's handler matches
//! every member of its family.

use crate::intl_prelude::*;
use quench_runtime::native_family;

/// Intl.NumberFormat and the supported-locales lookups.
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

/// Intl.RelativeTimeFormat, Intl.Segmenter and Intl.Collator.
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

/// Intl.DisplayNames, Intl.DurationFormat and Intl.ListFormat.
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

/// Intl.PluralRules.
native_family! {
    pub(crate) PluralRulesNative {
        IntlPluralRulesSupportedLocalesOf => IntlPluralRulesSupportedLocalesOf,
        IntlPluralRulesSelect => IntlPluralRulesSelect,
        IntlPluralRulesSelectRange => IntlPluralRulesSelectRange,
        IntlPluralRulesResolvedOptions => IntlPluralRulesResolvedOptions,
    }
}

/// The Intl namespace functions, Intl.Locale and Intl.DateTimeFormat.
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

/// Intl.DateTimeFormat instances.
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
            IntlTextNative::IntlRelativeTimeFormat
            | IntlTextNative::IntlRelativeTimeFormatFormat
            | IntlTextNative::IntlRelativeTimeFormatFormatToParts => {
                self.intl_relative_time_format_native(p, call.native(), this, args)
            }
            IntlTextNative::IntlRelativeTimeFormatResolvedOptions => {
                self.intl_relative_time_format_resolved_options(p, this)
            }
            IntlTextNative::IntlRelativeTimeFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            IntlTextNative::IntlSegmenterSupportedLocalesOf
            | IntlTextNative::IntlSegmenterSegment
            | IntlTextNative::IntlSegmenterResolvedOptions
            | IntlTextNative::IntlSegmenterSegmentsIterator
            | IntlTextNative::IntlSegmenterSegmentsContaining
            | IntlTextNative::IntlSegmenterIteratorNext => {
                self.intl_segmenter_native(p, call.native(), this, args)
            }
            IntlTextNative::IntlCollator
            | IntlTextNative::IntlCollatorSupportedLocalesOf
            | IntlTextNative::IntlCollatorCompareGetter
            | IntlTextNative::IntlCollatorCompare
            | IntlTextNative::IntlCollatorResolvedOptions => {
                self.intl_collator_native(p, call.native(), this, args)
            }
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
            IntlTextMoreNative::IntlDisplayNamesOf
            | IntlTextMoreNative::IntlDisplayNamesResolvedOptions => {
                self.intl_display_names_native(p, call.native(), this, args)
            }
            IntlTextMoreNative::IntlDurationFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            IntlTextMoreNative::IntlDurationFormatFormatGetter
            | IntlTextMoreNative::IntlDurationFormatFormat
            | IntlTextMoreNative::IntlDurationFormatFormatToParts
            | IntlTextMoreNative::IntlDurationFormatResolvedOptions => {
                self.intl_duration_format_native(p, call.native(), this, args)
            }
            IntlTextMoreNative::IntlListFormatFormatGetter
            | IntlTextMoreNative::IntlListFormatFormat
            | IntlTextMoreNative::IntlListFormatFormatToParts
            | IntlTextMoreNative::IntlListFormatResolvedOptions
            | IntlTextMoreNative::IntlListFormatSupportedLocalesOf => {
                self.intl_list_format_native(p, call.native(), this, args)
            }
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
            PluralRulesNative::IntlPluralRulesSupportedLocalesOf
            | PluralRulesNative::IntlPluralRulesSelect
            | PluralRulesNative::IntlPluralRulesSelectRange
            | PluralRulesNative::IntlPluralRulesResolvedOptions => {
                self.intl_plural_rules_native(p, call.native(), this, args)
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
            LocaleNamespaceNative::IntlGetCanonicalLocales
            | LocaleNamespaceNative::IntlSupportedValuesOf
            | LocaleNamespaceNative::IntlLocale => {
                self.intl_namespace_native(p, call.native(), args)
            }
            LocaleNamespaceNative::IntlLocaleToString
            | LocaleNamespaceNative::IntlLocaleMaximize
            | LocaleNamespaceNative::IntlLocaleMinimize
            | LocaleNamespaceNative::IntlLocaleGetCalendars
            | LocaleNamespaceNative::IntlLocaleGetCollations
            | LocaleNamespaceNative::IntlLocaleGetHourCycles
            | LocaleNamespaceNative::IntlLocaleGetNumberingSystems
            | LocaleNamespaceNative::IntlLocaleGetTimeZones
            | LocaleNamespaceNative::IntlLocaleGetTextInfo
            | LocaleNamespaceNative::IntlLocaleGetWeekInfo
            | LocaleNamespaceNative::IntlLocaleBaseNameGetter
            | LocaleNamespaceNative::IntlLocaleLanguageGetter
            | LocaleNamespaceNative::IntlLocaleScriptGetter
            | LocaleNamespaceNative::IntlLocaleRegionGetter
            | LocaleNamespaceNative::IntlLocaleVariantsGetter
            | LocaleNamespaceNative::IntlLocaleCalendarGetter
            | LocaleNamespaceNative::IntlLocaleCollationGetter
            | LocaleNamespaceNative::IntlLocaleHourCycleGetter
            | LocaleNamespaceNative::IntlLocaleCaseFirstGetter
            | LocaleNamespaceNative::IntlLocaleFirstDayOfWeekGetter
            | LocaleNamespaceNative::IntlLocaleNumberingSystemGetter
            | LocaleNamespaceNative::IntlLocaleNumericGetter => {
                self.intl_locale_native(p, call.native(), this)
            }
            LocaleNamespaceNative::IntlDateTimeFormat => {
                self.intl_date_time_format_call(p, this, args)
            }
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
            DateTimeFormatNative::IntlDateTimeFormatFormatGetter
            | DateTimeFormatNative::IntlDateTimeFormatFormat
            | DateTimeFormatNative::IntlDateTimeFormatFormatToParts
            | DateTimeFormatNative::IntlDateTimeFormatFormatRange
            | DateTimeFormatNative::IntlDateTimeFormatFormatRangeToParts
            | DateTimeFormatNative::IntlDateTimeFormatSupportedLocalesOf
            | DateTimeFormatNative::IntlDateTimeFormatResolvedOptions => {
                self.intl_date_time_format_native(p, call.native(), this, args)
            }
        }
    }
}
