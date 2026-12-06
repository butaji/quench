//! `createHistogram(options)` (`lib/internal/histogram.js`): a recordable histogram of the
//! `lowest`, `highest` and `figures` its options name.
use super::*;

/// `highest` is at least this many `lowest`s, as an HdrHistogram requires.
const HIGHEST_LOWEST_RATIO: i64 = 2;

/// `createHistogram(options)`: a recordable histogram of `lowest`, `highest` and `figures`.
pub(crate) fn create_histogram(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    validate_object(c, options, "options")?;
    let lowest_value = option_or(c, options, "lowest", DEFAULT_LOWEST as f64)?;
    let highest_value = option_or(c, options, "highest", MAX_SAFE_INTEGER as f64)?;
    let figures_value = option_or(c, options, "figures", DEFAULT_FIGURES as f64)?;
    let lowest = bound(c, lowest_value, "options.lowest", DEFAULT_LOWEST)?;
    let highest = highest_bound(c, highest_value, lowest)?;
    let maximum = c.number(*FIGURES.end() as f64);
    let figures = crate::modules::util_shared_vm::validate_integer(
        c,
        figures_value,
        "options.figures",
        *FIGURES.start() as f64,
        maximum,
    )? as i64;
    let prototype = api_member(c, api::RECORDABLE_PROTOTYPE)?;
    let histogram = create(c, prototype, (lowest, highest, figures), true)?;
    let class = api_member(c, api::RECORDABLE_CLASS)?;
    put(c, histogram, "constructor", class)?;
    Ok(histogram)
}

/// `options.highest`: a bigint or a safe integer, at least `HIGHEST_LOWEST_RATIO` times `lowest`.
fn highest_bound(c: &mut Context<'_>, value: RootId, lowest: i64) -> Result<i64, RootedError> {
    if c.value_type_rooted(value) != Some(ValueType::BigInt) {
        return bound(c, value, "options.highest", HIGHEST_LOWEST_RATIO * lowest);
    }
    let highest = bigint_i64(c, value)?.0;
    if i128::from(highest) < i128::from(HIGHEST_LOWEST_RATIO) * i128::from(lowest) {
        let error = match crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            "options.highest",
            "is invalid",
        ) {
            Ok(error) | Err(error) => error,
        };
        return Err(as_range_error(c, error));
    }
    Ok(highest)
}

/// An integer option: a bigint as is, else a safe integer at least `minimum`.
fn bound(c: &mut Context<'_>, value: RootId, name: &str, minimum: i64) -> Result<i64, RootedError> {
    if c.value_type_rooted(value) == Some(ValueType::BigInt) {
        return Ok(bigint_i64(c, value)?.0);
    }
    let maximum = c.number(MAX_SAFE_INTEGER as f64);
    Ok(
        crate::modules::util_shared_vm::validate_integer(c, value, name, minimum as f64, maximum)?
            as i64,
    )
}

/// `ERR_INVALID_ARG_VALUE.RangeError`: the thrown TypeError's message and code on a RangeError.
fn as_range_error(c: &mut Context<'_>, error: RootedError) -> RootedError {
    let Some(thrown) = error.exception else {
        return error;
    };
    let rebuilt = (|| {
        let message = get(c, thrown, "message")?;
        let message = c.to_string(message)?;
        let range = c.range_error_rooted(&message)?;
        crate::modules::node_errors_shared_vm::decorate_range_error(
            c,
            range,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        Ok(c.throw(range))
    })();
    rebuilt.unwrap_or_else(|error| error)
}
