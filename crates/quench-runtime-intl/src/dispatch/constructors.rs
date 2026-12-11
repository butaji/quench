//! The constructors the layer's constructor dispatch hands over after its own Intl arms.
use crate::intl_prelude::*;

#[quench_macros::ext(IntlConstructorTailVm)]
impl Vm {
    /// Intl.Locale, Intl.RelativeTimeFormat and Intl.Segmenter; the Temporal constructors follow.
    fn intl_constructor_tail(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlLocale => self.intl_namespace_construct(p, native, args, new_target),
            Native::IntlRelativeTimeFormat => {
                self.intl_relative_time_format_construct(p, args, new_target)
            }
            Native::IntlSegmenter => self.intl_segmenter_construct(p, args, new_target),
            _ => self.temporal_constructor(p, native, args, new_target),
        }
    }

    /// The Temporal constructors.
    fn temporal_constructor(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalDuration => self.temporal_duration_construct(p, args),
            Native::TemporalPlainTime => self.temporal_plain_time_construct(p, args),
            Native::TemporalPlainDate => self.temporal_plain_date_construct(p, args, new_target),
            Native::TemporalPlainDateTime => {
                self.temporal_plain_date_time_construct(p, args, new_target)
            }
            Native::TemporalPlainMonthDay | Native::TemporalPlainYearMonth => {
                self.temporal_calendar_projection_construct(p, native, args, new_target)
            }
            Native::TemporalZonedDateTime => {
                self.temporal_zoned_date_time_construct(p, args, new_target)
            }
            Native::TemporalInstant => self.temporal_instant_construct(p, args, new_target),
            _ => unreachable!("not an Intl or Temporal constructor: {native:?}"),
        }
    }
}
