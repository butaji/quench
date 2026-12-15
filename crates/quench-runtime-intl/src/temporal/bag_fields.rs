//! The property bags a Temporal type reads its fields from. A type names the fields it reads as a
//! `BagSpec`, a const list in the order its spec reads them. `read_fields` reads them in that order
//! and converts each value as it is read, so the Get and conversion order is the spec's.

use crate::intl_prelude::*;
use crate::option_read::{first_defined_option, read_option};

/// A bag property a Temporal type reads. Its name is the property it is read from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum BagField {
    Day,
    Era,
    EraYear,
    Hour,
    Microsecond,
    Millisecond,
    Minute,
    Month,
    MonthCode,
    Nanosecond,
    Offset,
    Second,
    TimeZone,
    Year,
}

impl BagField {
    fn name(self) -> &'static str {
        match self {
            Self::Day | Self::Era | Self::EraYear | Self::Month | Self::MonthCode | Self::Year => {
                calendar_field_name(self)
            }
            Self::Hour
            | Self::Microsecond
            | Self::Millisecond
            | Self::Minute
            | Self::Nanosecond
            | Self::Second => clock_field_name(self),
            Self::Offset | Self::TimeZone => zone_field_name(self),
        }
    }

    /// Whether the field is read only in a calendar that has eras.
    fn needs_eras(self) -> bool {
        matches!(self, Self::Era | Self::EraYear)
    }
}

/// The property name of a calendar field.
fn calendar_field_name(field: BagField) -> &'static str {
    match field {
        BagField::Day => "day",
        BagField::Era => "era",
        BagField::EraYear => "eraYear",
        BagField::Month => "month",
        BagField::MonthCode => "monthCode",
        _ => "year",
    }
}

/// The property name of a clock field.
fn clock_field_name(field: BagField) -> &'static str {
    match field {
        BagField::Hour => "hour",
        BagField::Microsecond => "microsecond",
        BagField::Millisecond => "millisecond",
        BagField::Minute => "minute",
        BagField::Nanosecond => "nanosecond",
        _ => "second",
    }
}

/// The property name of a time zone field.
fn zone_field_name(field: BagField) -> &'static str {
    match field {
        BagField::Offset => "offset",
        _ => "timeZone",
    }
}

/// How a bag field's value is converted once it is read. An undefined value is absent, except where
/// the conversion says otherwise.
#[derive(Clone, Copy)]
pub(crate) enum BagConversion {
    /// ToIntegerWithTruncation.
    Integer,
    /// ToIntegerWithTruncation that must be positive.
    PositiveInteger,
    /// A required day: undefined is a TypeError, then as PositiveInteger.
    RequiredDay,
    /// ToString.
    Text,
    /// A monthCode value: a string, or an object converted to one, parsed as a month code.
    MonthCode,
    /// A monthCode converted with ToString, then parsed as a month code.
    MonthCodeText,
    /// An offset string: a string or an object, converted with ToString.
    Offset,
    /// An offset string that must also be a valid offset.
    ValidOffset,
    /// An optional time zone identifier, which must be a string.
    TimeZone,
    /// A required time zone identifier: a string or a ZonedDateTime's zone.
    ZoneId,
}

/// The fields a type's bag reads, in the order its spec reads them.
pub(crate) type BagSpec = &'static [(BagField, BagConversion)];

/// One converted field value.
enum BagValue {
    Integer(i32),
    Text(String),
    MonthCode { text: String, code: i32 },
}

impl BagValue {
    fn int(&self) -> Option<i32> {
        match self {
            Self::Integer(value) => Some(*value),
            Self::Text(_) | Self::MonthCode { .. } => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::MonthCode { text, .. } => Some(text),
            Self::Integer(_) => None,
        }
    }

    fn code(&self) -> Option<i32> {
        match self {
            Self::MonthCode { code, .. } => Some(*code),
            Self::Integer(_) | Self::Text(_) => None,
        }
    }
}

