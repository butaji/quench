//! The high water mark policy: the defaults `get/setDefaultHighWaterMark` read and write, and
//! `getHighWaterMark` for a state's options.

use super::*;
use quench_runtime::units::MAX_SAFE_INTEGER;

/// The two defaults `getDefaultHighWaterMark` returns, which `setDefaultHighWaterMark` changes.
#[derive(Clone, Copy)]
pub(crate) struct DefaultHighWaterMarks {
    bytes: f64,
    objects: f64,
}

/// Bytes a byte stream buffers by default (Node's non-Windows default; Windows uses 16 KiB).
const DEFAULT_BYTE_HIGH_WATER_MARK: f64 = (64 * 1024) as f64;
/// Objects an object-mode stream buffers by default.
const DEFAULT_OBJECT_HIGH_WATER_MARK: f64 = 16.0;

crate::host::startup_snapshot::host_snap_struct!(DefaultHighWaterMarks { bytes, objects });

impl Default for DefaultHighWaterMarks {
    fn default() -> Self {
        Self {
            bytes: DEFAULT_BYTE_HIGH_WATER_MARK,
            objects: DEFAULT_OBJECT_HIGH_WATER_MARK,
        }
    }
}

pub(crate) fn default_high_water_mark(c: &mut Context<'_>, object_mode: bool) -> f64 {
    let defaults = crate::modules::js::node_state(c)
        .borrow()
        .stream_high_water_marks;
    if object_mode {
        defaults.objects
    } else {
        defaults.bytes
    }
}

/// `getHighWaterMark(state, options, duplexKey, isDuplex)`.
pub(crate) fn high_water_mark(
    c: &mut Context<'_>,
    object_mode: bool,
    options: RootId,
    duplex_key: &str,
    duplex: bool,
) -> Result<f64, RootedError> {
    let mut value = get(c, options, "highWaterMark")?;
    if is_nullish(c, value) {
        value = if duplex {
            get(c, options, duplex_key)?
        } else {
            c.null()
        };
    }
    if is_nullish(c, value) {
        return Ok(default_high_water_mark(c, object_mode));
    }
    let integer = c
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|number| number.fract() == 0.0);
    match integer {
        Some(number) if number >= 0.0 => Ok(number.floor()),
        _ => {
            let name = if duplex {
                format!("options.{duplex_key}")
            } else {
                "options.highWaterMark".to_owned()
            };
            Err(crate::modules::util_shared_vm::argument_value_error(
                c,
                value,
                &name,
                "is invalid",
            )?)
        }
    }
}

/// `getDefaultHighWaterMark(objectMode)`.
pub(crate) fn get_default_high_water_mark(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Outcome {
    let object_mode = arg(c, args, 0);
    let object_mode = c.truthy_rooted(object_mode)?;
    let mark = default_high_water_mark(c, object_mode);
    Ok(c.number(mark))
}

/// `setDefaultHighWaterMark(objectMode, value)`.
pub(crate) fn set_default_high_water_mark(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Outcome {
    let (object_mode, value) = (arg(c, args, 0), arg(c, args, 1));
    let maximum = c.number(MAX_SAFE_INTEGER);
    let mark = crate::modules::util_shared_vm::validate_integer(c, value, "value", 0.0, maximum)?;
    let object_mode = c.truthy_rooted(object_mode)?;
    let shared = crate::modules::js::node_state(c);
    let mut shared = shared.borrow_mut();
    if object_mode {
        shared.stream_high_water_marks.objects = mark;
    } else {
        shared.stream_high_water_marks.bytes = mark;
    }
    Ok(c.undefined())
}
