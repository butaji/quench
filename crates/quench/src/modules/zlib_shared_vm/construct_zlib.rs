//! Construction of the zlib-family engine: the window, level, memory, strategy and dictionary options.

use crate::modules::js::{call_method, get, is_nullish, is_undefined, put, Context};
use crate::modules::stream_shared_vm::put_number;
use crate::modules::zlib_constants::{self as constants, Mode};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

use super::base::initialize_base;
use super::buffers::buffer_over;
use super::construct::{binding_handle, write_state};
use super::families::Family;
use super::validation::{brand, in_range_or, invalid_type, option_in_range};
use super::{Internal, internal};

/// `Zlib(opts, mode)`: the zlib-backed streams.
pub(super) fn initialize_zlib(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    mode: Mode,
) -> Result<(), RootedError> {
    let mut window_bits = constants::Z_DEFAULT_WINDOWBITS;
    let mut level = constants::Z_DEFAULT_COMPRESSION;
    let mut memory_level = constants::Z_DEFAULT_MEMLEVEL;
    let mut strategy = constants::Z_DEFAULT_STRATEGY;
    let mut dictionary = c.undefined();
    if c.truthy_rooted(options)? {
        let bits = get(c, options, "windowBits")?;
        let unset = is_nullish(c, bits)
            || c.rooted_value(bits).and_then(|value| value.as_number()) == Some(0.0);
        if unset && matches!(mode, Mode::Inflate | Mode::Gunzip | Mode::Unzip) {
            window_bits = 0.0;
        } else {
            let minimum = constants::Z_MIN_WINDOWBITS + if mode == Mode::Gzip { 1.0 } else { 0.0 };
            window_bits = in_range_or(
                c,
                bits,
                "options.windowBits",
                (minimum, constants::Z_MAX_WINDOWBITS),
                constants::Z_DEFAULT_WINDOWBITS,
            )?;
        }
        level = option_in_range(
            c,
            options,
            "level",
            (constants::Z_MIN_LEVEL, constants::Z_MAX_LEVEL),
            constants::Z_DEFAULT_COMPRESSION,
        )?;
        memory_level = option_in_range(
            c,
            options,
            "memLevel",
            (constants::Z_MIN_MEMLEVEL, constants::Z_MAX_MEMLEVEL),
            constants::Z_DEFAULT_MEMLEVEL,
        )?;
        strategy = option_in_range(
            c,
            options,
            "strategy",
            (constants::Z_DEFAULT_STRATEGY, constants::Z_FIXED),
            constants::Z_DEFAULT_STRATEGY,
        )?;
        dictionary = get(c, options, "dictionary")?;
        if !is_undefined(c, dictionary) && !brand(c, dictionary, BuiltinBrand::ArrayBufferView)? {
            if brand(c, dictionary, BuiltinBrand::AnyArrayBuffer)? {
                dictionary = buffer_over(c, &[dictionary])?;
            } else {
                return Err(invalid_type(
                    c,
                    dictionary,
                    "options.dictionary",
                    "an instance of Buffer, TypedArray, DataView, or ArrayBuffer",
                ));
            }
        }
    }
    let handle = binding_handle(c, "Zlib", mode)?;
    let state = write_state(c)?;
    put(c, this, "_writeState", state)?;
    let callback = internal(c, Internal::ProcessCallback)?;
    let values = [window_bits, level, memory_level, strategy].map(|value| c.number(value));
    call_method(
        c,
        handle,
        "init",
        &[
            values[0], values[1], values[2], values[3], state, callback, dictionary,
        ],
    )?;
    initialize_base(c, this, options, handle, Family::Zlib)?;
    put_number(c, this, "_level", level)?;
    put_number(c, this, "_strategy", strategy)?;
    put_number(c, this, "_mode", mode as i32 as f64)
}
