//! The Intl and Temporal constructors, each run with the `new.target` it was called with.
use crate::intl_prelude::*;
use quench_runtime::native_family;

native_family! {
    /// The natives that construct an Intl or Temporal object.
    pub(crate) ConstructorNative {
        IntlNumberFormat => IntlNumberFormat,
        IntlCollator => IntlCollator,
        IntlPluralRules => IntlPluralRules,
        IntlDateTimeFormat => IntlDateTimeFormat,
        IntlDisplayNames => IntlDisplayNames,
        IntlDurationFormat => IntlDurationFormat,
        IntlListFormat => IntlListFormat,
        IntlLocale => IntlLocale,
        IntlRelativeTimeFormat => IntlRelativeTimeFormat,
        IntlSegmenter => IntlSegmenter,
        TemporalDuration => TemporalDuration,
        TemporalPlainTime => TemporalPlainTime,
        TemporalPlainDate => TemporalPlainDate,
        TemporalPlainDateTime => TemporalPlainDateTime,
        TemporalPlainMonthDay => TemporalPlainMonthDay,
        TemporalPlainYearMonth => TemporalPlainYearMonth,
        TemporalZonedDateTime => TemporalZonedDateTime,
        TemporalInstant => TemporalInstant,
    }
}

#[quench_macros::ext(IntlConstructorVm)]
impl Vm {
    /// The Intl and Temporal constructor a native names.
    fn intl_constructor(
        &mut self,
        p: &ResidualProgram,
        call: ConstructorNative,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match call {
            ConstructorNative::IntlNumberFormat => {
                self.intl_number_format_construct(p, args, new_target)
            }
            ConstructorNative::IntlCollator => self.intl_collator_construct(p, args, new_target),
            ConstructorNative::IntlPluralRules => {
                self.intl_plural_rules_construct(p, args, new_target)
            }
            ConstructorNative::IntlDateTimeFormat => {
                self.intl_date_time_format_construct(p, args, new_target)
            }
            ConstructorNative::IntlDisplayNames => {
                self.intl_display_names_construct(p, args, new_target)
            }
            _ => self.intl_constructor_more(p, call, args, new_target),
        }
    }

    /// The Intl constructors past the first five, which the Temporal ones follow.
    fn intl_constructor_more(
        &mut self,
        p: &ResidualProgram,
        call: ConstructorNative,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match call {
            ConstructorNative::IntlDurationFormat => {
                self.intl_duration_format_construct(p, args, new_target)
            }
            ConstructorNative::IntlListFormat => {
                self.intl_list_format_construct(p, args, new_target)
            }
            ConstructorNative::IntlLocale => self.intl_locale_construct(p, args, new_target),
            ConstructorNative::IntlRelativeTimeFormat => {
                self.intl_relative_time_format_construct(p, args, new_target)
            }
            ConstructorNative::IntlSegmenter => self.intl_segmenter_construct(p, args, new_target),
            _ => self.temporal_constructor(p, call, args, new_target),
        }
    }

    /// The Temporal constructors, each run with the `new.target` it was called with.
    fn temporal_constructor(
        &mut self,
        p: &ResidualProgram,
        call: ConstructorNative,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match call {
            ConstructorNative::TemporalDuration => self.temporal_duration_construct(p, args),
            ConstructorNative::TemporalPlainTime => self.temporal_plain_time_construct(p, args),
            ConstructorNative::TemporalPlainDate => {
                self.temporal_plain_date_construct(p, args, new_target)
            }
            ConstructorNative::TemporalPlainDateTime => {
                self.temporal_plain_date_time_construct(p, args, new_target)
            }
            ConstructorNative::TemporalPlainMonthDay => {
                self.temporal_plain_month_day_construct(p, args, new_target)
            }
            ConstructorNative::TemporalPlainYearMonth => {
                self.temporal_plain_year_month_construct(p, args, new_target)
            }
            ConstructorNative::TemporalZonedDateTime => {
                self.temporal_zoned_date_time_construct(p, args, new_target)
            }
            ConstructorNative::TemporalInstant => {
                self.temporal_instant_construct(p, args, new_target)
            }
            _ => unreachable!("the Intl constructors route their natives before this one"),
        }
    }
}
