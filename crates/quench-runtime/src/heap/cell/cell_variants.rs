//! The cell enum: every heap cell's variant and the methods that name, count and visit them.

use super::*;
use quench_temporal::CalendarId;

/// Declares `Cell` from one row per variant: the variant as written, then its facts. The profile
/// name, the `CellKind` the variant counts as, and its built-in class name where one is uniform.
/// Each fact is matched exhaustively over the rows, so a new variant has to add its row.
macro_rules! cells {
    ($($(#[$meta:meta])* $variant:ident $fields:tt => $profile:literal, $kind:ident, $class:expr,)*) => {
        #[derive(Debug)]
        pub enum Cell {
            $($(#[$meta])* $variant $fields,)*
        }

        impl Cell {
            pub(crate) fn profile_variant_name(&self) -> &'static str {
                match self {
                    $(Self::$variant { .. } => $profile,)*
                }
            }

            /// The kind each cell is counted as.
            pub(crate) fn cell_kind(&self) -> crate::heap::CellKind {
                match self {
                    $(Self::$variant { .. } => crate::heap::CellKind::$kind,)*
                }
            }

            /// The class a variant names by its kind alone; `class_name` takes the rest.
            fn table_class_name(&self) -> Option<&'static str> {
                match self {
                    $(Self::$variant { .. } => $class,)*
                }
            }
        }
    };
}

cells! {
    ArrayBuffer {
        object: Box<Object>,
        bytes: super::BufferBytes,
        state: BufferState,
    } => "array_buffer", Object, Some("ArrayBuffer"),
    // A view names its class by the buffer kind it views, so `class_name` takes it.
    TypedArray {
        object: Box<BufferViewObject>,
        buffer: Value,
        length: ViewLength,
    } => "typed_array", Object, None,
    DataView {
        object: Box<BufferViewObject>,
        buffer: Value,
        length: ViewLength,
    } => "data_view", Object, Some("DataView"),
    ShadowRealm {
        object: Box<Object>,
        caller_global: Value,
        realm_global: Value,
    } => "shadow_realm", Object, None,
    WeakMap {
        object: Box<Object>,
        entries: Box<WeakMapEntries>,
    } => "weak_map", WeakMap, Some("WeakMap"),
    WeakSet {
        object: Box<Object>,
        entries: Box<WeakSetEntries>,
    } => "weak_set", WeakSet, Some("WeakSet"),
    WeakRef {
        object: Box<Object>,
        target: Option<WeakHandle>,
    } => "weak_ref", WeakRef, Some("WeakRef"),
    FinalizationRegistry {
        object: Box<Object>,
        callback: Value,
        entries: Box<FinalizationEntries>,
    } => "finalization_registry", WeakRef, Some("FinalizationRegistry"),
    ArrayFromAsyncState(Box<ArrayFromAsyncState>) => "array_from_async_state", ArrayFromAsync, None,
    AwaitState(Box<AwaitState>) => "await_state", AwaitState, None,
    Coroutine(Box<crate::vm::coroutine::CoroutineState>) => "coroutine", Coroutine, None,
    Proxy {
        object: Box<Object>,
        kind: ProxyKind,
        target: Value,
        handler: Value,
    } => "proxy", Object, None,
    BindingReference {
        environment: Value,
        slot: u16,
        kind: crate::bytecode::LexicalBindingKind,
    } => "binding_reference", Environment, None,
    // Immutable raw 64-bit Wasm scalars cannot fit the tagged Value payload.
    WasmBits64(u64) => "wasm_bits64", WasmBits64, None,
    WasmV128([u8; crate::wasm::V128_BYTES]) => "wasm_v128", WasmV128, None,
    /// Opaque external payload in the internal anyref hierarchy, outside eqref.
    WasmExtern(Value) => "wasm_extern", WasmExtern, None,
    /// The getter and setter of an accessor property whose shape keeps them in its slot
    /// (`ShapeAttributes::SLOT_ACCESSOR_PAIR`), so objects that each define their own pair, as
    /// an object literal's `get x() {}` and `set x(v) {}` do, share one shape. Only that slot
    /// holds one; no guest code sees it as a value.
    AccessorPair { getter: Value, setter: Value } => "accessor_pair", Function, None,
    /// One exception identity owns its original tag and traced payload.
    WasmException {
        tag: Value,
        // Boxed so this payload keeps `Cell` narrow; the heap stores cells inline.
        #[allow(clippy::box_collection)]
        payload: Box<Vec<Value>>,
    } => "wasm_exception", WasmException, None,
    /// A tag retains its original declaration; identity is independent of type equality.
    WasmTag { object: Box<Object>, declarations: crate::WasmTypes, ty: u32 } => "wasm_tag", WasmTag, None,
    /// The native callable's immutable host operation and structural signature.
    WasmHostFunction {
        target: WasmHostTarget,
        signature: Rc<crate::wasm::WasmHostSignature>,
    } => "wasm_host_function", WasmHostFunction, None,
    /// Immutable references available until an element segment drops.
    WasmElements(Vec<Value>) => "wasm_elements", WasmElements, None,
    /// A `WebAssembly.Module` or `WebAssembly.Instance`.
    WasmObject { object: Box<Object>, slot: WasmObjectSlot } => "wasm_object", Object, None,
    /// A global, memory or table is also its `WebAssembly.Global`, `.Memory` or `.Table`
    /// object, so every export of it is the same JavaScript object. `bits` is its one native
    /// slot, which compiled code reads and writes in place: the raw payload of an i32, i64, f32
    /// or f64 (a 32-bit one zero-extended), else the bits of the reference or vector handle,
    /// the only kind the collector follows (`Storage`).
    WasmGlobal { header: Box<WasmGlobalHeader>, bits: u64, ty: crate::WasmType, mutable: bool } => "wasm_global", WasmGlobal, None,
    /// The persistent context of a Wasm instance, which its environment holds in a slot of its
    /// own: native code reads the instance's words in place and rows name the instance by it.
    WasmInstance(crate::vm::InstanceRecord) => "wasm_instance", WasmElements, None,
    /// One memory identity owns its bytes and original optional maximum. `buffer` is the
    /// ArrayBuffer currently viewing the bytes, or undefined until one is requested; growth
    /// detaches it.
    WasmMemory { header: Box<WasmMemoryHeader>, bytes: std::rc::Rc<crate::wasm::memory::MemoryStorage>, buffer: Value } => "wasm_memory", WasmMemory, None,
    /// Typed references owned by a Wasm instance, traced like other heap edges.
    WasmTable {
        object: Box<Object>,
        table64: bool,
        elements: Box<WasmTableElements>,
        element_type: wasmparser::RefType,
        declarations: crate::WasmTypes,
    } => "wasm_table", WasmTable, None,
    /// Digits inline up to `bigint::INLINE_DIGITS`, within the slot (`cells_stay_compact`).
    BigInt(crate::bigint::JsBigInt) => "bigint", BigInt, None,
    Date { milliseconds: f64, object: Box<Object> } => "date", Date, Some("Date"),
    /// `meta` is shared: every evaluation of one literal site takes the site's record
    /// (`ProgramStore::regexp_literal_meta`), and `compile` replaces the receiver's copy.
    RegExp {
        object: Object,
        meta: Rc<RegExpMeta>,
    } => "regexp", RegExp, Some("RegExp"),
    Error(String) => "error", Error, Some("Error"),
    /// A promise: an ordinary object with its [[PromiseState]] and reactions.
    Promise(Box<super::PromiseCell>) => "promise", Object, None,
    PromiseResolvingState {
        promise: Value,
        already_resolved: bool,
    } => "promise_resolving_state", Object, None,
    TemporalDuration {
        object: Box<Object>,
        fields: Box<[f64; 10]>,
    } => "temporal_duration", TemporalDuration, None,
    TemporalPlainDate {
        object: Box<Object>,
        year: i32,
        month: u32,
        day: u32,
        calendar: CalendarId,
    } => "temporal_plain_date", TemporalPlainDate, None,
    TemporalPlainDateTime {
        object: Box<Object>,
        date_time: Box<IsoDateTimeFields>,
        calendar: CalendarId,
    } => "temporal_plain_date_time", TemporalPlainDateTime, None,
    TemporalPlainMonthDay {
        object: Box<Object>,
        month: u32,
        day: u32,
        calendar: CalendarId,
        reference_iso_year: i32,
    } => "temporal_plain_month_day", TemporalPlainMonthDay, None,
    TemporalPlainYearMonth {
        object: Box<Object>,
        year: i32,
        month: u32,
        calendar: CalendarId,
        reference_iso_day: u32,
    } => "temporal_plain_year_month", TemporalPlainYearMonth, None,
    TemporalZonedDateTime {
        object: Box<Object>,
        instant: Box<ZonedInstant>,
        calendar: CalendarId,
    } => "temporal_zoned_date_time", TemporalZonedDateTime, None,
    TemporalInstant {
        object: Box<Object>,
        epoch_nanoseconds: Box<i128>,
    } => "temporal_instant", TemporalInstant, None,
    /// Exact signed 64-bit integer outside unboxed int32 range. Its profile name is the one the
    /// old fallthrough gave it, `temporal_instant`; kept so the composition output is unchanged.
    ExactInt64(i64) => "temporal_instant", ExactInt64, None,
}

impl Cell {
    pub fn bigint(value: num_bigint::BigInt) -> Self {
        Self::BigInt(crate::bigint::JsBigInt::from(&value))
    }

    /// Whether a collection prunes this cell's entries by the liveness of their targets
    /// (`Heap::prune_weak_cell`).
    pub(crate) fn has_weak_entries(&self) -> bool {
        matches!(
            self,
            Self::WeakMap { .. }
                | Self::WeakSet { .. }
                | Self::WeakRef { .. }
                | Self::FinalizationRegistry { .. }
        )
    }

    /// Whether this cell is a view over an `ArrayBuffer`: a typed array or a DataView.
    pub(crate) fn is_buffer_view(&self) -> bool {
        matches!(self, Self::TypedArray { .. } | Self::DataView { .. })
    }

    /// Whether this cell is a typed array.
    pub(crate) fn is_typed_array(&self) -> bool {
        matches!(self, Self::TypedArray { .. })
    }

    /// Whether this cell is an `ArrayBuffer`, shared or not.
    pub(crate) fn is_array_buffer(&self) -> bool {
        matches!(self, Self::ArrayBuffer { .. })
    }

    /// The built-in class this cell's object is, by its kind alone: the one table behind
    /// inspection, embedder diagnostics and the structured-clone error text. Map and Set
    /// live outside `Cell` (`Heap::is_map` / `is_set`); callers check them, and keep their
    /// own spec-required exceptions in front of this table.
    pub(crate) fn class_name(&self) -> Option<&'static str> {
        match self {
            Self::ArrayBuffer { state, .. } if state.shared() => Some("SharedArrayBuffer"),
            Self::TypedArray { object, .. } => Some(crate::vm::static_atoms::name_text(object.native.kind().name())),
            _ => self.table_class_name(),
        }
    }
}

impl Cell {
    /// Each program whose code this cell can still run or resolve names in:
    /// a user function's code, an environment's scope, a suspended generator.
    pub(crate) fn program_references(&self, mut visit: impl FnMut(ProgramId)) {
        match self {
            Self::AwaitState(state) => state.program_references(&mut visit),
            Self::Coroutine(state) => state.program_references(&mut visit),
            _ => {}
        }
    }
}

/// The union of two ascending index sequences, ascending and without repeats.
pub(crate) fn merge_ascending(
    left: impl Iterator<Item = usize>,
    right: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let (mut left, mut right) = (left.peekable(), right.peekable());
    let mut merged = Vec::with_capacity(left.size_hint().0 + right.size_hint().0);
    loop {
        let next = match (left.peek().copied(), right.peek().copied()) {
            (Some(l), Some(r)) if l <= r => {
                left.next();
                l
            }
            (_, Some(r)) => {
                right.next();
                r
            }
            (Some(l), None) => {
                left.next();
                l
            }
            (None, None) => return merged,
        };
        if merged.last() != Some(&next) {
            merged.push(next);
        }
    }
}
