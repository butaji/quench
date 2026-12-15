//! `createHistogram` and `monitorEventLoopDelay` (`lib/internal/histogram.js`,
//! `lib/internal/perf/event_loop_delay.js`): `Histogram`, `RecordableHistogram` and
//! `ELDHistogram` over an HdrHistogram (`hdr_histogram`).
//!
//! A histogram's private slot holds its record (`HISTOGRAM_FIELDS`): the HdrHistogram's
//! buffer, the `Map` its `percentiles` refills, whether it records, and for an event loop
//! delay histogram its enabled state, timer and resolution.
use crate::modules::event_target_shared_vm::{DataValue, Key};
use super::hdr_histogram::{buffer_len, Histogram, FIGURES};
use super::node_errors_shared_vm::{throw_coded, ErrorClass};
use super::perf_hooks::{
    api, api_member, attach_slot, class, define_inspect, getter, illegal_constructor, inspect_as,
    invalid_this, method, plain_object, slot, type_error_arg, validate_number,
};
use crate::modules::event_target_shared_vm::{Attrs, Member, MethodData, install_members};
use crate::modules::js::{arg, get, is_undefined, node_state, put, Context, Outcome};
use crate::modules::util_shared_vm::validate_object;
use quench_runtime::{RootId, RootedError, ValueType};

#[path = "perf_histogram/event_loop_delay.rs"]
mod event_loop_delay;
#[path = "perf_histogram/histogram_options.rs"]
mod histogram_options;
#[path = "perf_histogram/percentile_methods.rs"]
mod percentile_methods;

pub(crate) use event_loop_delay::{eld_disable, eld_enable, eld_tick, monitor_event_loop_delay};
pub(crate) use histogram_options::create_histogram;
pub(crate) use percentile_methods::{percentile, percentile_big_int, percentiles};

const HISTOGRAM_FIELDS: [&str; 6] = [
    "state",
    "map",
    "recordable",
    "enabled",
    "timer",
    "resolution",
];

/// A statistic getter of `Histogram.prototype`, named after the statistic its data names.
const fn statistic_getter(name: &'static str) -> Member {
    getter(
        name,
        crate::host::shared_vm::marked_operation!("perfHistogramStatistic"),
        MethodData::Text(name),
    )
}

/// `Histogram.prototype`'s members in Node's order, all hidden: the statistic getters, the
/// percentile methods, the `percentiles` getters (captures: the `percentiles` flag `false`,
/// then `true` for `percentilesBigInt`), `reset` and `toJSON`.
const HISTOGRAM_MEMBERS: [Member; 16] = [
    statistic_getter("count"),
    statistic_getter("countBigInt"),
    statistic_getter("min"),
    statistic_getter("minBigInt"),
    statistic_getter("max"),
    statistic_getter("maxBigInt"),
    statistic_getter("mean"),
    statistic_getter("exceeds"),
    statistic_getter("exceedsBigInt"),
    statistic_getter("stddev"),
    method(
        "percentile",
        crate::host::shared_vm::marked_operation!("perfHistogramPercentile"),
        1,
    ),
    method(
        "percentileBigInt",
        crate::host::shared_vm::marked_operation!("perfHistogramPercentileBigInt"),
        1,
    ),
    getter(
        "percentiles",
        crate::host::shared_vm::marked_operation!("perfHistogramPercentiles"),
        MethodData::Capture(0),
    ),
    getter(
        "percentilesBigInt",
        crate::host::shared_vm::marked_operation!("perfHistogramPercentiles"),
        MethodData::Capture(1),
    ),
    method(
        "reset",
        crate::host::shared_vm::marked_operation!("perfHistogramReset"),
        0,
    ),
    method(
        "toJSON",
        crate::host::shared_vm::marked_operation!("perfHistogramToJson"),
        0,
    ),
];
const RECORDABLE_MEMBERS: [Member; 3] = [
    method(
        "record",
        crate::host::shared_vm::marked_operation!("perfHistogramRecord"),
        1,
    ),
    method(
        "recordDelta",
        crate::host::shared_vm::marked_operation!("perfHistogramRecordDelta"),
        0,
    ),
    method(
        "add",
        crate::host::shared_vm::marked_operation!("perfHistogramAdd"),
        1,
    ),
];
const ELD_MEMBERS: [Member; 2] = [
    method(
        "enable",
        crate::host::shared_vm::marked_operation!("perfEldEnable"),
        0,
    ),
    method(
        "disable",
        crate::host::shared_vm::marked_operation!("perfEldDisable"),
        0,
    ),
];
/// The fields `toJSON` and inspection report, in their orders.
const JSON_FIELDS: [&str; 6] = ["count", "min", "max", "mean", "exceeds", "stddev"];
const INSPECT_FIELDS: [&str; 6] = ["min", "max", "mean", "exceeds", "stddev", "count"];

