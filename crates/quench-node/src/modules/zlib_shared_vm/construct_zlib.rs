//! Construction of the zlib-family engine: the window, level, memory, strategy and dictionary options.

use crate::modules::js::{call_method, get, is_nullish, is_undefined, put, Context};
use crate::modules::stream_shared_vm::put_number;
use crate::modules::zlib_constants::{self as constants, Mode, ZlibMode};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

use super::base::initialize_base;
use super::buffers::buffer_over;
use super::construct::{binding_handle, write_state};
use super::families::Family;
use super::validation::{brand, in_range_or, invalid_type, option_in_range};
use super::{internal, Internal};

/// The `windowBits` option: an inflater's `0` or `undefined` reads the window from the stream.
pub(super) fn window_bits_option(
    c: &mut Context<'_>,
    options: RootId,
    mode: Mode,
) -> Result<f64, RootedError> {
    let bits = get(c, options, "windowBits")?;
    let unset = is_nullish(c, bits)
        || c.rooted_value(bits).and_then(|value| value.as_number()) == Some(0.0);
    if unset
        && matches!(
            mode,
            Mode::Zlib(ZlibMode::Inflate | ZlibMode::Gunzip | ZlibMode::Unzip)
        )
    {
        return Ok(0.0);
    }
    let minimum = constants::Z_MIN_WINDOWBITS
        + if mode == Mode::Zlib(ZlibMode::Gzip) {
            1.0
        } else {
            0.0
        };
    in_range_or(
        c,
        bits,
        "options.windowBits",
        (minimum, constants::Z_MAX_WINDOWBITS),
        constants::Z_DEFAULT_WINDOWBITS,
    )
}

/// The `dictionary` option as the view a handle reads: an ArrayBuffer becomes a Buffer over it.
pub(super) fn dictionary_option(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let dictionary = get(c, options, "dictionary")?;
    if is_undefined(c, dictionary) || brand(c, dictionary, BuiltinBrand::ArrayBufferView)? {
        Ok(dictionary)
    } else if brand(c, dictionary, BuiltinBrand::AnyArrayBuffer)? {
        buffer_over(c, &[dictionary])
    } else {
        Err(invalid_type(
            c,
            dictionary,
            "options.dictionary",
            "an instance of Buffer, TypedArray, DataView, or ArrayBuffer",
        ))
    }
}

/// The engine's `[windowBits, level, memLevel, strategy]` and dictionary, each option or its default.
pub(super) fn engine_options(
    c: &mut Context<'_>,
    options: RootId,
    mode: Mode,
) -> Result<([f64; 4], RootId), RootedError> {
    if !c.truthy_rooted(options)? {
        let defaults = [
            constants::Z_DEFAULT_WINDOWBITS,
            constants::Z_DEFAULT_COMPRESSION,
            constants::Z_DEFAULT_MEMLEVEL,
            constants::Z_DEFAULT_STRATEGY,
        ];
        return Ok((defaults, c.undefined()));
    }
    let window_bits = window_bits_option(c, options, mode)?;
    let level = option_in_range(
        c,
        options,
        "level",
        (constants::Z_MIN_LEVEL, constants::Z_MAX_LEVEL),
        constants::Z_DEFAULT_COMPRESSION,
    )?;
    let memory_level = option_in_range(
        c,
        options,
        "memLevel",
        (constants::Z_MIN_MEMLEVEL, constants::Z_MAX_MEMLEVEL),
        constants::Z_DEFAULT_MEMLEVEL,
    )?;
    let strategy = option_in_range(
        c,
        options,
        "strategy",
        (constants::Z_DEFAULT_STRATEGY, constants::Z_FIXED),
        constants::Z_DEFAULT_STRATEGY,
    )?;
    let dictionary = dictionary_option(c, options)?;
    Ok(([window_bits, level, memory_level, strategy], dictionary))
}

/// `Zlib(opts, mode)`: the zlib-backed streams.
pub(super) fn initialize_zlib(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    mode: Mode,
) -> Result<(), RootedError> {
    let (params, dictionary) = engine_options(c, options, mode)?;
    let [window_bits, level, memory_level, strategy] = params;
    let handle = binding_handle(c, "Zlib", mode)?;
    let state = write_state(c)?;
    put(c, this, "_writeState", state)?;
    let callback = internal(c, Internal::ProcessCallback)?;
    let [window_bits_arg, level_arg, memory_arg, strategy_arg] =
        [window_bits, level, memory_level, strategy].map(|value| c.number(value));
    call_method(
        c,
        handle,
        "init",
        &[
            window_bits_arg,
            level_arg,
            memory_arg,
            strategy_arg,
            state,
            callback,
            dictionary,
        ],
    )?;
    initialize_base(c, this, options, handle, Family::Zlib)?;
    put_number(c, this, "_level", level)?;
    put_number(c, this, "_strategy", strategy)?;
    put_number(c, this, "_mode", mode.number() as f64)
}
