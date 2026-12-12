//! The Intl natives, grouped by the object family each one serves. Each route hands the natives it does not own to the next.

use super::temporal::TemporalNativeVm;
use crate::intl_prelude::*;

#[quench_macros::ext(IntlNativeVm)]
impl Vm {
    fn intl_number_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlNumberFormat => self.intl_number_format_call(p, this, args),
            Native::IntlNumberFormatSupportedLocalesOf
            | Native::IntlDisplayNamesSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            Native::IntlNumberFormatFormatGetter => self.intl_number_format_format_getter(p, this),
            Native::IntlNumberFormatFormat => self.intl_number_format_format(p, this, args),
            Native::IntlNumberFormatFormatToParts => {
                self.intl_number_format_format_to_parts(p, this, args)
            }
            Native::IntlNumberFormatFormatRange => {
                self.intl_number_format_format_range(p, this, args)
            }
            Native::IntlNumberFormatFormatRangeToParts => {
                self.intl_number_format_format_range_to_parts(p, this, args)
            }
            Native::IntlNumberFormatResolvedOptions => {
                self.intl_number_format_resolved_options(p, this)
            }
            _ => self.intl_text_route(p, native, this, args),
        }
    }

    fn intl_text_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlRelativeTimeFormat => {
                self.intl_relative_time_format_native(p, native, this, args)
            }
            Native::IntlRelativeTimeFormatResolvedOptions => {
                self.intl_relative_time_format_resolved_options(p, this)
            }
            Native::IntlRelativeTimeFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            Native::IntlRelativeTimeFormatFormat | Native::IntlRelativeTimeFormatFormatToParts => {
                self.intl_relative_time_format_native(p, native, this, args)
            }
            Native::IntlSegmenterSupportedLocalesOf
            | Native::IntlSegmenterSegment
            | Native::IntlSegmenterResolvedOptions
            | Native::IntlSegmenterSegmentsIterator
            | Native::IntlSegmenterSegmentsContaining
            | Native::IntlSegmenterIteratorNext => {
                self.intl_segmenter_native(p, native, this, args)
            }
            Native::IntlCollator
            | Native::IntlCollatorSupportedLocalesOf
            | Native::IntlCollatorCompareGetter
            | Native::IntlCollatorCompare
            | Native::IntlCollatorResolvedOptions => {
                self.intl_collator_native(p, native, this, args)
            }
            _ => self.intl_text_more_route(p, native, this, args),
        }
    }

    fn intl_text_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlDisplayNamesOf | Native::IntlDisplayNamesResolvedOptions => {
                self.intl_display_names_native(p, native, this, args)
            }
            Native::IntlDurationFormatSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            Native::IntlDurationFormatFormatGetter
            | Native::IntlDurationFormatFormat
            | Native::IntlDurationFormatFormatToParts
            | Native::IntlDurationFormatResolvedOptions => {
                self.intl_duration_format_native(p, native, this, args)
            }
            Native::IntlListFormatFormatGetter
            | Native::IntlListFormatFormat
            | Native::IntlListFormatFormatToParts
            | Native::IntlListFormatResolvedOptions
            | Native::IntlListFormatSupportedLocalesOf => {
                self.intl_list_format_native(p, native, this, args)
            }
            _ => self.intl_locale_date_route(p, native, this, args),
        }
    }

    fn intl_locale_date_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlPluralRulesSupportedLocalesOf
            | Native::IntlPluralRulesSelect
            | Native::IntlPluralRulesSelectRange
            | Native::IntlPluralRulesResolvedOptions => {
                self.intl_plural_rules_native(p, native, this, args)
            }
            _ => self.intl_locale_date_more_route(p, native, this, args),
        }
    }

    fn intl_locale_date_more_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlGetCanonicalLocales
            | Native::IntlSupportedValuesOf
            | Native::IntlLocale => self.intl_namespace_native(p, native, args),
            Native::IntlLocaleToString
            | Native::IntlLocaleMaximize
            | Native::IntlLocaleMinimize
            | Native::IntlLocaleGetCalendars
            | Native::IntlLocaleGetCollations
            | Native::IntlLocaleGetHourCycles
            | Native::IntlLocaleGetNumberingSystems
            | Native::IntlLocaleGetTimeZones
            | Native::IntlLocaleGetTextInfo
            | Native::IntlLocaleGetWeekInfo
            | Native::IntlLocaleBaseNameGetter
            | Native::IntlLocaleLanguageGetter
            | Native::IntlLocaleScriptGetter
            | Native::IntlLocaleRegionGetter
            | Native::IntlLocaleVariantsGetter
            | Native::IntlLocaleCalendarGetter
            | Native::IntlLocaleCollationGetter
            | Native::IntlLocaleHourCycleGetter
            | Native::IntlLocaleCaseFirstGetter
            | Native::IntlLocaleFirstDayOfWeekGetter
            | Native::IntlLocaleNumberingSystemGetter
            | Native::IntlLocaleNumericGetter => self.intl_locale_native(p, native, this),
            Native::IntlDateTimeFormat => self.intl_date_time_format_call(p, this, args),
            _ => self.intl_locale_date_more2_route(p, native, this, args),
        }
    }

    fn intl_locale_date_more2_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlDateTimeFormatFormatGetter
            | Native::IntlDateTimeFormatFormat
            | Native::IntlDateTimeFormatFormatToParts
            | Native::IntlDateTimeFormatFormatRange
            | Native::IntlDateTimeFormatFormatRangeToParts
            | Native::IntlDateTimeFormatSupportedLocalesOf
            | Native::IntlDateTimeFormatResolvedOptions => {
                self.intl_date_time_format_native(p, native, this, args)
            }
            _ => self.temporal_duration_route(p, native, this, args),
        }
    }
}
