//! Starting a handle (`init`): builds its engine from the initialization arguments and binds
//! the write state and callback the JavaScript side passed with them.
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(crate) fn initialize(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let i = index(c, handle)?;
    let shared = node_state(c);
    let mode = shared.borrow().native.zlib.entries[i].mode;
    if !matches!(shared.borrow().native.zlib.entries[i].phase, Phase::New) {
        return Err(fail(c, "Compression handle already initialized"));
    }
    let (engine, state_index, callback_index) = engine_for(c, mode, args)?;
    let api = c.host_function_data()?;
    let engine = match engine {
        Ok(engine) => engine,
        Err(error) => return Err(initialization_failure(c, handle, mode, &error)),
    };
    let data = payload(c, api, handle)?;
    bind_callbacks(c, data, args, state_index, callback_index)?;
    shared.borrow_mut().native.zlib.entries[i].phase = Phase::Ready(engine);
    Ok(c.undefined())
}

/// Argument slots of an `init` call. zstd takes the parameters, then the pledged size, the
/// state and callback, the dictionary and the trailing-garbage flag; brotli takes the
/// parameters, then the state and callback and the dictionary; zlib takes four numeric
/// parameters, then the state and callback, the dictionary and the flag.
const ZSTD_PLEDGED_SIZE_ARG: usize = 1;
const ZSTD_STATE_ARG: usize = 2;
const ZSTD_CALLBACK_ARG: usize = 3;
const ZSTD_DICTIONARY_ARG: usize = 4;
const ZSTD_REJECT_TRAILING_ARG: usize = 5;
const BROTLI_STATE_ARG: usize = 1;
const BROTLI_CALLBACK_ARG: usize = 2;
const BROTLI_DICTIONARY_ARG: usize = 3;
const ZLIB_PARAMETER_COUNT: usize = 4;
const ZLIB_STATE_ARG: usize = 4;
const ZLIB_CALLBACK_ARG: usize = 5;
const ZLIB_DICTIONARY_ARG: usize = 6;
const ZLIB_REJECT_GARBAGE_ARG: usize = 7;

/// The engine `mode` starts with, built from the initialization arguments, with the argument
/// indices that hold its write state and its callback.
fn engine_for(
    c: &mut Context<'_>,
    mode: Mode,
    args: &[RootId],
) -> Result<(Result<Engine, Failure>, usize, usize), RootedError> {
    if mode.is_zstd() {
        let params = parameter_values(c, args)?;
        let pledge = pledged_size(c, args.get(ZSTD_PLEDGED_SIZE_ARG).copied())?;
        let dictionary = dictionary_bytes(c, args.get(ZSTD_DICTIONARY_ARG).copied())?;
        let reject_trailing = flag(c, args, ZSTD_REJECT_TRAILING_ARG);
        Ok((
            Engine::zstd(mode, &params, pledge, dictionary, reject_trailing),
            ZSTD_STATE_ARG,
            ZSTD_CALLBACK_ARG,
        ))
    } else if matches!(mode, Mode::BrotliCompress | Mode::BrotliDecompress) {
        let params = parameter_values(c, args)?;
        let dictionary = dictionary_bytes(c, args.get(BROTLI_DICTIONARY_ARG).copied())?;
        Ok((
            Engine::brotli(mode, &params, dictionary),
            BROTLI_STATE_ARG,
            BROTLI_CALLBACK_ARG,
        ))
    } else {
        initialize_zlib(c, mode, args)
    }
}

/// The error `initialize` throws when its engine cannot start: zstd's own message, or zlib's
/// generic one; `onerror` hears the codec's error first, as `EmitError` does.
fn initialization_failure(
    c: &mut Context<'_>,
    handle: RootId,
    mode: Mode,
    error: &Failure,
) -> RootedError {
    if let Err(e) = emit_error(c, handle, error) {
        return e;
    }
    let init_message = if mode.is_zstd() {
        &error.message
    } else {
        "Initialization failed"
    };
    throw_plain_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::ZLIB_INITIALIZATION_FAILED,
        init_message,
    )
}

