//! The cell kinds: one row per kind, generating CellKind and its count.

/// Every cell kind, once, in discriminant order. `CellKind` and its `COUNT` are generated from
/// these rows.
macro_rules! cell_kinds {
    ($($(#[$meta:meta])* $kind:ident,)*) => {
        #[repr(usize)]
        #[derive(Clone, Copy)]
        pub enum CellKind {
            $($(#[$meta])* $kind,)*
        }
        impl CellKind {
            pub(crate) const COUNT: usize = [$(stringify!($kind)),*].len();
        }
    };
}

cell_kinds! {
    Object,
    Array,
    Map,
    Set,
    Iterator,
    WeakMap,
    WeakSet,
    WeakRef,
    Function,
    Environment,
    /// String records; only the allocation profile counts them by kind.
    String,
    BigInt,
    ExactInt64,
    Symbol,
    Date,
    Error,
    RegExp,
    ArrayFromAsync,
    AwaitState,
    Coroutine,
    TemporalDuration,
    TemporalPlainDate,
    TemporalPlainDateTime,
    TemporalPlainMonthDay,
    TemporalPlainYearMonth,
    TemporalZonedDateTime,
    TemporalInstant,
    WasmGlobal,
    WasmMemory,
    WasmTable,
    WasmElements,
    WasmBits64,
    WasmHostFunction,
    WasmV128,
    WasmGc,
    WasmExtern,
    WasmTag,
    WasmException,
}
