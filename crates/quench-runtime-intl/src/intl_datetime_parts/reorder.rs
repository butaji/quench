use super::*;

pub(super) fn reorder_numeric_date_parts(
    parts: &mut Vec<(String, String)>,
    date_parts_start: usize,
    fields: &DateTimeFields,
    options: &DateTimePartOptions,
) {
    if !numeric_date_order_applies(fields, options) {
        return;
    }
    let Some(pattern) = quench_intl::numeric_date_pattern(options.locale.as_deref()) else {
        return;
    };
    let Some([month, day, year]) = numeric_date_fields(&parts[date_parts_start..]) else {
        return;
    };
    let ordered = pattern.field_order.map(|field| match field {
        quench_intl::NumericDateField::Day => day.clone(),
        quench_intl::NumericDateField::Month => month.clone(),
        quench_intl::NumericDateField::Year => year.clone(),
    });
    parts.truncate(date_parts_start);
    for (index, part) in ordered.into_iter().enumerate() {
        if index != 0 {
            push(parts, "literal", pattern.separator);
        }
        parts.push(part);
    }
}

fn numeric_date_fields(parts: &[(String, String)]) -> Option<[(String, String); 3]> {
    let [month, first_separator, day, second_separator, year] = parts else {
        return None;
    };
    (month.0 == "month"
        && first_separator.0 == "literal"
        && day.0 == "day"
        && second_separator.0 == "literal"
        && year.0 == "year")
        .then(|| [month.clone(), day.clone(), year.clone()])
}

fn numeric_date_order_applies(fields: &DateTimeFields, options: &DateTimePartOptions) -> bool {
    let numeric =
        |style: Option<&str>| style.is_some_and(|style| matches!(style, "numeric" | "2-digit"));
    options.weekday.is_none()
        && options.era.is_none()
        && fields.related_year.is_none()
        && numeric(options.month.as_deref())
        && numeric(options.day.as_deref())
        && numeric(options.year.as_deref())
}