/// `createHistogram`'s defaults: `lowest`, `highest` (`Number.MAX_SAFE_INTEGER`), `figures`.
const DEFAULT_LOWEST: i64 = 1;
const MAX_SAFE_INTEGER: i64 = quench_runtime::units::MAX_SAFE_INTEGER_U64 as i64;
const DEFAULT_FIGURES: i64 = 3;
/// A `Map` preview's entry: the key, then the value.
const MAP_ENTRY_WIDTH: usize = 2;
/// The base of a bigint's decimal digits, which `BigInt.asIntN(64, value)` reads.
const DECIMAL_BASE: u64 = quench_runtime::units::DECIMAL_RADIX as u64;

/// The histogram classes and the module's factories.
pub(super) fn build(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let histogram = class(
        c,
        "Histogram",
        crate::host::shared_vm::marked_operation!("perfHistogramConstructor"),
        0.0,
        None,
    )?;
    let prototype = get(c, histogram, "prototype")?;
    define_histogram_members(c, prototype)?;
    let shared = build_recordable(c, histogram)?;
    build_event_loop_delay(c, histogram, shared)?;
    let create = c.host_function_named(
        crate::host::shared_vm::operation!("perfCreateHistogram"),
        "createHistogram",
    )?;
    let monitor = c.host_function_named(
        crate::host::shared_vm::operation!("perfMonitorEventLoopDelay"),
        "monitorEventLoopDelay",
    )?;
    for function in [create, monitor] {
        let zero = c.number(0.0);
        install_members(
            c,
            function,
            &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[zero],
        )?;
    }
    Ok((create, monitor))
}

/// `Histogram.prototype`'s inspection and members, with the `percentiles` flags as captures.
fn define_histogram_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_inspect(
        c,
        prototype,
        crate::host::shared_vm::marked_operation!("perfHistogramInspect"),
    )?;
    let percentiles = c.boolean(false);
    let big_int_percentiles = c.boolean(true);
    install_members(
        c,
        prototype,
        &HISTOGRAM_MEMBERS,
        Attrs::HIDDEN,
        &[percentiles, big_int_percentiles],
    )
}

/// `RecordableHistogram`: the recording methods, published on the module's shared API.
/// Returns that shared API object.
fn build_recordable(c: &mut Context<'_>, histogram: RootId) -> Result<RootId, RootedError> {
    let recordable = class(
        c,
        "RecordableHistogram",
        crate::host::shared_vm::marked_operation!("perfHistogramConstructor"),
        0.0,
        Some(histogram),
    )?;
    let recordable_prototype = get(c, recordable, "prototype")?;
    install_members(c, recordable_prototype, &RECORDABLE_MEMBERS, Attrs::HIDDEN, &[])?;
    let shared = super::perf_hooks::shared_api(c)?;
    put(c, shared, api::RECORDABLE_CLASS, recordable)?;
    put(c, shared, api::RECORDABLE_PROTOTYPE, recordable_prototype)?;
    Ok(shared)
}

/// `ELDHistogram`: its enable and disable methods, published on the shared API.
fn build_event_loop_delay(
    c: &mut Context<'_>,
    histogram: RootId,
    shared: RootId,
) -> Result<(), RootedError> {
    let eld = class(
        c,
        "ELDHistogram",
        crate::host::shared_vm::marked_operation!("perfHistogramConstructor"),
        1.0,
        Some(histogram),
    )?;
    let eld_prototype = get(c, eld, "prototype")?;
    install_members(c, eld_prototype, &ELD_MEMBERS, Attrs::HIDDEN, &[])?;
    put(c, shared, api::ELD_PROTOTYPE, eld_prototype)
}

