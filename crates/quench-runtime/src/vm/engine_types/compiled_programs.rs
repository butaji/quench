//! Compiled programs: native code memory, compiled functions and their side tables.

use super::*;

/// The quote marks around a JSON string: `json_string` adds one at each end.
const JSON_STRING_QUOTES: usize = 2;

/// A program's compiled functions, sharing one code mapping and one call table.
pub struct CompiledProgram {
    pub _code: CodeMemory,
    pub table: Box<[usize]>,
    /// Each function's entry address, which stitched rows call through (`World`).
    pub _entry_cells: Box<[std::cell::Cell<usize>]>,
    /// The compiled functions in index order: a selective tier holds a few of a module's
    /// thousands, so only `positions` is as long as the module.
    pub functions: Box<[CompiledFunction]>,
    /// Each module function's place in `functions`; `NOT_COMPILED` where it has none.
    pub positions: Box<[u32]>,
    /// The environment slot of the memory compiled code accesses.
    pub memory_slot: Option<u32>,
    /// Memory accesses rely on the memory's guard reservation instead of
    /// bounds checks.
    pub guarded: bool,
    /// The guarded memory's base, when code addresses it as a constant
    /// displacement (see `displacement_base`); calls with another base fall
    /// back to the interpreter.
    pub fixed_base: Option<i32>,
    pub diagnostics: Option<WasmJitDiagnostics>,
    /// How often the VM's callout resolved each target at each actual compiled `call_indirect`
    /// site.
    pub indirect_hits: SiteHits,
    /// The owner, bytecode PC and table binding of each site `indirect_hits` counts.
    pub reference_cache_sites: Vec<(usize, usize, u32)>,
}

/// A guarded JavaScript numeric function compiled from a narrow residual
/// bytecode subset. It owns one W^X executable mapping and has no heap roots.
pub struct CompiledJsFunction {
    pub _code: CodeMemory,
    pub entry: BodyEntry,
    pub result: NativeNumberResult,
    pub params: usize,
    pub mapped_bytes: usize,
    /// Test counter, kept in every build: quench-runtime's `test-support` feature unifies on in a
    /// workspace check while the engine crate that builds this struct is not `cfg(test)`.
    pub native_entries: std::cell::Cell<u64>,
}

/// What a frame holds beyond its 8-word header (one-frame-one-call.md F4): one entry of
/// `LaneStack::sides` per frame that has one, innermost last, tagged by its header's flags
/// (`frame::SIDE_FLAGS`, `staged::call_complete::side_flags`), or, for a record, by its
/// completion (`LaneStack::record_sided`, which reads only `payload`). A frame finds its own as
/// the top of the side records while it is the innermost; a walk pairs frames with sides
/// innermost first, taking one side per sided frame (`LaneStack::walk_innermost`).
#[derive(Clone, Copy)]
pub struct Side {
    /// The table index (`LaneStack::native_table`, `body_table`) of a linked native header, or
    /// `NO_NATIVE` (one-frame-one-call.md F5).
    pub native: usize,
    /// What its return yields to its call (`frame::COMPLETION_FLAG`, `frame::CROSSES_FLAG`).
    pub completion: Completion,
    /// It keeps the values passed past its registers (`frame::KEEPS_FLAG`, `ScriptActivation::forwards`).
    pub forwards: bool,
    /// The register of the first value it keeps, 0 for none (`ScriptActivation::kept`).
    pub kept: u16,
    /// Its environment and frame locals follow its registers (`frame::ENV_FLAG`).
    pub environment: bool,
    /// The program its caller runs: another than its own where it crosses.
    pub caller_program: ProgramId,
    /// The eval record it owns (`frame::OWNS_FLAG`, `LaneStack::records`), null for none: a
    /// record's `ScriptActivation::record`.
    pub record: *mut crate::vm::activation::FrameRecord,
    /// What its completion carries (one-frame-one-call.md F4 (3)).
    pub payload: SidePayload,
}

