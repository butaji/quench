//! Compiling and linking Wasm: the u-jit Wasm tier, built functions, entries and their link.

use super::*;

/// The u-jit as a Wasm tier (`staged::wasm_step::WasmTier`): each family emits its staged
/// rules over the compiled frame and answers whether control falls through.
pub(super) struct UjitTier<'t, 'e, 'f> {
    pub(super) emitter: &'t mut Emitter<'e, 'f>,
    pub(super) function: &'t Function,
}

impl quench_runtime::staged::wasm_step::WasmTier for UjitTier<'_, '_, '_> {
    type Out = bool;

    fn numeric(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        operation: quench_runtime::staged::wasm_operation::WasmOperation,
    ) -> bool {
        self.emitter.operation(pc, instruction, operation)
    }

    fn instance(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        step: quench_runtime::staged::wasm_instance::Instance,
    ) -> bool {
        self.emitter.instance(pc, instruction, step);
        true
    }

    fn memory(
        &mut self,
        _pc: usize,
        instruction: WideInstruction,
        step: quench_runtime::staged::wasm_memory::Memory,
    ) -> bool {
        self.emitter.memory(instruction, step);
        true
    }

    fn flow(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        flow: quench_runtime::staged::wasm_flow::Flow,
    ) -> bool {
        self.emitter.flow(self.function, pc, instruction, flow)
    }

    fn call(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        call: quench_runtime::staged::wasm_call::Call,
    ) -> bool {
        self.emitter.call(pc, instruction, call);
        // A tail call returns from the function with its result: nothing follows it.
        !wasm_call_stage::is_tail_call(instruction)
    }

    fn table(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: quench_runtime::staged::wasm_table_ops::TableOp,
    ) -> bool {
        self.emitter.table(pc, instruction, op);
        true
    }

    fn simd(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        step: quench_runtime::staged::wasm_simd::Simd,
    ) -> bool {
        self.emitter.simd(pc, instruction, step);
        true
    }

    fn gc(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: quench_runtime::staged::wasm_gc::GcOp,
    ) -> bool {
        self.emitter.gc(pc, instruction, op);
        true
    }

    fn exception(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: quench_runtime::staged::wasm_exception::Exception,
    ) -> bool {
        self.emitter.exception_op(pc, instruction, op)
    }

    fn atomic(
        &mut self,
        _pc: usize,
        _instruction: WideInstruction,
        _op: quench_runtime::staged::wasm_atomic::Atomic,
    ) -> bool {
        unreachable!("the analysis rejects atomic steps")
    }
}

