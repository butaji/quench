//! The Wasm call context: its field offsets, callout types, and the memory and SIMD helpers compiled code calls.

use super::*;

#[quench_macros::ext(CallContextOps1)]
impl CallContext {
    fn native_adapter(
        adapter_payload: *mut (),
        interrupt: *const std::sync::atomic::AtomicBool,
        poll_page: Option<(usize, usize)>,
    ) -> Self {
        let mut context = Self {
            head: CallContextFields {
                stack_limit: 0,
                interrupt: std::ptr::null(),
                table: std::ptr::null(),
                vm: std::ptr::null_mut(),
                env: Value::NULL,
                entry_stack: 0,
                guard_start: 0,
                guard_end: 0,
                globals: std::ptr::null(),
                table_words: std::ptr::null(),
                callout: 0,
                call_reference: 0,
                compiled: std::ptr::null(),
                program: ProgramId::MAIN,
                import_callouts: std::ptr::null_mut(),
                known_callouts: std::ptr::null_mut(),
                reference_callouts: std::ptr::null_mut(),
                memory: Value::NULL,
                memory_length: 0,
                raised: None,
                call_reference_diagnostic: 0,
                reference_call_sites: std::ptr::null(),
                reference_call_site_count: 0,
                poll_start: 0,
                poll_end: 0,
                emscripten_memcpy_fast_path_hits: std::ptr::null_mut(),
                import_callout_counts: std::ptr::null(),
                import_callout_count: 0,
                adapter_payload: std::ptr::null_mut(),
            },
            interrupt_owner: std::ptr::null(),
            instance: std::ptr::null(),
            native_roots: std::ptr::null_mut(),
            memory_grow: 0,
            wasm_gc_records: 0,
        };
        context.bind_native_adapter(adapter_payload, interrupt, poll_page);
        context
    }

    fn bind_native_adapter(
        &mut self,
        payload: *mut (),
        interrupt: *const std::sync::atomic::AtomicBool,
        poll_page: Option<(usize, usize)>,
    ) {
        self.stack_limit = native_stack_limit();
        self.interrupt = interrupt;
        self.adapter_payload = payload;
        self.bind_poll_page(poll_page);
    }

    /// The poll page whose fault ends the entry as terminated (`guard_fault`), or none.
    fn bind_poll_page(&mut self, poll_page: Option<(usize, usize)>) {
        self.poll_start = poll_page.map_or(0, |(start, _)| start);
        self.poll_end = poll_page.map_or(0, |(start, bytes)| start + bytes);
    }

    /// The context of code that reads only the interrupt state: the flag, and the VM's
    /// poll page, whose fault ends the call as terminated (`guard_fault`), where the entry
    /// runs through the fault-resuming trampoline (`native_poll_page`).
    fn interrupt_only(interrupt: &quench_runtime::execution_interrupt::ExecutionInterrupt) -> Self {
        let poll = native_poll_page(interrupt);
        Self {
            head: CallContextFields {
                stack_limit: 0,
                interrupt: interrupt.attention_flag(),
                table: std::ptr::null(),
                vm: std::ptr::null_mut(),
                env: Value::NULL,
                entry_stack: 0,
                guard_start: 0,
                guard_end: 0,
                globals: std::ptr::null(),
                table_words: std::ptr::null(),
                callout: 0,
                call_reference: 0,
                compiled: std::ptr::null(),
                program: ProgramId::MAIN,
                import_callouts: std::ptr::null_mut(),
                known_callouts: std::ptr::null_mut(),
                reference_callouts: std::ptr::null_mut(),
                memory: Value::NULL,
                memory_length: 0,
                raised: None,
                call_reference_diagnostic: 0,
                reference_call_sites: std::ptr::null(),
                reference_call_site_count: 0,
                poll_start: poll.map_or(0, |(start, _)| start),
                poll_end: poll.map_or(0, |(start, bytes)| start + bytes),
                emscripten_memcpy_fast_path_hits: std::ptr::null_mut(),
                import_callout_counts: std::ptr::null(),
                import_callout_count: 0,
                adapter_payload: std::ptr::null_mut(),
            },
            interrupt_owner: interrupt,
            instance: std::ptr::null(),
            native_roots: std::ptr::null_mut(),
            memory_grow: 0,
            wasm_gc_records: 0,
        }
    }

    /// A nested native entry shares the caller's instance and callout state,
    /// but needs its own guard-resume stack pointer and raised completion, as a
    /// nested `run_compiled` invocation would. Its stack limit is never below
    /// the caller's: recursion through the callout (a runaway `call_indirect`)
    /// spends the outermost entry's budget and traps as exhausted, rather than
    /// taking a fresh budget at each level until the native stack overflows.
    fn nested_entry(&self) -> Self {
        let marker = 0u8;
        let stack_pointer = std::hint::black_box(&marker as *const u8 as usize);
        Self {
            head: self.nested_head(stack_pointer),
            interrupt_owner: self.interrupt_owner,
            instance: self.instance,
            native_roots: self.native_roots,
            memory_grow: self.memory_grow,
            wasm_gc_records: self.wasm_gc_records,
        }
    }