pub(crate) fn histogram_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(illegal_constructor(c))
}

/// `isHistogram(value)`: it carries a histogram's state.
pub(super) fn is_histogram(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(slot(c, value, api::HISTOGRAM_SLOT)?.is_some())
}

/// A histogram of `prototype`'s class over a new HdrHistogram of these bounds.
fn create(
    c: &mut Context<'_>,
    prototype: RootId,
    bounds: (i64, i64, i64),
    recordable: bool,
) -> Outcome {
    let (lowest, highest, figures) = bounds;
    let Some(length) = buffer_len(lowest, highest, figures) else {
        let error = c.error_rooted("The histogram could not be created")?;
        return Err(c.throw(error));
    };
    let mut bytes = vec![0; length];
    Histogram::initialize(&mut bytes, lowest, highest, figures);
    let state = c.uint8_array_from_rooted(bytes)?;
    let map = api_member(c, api::MAP)?;
    let map = c.construct_rooted(map, map, &[])?;
    let recordable = c.boolean(recordable);
    let undefined = c.undefined();
    let record = c.record_rooted(
        false,
        &HISTOGRAM_FIELDS,
        &[state, map, recordable, undefined, undefined, undefined],
    )?;
    let histogram = c.object_rooted()?;
    c.set_prototype_rooted(histogram, prototype)?;
    attach_slot(c, histogram, api::HISTOGRAM_SLOT, record)?;
    Ok(histogram)
}

fn record_of(c: &mut Context<'_>, receiver: RootId, class: &str) -> Outcome {
    match slot(c, receiver, api::HISTOGRAM_SLOT)? {
        Some(record) => Ok(record),
        None => Err(invalid_this(c, class)),
    }
}

/// `f` over the receiver's HdrHistogram.
fn with_histogram<T>(
    c: &mut Context<'_>,
    record: RootId,
    f: impl FnOnce(&mut Histogram<'_>) -> T,
) -> Result<T, RootedError> {
    let state = get(c, record, "state")?;
    c.with_buffer_bytes_mut_rooted(state, |bytes| f(&mut Histogram::open(bytes)))
        .ok_or_else(|| RootedError::host("histogram state is not a buffer"))
}

fn integer(c: &mut Context<'_>, value: i64, big: bool) -> RootId {
    if big {
        c.bigint_rooted(i128::from(value))
    } else {
        c.number(value as f64)
    }
}

/// A statistic getter: the one its data names.
pub(crate) fn statistic(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let name = c.host_function_data()?;
    let name = c.to_string(name)?;
    let record = record_of(c, receiver, "Histogram")?;
    let (base, big) = match name.strip_suffix("BigInt") {
        Some(base) => (base, true),
        None => (name.as_str(), false),
    };
    let value = with_histogram(c, record, |histogram| match base {
        "count" => Ok(histogram.count()),
        "min" => Ok(histogram.min()),
        "max" => Ok(histogram.max()),
        "exceeds" => Ok(histogram.exceeds()),
        "mean" => Err(histogram.mean()),
        _ => Err(histogram.stddev()),
    })?;
    Ok(match value {
        Ok(integer_value) => integer(c, integer_value, big),
        Err(real) => c.number(real),
    })
}

pub(crate) fn reset(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let record = record_of(c, receiver, "Histogram")?;
    with_histogram(c, record, |histogram| histogram.reset())?;
    Ok(c.undefined())
}

pub(crate) fn to_json(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let mut fields = Vec::new();
    for name in JSON_FIELDS {
        fields.push((name, get(c, receiver, name)?));
    }
    let percentiles = get(c, receiver, "percentiles")?;
    let entries = c
        .collection_preview_rooted(percentiles)?
        .map(|preview| preview.entries)
        .unwrap_or_default();
    let object = c.object_rooted()?;
    for &[key, value] in entries.as_chunks::<MAP_ENTRY_WIDTH>().0 {
        c.set_property_rooted(object, key, value, object)?;
    }
    fields.push(("percentiles", object));
    plain_object(c, &fields)
}

pub(crate) fn inspect(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    inspect_as(c, receiver, args, "Histogram", |c| {
        let mut fields = Vec::new();
        for name in INSPECT_FIELDS.into_iter().chain(["percentiles"]) {
            fields.push((name, get(c, receiver, name)?));
        }
        plain_object(c, &fields)
    })
}

fn recordable_record(c: &mut Context<'_>, receiver: RootId) -> Outcome {
    let record = slot(c, receiver, api::HISTOGRAM_SLOT)?;
    if let Some(record) = record {
        let recordable = get(c, record, "recordable")?;
        if c.truthy_rooted(recordable)? {
            return Ok(record);
        }
    }
    Err(invalid_this(c, "RecordableHistogram"))
}

/// A bigint's value modulo 2^64, as `BigInt::Int64Value` reads it, and whether that is
/// its value.
fn bigint_i64(c: &mut Context<'_>, value: RootId) -> Result<(i64, bool), RootedError> {
    let text = c.to_string(value)?;
    if let Ok(exact) = text.parse::<i64>() {
        return Ok((exact, true));
    }
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text.as_str()),
    };
    let magnitude = digits.bytes().fold(0u64, |total, digit| {
        total
            .wrapping_mul(DECIMAL_BASE)
            .wrapping_add(u64::from(digit - b'0'))
    });
    let wrapped = if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    Ok((wrapped as i64, false))
}