/// The machine code of a built function and its calls to other compiled functions; `None`
/// when Cranelift refuses it or its code needs a relocation other than such a call. It reads
/// only the function and the target, so any thread may run it.
fn compile_built(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    func: ir::Function,
) -> Option<(Vec<u8>, Vec<Call>)> {
    quench_emit::jit_backend::compile_function(func, isa, None, |compiled, function| {
        let code = compiled.code_buffer().to_vec();
        let names = function.params.user_named_funcs();
        let calls = compiled
            .buffer
            .relocs()
            .iter()
            .map(|relocation| {
                let quench_emit::codegen::RelocTarget::ExternalName(ir::ExternalName::User(name)) =
                    &relocation.target
                else {
                    return None;
                };
                let name = names.get(*name)?;
                (name.namespace == FUNCTION_NAMESPACE).then_some(Call {
                    offset: relocation.offset as usize,
                    kind: relocation.kind,
                    addend: relocation.addend,
                    callee: name.index as usize,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(NativeCompileRejection::Relocations)?;
        Ok((code, calls))
    })
    .ok()
}

/// Built functions queued for each compile worker: one compiling and one ready keeps every
/// worker busy while the building thread stays ahead, and bounds the Cranelift functions
/// alive at once (each holds its whole body's IR) to a few per worker.
const BUILT_FUNCTIONS_QUEUED_PER_WORKER: usize = 2;

/// A function's compiled body with its calls, and its compiled entry (`build_entry`).
type CompiledBody = (Vec<u8>, Vec<Call>, Vec<u8>);

/// The compile result of the function at an index, with its instruction count, which leaves
/// the in-flight bound when the result arrives.
type CompiledBuilt = (usize, usize, Option<CompiledBody>);

/// RAII guard binding a Wasm compilation thread to the scratch allocator while building and compiling.
pub(super) struct WasmScratchThread;

impl WasmScratchThread {
    pub(super) fn enter() -> Self {
        quench_alloc::adopt_scratch_thread();
        Self
    }
}

impl Drop for WasmScratchThread {
    fn drop(&mut self) {
        quench_emit::jit_backend::release_compile_context();
        quench_alloc::leave_scratch_thread();
        quench_alloc::release_scratch_phase();
        quench_alloc::release_all_empty_pages();
    }
}

/// A built function's body and entry, compiled (`compile_built`, `code_heap::closed_code`).
/// Outlier bodies past `WASM_LARGE_BODY_IR_INSTS` compile with `CompileLevel::Large`, and any
/// context oversized past `WASM_LARGE_CONTEXT_DROP_INSTS` is dropped right after compiling.
fn compile_body_and_entry(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    func: ir::Function,
    entry: ir::Function,
) -> Option<CompiledBody> {
    let instructions = func.dfg.num_insts();
    let large_isa = (instructions > WASM_LARGE_BODY_IR_INSTS)
        .then(|| {
            quench_emit::jit_backend::target_isa_level(
                quench_emit::jit_backend::CompileLevel::Large,
            )
        })
        .flatten();
    let body_isa = large_isa.as_deref().unwrap_or(isa);
    let compiled = compile_built(body_isa, func).and_then(|(code, calls)| {
        Some((code, calls, super::code_heap::closed_code(entry, isa, None)?))
    });
    if instructions > WASM_LARGE_CONTEXT_DROP_INSTS {
        quench_emit::jit_backend::release_compile_context();
        quench_alloc::release_scratch_phase();
        quench_alloc::release_all_empty_pages();
    }
    compiled
}

/// The workers `count` functions compile on: one per available CPU, and never more than there are functions.
fn worker_count(count: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(count)
}

/// Each of `count` functions' compiled body, by index, from the built functions `build`
/// yields in any order: the building stays on this thread, which owns the VM, and the
/// compiling, which needs only the function and the target, runs on one worker per
/// available CPU, holding at most `policy`'s `WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT`. `None`
/// when any function fails to build or compile, as the sequential artifact fails.
pub(super) fn compile_built_functions(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    count: usize,
    policy: quench_runtime::MemoryPolicy,
    build: impl Iterator<Item = Option<(usize, ir::Function, ir::Function)>>,
) -> Option<Vec<Option<CompiledBody>>> {
    let workers = worker_count(count);
    let mut bodies: Vec<Option<CompiledBody>> =
        std::iter::repeat_with(|| None).take(count).collect();
    if workers <= 1 {
        compile_in_order(isa, build, &mut bodies)?;
        return Some(bodies);
    }
    let bound = WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT[policy as usize];
    let failed = std::sync::atomic::AtomicBool::new(false);
    let (work, queue) = std::sync::mpsc::sync_channel::<(usize, ir::Function, ir::Function)>(
        workers * BUILT_FUNCTIONS_QUEUED_PER_WORKER,
    );
    let queue = std::sync::Mutex::new(queue);
    let (done, results) = std::sync::mpsc::channel::<CompiledBuilt>();
    let mut place = |(index, _, body): CompiledBuilt| bodies[index] = body;
    let built_all = std::thread::scope(|scope| {
        for _ in 0..workers {
            let (queue, done, failed) = (&queue, done.clone(), &failed);
            scope.spawn(move || compile_worker(isa, queue, done, failed));
        }
        feed_workers(build, bound, work, done, &results, &failed, &mut place)
    });
    quench_alloc::release_scratch_phase();
    if !built_all || failed.into_inner() {
        return None;
    }
    results.into_iter().for_each(place);
    Some(bodies)
}

/// The sequential compile of `compile_built_functions`: each built function, in order, into `bodies`.
fn compile_in_order(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    build: impl Iterator<Item = Option<(usize, ir::Function, ir::Function)>>,
    bodies: &mut [Option<CompiledBody>],
) -> Option<()> {
    for built in build {
        let (index, func, entry) = built?;
        bodies[index] = Some(compile_body_and_entry(isa, func, entry)?);
    }
    quench_emit::jit_backend::release_compile_context();
    quench_alloc::release_scratch_phase();
    Some(())
}

/// One worker of `compile_built_functions`: compiles the functions it takes from `queue` until it
/// closes, sending each result back, and compiles none once a function has failed.
fn compile_worker(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    queue: &std::sync::Mutex<std::sync::mpsc::Receiver<(usize, ir::Function, ir::Function)>>,
    done: std::sync::mpsc::Sender<CompiledBuilt>,
    failed: &std::sync::atomic::AtomicBool,
) {
    let _scratch = WasmScratchThread::enter();
    loop {
        let next = queue.lock().ok().and_then(|queue| queue.recv().ok());
        let Some((index, func, entry)) = next else {
            break;
        };
        let instructions = func.dfg.num_insts();
        let body = if failed.load(std::sync::atomic::Ordering::Relaxed) {
            None
        } else {
            compile_body_and_entry(isa, func, entry)
        };
        if body.is_none() {
            failed.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let _ = done.send((index, instructions, body));
    }
}

struct InFlight<'a> {
    bound: Option<usize>,
    results: &'a std::sync::mpsc::Receiver<CompiledBuilt>,
    place: &'a mut dyn FnMut(CompiledBuilt),
    instructions: usize,
    pending: usize,
}

impl InFlight<'_> {
    fn drain(&mut self, needed: usize) {
        let Some(limit) = self
            .bound
            .filter(|&limit| self.instructions + needed > limit)
            .map(|limit| limit.saturating_sub(needed))
        else {
            return;
        };
        while self.pending > 0 && self.instructions > limit {
            let Ok(result) = self.results.recv() else { break };
            self.instructions -= result.1;
            self.pending -= 1;
            (self.place)(result);
        }
    }
}

/// Sends each built function to the workers through `work`, placing the results they finish
/// whenever the instructions in flight would exceed `bound`; `false` where a function fails to build.
fn feed_workers(
    mut build: impl Iterator<Item = Option<(usize, ir::Function, ir::Function)>>,
    bound: Option<usize>,
    work: std::sync::mpsc::SyncSender<(usize, ir::Function, ir::Function)>,
    done: std::sync::mpsc::Sender<CompiledBuilt>,
    results: &std::sync::mpsc::Receiver<CompiledBuilt>,
    failed: &std::sync::atomic::AtomicBool,
    place: &mut dyn FnMut(CompiledBuilt),
) -> bool {
    drop(done);
    let mut built_all = true;
    let mut flight = InFlight { bound, results, place, instructions: 0, pending: 0 };
    loop {
        flight.drain(1);
        let Some(built) = build.next() else { break };
        let Some((index, func, entry)) = built else {
            built_all = false;
            break;
        };
        let instructions = func.dfg.num_insts();
        flight.drain(instructions);
        if failed.load(std::sync::atomic::Ordering::Relaxed)
            || work.send((index, func, entry)).is_err()
        {
            break;
        }
        flight.instructions += instructions;
        flight.pending += 1;
    }
    drop(work);
    built_all
}

/// The compiled code of an entry `build_entry` built, which calls only through the table.
/// A memory base an x86-64 addressing mode can carry as its signed 32-bit
/// displacement.
#[quench_macros::test_visible]
pub(super) fn displacement_base(base: *mut u8) -> Option<i32> {
    i32::try_from(base as usize).ok()
}

/// The guard reservation of a direct memory binding.
pub(super) fn guarded_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)> {
    crate::compiled::lane_words::direct_memory_and_guard(vm, binding)?.1
}

/// The name namespace of compiled function bodies; their C entries use
/// `ENTRY_NAMESPACE`.
const FUNCTION_NAMESPACE: u32 = 0;

pub(super) const ENTRY_NAMESPACE: u32 = 1;

pub(super) fn function_name(index: usize) -> ir::UserExternalName {
    ir::UserExternalName::new(FUNCTION_NAMESPACE, index as u32)
}

/// A direct call in a function body, linked once bodies are placed.
pub(super) struct Call {
    /// The relocated field, from the start of the body.
    offset: usize,
    kind: quench_emit::codegen::binemit::Reloc,
    addend: i64,
    pub(super) callee: usize,
}

/// Point `call` in the body at `body` to the callee placed at `callee`; all
/// are offsets in one buffer, so the relative displacement is final.
pub(super) fn link(bytes: &mut [u8], body: usize, call: &Call, callee: usize) -> Option<()> {
    use quench_emit::codegen::binemit::Reloc;
    let site = body + call.offset;
    let displacement = callee as i64 - site as i64 + call.addend;
    match call.kind {
        Reloc::X86CallPCRel4 => {
            let field = i32::try_from(displacement).ok()?;
            bytes
                .get_mut(site..site + size_of::<i32>())?
                .copy_from_slice(&field.to_le_bytes());
        }
        Reloc::Arm64Call => {
            /// A BL immediate: a signed word displacement in the low bits.
            const IMMEDIATE_BITS: u32 = 26;
            const WORD_SHIFT: u32 = 2;
            let words = displacement >> WORD_SHIFT;
            let range = 1i64 << (IMMEDIATE_BITS - 1);
            if displacement & ((1 << WORD_SHIFT) - 1) != 0 || !(-range..range).contains(&words) {
                return None;
            }
            let field = bytes.get_mut(site..site + size_of::<u32>())?;
            let mask = (1u32 << IMMEDIATE_BITS) - 1;
            let instruction = u32::from_le_bytes(field.try_into().ok()?);
            let instruction = (instruction & !mask) | (words as u32 & mask);
            field.copy_from_slice(&instruction.to_le_bytes());
        }
        _ => return None,
    }
    Some(())
}
