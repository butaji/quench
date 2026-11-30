use super::*;

pub(crate) fn native(
    vm: &mut Vm,
    p: &ResidualProgram,
    native: Native,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    if matches!(
        native,
        Native::TemporalPlainMonthDayToLocaleString | Native::TemporalPlainYearMonthToLocaleString
    ) {
        return vm.temporal_to_locale_string(p, this, args);
    }
    let options = string_options(native, args);
    if let Some(text) = month_day_string(vm, p, this, options)? {
        return Ok(vm.allocate_string(text.into()));
    }
    if let Some(text) = year_month_string(vm, p, this, options)? {
        return Ok(vm.allocate_string(text.into()));
    }
    Err(vm.type_error(p, "Invalid Temporal calendar object".into()))
}

fn string_options(native: Native, args: &[Value]) -> Value {
    match native {
        Native::TemporalPlainMonthDayToString | Native::TemporalPlainYearMonthToString => {
            args.first().copied().unwrap_or(Value::UNDEFINED)
        }
        _ => Value::UNDEFINED,
    }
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
        let (month, day, calendar, year) =
            (*month, *day, calendar.to_string(), *reference_iso_year);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, &calendar, options)?;
        if calendar == "iso8601" && !text.contains('[') {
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
        let (year, month, calendar, day) =
            (*year, *month, calendar.to_string(), *reference_iso_day);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, &calendar, options)?;
        return Ok(Some(year_month_text(&text, &calendar)));
    }
    Ok(None)
}

fn year_month_text(text: &str, calendar: &str) -> String {
    let (date, annotation) = text.split_once('[').unwrap_or((text, ""));
    let month_end = if annotation.is_empty() && calendar == "iso8601" {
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
