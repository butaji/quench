use super::*;

use crate::dispatch::temporal::ProjectionStringNative;

pub(crate) fn native(
    vm: &mut Vm,
    p: &ResidualProgram,
    call: ProjectionStringNative,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    match call {
        ProjectionStringNative::TemporalPlainMonthDayToLocaleString
        | ProjectionStringNative::TemporalPlainYearMonthToLocaleString => {
            vm.temporal_to_locale_string(p, this, args)
        }
        ProjectionStringNative::TemporalPlainMonthDayToString
        | ProjectionStringNative::TemporalPlainYearMonthToString => {
            calendar_text(vm, p, this, args.first().copied().unwrap_or(Value::UNDEFINED))
        }
        ProjectionStringNative::TemporalPlainMonthDayToJSON
        | ProjectionStringNative::TemporalPlainYearMonthToJSON => {
            calendar_text(vm, p, this, Value::UNDEFINED)
        }
    }
}

/// The text of a PlainMonthDay or PlainYearMonth receiver, formatted with the options.
fn calendar_text(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    options: Value,
) -> Result<Value, JsError> {
    if let Some(text) = month_day_string(vm, p, this, options)? {
        return Ok(vm.allocate_string(text.into()));
    }
    if let Some(text) = year_month_string(vm, p, this, options)? {
        return Ok(vm.allocate_string(text.into()));
    }
    Err(vm.type_error(p, "Invalid Temporal calendar object".into()))
}

fn month_day_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    options: Value,
) -> Result<Option<String>, JsError> {
    if let Some(Cell::TemporalPlainMonthDay {
        month,
        day,
        calendar,
        reference_iso_year,
        ..
    }) = vm.heap_reads().get(this)
    {
        let (month, day, calendar, year) = (*month, *day, *calendar, *reference_iso_year);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, calendar, options)?;
        if calendar == CalendarId::Iso8601 && !text.contains('[') {
            return Ok(Some(format!("{month:02}-{day:02}")));
        }
        return Ok(Some(text));
    }
    Ok(None)
}

fn year_month_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    options: Value,
) -> Result<Option<String>, JsError> {
    if let Some(Cell::TemporalPlainYearMonth {
        year,
        month,
        calendar,
        reference_iso_day,
        ..
    }) = vm.heap_reads().get(this)
    {
        let (year, month, calendar, day) = (*year, *month, *calendar, *reference_iso_day);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, calendar, options)?;
        return Ok(Some(year_month_text(&text, calendar)));
    }
    Ok(None)
}

fn year_month_text(text: &str, calendar: CalendarId) -> String {
    let (date, annotation) = text.split_once('[').unwrap_or((text, ""));
    let month_end = if annotation.is_empty() && calendar == CalendarId::Iso8601 {
        date.rfind('-').unwrap_or(date.len())
    } else {
        date.len()
    };
    let date = &date[..month_end];
    if annotation.is_empty() {
        date.to_owned()
    } else {
        format!("{date}[{annotation}")
    }
}
