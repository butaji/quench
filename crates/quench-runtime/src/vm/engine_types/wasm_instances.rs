//! Wasm instances: instance contexts and records, JS import plans and memory views.

use super::*;

#[repr(C)]
pub struct InstanceContext {
    pub env: Value,
    /// The record itself: what a call context names the running instance by, and a mirror row
    /// names its function's.
    pub instance: *const InstanceContext,
    /// Per environment slot, the address of the native slot of the global bound there (null for
    /// any other binding): the global area. A global is shared by every instance that imports
    /// it, so the area holds its address, which its cell keeps.
    pub globals: *const *mut u64,
    /// Per environment slot, the words that publish the table bound there (null for any other).
    pub table_words: *const *const TableWords,
    /// The code table of the artifact last published (`publish`): per function, its body or null.
    pub table: *const usize, // AUDIT(TOD-2542 #71d) open work order (do it, then delete this comment; never delete it unfixed): replace this raw pointer with enum Publication {None, Published{artifact, table}}, so null is not a state.
    pub compiled: *const CompiledProgram,
    pub program: ProgramId,
    pub memory: Value,
    pub memory_length: u64,
    pub guard_start: usize,
    pub guard_end: usize,
    pub call_reference_diagnostic: usize,
    pub reference_call_sites: *const ReferenceCallSiteDiagnostics,
    pub reference_call_site_count: usize,
    pub import_callout_counts: *const std::cell::Cell<u64>,
    pub import_callout_count: usize,
    /// The base of the memory, which a callee that takes one is passed.
    pub memory_base: u64,
    /// The memory arguments of the artifact's bodies (`MemoryArguments::word`), or
    /// `ABI_NOT_DIRECT`.
    pub abi: u64,
    pub global_area: Box<[*mut u64]>,
    pub table_area: Box<[*const TableWords]>,
    /// Every artifact published, kept until the instance dies: a body another instance's code
    /// is running may not be freed by a later publication.
    pub retained: Vec<Rc<CompiledProgram>>,
}

/// A JavaScript-backed import's call facts, fixed by its wrapper (`Cell::WasmHostFunction`):
/// the wrapper and its realm, the JavaScript callee, the scalar kind of each parameter
/// (`JS_IMPORT_I32`, `_F32`, `_F64`) and the result type.
#[derive(Clone, Copy)]
pub struct JsImportPlan {
    pub wrapper: Value,
    pub realm: Value,
    pub callee: Value,
    pub argc: u8,
    pub kinds: [u8; JS_IMPORT_ARGUMENTS],
    pub result: Option<crate::WasmType>,
}

/// Counters allocated only for opt-in benchmark diagnostics. These runs are
/// intended to explain coverage; their timings are not qualification scores.
pub struct WasmJitDiagnostics {
    pub program: u32,
    pub total_functions: usize,
    pub compiled_functions: usize,
    pub code_bytes: usize,
    pub mapped_bytes: usize,
    pub compile_ns: u128,
    pub native_entry_requests: Vec<std::cell::Cell<u64>>,
    /// Deterministic 1-in-256 samples of inclusive native-entry wall time.
    pub native_entry_samples: Vec<std::cell::Cell<u64>>,
    /// Sum of sampled elapsed nanoseconds; nested native calls may overlap.
    pub native_entry_sampled_ns: Vec<std::cell::Cell<u64>>,
    pub interpreter_fallback_entries: Vec<std::cell::Cell<u64>>,
    pub compiled_to_vm_callouts: std::cell::Cell<u64>,
    pub compiled_import_callouts: std::cell::Cell<u64>,
    pub compiled_known_callouts: std::cell::Cell<u64>,
    pub compiled_reference_callouts: std::cell::Cell<u64>,
    pub emscripten_memcpy_fast_path_hits: std::cell::Cell<u64>,
    pub import_callout_names: Vec<(u32, u32, String, String)>,
    pub import_callout_counts: Vec<std::cell::Cell<u64>>,
    pub reference_call_sites: Vec<ReferenceCallSiteDiagnostics>,
}

/// The most parameters an activated import passes (`JsImportPlan`).
pub const JS_IMPORT_ARGUMENTS: usize = 8;

/// What a `Completion::ToWasm` activation's return restores of its Wasm caller: the instance
/// it ran over (`LaneContext::instance`), the memory binding its view was of, read again on
/// return since the callee may grow the memory, and the import's result type.
#[derive(Clone, Copy)]
pub struct ToWasmCall {
    pub instance: Value,
    pub memory: Option<Value>,
    pub result: Option<crate::WasmType>,
}

/// A compiled Wasm function's entry: (context, memory base, memory length,
/// arguments, result) -> status.
pub type WasmEntry = unsafe extern "C" fn(*mut CallContext, u64, u64, *const u64, *mut u64) -> u32;

