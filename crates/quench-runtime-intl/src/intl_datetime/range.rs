use super::*;
use crate::intl_datetime_parts::{DateTimePartOptions, TemporalKind};

/// What a formatRange call returns: the joined text, or a parts array.
pub(crate) enum RangeOutput {
    Text,
    Parts,
}

/// The parts a range separator adds.
const RANGE_SEPARATOR_PARTS: usize = 1;
/// The parts a date and time separator adds.
const DATE_TIME_SEPARATOR_PARTS: usize = 1;

#[quench_macros::ext(IntlDatetimeRangeVm)]
impl Vm {
    pub(crate) fn date_time_format_range(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        output: RangeOutput,
    ) -> Result<Value, JsError> {
        if self.date_time_locale(this).is_none() {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        }
        let (start, end) = self.range_arguments(p, args)?;
        let (start, start_temporal) = self.date_time_formattable(p, start)?;
        let (end, end_temporal) = self.date_time_formattable(p, end)?;
        if !same_datetime_range_kind(start_temporal, end_temporal) {
            return Err(self.type_error(p, "formatRange arguments have different types".into()));
        }
        let parts = self.date_time_range_parts(p, this, start, end)?;
        match output {
            RangeOutput::Parts => self.date_time_parts_array_with_sources(parts),
            RangeOutput::Text => {
                let text = parts
                    .into_iter()
                    .map(|(_, value, _)| value)
                    .collect::<String>();
                Ok(self.allocate_string(text.into()))
            }
        }
    }

    /// The two dates a range formats, which must both be present.
    fn range_arguments(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<(Value, Value), JsError> {
        match (args.first(), args.get(1)) {
            (Some(&start), Some(&end)) if !start.is_undefined() && !end.is_undefined() => {
                Ok((start, end))
            }
            _ => Err(self.type_error(p, "formatRange requires two date values".into())),
        }
    }

    /// The merged parts of a range, with each part's source marked.
    fn date_time_range_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        start: Value,
        end: Value,
    ) -> Result<Vec<(String, String, Option<String>)>, JsError> {
        let start_fields = self.date_time_fields_for_value(p, this, start)?;
        let end_fields = self.date_time_fields_for_value(p, this, end)?;
        let start_parts = self.date_time_parts_for_fields(this, &start_fields);
        let end_parts = self.date_time_parts_for_fields(this, &end_fields);
        let start_options: DateTimePartOptions = self.date_time_part_options(this, &start_fields);
        let end_options: DateTimePartOptions = self.date_time_part_options(this, &end_fields);
        let same_date = (start_fields.year, start_fields.month, start_fields.day)
            == (end_fields.year, end_fields.month, end_fields.day);
        let same_year = start_fields.year == end_fields.year;
        let fields_have_time = start_fields.has_time && end_fields.has_time;
        let compress_date = same_year
            && (is_textual_month_style(&start_options) || is_textual_month_style(&end_options));
        Ok(merge_date_time_range_parts(
            start_parts,
            end_parts,
            same_date,
            fields_have_time,
            compress_date,
        ))
    }