/// The fields a bag supplied. A field the bag left undefined is absent.
#[derive(Default)]
pub(crate) struct BagFields {
    values: Vec<(BagField, BagValue)>,
}

impl BagFields {
    fn value(&self, field: BagField) -> Option<&BagValue> {
        self.values
            .iter()
            .find(|(name, _)| *name == field)
            .map(|(_, value)| value)
    }

    /// Whether the bag supplied none of the fields its spec names.
    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub(crate) fn int(&self, field: BagField) -> Option<i32> {
        self.value(field).and_then(BagValue::int)
    }

    /// The text of a text field, or of a monthCode field whatever its conversion.
    pub(crate) fn text(&self, field: BagField) -> Option<&str> {
        self.value(field).and_then(BagValue::text)
    }

    /// The parsed month code of a monthCode field.
    pub(crate) fn code(&self, field: BagField) -> Option<i32> {
        self.value(field).and_then(BagValue::code)
    }

    /// The time fields in `[hour, minute, second, millisecond, microsecond, nanosecond]` order.
    pub(crate) fn time(&self) -> [Option<i32>; 6] {
        [
            BagField::Hour,
            BagField::Minute,
            BagField::Second,
            BagField::Millisecond,
            BagField::Microsecond,
            BagField::Nanosecond,
        ]
        .map(|field| self.int(field))
    }
}

/// The calendar fields a `with` call names: PlainDate.with.
pub(crate) const DATE_WITH_FIELDS: BagSpec = &[
    (BagField::Day, BagConversion::Integer),
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Month, BagConversion::Integer),
    (BagField::MonthCode, BagConversion::Text),
    (BagField::Year, BagConversion::Integer),
];

/// The calendar fields a `with` call names: PlainYearMonth.with.
pub(crate) const YEAR_MONTH_WITH_FIELDS: BagSpec = &[
    (BagField::Era, BagConversion::Text),
    (BagField::EraYear, BagConversion::Integer),
    (BagField::Month, BagConversion::Integer),
    (BagField::MonthCode, BagConversion::Text),
    (BagField::Year, BagConversion::Integer),
];

