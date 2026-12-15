//! The `assert` module (`lib/assert.js`, `lib/internal/assert/assertion_error.js`).
//!
//! `require('assert')` is the `ok` function carrying every assertion; `assert.strict` is the
//! `strict` function with the strict comparisons under the loose names. Failures throw an
//! `AssertionError` whose generated message follows Node's: a short `actual !== expected`
//! line or a line diff of the values inspected one entry per line, the falsy call's own
//! source for `ok`, and the throws/rejects/match families' explanations.
use crate::modules::js::{Context, node_state};
use quench_runtime::{RootId, RootedError, ValueType};

#[path = "assert_shared_vm/comparison.rs"]
mod comparison;
#[path = "assert_shared_vm/error_object.rs"]
mod error_object;
#[path = "assert_shared_vm/expected.rs"]
mod expected;
#[path = "assert_shared_vm/exports.rs"]
mod exports;
#[path = "assert_shared_vm/message.rs"]
mod message;
#[path = "assert_shared_vm/promise.rs"]
mod promise;
#[path = "assert_shared_vm/throws.rs"]
mod throws;
#[path = "assert_shared_vm/truthy.rs"]
mod truthy;

pub(crate) use error_object::{error_constructor, error_to_string};
pub(crate) use exports::{assert_constructor, module, strict_module};
pub(crate) use promise::{rejected, settled};

const DEFAULT_DIFF: &str = "simple";
/// The `actual` and `expected` arguments of a two-operand assertion.
const OPERAND_COUNT: usize = 2;
/// The argument position of an assertion's `message`.
const MESSAGE_ARG: usize = 2;
/// The argument position of the legacy `fail`'s `operator`.
const OPERATOR_ARG: usize = 3;
/// The declared parameter count of the legacy `assert.fail(actual, expected, message, operator,
/// stackStartFn)`.
const FAIL_LENGTH: f64 = 5.0;
/// The declared parameter count of a comparison assertion `(actual, expected, message)`.
const COMPARISON_LENGTH: f64 = 3.0;

/// Every assertion function; its function data is its position in `ALL`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Assertion {
    Ok,
    Fail,
    Equal,
    NotEqual,
    DeepEqual,
    NotDeepEqual,
    DeepStrictEqual,
    NotDeepStrictEqual,
    StrictEqual,
    NotStrictEqual,
    PartialDeepStrictEqual,
    Match,
    DoesNotMatch,
    Throws,
    Rejects,
    DoesNotThrow,
    DoesNotReject,
    IfError,
    Strict,
}

impl Assertion {
    const ALL: [Assertion; 19] = [
        Assertion::Ok,
        Assertion::Fail,
        Assertion::Equal,
        Assertion::NotEqual,
        Assertion::DeepEqual,
        Assertion::NotDeepEqual,
        Assertion::DeepStrictEqual,
        Assertion::NotDeepStrictEqual,
        Assertion::StrictEqual,
        Assertion::NotStrictEqual,
        Assertion::PartialDeepStrictEqual,
        Assertion::Match,
        Assertion::DoesNotMatch,
        Assertion::Throws,
        Assertion::Rejects,
        Assertion::DoesNotThrow,
        Assertion::DoesNotReject,
        Assertion::IfError,
        Assertion::Strict,
    ];