    fn date_time_formattable(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(Value, Option<TemporalKind>), JsError> {
        let temporal = temporal_date_time_fields(self.heap_reads().get(value))
            .or_else(|| self.temporal_plain_time_fields(value));
        if let Some(fields) = temporal {
            return Ok((value, fields.temporal_kind));
        }
        let temporal_kind = match self.heap_reads().get(value) {
            Some(Cell::TemporalInstant { .. }) => Some(TemporalKind::Instant),
            Some(Cell::TemporalZonedDateTime { .. }) => Some(TemporalKind::ZonedDateTime),
            _ => None,
        };
        if temporal_kind.is_some() {
            return Ok((value, temporal_kind));
        }
        let number = self.to_number(p, value)?;
        Ok((Value::number(number), None))
    }
}

fn same_datetime_range_kind(
    start_temporal: Option<TemporalKind>,
    end_temporal: Option<TemporalKind>,
) -> bool {
    start_temporal == end_temporal
}

/// Whether a date's month is written as text, which a range may compress.
fn is_textual_month_style(options: &DateTimePartOptions) -> bool {
    options
        .month
        .as_deref()
        .is_some_and(|style| matches!(style, "long" | "short" | "narrow"))
}

fn merge_date_time_range_parts(
    start: Vec<(String, String)>,
    end: Vec<(String, String)>,
    same_date: bool,
    has_time: bool,
    compress_date: bool,
) -> Vec<(String, String, Option<String>)> {
    if start == end {
        return shared_range_parts(start);
    }
    if same_date && has_time {
        return merge_same_date_time_parts(start, end);
    }
    if !compress_date {
        return join_range_parts(&start, &end);
    }
    merge_compressed_date_parts(&start, &end)
}

fn shared_range_parts(parts: Vec<(String, String)>) -> Vec<(String, String, Option<String>)> {
    parts
        .into_iter()
        .map(|(kind, value)| (kind, value, Some("shared".into())))
        .collect()
}

/// The start and end parts joined by a range separator.
fn join_range_parts(
    start: &[(String, String)],
    end: &[(String, String)],
) -> Vec<(String, String, Option<String>)> {
    let mut parts = Vec::with_capacity(start.len() + end.len() + RANGE_SEPARATOR_PARTS);
    append_range_parts(&mut parts, start, "startRange");
    parts.push(("literal".into(), " – ".into(), Some("shared".into())));
    append_range_parts(&mut parts, end, "endRange");
    parts
}

/// Two dates that share a prefix and suffix, which the range writes once.
fn merge_compressed_date_parts(
    start: &[(String, String)],
    end: &[(String, String)],
) -> Vec<(String, String, Option<String>)> {
    let shared_prefix = start
        .iter()
        .zip(end)
        .take_while(|(left, right)| left == right)
        .count();
    let shared_suffix = start[shared_prefix..]
        .iter()
        .rev()
        .zip(end[shared_prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let start_end = start.len() - shared_suffix;
    let end_end = end.len() - shared_suffix;
    let mut merged = Vec::with_capacity(start.len() + end.len() + RANGE_SEPARATOR_PARTS);
    append_range_parts(&mut merged, &start[..shared_prefix], "shared");
    append_range_parts(&mut merged, &start[shared_prefix..start_end], "startRange");
    if shared_prefix < start_end || shared_prefix < end_end {
        merged.push(("literal".into(), " – ".into(), Some("shared".into())));
    }
    append_range_parts(&mut merged, &end[shared_prefix..end_end], "endRange");
    append_range_parts(&mut merged, &start[start_end..], "shared");
    merged
}

fn merge_same_date_time_parts(
    start: Vec<(String, String)>,
    end: Vec<(String, String)>,
) -> Vec<(String, String, Option<String>)> {
    let time_start = start
        .iter()
        .position(|(kind, _)| matches!(kind.as_str(), "hour" | "minute" | "second"))
        .unwrap_or(start.len());
    let end_time_start = end
        .iter()
        .position(|(kind, _)| matches!(kind.as_str(), "hour" | "minute" | "second"))
        .unwrap_or(end.len());
    if time_start == start.len() || end_time_start == end.len() {
        return merge_identical_parts(start, end);
    }
    let date_end = time_start.saturating_sub(DATE_TIME_SEPARATOR_PARTS);
    let mut merged = Vec::with_capacity(start.len() + end.len() + RANGE_SEPARATOR_PARTS);
    append_range_parts(&mut merged, &start[..date_end], "shared");
    append_range_parts(&mut merged, &start[date_end..time_start], "shared");
    append_range_parts(&mut merged, &start[time_start..], "startRange");
    merged.push(("literal".into(), " – ".into(), Some("shared".into())));
    append_range_parts(&mut merged, &end[end_time_start..], "endRange");
    merged
}

fn merge_identical_parts(
    start: Vec<(String, String)>,
    end: Vec<(String, String)>,
) -> Vec<(String, String, Option<String>)> {
    if start == end {
        return shared_range_parts(start);
    }
    join_range_parts(&start, &end)
}

fn append_range_parts(
    output: &mut Vec<(String, String, Option<String>)>,
    parts: &[(String, String)],
    source: &str,
) {
    output.extend(
        parts
            .iter()
            .map(|(kind, value)| (kind.clone(), value.clone(), Some(source.into()))),
    );
}
