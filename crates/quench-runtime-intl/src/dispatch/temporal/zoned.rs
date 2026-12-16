//! Temporal routes of the zoned family: each family's natives, matched by member.

use super::*;

#[quench_macros::ext(TemporalZonedRoutes)]
impl Vm {
    fn temporal_zoned_date_time_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeNative::Time => {
                Err(self.type_error(p, "Temporal.ZonedDateTime requires new".into()))
            }
            ZonedDateTimeNative::TimeFrom => self.zoned_date_time_from(p, args),
            ZonedDateTimeNative::TimeCompare => {
                self.zoned_date_time_compare(p, args)
            }
            ZonedDateTimeNative::TimeEquals => {
                self.zoned_date_time_equals(p, this, args)
            }
            ZonedDateTimeNative::TimeWith => {
                self.temporal_zoned_date_time_with(p, this, args)
            }
            ZonedDateTimeNative::TimeWithTimeZone => {
                self.zoned_date_time_with_time_zone(p, this, args)
            }
            ZonedDateTimeNative::TimeWithCalendar => {
                self.temporal_zoned_date_time_with_calendar(p, this, args)
            }
            ZonedDateTimeNative::TimeWithPlainTime => {
                self.temporal_zoned_date_time_with_plain_time(p, this, args)
            }
            _ => self.temporal_zoned_date_time_route_methods_2(p, call, this, args),
        }
    }

    fn temporal_zoned_date_time_route_methods_2(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeNative::TimeToInstant => {
                self.temporal_zoned_date_time_to_instant(p, this)
            }
            ZonedDateTimeNative::TimeToPlainDate => {
                self.temporal_zoned_date_time_to_plain_date(p, this)
            }
            ZonedDateTimeNative::TimeToPlainDateTime => {
                self.temporal_zoned_date_time_to_plain_date_time(p, this)
            }
            ZonedDateTimeNative::TimeToPlainTime => {
                self.temporal_zoned_date_time_to_plain_time(p, this)
            }
            ZonedDateTimeNative::TimeValueOf => {
                self.temporal_zoned_date_time_value_of(p, this)
            }
            ZonedDateTimeNative::TimeAdd => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Add, this, args)
            }
            ZonedDateTimeNative::TimeSubtract => {
                self.temporal_zoned_date_time_arithmetic(p, Arithmetic::Subtract, this, args)
            }
            ZonedDateTimeNative::TimeGetTimeZoneTransition => {
                self.temporal_zoned_date_time_transition(p, this, args)
            }
            _ => self.temporal_zoned_date_time_route_methods_3(p, call, this, args),
        }
    }

    fn temporal_zoned_date_time_route_methods_3(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeNative::TimeStartOfDay => {
                self.temporal_zoned_date_time_start_of_day(p, this)
            }
            ZonedDateTimeNative::TimeRound => {
                self.temporal_zoned_date_time_round(p, this, args)
            }
            ZonedDateTimeNative::TimeUntil => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Until, this, args)
            }
            ZonedDateTimeNative::TimeSince => {
                self.temporal_zoned_date_time_difference(p, DifferenceDirection::Since, this, args)
            }
            ZonedDateTimeNative::TimeToString => {
                self.temporal_zoned_date_time_to_string_method(p, this, args)
            }
            ZonedDateTimeNative::TimeToJSON => {
                self.temporal_zoned_date_time_to_json(p, this)
            }
            ZonedDateTimeNative::TimeToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
            _ => unreachable!("the route families before this one route their natives"),
        }
    }

    fn temporal_zoned_date_time_field_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeFieldNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeFieldNative::EpochNanoseconds => {
                self.temporal_zoned_date_time_epoch_nanoseconds_getter(p, this)
            }
            ZonedDateTimeFieldNative::TimeZoneId => {
                self.temporal_zoned_date_time_time_zone_id_getter(p, this)
            }
            _ => self.calendar_route(p, ZONED_FIELD_ROWS, call, this, Self::temporal_zoned_date_time_view),
        }
    }

    fn temporal_zoned_date_time_more_route(
        &mut self,
        p: &ResidualProgram,
        call: ZonedDateTimeMoreNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            ZonedDateTimeMoreNative::EpochMilliseconds => {
                self.temporal_zoned_date_time_epoch_milliseconds_getter(p, this)
            }
            ZonedDateTimeMoreNative::HoursInDay => {
                self.temporal_zoned_date_time_hours_in_day_getter(p, this)
            }
            ZonedDateTimeMoreNative::Offset => {
                self.temporal_zoned_date_time_offset_getter(p, this)
            }
            ZonedDateTimeMoreNative::OffsetNanoseconds => {
                self.temporal_zoned_date_time_offset_nanoseconds_getter(p, this)
            }
            _ => match getter_row(ZONED_MORE_CLOCK_ROWS, call) {
                Some(field) => self.clock_field(p, this, field, Self::temporal_zoned_date_time_clock),
                None => self.calendar_route(
                    p,
                    ZONED_MORE_CALENDAR_ROWS,
                    call,
                    this,
                    Self::temporal_zoned_date_time_view,
                ),
            },
        }
    }
}