#[quench_macros::ext(BagFieldsVm)]
impl Vm {
    /// Reads the fields of `bag` that `spec` names, in the spec's order, converting each as it is
    /// read. The era fields are read only in a calendar that has eras.
    pub(crate) fn read_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        calendar: CalendarId,
        spec: BagSpec,
    ) -> Result<BagFields, JsError> {
        let mut fields = BagFields::default();
        for &(field, conversion) in spec {
            if field.needs_eras() && !quench_intl::calendar_uses_eras(calendar) {
                continue;
            }
            let value = read_option(self, p, bag, field.name())?;
            if let Some(converted) = self.convert_bag_field(p, conversion, value)? {
                fields.values.push((field, converted));
            }
        }
        Ok(fields)
    }

    fn convert_bag_field(
        &mut self,
        p: &ResidualProgram,
        conversion: BagConversion,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        match conversion {
            BagConversion::Integer
            | BagConversion::PositiveInteger
            | BagConversion::RequiredDay => self.convert_integer_field(p, conversion, value),
            _ => self.convert_text_field(p, conversion, value),
        }
    }

    /// The conversions of integer fields.
    fn convert_integer_field(
        &mut self,
        p: &ResidualProgram,
        conversion: BagConversion,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        match conversion {
            BagConversion::Integer => Ok(self
                .plain_date_optional_integer(p, value)?
                .map(BagValue::Integer)),
            BagConversion::RequiredDay if value.is_undefined() => {
                Err(self.type_error(p, "Missing day".into()))
            }
            BagConversion::PositiveInteger | BagConversion::RequiredDay => {
                self.convert_positive(p, value)
            }
            _ => unreachable!("convert_bag_field routes only integer conversions here"),
        }
    }

    /// The conversions of text, time zone and offset fields.
    fn convert_text_field(
        &mut self,
        p: &ResidualProgram,
        conversion: BagConversion,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        match conversion {
            BagConversion::ZoneId => Ok(Some(BagValue::Text(self.temporal_timezone_id(p, value)?))),
            BagConversion::TimeZone => self.convert_time_zone(p, value),
            BagConversion::Offset => self.convert_offset(p, value, false),
            BagConversion::ValidOffset => self.convert_offset(p, value, true),
            BagConversion::MonthCode => self.convert_month_code(p, value),
            BagConversion::MonthCodeText => self.convert_month_code_text(p, value),
            BagConversion::Text => self.convert_text(p, value),
            _ => unreachable!("convert_bag_field routes only text conversions here"),
        }
    }

    fn convert_positive(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        Ok(Some(BagValue::Integer(
            self.plain_date_positive_integer(p, value)?,
        )))
    }

    fn convert_text(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        Ok(Some(BagValue::Text(self.to_string(p, value)?)))
    }

    fn convert_time_zone(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        if !self.is_string(value) {
            return Err(self.type_error(p, "Invalid time zone".into()));
        }
        Ok(Some(BagValue::Text(self.to_string(p, value)?)))
    }

    /// An offset string: a string or object, converted with ToString, and checked when `validate`.
    fn convert_offset(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        validate: bool,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        if !self.is_string(value) && !self.is_object_like(value) {
            return Err(self.type_error(p, "Invalid offset".into()));
        }
        let offset = self.to_string(p, value)?;
        if validate && !quench_temporal::valid_timezone_offset(&offset) {
            return Err(self.range_error(p, "Invalid offset".into()));
        }
        Ok(Some(BagValue::Text(offset)))
    }

    /// A monthCode value: a string, or an object converted to one, parsed as a month code.
    fn convert_month_code(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        let primitive = if self.is_string(value) {
            value
        } else if self.is_object_like(value) {
            self.to_primitive(p, value, "string")?
        } else {
            return Err(self.type_error(p, "Invalid monthCode".into()));
        };
        let Some(text) = self.heap_reads().string(primitive) else {
            return Err(self.type_error(p, "Invalid monthCode".into()));
        };
        let text = text.host_string().to_owned();
        let code = self.parse_month_code_text(p, &text)?;
        Ok(Some(BagValue::MonthCode { text, code }))
    }

    /// A monthCode converted with ToString, then parsed as a month code.
    fn convert_month_code_text(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<BagValue>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        let text = self.to_string(p, value)?;
        let code = self.parse_month_code_text(p, &text)?;
        Ok(Some(BagValue::MonthCode { text, code }))
    }

    fn parse_month_code_text(&mut self, p: &ResidualProgram, text: &str) -> Result<i32, JsError> {
        crate::temporal_date::parse_iso_month_code_syntax(text)
            .ok_or_else(|| self.range_error(p, "Invalid monthCode".into()))
    }

    /// Rejects a `with` bag that is not a plain object, or that carries a calendar or time zone.
    pub(crate) fn validate_with_bag(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
    ) -> Result<(), JsError> {
        self.reject_non_plain_with_bag(p, changes)?;
        if first_defined_option(self, p, changes, &["calendar", "timeZone"])?.is_some() {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        Ok(())
    }

    /// The year and monthCode a `with` call ends with. The year is the one it supplies, else the
    /// base year, else the year its era names. A `with` that names no month and moves the year keeps
    /// the base monthCode.
    pub(crate) fn resolve_with(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        (base_year, base_month_code): (i32, Option<&str>),
        changes: &BagFields,
    ) -> Result<(i32, Option<String>), JsError> {
        let era = changes.text(BagField::Era);
        let era_year = changes.int(BagField::EraYear);
        let year = match changes.int(BagField::Year) {
            Some(year) => year,
            None if era.is_none() && era_year.is_none() => base_year,
            None => self.resolve_calendar_year(p, calendar, None, era, era_year)?,
        };
        let month_code = match changes.text(BagField::MonthCode) {
            None if changes.int(BagField::Month).is_none() && year != base_year => {
                base_month_code.map(str::to_owned)
            }
            code => code.map(str::to_owned),
        };
        Ok((year, month_code))
    }
}
