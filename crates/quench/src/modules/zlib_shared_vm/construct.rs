//! Construction of the zlib classes: the mode dispatch, binding handles, parameter arrays and the Brotli and Zstd engines.

use crate::modules::js::{arg, call_method, captures, get, is_nullish, put, Context, Outcome};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::stream_shared_vm::put_number;
use crate::modules::zlib_constants::{self as constants, Mode, ZlibMode};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

use super::base::initialize_base;
use super::construct_zlib::initialize_zlib;
use super::families::Family;
use super::tables::{
    BROTLI_PARAMETERS, PUBLIC_CLASSES, UNSET_PARAMETER, WRITE_STATE_SLOTS,
    ZSTD_COMPRESS_PARAMETERS, ZSTD_DECOMPRESS_PARAMETERS,
};
use super::validation::{brand, internal_assertion, invalid_type, range_error, thrown};
use super::{internal, Internal};

pub(super) fn mode_of(value: f64) -> Option<Mode> {
    PUBLIC_CLASSES
        .iter()
        .map(|(_, mode)| *mode)
        .find(|mode| mode.number() as f64 == value)
}

/// `new Deflate(options)` and its siblings: the class closes over `[mode, class]`.
pub(crate) fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [mode, class] = captures(c)?;
    let mode = c.to_number(mode)?;
    let mode = mode_of(mode).ok_or_else(|| RootedError::host("zlib class without a mode"))?;
    let options = arg(c, args, 0);
    if mode == Mode::Zlib(ZlibMode::DeflateRaw) && c.truthy_rooted(options)? {
        let bits = get(c, options, "windowBits")?;
        if c.rooted_value(bits).and_then(|value| value.as_number())
            == Some(constants::Z_MIN_WINDOWBITS)
        {
            put_number(c, options, "windowBits", constants::Z_MIN_WINDOWBITS + 1.0)?;
        }
    }
    if c.new_target_rooted().is_none()
        && !(c.is_object_rooted(this)? && c.instance_of_rooted(this, class)?)
    {
        return c.construct_rooted(class, class, &[options]);
    }
    match Family::of(mode) {
        Family::Zlib => initialize_zlib(c, this, options, mode)?,
        Family::Brotli => initialize_brotli(c, this, options, mode)?,
        Family::Zstd => initialize_zstd(c, this, options, mode)?,
    }
    Ok(c.undefined())
}

/// `ZlibBase`, `Zlib`, `Brotli` and `Zstd` are not constructed directly.
pub(crate) fn construct_abstract(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(internal_assertion(c, None))
}

pub(super) fn binding_handle(c: &mut Context<'_>, class: &str, mode: Mode) -> Outcome {
    let binding = crate::modules::zlib_native_shared_vm::binding(c)?;
    let constructor = get(c, binding, class)?;
    let mode = c.number(mode.number() as f64);
    c.construct_rooted(constructor, constructor, &[mode])
}

pub(super) fn write_state(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    let class = get(c, global, "Uint32Array")?;
    let slots = c.number(WRITE_STATE_SLOTS);
    c.construct_rooted(class, class, &[slots])
}

/// One `params` value as the slot it fills: a boolean is 0 or 1, a number is `ToUint32`.
pub(super) fn parameter_value(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    match c.rooted_value(value) {
        Some(value) if value.as_bool().is_some() => Ok(u32::from(value.as_bool() == Some(true))),
        Some(value) if value.as_number().is_some() => Ok(quench_runtime::units::to_uint32(
            value.as_number().unwrap_or_default(),
        )),
        _ => Err(invalid_type(
            c,
            value,
            "options.params[key]",
            "of type number",
        )),
    }
}

/// `opts.params` as the `Uint32Array` a Brotli or Zstd handle reads: each slot
/// `ToUint32(value)`, unset slots all ones.
pub(super) fn parameters(
    c: &mut Context<'_>,
    options: RootId,
    largest: f64,
    invalid: fn(&str) -> String,
    code: Code,
) -> Outcome {
    let mut values = vec![UNSET_PARAMETER; largest as usize + 1];
    let given = if c.truthy_rooted(options)? {
        get(c, options, "params")?
    } else {
        c.undefined()
    };
    if c.truthy_rooted(given)? {
        for key in c.enumerable_own_keys_rooted(given, false, true)? {
            let name = c.to_string(key)?;
            let index = c.to_number(key)?;
            let slot = (index >= 0.0 && index <= largest).then_some(index as usize);
            let Some(slot) = slot.filter(|slot| values[*slot] == UNSET_PARAMETER) else {
                let built = range_error(c, &invalid(&name), code);
                return Err(thrown(c, built));
            };
            let value = c.get_property_rooted(given, key)?;
            values[slot] = parameter_value(c, value)?;
        }
    }
    let bytes: Vec<u8> = values
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect();
    c.uint8_array_from_rooted(bytes)
}

/// `Brotli(opts, mode)`.
pub(super) fn initialize_brotli(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    mode: Mode,
) -> Result<(), RootedError> {
    let largest = constants::largest_with_prefix(BROTLI_PARAMETERS);
    let params = parameters(
        c,
        options,
        largest,
        |key| format!("{key} is not a valid Brotli parameter"),
        crate::modules::codes::BROTLI_INVALID_PARAM,
    )?;
    let class = if mode == Mode::BrotliDecompress {
        "BrotliDecoder"
    } else {
        "BrotliEncoder"
    };
    let handle = binding_handle(c, class, mode)?;
    let state = write_state(c)?;
    put(c, this, "_writeState", state)?;
    let callback = internal(c, Internal::ProcessCallback)?;
    call_method(c, handle, "init", &[params, state, callback])?;
    initialize_base(c, this, options, handle, Family::Brotli)
}

/// The `pledgedSrcSize` option and the `dictionary` a zstd handle takes, `undefined` when absent.
pub(super) fn pledged_and_dictionary(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let undefined = c.undefined();
    if !c.truthy_rooted(options)? {
        return Ok((undefined, undefined));
    }
    let pledged = get(c, options, "pledgedSrcSize")?;
    let pledged = if is_nullish(c, pledged) {
        undefined
    } else {
        pledged
    };
    let dictionary = get(c, options, "dictionary")?;
    let usable =
        c.truthy_rooted(dictionary)? && brand(c, dictionary, BuiltinBrand::ArrayBufferView)?;
    Ok((pledged, if usable { dictionary } else { undefined }))
}

/// `new Zstd(opts, mode, ...)`: `_writeState` is set after the base, as a class's
/// `super()` must run first.
pub(super) fn initialize_zstd(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    mode: Mode,
) -> Result<(), RootedError> {
    let prefix = if mode == Mode::ZstdCompress {
        ZSTD_COMPRESS_PARAMETERS
    } else {
        ZSTD_DECOMPRESS_PARAMETERS
    };
    let largest = constants::largest_with_prefix(prefix);
    let params = parameters(
        c,
        options,
        largest,
        |key| format!("{key} is not a valid zstd parameter"),
        crate::modules::codes::ZSTD_INVALID_PARAM,
    )?;
    let class = if mode == Mode::ZstdCompress {
        "ZstdCompress"
    } else {
        "ZstdDecompress"
    };
    let handle = binding_handle(c, class, mode)?;
    let (pledged, dictionary) = pledged_and_dictionary(c, options)?;
    let state = write_state(c)?;
    let callback = internal(c, Internal::ProcessCallback)?;
    call_method(
        c,
        handle,
        "init",
        &[params, pledged, state, callback, dictionary],
    )?;
    initialize_base(c, this, options, handle, Family::Zstd)?;
    put(c, this, "_writeState", state)
}