/// What a frame's completion carries past its header, in its side record, so it pushes and pops
/// with its frame (one-frame-one-call.md F4 (3)); its frame takes it when it materializes
/// (`Vm::materialize_lane_activations`). Exactly the frames whose completion is one of these,
/// a native frame's skipped constructor apart (its descriptor's), carry one.
#[derive(Clone, Copy)]
pub enum SidePayload {
    None,
    /// `Completion::Forwarder`: the forwarding constructor the construction skipped.
    Forwarder(SkippedForwarder),
    /// `Completion::SettlesPromise`: the call's rooted promise, which its return resolves.
    /// `None` for a call whose result only the `await` after it reads
    /// (`ImmediateLayout::LANE_CALL_RESULT_AWAITED_FLAG`): its promise is made only where one
    /// is observable, and a primitive return reaches the `await` as it is.
    Settles(Option<crate::heap::RootId>),
    /// `Completion::ToWasm`: what its return restores of its Wasm caller.
    ToWasm(ToWasmCall),
    /// `Completion::ReadsTrapped` and `AssignsTrapped`: what the trap owes its target's
    /// invariants (`CallCompletion::Trapped`).
    Trapped(crate::vm::activation::TrapCheck),
}

/// The code of `function`: the entry, the trap routine, then the rows, every successor patched;
/// `None` where an instruction has no rows yet. The code is position independent: it calls and
/// jumps only within itself.
/// What the rows of a module's functions name outside the function: its constants' frame words
/// (`None` for one a row cannot hold, a vector), the instance binding of the memory the entry
/// passes (`WasmEntry`'s base and length), whose binding instruction then places nothing, and
/// the address of the cell holding a function's entry, which its direct calls call through
/// (`None` for a function that is not stitched: its direct calls then go through `vm_call`).
pub struct World<'a> {
    pub constant: &'a dyn Fn(usize) -> Option<u64>,
    pub memory_slot: Option<u32>,
    /// Whether the frame's memory keeps its base when it grows (a reservation, or no memory):
    /// rows that can run a growth (`memory.grow`, an indirect call's VM callout) reload only
    /// the length, so over a movable memory they have none.
    pub memory_stable: bool,
    pub callee: &'a dyn Fn(usize) -> Option<u64>,
    /// The defined functions that may grow the memory (`wasm_growth`): a direct call of one that
    /// may not plans `CALL_KEEP`. A function past the set's bound counts as growing.
    pub grows_memory: &'a crate::bitset::BitSet,
    /// The VM callout a `CALL_VM` row makes for a direct call of an unstitched function, as an
    /// address (`wasm_call_vm.rs`'s `vm_call_callout`).
    pub vm_call: u64,
    /// The global a global access at `pc` binds: its environment slot and its storage; `None`
    /// where the plan did not admit the access.
    pub global: &'a dyn Fn(usize) -> Option<(u32, Storage)>,
    /// The byte offset of the context's `globals` pointer (`CONTEXT_GLOBALS`).
    pub globals_offset: u64,
    /// The indirect site of a `Call::Reference` at `pc` (`indirect::site`).
    pub indirect: &'a dyn Fn(usize) -> Option<IndirectSite>,
    /// The table or segment operation's callout, `table_op_callout` as an address: the
    /// stitched code is the program's own, so it names its Host type's callout.
    pub table_callout: u64,
    /// The GC operations' callout, `wasm_gc_callout` as an address (`wasm_gc_callout.rs`):
    /// the stitched code names its Host type's callout, as `table_callout` does.
    pub gc_callout: u64,
    /// The allocating GC steps' callout, `allocate_frame` as an address (`wasm_gc_allocate.rs`).
    pub allocate_callout: u64,
    /// The reference registers a pc's calls hold (`Plan::references`), which the native roots hold
    /// across them (`wasm_stitch_roots.rs`).
    pub references: &'a dyn Fn(usize) -> Vec<u16>,
    /// The operand registers of an allocating GC step at a pc, each with its kind's code
    /// (`Plan::gc_reads`, the kind as `Kind as u64`), in the order `allocating_reads` gives them.
    pub gc_reads: &'a dyn Fn(usize) -> Vec<(u16, u64)>,
    /// The environment slots a table or segment operation at `pc` binds (`TableOp::bindings`:
    /// the first, then the second), from the function's full plan; `None` where the plan did not
    /// reach `pc` or names no first binding.
    pub table_bindings: &'a dyn Fn(usize) -> Option<(Option<u32>, Option<u32>)>,
    /// The function's register count: the scalar frame's, which places the vector area.
    pub registers: u16,
    /// A v128 constant's bytes, `None` for a constant that is not a vector.
    pub vector_constant: &'a dyn Fn(usize) -> Option<[u8; crate::wasm::V128_BYTES]>,
    /// Whether the move at `pc` moves a vector (the u-jit's slot of the move is `Slot::Vector`).
    pub vector_move: &'a dyn Fn(usize) -> bool,
}