/// Which arrays a region's loops index in place (`LoopArray`): dense arrays' elements, or
/// typed arrays' (`Vm::typed_array_elements_in_lane`). A region assumes one, proved on each
/// loop's entering edge, so no access chooses between them; a static image publishes a
/// typed variant beside the dense one, which its dispatcher tries next at the header, and a
/// loop site compiles the one its entry found (`LoopTier::views`). A typed view carries the
/// kind the site observed, which the proof compares once and the accesses fold; `None` where
/// the entries showed several kinds (or none was observed), the accesses dispatching on the
/// record's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ElementViews {
    #[default]
    Dense,
    Typed(Option<crate::heap::TypedArrayKind>),
    /// Record arrays whose backings are double (`heap::DOUBLE_LEN`) and hold no hole, each read
    /// and written in place as the raw doubles a `Float64Array` holds (`elements::double_view`):
    /// an element read is a bounds test and one 8-byte load into a Float64 register, a Number
    /// store one 8-byte store. A helper that may change a backing reads it again
    /// (`reload_dense_arrays`), and one no longer double reads as empty.
    Double,
}

/// The right operand of an i32 comparison: a register or an immediate.
#[derive(Clone, Copy, Debug)]
pub enum I32Right {
    Register(u16),
    Immediate(i32),
}

/// A record in a heap cell: boxed, so its address stays, and a copy is a record of its own.
pub struct InstanceRecord(pub Box<InstanceContext>);

pub const KIND_WASM: u8 = 2;

#[derive(Clone, Copy)]
pub struct MemoryView {
    pub bytes: *mut u8,
    /// The memory's length less the widest direct access: an access
    /// starting at or below it is in bounds whatever its width, so the hot
    /// path compares the address alone. Negative when the memory is
    /// narrower than that access. Unset in a JavaScript view (`MemoryView::script`).
    pub reach: Slot<isize>,
}

impl std::ops::Deref for InstanceRecord {
    type Target = InstanceContext;
    #[inline(always)]
    fn deref(&self) -> &InstanceContext {
        &self.0
    }
}

impl std::ops::DerefMut for InstanceRecord {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut InstanceContext {
        &mut self.0
    }
}

impl Clone for InstanceRecord {
    fn clone(&self) -> Self {
        let mut copy = InstanceContext::new(self.env, self.program, self.global_area.len());
        copy.global_area.copy_from_slice(&self.global_area);
        copy.table_area.copy_from_slice(&self.table_area);
        copy.table = self.table;
        copy.compiled = self.compiled;
        copy.abi = self.abi;
        // The bodies `abi` describes address the memory directly: the copy keeps the memory they were compiled for.
        copy.memory = self.memory;
        copy.memory_length = self.memory_length;
        copy.memory_base = self.memory_base;
        (copy.guard_start, copy.guard_end) = (self.guard_start, self.guard_end);
        copy.retained.clone_from(&self.retained);
        Self(copy)
    }
}

impl std::fmt::Debug for InstanceRecord {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("InstanceRecord")
    }
}

impl InstanceContext {
    /// The record of the instance of `program` whose environment is `env` and which binds
    /// `slots` things; nothing is published yet.
    pub fn new(env: Value, program: ProgramId, slots: usize) -> Box<Self> {
        let mut record = Box::new(Self {
            env,
            instance: std::ptr::null(),
            globals: std::ptr::null(),
            table_words: std::ptr::null(),
            table: std::ptr::null(),
            compiled: std::ptr::null(),
            program,
            memory: Value::UNDEFINED,
            memory_length: 0,
            guard_start: 0,
            guard_end: 0,
            call_reference_diagnostic: 0,
            reference_call_sites: std::ptr::null(),
            reference_call_site_count: 0,
            import_callout_counts: std::ptr::null(),
            import_callout_count: 0,
            memory_base: 0,
            abi: ABI_NOT_DIRECT,
            global_area: vec![std::ptr::null_mut(); slots].into(),
            table_area: vec![std::ptr::null(); slots].into(),
            retained: Vec::new(),
        });
        let address: *const Self = &*record;
        record.instance = address;
        record.globals = record.global_area.as_ptr();
        record.table_words = record.table_area.as_ptr();
        record
    }

    /// The body the record at `address` publishes for function `entry`, or 0 when it publishes
    /// none for it, or `entry` is `NO_ENTRY`. A table row's `body` is this value (`TableTarget`).
    pub fn published_body(address: usize, entry: u32) -> usize {
        if address == 0 || entry == u32::MAX {
            return 0;
        }
        // SAFETY: a row names a record its function keeps alive (the function's environment holds
        // the record's cell), so the address is a live record.
        let record = unsafe { &*(address as *const InstanceContext) };
        // SAFETY: `compiled` is null or the artifact `publish` retained, which lives as long as
        // the record (`retained`).
        let Some(compiled) = (unsafe { record.compiled.as_ref() }) else {
            return 0;
        };
        compiled.table.get(entry as usize).copied().unwrap_or(0)
    }
}

pub fn format_import_callout_targets(
    names: &[(u32, u32, String, String)],
    counters: &[std::cell::Cell<u64>],
) -> String {
    debug_assert_eq!(names.len(), counters.len());
    names
        .iter()
        .zip(counters)
        .filter_map(|((function, import_index, module, name), count)| {
            let count = count.get();
            (count > 0).then(|| {
                format!(
                    "{{\"function\":{function},\"import_index\":{import_index},\"module\":{},\"name\":{},\"count\":{count}}}",
                    json_string(module),
                    json_string(name)
                )
            })
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl MemoryView {
    #[inline]

    pub const fn new(bytes: *mut u8, len: usize) -> Self {
        Self {
            bytes,
            reach: Slot::of(len as isize - WIDEST_DIRECT_ACCESS as isize),
        }
    }
}
