use super::*;
use crate::option_read::read_overflow;

/// The date a `with` call starts from, in the receiver's calendar.
struct WithBase {
    year: i32,
    month: i32,
    day: i32,
}

/// The date fields a `with` call starts from: the calendar's fields when it has them, else the ISO ones.
fn with_base(
    iso_year: i32,
    iso_month: u32,
    iso_day: u32,
    calendar_fields: &Option<quench_intl::CalendarDate>,
) -> WithBase {
    WithBase {
        year: calendar_fields
            .as_ref()
            .map_or(iso_year, |fields| fields.year),
        month: calendar_fields
            .as_ref()
            .map_or(iso_month as i32, |fields| fields.month as i32),
        day: calendar_fields
            .as_ref()
            .map_or(iso_day as i32, |fields| fields.day as i32),
    }
}

#[quench_macros::ext(TemporalDateWithVm)]
impl Vm {
    pub(super) fn temporal_plain_date_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (iso_year, iso_month, iso_day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let calendar_fields =
            quench_intl::calendar_fields_from_iso(iso_year, iso_month, iso_day, calendar);
        let base = with_base(iso_year, iso_month, iso_day, &calendar_fields);
        let changes = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.validate_with_bag(p, changes)?;
        let changes = self.read_fields(p, changes, calendar, DATE_WITH_FIELDS)?;
        if changes.is_empty() {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        let base_month_code = calendar_fields
            .as_ref()
            .map(|fields| fields.month_code.as_str());
        let (year, month_code) =
            self.resolve_with(p, calendar, (base.year, base_month_code), &changes)?;
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let primitive_options = !options.is_undefined() && !self.is_object_like(options);
        let overflow = read_overflow(self, p, options, primitive_options)?;
        let month_code = month_code
            .map(|code| self.parse_plain_date_month_code(p, &code, calendar, year, overflow))
            .transpose()?;
        let month = self
            .agreed_month(p, changes.int(BagField::Month), month_code)?
            .unwrap_or(base.month);
        let day = changes.int(BagField::Day).unwrap_or(base.day);
        let date = self.plain_date_from_calendar_fields(p, year, month, day, calendar, overflow)?;
        if primitive_options {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        Ok(self.allocate_plain_date(date, calendar))
    }
}