/// A compiled body's executable memory in the code zone.
pub struct CodeMemory {
    pub pointer: *mut u8,
    pub length: usize,
    pub block: Block,
}

pub struct CompiledFunction {
    pub entry: WasmEntry,
    pub params: Vec<crate::WasmType>,
    pub result: Option<crate::WasmType>,
    /// Test counter, kept in every build: quench-runtime's `test-support` feature unifies on in a
    /// workspace check while the engine crate that builds this struct is not `cfg(test)`.
    pub native_entries: std::cell::Cell<u64>,
    pub direct_reference_entries: std::cell::Cell<u64>,
}

impl CompiledJsFunction {
    #[inline]

    pub fn mapped_bytes(&self) -> usize {
        self.mapped_bytes
    }
}

impl CompiledProgram {
    #[inline]
    pub fn has_function(&self, function: usize) -> bool {
        self.function(function).is_some()
    }
    /// The functions it holds code for.
    #[inline]
    pub fn held_functions(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.positions.len()).filter(|&function| self.has_function(function))
    }

    #[inline]

    pub fn mapped_bytes(&self) -> usize {
        self._code.length()
    }

    #[inline]

    pub fn has_function_or_note_fallback(&self, function: usize) -> bool {
        let available = self.has_function(function);
        if !available
            && let Some(stats) = &self.diagnostics
            && let Some(fallbacks) = stats.interpreter_fallback_entries.get(function)
        {
            fallbacks.set(fallbacks.get().saturating_add(1));
        }
        available
    }
}

impl CodeMemory {
    /// The bytes the zone holds for the body: its length rounded to the zone's granule.
    #[inline]
    pub fn length(&self) -> usize {
        self.length
    }
}

impl CompiledProgram {
    /// Module function `index`'s compiled code, if this artifact holds it.
    #[inline]
    pub fn function(&self, index: usize) -> Option<&CompiledFunction> {
        self.functions.get(*self.positions.get(index)? as usize)
    }
}

impl SidePayload {
    /// A forwarder frame's skipped constructor; `None` for a native frame's, its descriptor's.
    #[inline]
    pub fn forwarder(self) -> Option<SkippedForwarder> {
        match self {
            Self::Forwarder(skipped) => Some(skipped),
            _ => None,
        }
    }
}

impl Drop for CompiledProgram {
    fn drop(&mut self) {
        let Some(stats) = &self.diagnostics else {
            return;
        };
        let entries = nonzero_counts_text(&stats.native_entry_requests);
        let native_entry_samples = native_entry_samples_text(stats);
        let fallbacks = nonzero_counts_text(&stats.interpreter_fallback_entries);
        let reference_sites = reference_sites_text(stats);
        let reference_targets = reference_targets_text(stats);
        let import_callout_targets = import_callout_targets_text(stats);
        let attributed_import_callouts = attributed_import_callout_total(stats);
        debug_assert_eq!(
            attributed_import_callouts,
            stats.compiled_import_callouts.get(),
            "per-import attribution must account for every compiled import callout"
        );
        let same_artifact_direct_hits = same_artifact_direct_hit_total(stats);
        eprintln!(
            "QUENCH_WASM_JIT_STATS {{\"program\":{},\"compile_attempts\":1,\"compiled_functions\":{},\"total_functions\":{},\"code_bytes\":{},\"mapped_bytes\":{},\"compile_ns\":{},\"native_entry_requests\":[{}],\"native_entry_sampling_interval\":{},\"native_entry_samples\":[{}],\"interpreter_fallback_entries\":[{}],\"compiled_to_vm_callouts\":{},\"compiled_import_callouts\":{},\"compiled_known_callouts\":{},\"compiled_reference_callouts\":{},\"import_callout_targets\":[{}],\"emscripten_memcpy_fast_path_hits\":{},\"reference_call_sites\":[{}],\"same_artifact_direct_reference_hits\":{},\"reference_call_targets\":[{}]}}",
            stats.program,
            stats.compiled_functions,
            stats.total_functions,
            stats.code_bytes,
            stats.mapped_bytes,
            stats.compile_ns,
            entries,
            JIT_NATIVE_ENTRY_SAMPLE_INTERVAL,
            native_entry_samples,
            fallbacks,
            stats.compiled_to_vm_callouts.get(),
            stats.compiled_import_callouts.get(),
            stats.compiled_known_callouts.get(),
            stats.compiled_reference_callouts.get(),
            import_callout_targets,
            stats.emscripten_memcpy_fast_path_hits.get(),
            reference_sites,
            same_artifact_direct_hits,
            reference_targets,
        );
    }
}

