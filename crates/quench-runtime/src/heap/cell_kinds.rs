//! The cell kinds: one row per kind, generating CellKind, its count and its names.

/// Every cell kind, once, in discriminant order: `Variant = "name"` rows, each with its attributes.
/// `CellKind`, its `COUNT` and its `NAMES` are generated from these rows.
macro_rules! cell_kinds {
    ($($(#[$meta:meta])* $kind:ident = $name:literal,)*) => {
        #[repr(usize)]
        #[derive(Clone, Copy)]
        pub enum CellKind {
            $($(#[$meta])* $kind,)*
        }
        impl CellKind {
            pub(crate) const COUNT: usize = [$(stringify!($kind)),*].len();
            #[cfg(feature = "profile-memory")]
            pub(crate) const NAMES: [&'static str; Self::COUNT] = [$($name,)*];
        }
    };
}

cell_kinds! {
    Object = "object",
    Array = "array",
    Map = "map",
    Set = "set",
    Iterator = "iterator",
    WeakMap = "weak_map",
    WeakSet = "weak_set",
    WeakRef = "weak_ref",
    Function = "function",
    Environment = "environment",
    /// String records; only the allocation profile counts them by kind.
    #[cfg_attr(not(feature = "profile-aggregate"), allow(dead_code))]
    String = "string",
    BigInt = "bigint",
    ExactInt64 = "exact_int64",
    Symbol = "symbol",
    Date = "date",
    Error = "error",
    RegExp = "regexp",
    ArrayFromAsync = "array_from_async",
    AwaitState = "await_state",
    Coroutine = "coroutine",
    TemporalDuration = "temporal_duration",
    TemporalPlainDate = "temporal_plain_date",
    TemporalPlainDateTime = "temporal_plain_date_time",
    TemporalPlainMonthDay = "temporal_plain_month_day",
    TemporalPlainYearMonth = "temporal_plain_year_month",
    TemporalZonedDateTime = "temporal_zoned_date_time",
    TemporalInstant = "temporal_instant",
    WasmGlobal = "wasm_global",
    WasmMemory = "wasm_memory",
    WasmTable = "wasm_table",
    WasmElements = "wasm_elements",
    WasmBits64 = "wasm_bits64",
    WasmHostFunction = "wasm_host_function",
    WasmV128 = "wasm_v128",
    WasmGc = "wasm_gc",
    WasmExtern = "wasm_extern",
    WasmTag = "wasm_tag",
    WasmException = "wasm_exception",
}