    /// The ABI prefix of a nested entry's context, the entry's stack budget counted from `stack_pointer`.
    fn nested_head(&self, stack_pointer: usize) -> CallContextFields {
        CallContextFields {
            stack_limit: self
                .stack_limit
                .max(stack_pointer.saturating_sub(COMPILED_STACK_BUDGET)),
            interrupt: self.interrupt,
            table: self.table,
            vm: self.vm,
            env: self.env,
            entry_stack: 0,
            guard_start: self.guard_start,
            guard_end: self.guard_end,
            globals: self.globals,
            table_words: self.table_words,
            callout: self.callout,
            call_reference: self.call_reference,
            compiled: self.compiled,
            program: self.program,
            import_callouts: self.import_callouts,
            known_callouts: self.known_callouts,
            reference_callouts: self.reference_callouts,
            memory: self.memory,
            memory_length: self.memory_length,
            raised: None,
            call_reference_diagnostic: self.call_reference_diagnostic,
            reference_call_sites: self.reference_call_sites,
            reference_call_site_count: self.reference_call_site_count,
            poll_start: self.poll_start,
            poll_end: self.poll_end,
            emscripten_memcpy_fast_path_hits: self.emscripten_memcpy_fast_path_hits,
            import_callout_counts: self.import_callout_counts,
            import_callout_count: self.import_callout_count,
            adapter_payload: std::ptr::null_mut(),
        }
    }
}

pub(super) const CONTEXT_INTERRUPT: i32 = std::mem::offset_of!(CallContext, head.interrupt) as i32;

pub(super) const CONTEXT_STACK_LIMIT: i32 =
    std::mem::offset_of!(CallContext, head.stack_limit) as i32;

pub(super) const CONTEXT_TABLE: i32 = std::mem::offset_of!(CallContext, head.table) as i32;

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
const CONTEXT_ENTRY_STACK: u8 = std::mem::offset_of!(CallContext, head.entry_stack) as u8;

pub(super) const CONTEXT_GLOBALS: i32 = std::mem::offset_of!(CallContext, head.globals) as i32;

pub(super) const CONTEXT_TABLE_WORDS: i32 =
    std::mem::offset_of!(CallContext, head.table_words) as i32;

pub(super) const CONTEXT_CALLOUT: i32 = std::mem::offset_of!(CallContext, head.callout) as i32;

pub(super) const CONTEXT_CALL_REFERENCE: i32 =
    std::mem::offset_of!(CallContext, head.call_reference) as i32;

pub(super) const CONTEXT_MEMORY_LENGTH: i32 =
    std::mem::offset_of!(CallContext, head.memory_length) as i32;

pub(super) const CONTEXT_MEMORY_GROW: i32 = std::mem::offset_of!(CallContext, memory_grow) as i32;

pub(super) const CONTEXT_CALL_REFERENCE_DIAGNOSTIC: i32 =
    std::mem::offset_of!(CallContext, head.call_reference_diagnostic) as i32;

pub(super) const CONTEXT_INSTANCE: i32 = std::mem::offset_of!(CallContext, instance) as i32;

pub(super) const CONTEXT_NATIVE_ROOTS: i32 = std::mem::offset_of!(CallContext, native_roots) as i32;

/// The callout's signature: (context, function index, arguments, result) ->
/// status; arguments and result are Wasm bits, one word each.
pub(super) type Callout = unsafe extern "C" fn(*mut CallContext, u64, *const u64, *mut u64) -> i64;

pub(super) type ReferenceCallout =
    unsafe extern "C" fn(*mut CallContext, u64, u64, u64, u64, *const u64, *mut u64) -> i64;

pub(super) type DiagnosticReferenceCallout = ReferenceCallout;

/// Fill an already bounds-checked range in the instance's direct memory.
/// The compiler checks against the exact current length before calling this
/// leaf, and no VM call can move the guarded memory during the operation.
pub(super) unsafe extern "C" fn compiled_memory_fill(address: u64, byte: u64, length: u64) -> i64 {
    // Wasm32 operands are zero-extended before this call; they fit every
    // supported host's address size.
    unsafe {
        std::ptr::write_bytes(address as usize as *mut u8, byte as u8, length as usize);
    }
    0
}

/// The machine type compiled code holds a Wasm vector in (`Slot::Vector`).
pub(super) const VECTOR_IR: ir::Type = types::I8X16;

/// The words of a SIMD kernel callout (`compiled_simd_kernel`), by position: each operand
/// and the result take two, low then high; a scalar sits in the low word.
pub(super) const SIMD_KERNEL_LEFT: usize = 0;

pub(super) const SIMD_KERNEL_RIGHT: usize = 2;

pub(super) const SIMD_KERNEL_RESULT: usize = 4;

pub(super) const SIMD_KERNEL_WORDS: usize = 6;

/// Applies the SIMD operator `selector` names to the operand words at `words` and writes
/// its result there (`SIMD_KERNEL_RESULT`): the kernel the interpreter runs, so compiled
/// code needs no lowering of its own for an operator.
pub(super) unsafe extern "C" fn compiled_simd_kernel(selector: u64, words: *mut u64) {
    let (kernel, lane) =
        quench_runtime::wasm::simd::SimdKernel::of(selector as u32).expect("planned SIMD operator");
    // SAFETY: the emitter passes its slot of SIMD_KERNEL_WORDS words.
    let words = unsafe { std::slice::from_raw_parts_mut(words, SIMD_KERNEL_WORDS) };
    let operand = |at: usize| u128::from(words[at]) | (u128::from(words[at + 1]) << u64::BITS);
    let result = kernel.apply_bits(operand(SIMD_KERNEL_LEFT), operand(SIMD_KERNEL_RIGHT), lane);
    words[SIMD_KERNEL_RESULT] = result as u64;
    words[SIMD_KERNEL_RESULT + 1] = (result >> u64::BITS) as u64;
}

/// `memory.copy` within one memory, whose ranges the caller checked: overlapping ranges copy
/// as if through a temporary buffer.
pub(super) unsafe extern "C" fn compiled_memory_copy(
    destination: u64,
    source: u64,
    length: u64,
) -> i64 {
    // Wasm32 operands are zero-extended before this call; they fit every supported host's
    // address size.
    unsafe {
        std::ptr::copy(
            source as usize as *const u8,
            destination as usize as *mut u8,
            length as usize,
        );
    }
    0
}