/// The `[index,count]` pairs of the nonzero counts, comma-joined, for the JIT statistics line.
fn nonzero_counts_text(counts: &[std::cell::Cell<u64>]) -> String {
    counts
        .iter()
        .enumerate()
        .filter_map(|(function, count)| {
            let count = count.get();
            (count > 0).then(|| format!("[{function},{count}]"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The `[index,samples,elapsed_ns]` triples of the sampled native entries, comma-joined.
fn native_entry_samples_text(stats: &WasmJitDiagnostics) -> String {
    stats
        .native_entry_samples
        .iter()
        .zip(&stats.native_entry_sampled_ns)
        .enumerate()
        .filter_map(|(function, (samples, elapsed_ns))| {
            let samples = samples.get();
            let elapsed_ns = elapsed_ns.get();
            (samples > 0).then(|| format!("[{function},{samples},{elapsed_ns}]"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The reference call sites that were called, comma-joined for the JIT statistics line.
fn reference_sites_text(stats: &WasmJitDiagnostics) -> String {
    stats
        .reference_call_sites
        .iter()
        .filter_map(|site| {
            let counts = site.counts.get();
            (counts.total > 0).then(|| {
                format!(
                    "[{},{},{},{},{}]",
                    site.function, site.pc, counts.total, counts.native, counts.fallback
                )
            })
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The reference call targets that were called, comma-joined for the JIT statistics line.
fn reference_targets_text(stats: &WasmJitDiagnostics) -> String {
    let mut reference_targets = Vec::new();
    for site in &stats.reference_call_sites {
        for target in site.targets.borrow().iter() {
            if target.total > 0 {
                reference_targets.push(format!(
                    "[{},{},{},{},{},{}]",
                    site.function,
                    site.pc,
                    target.function,
                    target.total,
                    target.native,
                    target.same_artifact_native
                ));
            }
        }
    }
    reference_targets.join(",")
}

/// The per-import callout targets, for the JIT statistics line.
fn import_callout_targets_text(stats: &WasmJitDiagnostics) -> String {
    format_import_callout_targets(&stats.import_callout_names, &stats.import_callout_counts)
}

/// The sum of the per-import callout counts.
fn attributed_import_callout_total(stats: &WasmJitDiagnostics) -> u64 {
    stats
        .import_callout_counts
        .iter()
        .map(std::cell::Cell::get)
        .fold(0u64, u64::saturating_add)
}

/// The sum of the same-artifact direct hits over every reference call site.
fn same_artifact_direct_hit_total(stats: &WasmJitDiagnostics) -> u64 {
    stats
        .reference_call_sites
        .iter()
        .map(|site| site.counts.get().same_artifact_direct)
        .fold(0u64, u64::saturating_add)
}

pub type DropCodeMemoryHook = fn(&mut CodeMemory);

crate::vm::layer_hooks::engine_hooks! {
    safe fn quench_engine_drop_code_memory(memory: &mut CodeMemory);
}
const _: DropCodeMemoryHook = quench_engine_drop_code_memory;

impl Drop for CodeMemory {
    #[inline]
    fn drop(&mut self) {
        quench_engine_drop_code_memory(self)
    }
}

/// One reserved region: where code runs from and where the compiler writes it.
#[derive(Clone, Copy)]
pub struct Views {
    pub exec: *mut u8,
    pub write: *mut u8,
}

pub fn json_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + JSON_STRING_QUOTES);
    escaped.push('"');
    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\u{08}' => escaped.push_str("\\b"),
            '\u{0C}' => escaped.push_str("\\f"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character if character <= '\u{1F}' => {
                use std::fmt::Write;
                write!(escaped, "\\u{:04x}", character as u32)
                    .expect("writing to a String cannot fail");
            }
            character => escaped.push(character),
        }
    }
    escaped.push('"');
    escaped
}

/// Whether the frame header below `window` carries a side record.
#[inline(always)]
pub fn header_sided(window: Registers) -> bool {
    !crate::staged::call_complete::concrete_frame_completes_plainly(
        window.0.expose_provenance() as u64
    )
}