/// Stores the write state and callback that `args` carry at the given indices on the payload.
fn bind_callbacks(
    c: &mut Context<'_>,
    data: RootId,
    args: &[RootId],
    state_index: usize,
    callback_index: usize,
) -> Result<(), RootedError> {
    let state = *args
        .get(state_index)
        .ok_or_else(|| RootedError::host("compression write state missing"))?;
    let callback = *args
        .get(callback_index)
        .ok_or_else(|| RootedError::host("compression callback missing"))?;
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("state"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[state],
    )?;
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("callback"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[callback],
    )?;
    Ok(())
}

fn pledged_size(c: &mut Context<'_>, value: Option<RootId>) -> Result<Option<u64>, RootedError> {
    const MAX_SAFE_JS_INTEGER: f64 = ((1u64 << f64::MANTISSA_DIGITS) - 1) as f64;
    let Some(value) = value.filter(|v| !c.rooted_value(*v).is_some_and(|v| v.is_undefined()))
    else {
        return Ok(None);
    };
    let Some(number) = c.rooted_value(value).and_then(|v| v.as_number()) else {
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "pledgedSrcSize must be a number",
        ));
    };
    let message =
        if !number.is_finite() || number.fract() != 0.0 || number.abs() > MAX_SAFE_JS_INTEGER {
            "pledgedSrcSize must be a safe integer"
        } else if number < 0.0 {
            "pledgedSrcSize must be non-negative"
        } else {
            return Ok(Some(number as u64));
        };
    Err(throw_plain_coded(
        c,
        ErrorClass::RangeError,
        crate::modules::codes::OUT_OF_RANGE,
        message,
    ))
}

fn dictionary_bytes(
    c: &mut Context<'_>,
    value: Option<RootId>,
) -> Result<Option<Vec<u8>>, RootedError> {
    let Some(value) = value.filter(|v| !c.rooted_value(*v).is_some_and(|v| v.is_undefined()))
    else {
        return Ok(None);
    };
    if let Some(bytes) = c.view_bytes_rooted(value) {
        return Ok(Some(bytes));
    }
    Err(throw_plain_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        "dictionary must be an ArrayBufferView if provided",
    ))
}

fn parameter_values(c: &mut Context<'_>, args: &[RootId]) -> Result<Vec<u32>, RootedError> {
    let params = args
        .first()
        .copied()
        .and_then(|v| c.view_bytes_rooted(v))
        .ok_or_else(|| fail(c, "Invalid compression parameters"))?;
    Ok(params
        .as_chunks::<{ std::mem::size_of::<u32>() }>()
        .0
        .iter()
        .map(|bytes| u32::from_ne_bytes(*bytes))
        .collect())
}

/// The optional `rejectGarbageAfterEnd` boolean at `index`.
fn flag(c: &Context<'_>, args: &[RootId], index: usize) -> bool {
    args.get(index)
        .and_then(|v| c.rooted_value(*v))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn initialize_zlib(
    c: &mut Context<'_>,
    mode: Mode,
    args: &[RootId],
) -> Result<(Result<Engine, Failure>, usize, usize), RootedError> {
    let values = args
        .iter()
        .take(ZLIB_PARAMETER_COUNT)
        .map(|arg| c.to_number(*arg).map(|n| n as i32))
        .collect::<Result<Vec<_>, _>>()?;
    let Ok([level, window_bits, mem_level, strategy]) =
        <[i32; ZLIB_PARAMETER_COUNT]>::try_from(values)
    else {
        return Err(fail(c, "Invalid zlib initialization"));
    };
    let dictionary = args
        .get(ZLIB_DICTIONARY_ARG)
        .copied()
        .and_then(|v| c.view_bytes_rooted(v));
    let reject_garbage_after_end = flag(c, args, ZLIB_REJECT_GARBAGE_ARG);
    Ok((
        Engine::new(
            mode,
            level,
            window_bits,
            mem_level,
            strategy,
            dictionary,
            reject_garbage_after_end,
        ),
        ZLIB_STATE_ARG,
        ZLIB_CALLBACK_ARG,
    ))
}
