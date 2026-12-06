//! The natives that are constructors, classified by the domain each belongs to.

use super::*;

/// The core language natives that are constructors.
fn core_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Function
            | Native::CallSiteConstructor
            | Native::AbstractModuleSource
            | Native::AsyncFunction
            | Native::GeneratorFunction
            | Native::AsyncGeneratorFunction
            | Native::Iterator
            | Native::Object
            | Native::Proxy
            | Native::Array
    )
}

/// The array buffer and typed array natives that are constructors.
fn buffer_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::TypedArray
            | Native::ArrayBuffer
            | Native::SharedArrayBuffer
            | Native::Uint8Array
            | Native::Uint8ClampedArray
            | Native::Uint16Array
            | Native::Uint32Array
            | Native::Int8Array
            | Native::Int16Array
            | Native::Int32Array
            | Native::BigInt64Array
            | Native::BigUint64Array
            | Native::Float16Array
            | Native::Float32Array
            | Native::Float64Array
            | Native::DataView
    )
}

/// The keyed collection, weak and disposable natives that are constructors.
fn collection_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Map
            | Native::Set
            | Native::ShadowRealm
            | Native::WeakMap
            | Native::WeakSet
            | Native::WeakRef
            | Native::FinalizationRegistry
            | Native::DisposableStack
            | Native::AsyncDisposableStack
    )
}

/// The error, primitive wrapper, date and pattern natives that are constructors.
fn value_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Date
            | Native::BigInt
            | Native::Error
            | Native::AggregateError
            | Native::SuppressedError
            | Native::EvalError
            | Native::RangeError
            | Native::ReferenceError
            | Native::SyntaxError
            | Native::TypeError
            | Native::RealmTypeError
            | Native::URIError
            | Native::RegExp
            | Native::String
            | Native::Boolean
            | Native::Number
    )
}

/// The Intl natives that are constructors.
fn intl_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::IntlNumberFormat
            | Native::IntlCollator
            | Native::IntlPluralRules
            | Native::IntlDateTimeFormat
            | Native::IntlDisplayNames
            | Native::IntlDurationFormat
            | Native::IntlListFormat
            | Native::IntlLocale
            | Native::IntlRelativeTimeFormat
            | Native::IntlSegmenter
    )
}

/// The promise, symbol and Temporal natives that are constructors.
fn promise_temporal_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Promise
            | Native::Symbol
            | Native::TemporalDuration
            | Native::TemporalPlainTime
            | Native::TemporalInstant
            | Native::TemporalPlainDate
            | Native::TemporalPlainDateTime
            | Native::TemporalZonedDateTime
            | Native::TemporalPlainMonthDay
            | Native::TemporalPlainYearMonth
    )
}

/// The WebAssembly natives that are constructors.
fn wasm_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::WasmModule
            | Native::WasmInstance
            | Native::WasmMemory
            | Native::WasmTable
            | Native::WasmGlobal
            | Native::WasmTag
            | Native::WasmCompileError
            | Native::WasmLinkError
            | Native::WasmRuntimeError
    )
}

/// Whether a native function is a constructor, by the domain it belongs to.
#[inline]
pub(super) fn native_is_constructor(native: Native) -> bool {
    core_constructor_native(native)
        || buffer_constructor_native(native)
        || collection_constructor_native(native)
        || value_constructor_native(native)
        || intl_constructor_native(native)
        || promise_temporal_constructor_native(native)
        || wasm_constructor_native(native)
}