    /// The function's name, also the operator its failures report.
    fn name(self) -> &'static str {
        Self::NAMES[self.index()]
    }

    const NAMES: [&'static str; 19] = [
        "ok",
        "fail",
        "equal",
        "notEqual",
        "deepEqual",
        "notDeepEqual",
        "deepStrictEqual",
        "notDeepStrictEqual",
        "strictEqual",
        "notStrictEqual",
        "partialDeepStrictEqual",
        "match",
        "doesNotMatch",
        "throws",
        "rejects",
        "doesNotThrow",
        "doesNotReject",
        "ifError",
        "strict",
    ];

    fn length(self) -> f64 {
        match self {
            Assertion::Ok | Assertion::Strict => 0.0,
            Assertion::Fail => FAIL_LENGTH,
            Assertion::Throws
            | Assertion::Rejects
            | Assertion::DoesNotThrow
            | Assertion::DoesNotReject
            | Assertion::IfError => 1.0,
            Assertion::Equal
            | Assertion::NotEqual
            | Assertion::DeepEqual
            | Assertion::NotDeepEqual
            | Assertion::DeepStrictEqual
            | Assertion::NotDeepStrictEqual
            | Assertion::StrictEqual
            | Assertion::NotStrictEqual
            | Assertion::PartialDeepStrictEqual
            | Assertion::Match
            | Assertion::DoesNotMatch => COMPARISON_LENGTH,
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|assertion| *assertion == self)
            .unwrap_or_default()
    }

    fn code(self) -> f64 {
        self.index() as f64
    }
}

/// One assertion call: its function and the receiver's diff option
/// (`this?.[kOptions]?.diff`, undefined for a detached call).
#[derive(Clone, Copy)]
struct Invocation {
    assertion: Assertion,
    diff: RootId,
}

/// `typeof value === 'object' && value !== null || typeof value === 'function'`.
fn is_object_like(c: &Context<'_>, value: RootId) -> bool {
    matches!(
        c.value_type_rooted(value),
        Some(ValueType::Object | ValueType::Function)
    )
}

/// The realm's `builtin_cache` entry under `key`, if one was stored.
fn cached(c: &mut Context<'_>, key: &str) -> Option<RootId> {
    node_state(c).borrow().apis.builtin_cache.get(key).copied()
}

/// Stores `value` in the realm's `builtin_cache` under `key`.
fn cache(c: &mut Context<'_>, key: &str, value: RootId) -> Result<(), RootedError> {
    let retained = c.retain(value)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.into(), retained);
    Ok(())
}

/// Every assertion's host function.
pub(crate) fn call(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = c.host_function_data()?;
    let assertion = Assertion::ALL[c.to_number(code)? as usize];
    let diff = exports::receiver_diff(c, receiver)?;
    check(c, Invocation { assertion, diff }, args)
}

/// Runs the assertion over `args` and returns `undefined`, or the promise `rejects` made.
fn check(c: &mut Context<'_>, call: Invocation, args: &[RootId]) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let outcome = match call.assertion {
        Assertion::Ok | Assertion::Strict => truthy::ok(c, call, args),
        Assertion::Fail => truthy::fail(c, call, args).and_then(Err),
        Assertion::Equal | Assertion::NotEqual => comparison::loose_equality(c, call, args),
        Assertion::StrictEqual | Assertion::NotStrictEqual => {
            comparison::strict_equality(c, call, args)
        }
        Assertion::DeepEqual
        | Assertion::NotDeepEqual
        | Assertion::DeepStrictEqual
        | Assertion::NotDeepStrictEqual
        | Assertion::PartialDeepStrictEqual => comparison::deep_equality(c, call, args),
        Assertion::Match | Assertion::DoesNotMatch => comparison::matches(c, call, args),
        Assertion::Throws | Assertion::DoesNotThrow => throws::throws_family(c, call, args),
        Assertion::Rejects | Assertion::DoesNotReject => return promise::awaiting(c, call, args),
        Assertion::IfError => truthy::if_error(c, call, args),
    };
    outcome.map(|()| undefined)
}

/// The `typeof` name of a value, for the messages that name it.
pub(crate) fn type_of(c: &Context<'_>, value: RootId) -> &'static str {
    match c.value_type_rooted(value) {
        Some(ValueType::Undefined) => "undefined",
        Some(ValueType::Boolean) => "boolean",
        Some(ValueType::Number) => "number",
        Some(ValueType::String) => "string",
        Some(ValueType::Symbol) => "symbol",
        Some(ValueType::BigInt) => "bigint",
        Some(ValueType::Function) => "function",
        _ => "object",
    }
}

#[cfg(test)]
#[path = "assert_shared_vm/source_tests.rs"]
mod source_tests;
