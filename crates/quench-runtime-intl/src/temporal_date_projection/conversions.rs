use super::*;
use quench_temporal::Overflow;

pub(crate) fn to_plain_month_day(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let constructor = vm.native_value(Native::TemporalPlainMonthDay);
    vm.make_plain_month_day_from_iso_date(p, constructor, (year, month, day), calendar, quench_temporal::Overflow::Constrain)
}

pub(crate) fn to_plain_year_month(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let reference_iso_day = quench_intl::calendar_fields_from_iso(year, month, day, calendar)
        .and_then(|fields| {
            quench_intl::calendar_year_month_reference_date(
                fields.year,
                fields.month,
                calendar,
                Overflow::Reject,
            )
        })
        .map_or(DEFAULT_REFERENCE_ISO_DAY, |(_, _, day)| day);
    Ok(vm.allocate_cell(Cell::TemporalPlainYearMonth {
        object: Box::new(Vm::empty_object(vm.proto.temporal_plain_year_month)),
        year,
        month,
        calendar,
        reference_iso_day,
    }))
}

pub(crate) fn to_zoned_date_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let item = args.first().copied().unwrap_or(Value::UNDEFINED);
    let (time_zone_value, time_value) = zoned_time_zone_and_time(vm, p, item)?;
    if time_zone_value.is_undefined() {
        return Err(vm.type_error(p, "Invalid time zone".into()));
    }
    let time_zone = vm.temporal_timezone_id(p, time_zone_value)?;
    let time = if time_value.is_undefined() {
        [0; TIME_OF_DAY_FIELD_COUNT]
    } else {
        crate::temporal_plain_date_time_conversion::to_time(vm, p, time_value)?
    };
    let time = unsigned_plain_time(vm, p, time)?;
    let date = crate::temporal_date::IsoDate { year, month, day };
    if time_value.is_undefined() {
        return zoned_start_of_day(vm, p, date, time_zone, calendar);
    }
    vm.make_zoned_date_time_from_local(p, date, time, calendar, time_zone, "compatible")
}

fn zoned_time_zone_and_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    item: Value,
) -> Result<(Value, Value), JsError> {
    if !vm.is_object_like(item) {
        return Ok((item, Value::UNDEFINED));
    }
    let time_zone_atom = vm.intern_atom("timeZone");
    let time_zone = vm.get_property(p, item, time_zone_atom)?;
    if time_zone.is_undefined() {
        return Err(vm.type_error(p, "Invalid time zone".into()));
    }
    let plain_time_atom = vm.intern_atom("plainTime");
    let plain_time = vm.get_property(p, item, plain_time_atom)?;
    Ok((time_zone, plain_time))
}

fn unsigned_plain_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    time: [i32; TIME_OF_DAY_FIELD_COUNT],
) -> Result<[u32; TIME_OF_DAY_FIELD_COUNT], JsError> {
    let [hour, minute, second, millisecond, microsecond, nanosecond] = time;
    let mut to_unsigned =
        |field| u32::try_from(field).map_err(|_| vm.range_error(p, "Invalid PlainTime".into()));
    Ok([
        to_unsigned(hour)?,
        to_unsigned(minute)?,
        to_unsigned(second)?,
        to_unsigned(millisecond)?,
        to_unsigned(microsecond)?,
        to_unsigned(nanosecond)?,
    ])
}

fn zoned_start_of_day(
    vm: &mut Vm,
    p: &ResidualProgram,
    date: crate::temporal_date::IsoDate,
    time_zone: String,
    calendar: CalendarId,
) -> Result<Value, JsError> {
    let epoch_nanoseconds =
        crate::temporal_zoned_date_time::timezone_start_of_day_epoch(date, &time_zone)
            .ok_or_else(|| vm.range_error(p, "Invalid ZonedDateTime".into()))?;
    let temporal_atom = vm.intern_atom("Temporal");
    let temporal = vm.get_property(p, vm.realm.globals, temporal_atom)?;
    let constructor_atom = vm.intern_atom("ZonedDateTime");
    let constructor = vm.get_property(p, temporal, constructor_atom)?;
    vm.make_temporal_zoned_date_time(
        p,
        constructor,
        crate::temporal_zoned_date_time::ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        },
    )
}