/// `record(val)`: an integer, or a bigint within 64 bits, of at least 1.
pub(crate) fn record(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let record = recordable_record(c, receiver)?;
    let value = arg(c, args, 0);
    let value = if c.value_type_rooted(value) == Some(ValueType::BigInt) {
        match bigint_i64(c, value)? {
            (value, true) if value >= 1 => value,
            _ => {
                return Err(throw_coded(
                    c,
                    ErrorClass::RangeError,
                    crate::modules::codes::OUT_OF_RANGE,
                    "value is out of range",
                ));
            }
        }
    } else {
        let maximum = c.number(MAX_SAFE_INTEGER as f64);
        super::util_shared_vm::validate_integer(c, value, "val", 1.0, maximum)? as i64
    };
    with_histogram(c, record, |histogram| histogram.record(value))?;
    Ok(c.undefined())
}

fn clock_ns(c: &mut Context<'_>) -> i64 {
    let control = node_state(c).borrow().process_control.clone();
    control.monotonic_now_ns().unwrap_or_default() as i64
}

pub(crate) fn record_delta(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let record = recordable_record(c, receiver)?;
    let now = clock_ns(c);
    with_histogram(c, record, |histogram| histogram.record_delta(now))?;
    Ok(c.undefined())
}

/// `add(other)`: another recordable histogram's counts added to this one's.
pub(crate) fn add(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let record = recordable_record(c, receiver)?;
    let other = arg(c, args, 0);
    let other_record = match slot(c, other, api::HISTOGRAM_SLOT)? {
        Some(other_record) => {
            let recordable = get(c, other_record, "recordable")?;
            c.truthy_rooted(recordable)?.then_some(other_record)
        }
        None => None,
    };
    let Some(other_record) = other_record else {
        return Err(type_error_arg(c, other, "other", "RecordableHistogram"));
    };
    let other_state = get(c, other_record, "state")?;
    let mut other_bytes = c
        .with_buffer_bytes_rooted(other_state, <[u8]>::to_vec)
        .ok_or_else(|| RootedError::host("histogram state is not a buffer"))?;
    let other = Histogram::open(&mut other_bytes);
    with_histogram(c, record, |histogram| histogram.add(&other))?;
    Ok(c.undefined())
}

fn option_or(c: &mut Context<'_>, options: RootId, name: &str, default: f64) -> Outcome {
    let value = get(c, options, name)?;
    Ok(if is_undefined(c, value) {
        c.number(default)
    } else {
        value
    })
}
