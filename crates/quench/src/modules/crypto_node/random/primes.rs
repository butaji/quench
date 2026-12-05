//! `crypto.checkPrime` and `crypto.generatePrime`: the candidate and option arguments, and the
//! primality tests and generation behind them.

use super::MAX_LENGTH;
use crate::modules::crypto_node::errors::{self, CryptoError};
use crate::modules::crypto_node::{
    Completion, array_buffer, buffer_bytes, callback_argument, complete_as, integer_argument,
    object_argument, option,
};
use crate::modules::js::{Context, Outcome, THIRD_ARGUMENT, arg, get, is_undefined};
use openssl::bn::{BigNum, BigNumContext};
use quench_runtime::{RootId, RootedError, ValueType};

/// A prime candidate: a bigint, or big-endian bytes.
fn candidate(c: &mut Context<'_>, value: RootId) -> Result<BigNum, RootedError> {
    if c.value_type_rooted(value) == Some(ValueType::BigInt) {
        let text = c.to_string(value)?;
        return BigNum::from_dec_str(&text).map_err(|stack| errors::openssl(c, stack));
    }
    match buffer_bytes(c, value) {
        Some(bytes) => BigNum::from_slice(&bytes).map_err(|stack| errors::openssl(c, stack)),
        None => Err(errors::invalid_type(
            c,
            value,
            "candidate",
            "of type bigint or an instance of ArrayBuffer, TypedArray, Buffer, or DataView",
        )),
    }
}

fn check_prime_value(c: &mut Context<'_>, args: &[RootId]) -> Result<bool, RootedError> {
    let (value, options) = (arg(c, args, 0), arg(c, args, 1));
    let number = candidate(c, value)?;
    let mut checks = 0;
    if !is_undefined(c, options) {
        object_argument(c, options, "options")?;
        let count = get(c, options, "checks")?;
        if !is_undefined(c, count) {
            checks = integer_argument(c, count, "options.checks", 0.0, i32::MAX as f64)? as i32;
        }
    }
    let mut context = BigNumContext::new().map_err(|stack| errors::openssl(c, stack))?;
    number
        .is_prime(checks, &mut context)
        .map_err(|stack| errors::openssl(c, stack))
}

/// `crypto.checkPrimeSync(candidate[, options])`.
pub(crate) fn check_prime_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let prime = check_prime_value(c, args)?;
    Ok(c.boolean(prime))
}

/// `crypto.checkPrime(candidate[, options], callback)`.
pub(crate) fn check_prime(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (callback, inputs) = trailing_callback(c, args)?;
    let result = check_prime_value(c, &inputs).map(|prime| vec![c.boolean(prime)]);
    complete_as(c, callback, result, Completion::JobUndefinedError)
}

/// The arguments before a trailing callback (an options argument may be omitted).
fn trailing_callback(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, Vec<RootId>), RootedError> {
    let first = arg(c, args, 1);
    if c.is_callable_rooted(first)? {
        let undefined = c.undefined();
        return Ok((first, vec![arg(c, args, 0), undefined]));
    }
    let callback = arg(c, args, THIRD_ARGUMENT);
    let callback = callback_argument(c, callback, "callback")?;
    Ok((callback, vec![arg(c, args, 0), first]))
}

/// A `generatePrime` option that is a prime bound (`add`, `rem`).
fn prime_option(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
) -> Result<Option<BigNum>, RootedError> {
    let value = option(c, options, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    if c.value_type_rooted(value) == Some(ValueType::BigInt) {
        let text = c.to_string(value)?;
        return BigNum::from_dec_str(&text)
            .map(Some)
            .map_err(|stack| errors::openssl(c, stack));
    }
    match buffer_bytes(c, value) {
        Some(bytes) => BigNum::from_slice(&bytes)
            .map(Some)
            .map_err(|stack| errors::openssl(c, stack)),
        None => Err(errors::invalid_type(
            c,
            value,
            &format!("options.{name}"),
            "of type bigint or an instance of ArrayBuffer, TypedArray, Buffer, or DataView",
        )),
    }
}

fn boolean_option(c: &mut Context<'_>, options: RootId, name: &str) -> Result<bool, RootedError> {
    let value = option(c, options, name)?;
    if is_undefined(c, value) {
        return Ok(false);
    }
    if c.value_type_rooted(value) != Some(ValueType::Boolean) {
        return Err(errors::invalid_type(
            c,
            value,
            &format!("options.{name}"),
            "of type boolean",
        ));
    }
    c.truthy_rooted(value)
}

fn generate_prime_value(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let (size, options) = (arg(c, args, 0), arg(c, args, 1));
    let bits = integer_argument(c, size, "size", 1.0, MAX_LENGTH)? as i32;
    if !is_undefined(c, options) {
        object_argument(c, options, "options")?;
    }
    let safe = boolean_option(c, options, "safe")?;
    let bigint = boolean_option(c, options, "bigint")?;
    let add = prime_option(c, options, "add")?;
    let rem = prime_option(c, options, "rem")?;
    if rem.is_some() && add.is_none() {
        return Err(errors::throw(c, CryptoError::Plain("invalid options.rem")));
    }
    let mut prime = BigNum::new().map_err(|stack| errors::openssl(c, stack))?;
    let generated = prime.generate_prime(bits, safe, add.as_deref(), rem.as_deref());
    generated.map_err(|stack| errors::openssl(c, stack))?;
    let bytes = prime.to_vec();
    if !bigint {
        return array_buffer(c, bytes);
    }
    let global = c.global_root()?;
    let constructor = get(c, global, "BigInt")?;
    let text = c.string_rooted(&format!("0x{}", hex::encode(bytes)));
    let undefined = c.undefined();
    c.call_rooted(constructor, undefined, &[text])
}

/// `crypto.generatePrimeSync(size[, options])`.
pub(crate) fn generate_prime_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    generate_prime_value(c, args)
}

/// `crypto.generatePrime(size[, options], callback)`.
pub(crate) fn generate_prime(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (callback, inputs) = trailing_callback(c, args)?;
    let result = generate_prime_value(c, &inputs).map(|prime| vec![prime]);
    complete_as(c, callback, result, Completion::JobUndefinedError)
}
