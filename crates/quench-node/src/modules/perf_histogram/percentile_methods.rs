//! `Histogram`'s percentile readers (`lib/internal/histogram.js`): `percentile(p)` and its
//! bigint form, and the `percentiles` map refilled from the histogram's iteration.
use super::*;
use crate::modules::util_shared_vm::{out_of_range, Decoration};

/// A percentile's bounds: above zero, at most 100.
const MAX_PERCENTILE: f64 = 100.0;
const PERCENTILE_RANGE: &str = "> 0 && <= 100";

/// A percentile argument: a number in (0, 100].
fn percentile_argument(c: &mut Context<'_>, args: &[RootId]) -> Result<f64, RootedError> {
    let value = arg(c, args, 0);
    let percentile = validate_number(c, value, "percentile")?;
    if percentile.is_nan() || percentile <= 0.0 || percentile > MAX_PERCENTILE {
        return Err(out_of_range(
            c,
            "percentile",
            PERCENTILE_RANGE,
            value,
            Decoration::Shown,
        ));
    }
    Ok(percentile)
}

fn percentile_of(c: &mut Context<'_>, receiver: RootId, args: &[RootId], big: bool) -> Outcome {
    let record = record_of(c, receiver, "Histogram")?;
    let percentile = percentile_argument(c, args)?;
    let value = with_histogram(c, record, |histogram| histogram.percentile(percentile))?;
    Ok(integer(c, value, big))
}

pub(crate) fn percentile(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    percentile_of(c, receiver, args, false)
}

pub(crate) fn percentile_big_int(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    percentile_of(c, receiver, args, true)
}

/// `get percentiles`: the histogram's one map, refilled with its percentile iteration.
pub(crate) fn percentiles(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let big = c.host_function_data()?;
    let big = c.truthy_rooted(big)?;
    let record = record_of(c, receiver, "Histogram")?;
    let map = get(c, record, "map")?;
    let clear = api_member(c, api::MAP_CLEAR)?;
    c.call_rooted(clear, map, &[])?;
    let set = api_member(c, api::MAP_SET)?;
    for (percentile, value) in with_histogram(c, record, |histogram| histogram.percentiles())? {
        let key = c.number(percentile);
        let value = integer(c, value, big);
        c.call_rooted(set, map, &[key, value])?;
    }
    Ok(map)
}
