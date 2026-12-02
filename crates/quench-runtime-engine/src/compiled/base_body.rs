//! A function's BaseJIT body (`--b-jit`): the whole function stitched from stencils
//! (`base_region::function`) and published as a lane body, so the tier prologue enters it and
//! its leaves resume the interpreter as a Cranelift body's do (`body_entry_in_lane`,
//! `LaneExit`). A call site that recorded a stable callee calls its entry cell (the direct row,
//! the callee's descriptor owned by the method like a Cranelift body's `direct`), any other call
//! takes the helper row, and an instruction with no row leaves the body at its PC.

use super::admission::{Refusal, refuse};
use super::base_region::callees::{Callees, InlineBody};
use super::base_region::function::{Body, BodySpec, ClassProto, build_body};
use super::base_region::{Known, RealmProof, SymbolSite};
use super::lane_facts::bind_callees;
use super::lane_region::StableFacts;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Atom, FieldLookup, Register, WideInstruction};
#[cfg_attr(not(feature = "jit"), allow(unused_imports))]
use quench_runtime::code_dependencies::{InstanceofFact, Invalidation};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::typed_ir::Type;
use quench_runtime::vm::global_facts::GlobalTable;

/// The types an entry's parameters hold, by register: the types the body's entry rows assume (a parameter
/// that is neither an int32 nor a Number is `Type::immediate`'s own type, which no unboxed row accepts).
fn observed(parameters: &[Value]) -> Vec<Type> {
    parameters
        .iter()
        .map(|value| Type::immediate(*value))
        .collect()
}

/// Whether `code` indexes a register an entry's parameter holds a typed array in: a body has no row of a typed
/// element (its loop regions do), so its first access of one would leave, and every entry after it.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite]
// Why: checks rows by hand for ElementRead and ElementWrite to see whether a base is a typed entry parameter.
// Delete by: an element access query on the staged row (staged/element_rows.rs) answers which base is typed, so this scan goes.
fn indexes_typed_parameter(code: &[WideInstruction], is_typed: impl Fn(Register) -> bool) -> bool {
    // merge: kept HEAD: decoded_completed sees a result-flagged element access that `Operation::of` declines.
    code.iter().any(
        |instruction| match crate::compiled::decoded_completed(instruction) {
            Some(quench_runtime::staged::Operation::ElementRead { base, .. }) => is_typed(base),
            Some(quench_runtime::staged::Operation::ElementWrite { base, .. }) => is_typed(base),
            // A frame local's base (`ElementReadOperand`) is no register an entry parameter holds.
            _ => false,
        },
    )
}

/// The PCs a previous body left at: its rows there take the general (tagged) semantics.
/// A loop's interpreter kernel, run on the loop's entry edge (`LaneHelper::KernelStep`, `base_region::kernel_entries`): the
/// record at `call_pc`, the loop's head, runs its kernel (`loop_kernel::enter_kernel`) over the running activation's
/// registers, as the interpreter's head does, and the body's rows continue the loop from where it left them. A body
/// running as a native callee runs it in its own frame, which the helper makes the context's
/// (`native_frames::in_innermost_frame`), as every helper of a native callee does. A head the kernel stood down from,
/// and a body running as a frameless leaf (whose records are its caller's), runs nothing here: the rows run the loop.
pub(super) unsafe extern "C" fn kernel_step_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    let cx = context as usize as *mut quench_runtime::vm::engine_types::LaneContext;
    // SAFETY: the payload holds the running lane context, live while the body runs.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return super::LANE_CALL_COMPLETED;
    }
    crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's records and registers are the running activation's (`in_innermost_frame`), and its
        // view holds `call_pc`.
        let ip = unsafe { (*cx).base.add(call_pc as usize) };
        // SAFETY: the kernel runs over the frame's registers, which the chain spilled the pinned ones to.
        let ran = unsafe { crate::dispatch_fast::loop_kernel::kernel_at(ip) }.is_some_and(
            |kernel| unsafe {
                crate::dispatch_fast::loop_kernel::enter_kernel(kernel, cx, (*cx).registers, ip)
            },
        );
        // A run wrote the registers the loop writes, whose values the body's pins and int proofs did not see: the
        // interpreter continues at the head from the frame as the kernel left it (a missed step's leave, which spills
        // nothing), where the loop's test now fails, as the interpreter's own head goes on after its kernel.
        if ran {
            super::LANE_CALL_MISSED
        } else {
            super::LANE_CALL_COMPLETED
        }
    })
}

/// The `LoadConst` record at `call_pc` of the running body (`LaneHelper::ConstantStep`): the running program's constant as
/// the VM materialized it (`ProgramStore::constant`), written to the record's register. `LANE_CALL_MISSED` for any other
/// record, which nothing ran for. A body running as a native callee runs it in its own frame (`in_innermost_frame`).
// HAND-WRITTEN [Meaning LoadConst]
// Why: checks by hand that the call row is a LoadConst with no result flags, then fetches the constant word itself.
// Delete by: the staged LoadConst row should run its own step for the call, so this helper only forwards the row result.
pub(super) unsafe extern "C" fn constant_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    let cx = context as usize as *mut quench_runtime::vm::engine_types::LaneContext;
    crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's program, records and registers are the running activation's (`in_innermost_frame`).
        let (code, program, registers) = unsafe { (&*(*cx).code, (*cx).program, (*cx).registers) };
        let body = code.function(crate::dispatch_fast::running_function_in_lane(cx) as usize);
        let instruction = body.widened(body.code[call_pc as usize]);
        let loaded = quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::LoadConst,
        ) && instruction.result_flags() == 0;
        // SAFETY: the VM is the running lane's.
        match loaded
            .then(|| {
                unsafe { &*(*cx).vm }
                    .programs
                    .constant(program, instruction.constant_index())
            })
            .flatten()
        {
            Some(value) => {
                registers.set(instruction.result_register(), value);
                super::LANE_CALL_COMPLETED
            }
            None => super::LANE_CALL_MISSED,
        }
    })
}

/// The `throw` at `call_pc` of the running body (`LaneHelper::ThrowStep`): the error of the value in its register
/// (`Vm::thrown_error`), raised where the record runs (`in_place_in_lane` stashes it for the general path, which the row
/// then leaves to at the record); `LANE_CALL_MISSED` always, as for any raise.
// HAND-WRITTEN [Operation Throw]
// Why: decodes the Throw operation by hand from the call pc to raise the thrown source for the lane.
// Delete by: decode the Throw row from the instruction with Operation decode and run its staged step, leaving this helper to forward.
pub(super) unsafe extern "C" fn throw_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    use quench_runtime::vm::engine_types::LaneContext;
    let cx = context as usize as *mut LaneContext;
    crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's records are the running activation's (`in_innermost_frame`).
        let body = unsafe { &*(*cx).code }
            .function(crate::dispatch_fast::running_function_in_lane(cx) as usize);
        let instruction = body.widened(body.code[call_pc as usize]).without_return();
        if let Some(quench_runtime::staged::Operation::Throw { source }) =
            super::decoded(instruction)
        {
            // SAFETY: the running lane's context and a record of its body.
            let (value, ip) = unsafe {
                (
                    (*cx).registers.get(source),
                    (*cx).base.add(call_pc as usize),
                )
            };
            crate::dispatch_fast::in_place_in_lane(cx, ip, |vm, _| {
                Err::<(), _>(vm.thrown_error(value))
            });
        }
        super::LANE_CALL_MISSED
    })
}

/// The element define of an array literal at `call_pc` of the running body (`LaneHelper::DefineElementStep`): the value
/// into the fresh dense array at its index (`Vm::define_literal_element`), which runs no guest code; where the array is
/// no such array, the general step.
// HAND-WRITTEN [Operation DefineElement]
// Why: decodes the DefineElement literal row by hand to write the array element from the lane context.
// Delete by: the staged DefineElement row should decode and run itself, so this helper only forwards the call result.
pub(super) unsafe extern "C" fn define_element_step(
    vm: u64,
    residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    use quench_runtime::vm::engine_types::LaneContext;
    let cx = context as usize as *mut LaneContext;
    let defined = crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's records are the running activation's (`in_innermost_frame`).
        let body = unsafe { &*(*cx).code }
            .function(crate::dispatch_fast::running_function_in_lane(cx) as usize);
        let Some(quench_runtime::staged::Operation::DefineElement {
            array,
            index,
            value,
        }) = quench_runtime::staged::Operation::<(), ()>::decode_literal(
            body.widened(body.code[call_pc as usize]).without_return(),
            (),
        )
        else {
            return super::LANE_CALL_MISSED;
        };
        // SAFETY: the running lane's context.
        let (r, vm) = unsafe { ((*cx).registers, &mut *(*cx).vm) };
        if vm.define_literal_element(r.get(array), index as usize, r.get(value)) {
            super::LANE_CALL_COMPLETED
        } else {
            super::LANE_CALL_MISSED
        }
    });
    if defined == super::LANE_CALL_COMPLETED {
        return defined;
    }
    // SAFETY: the caller's contract, which the general step shares.
    unsafe { crate::dispatch_fast::body_general_step(vm, residual, context, call_pc) }
}

/// The staged call-out of the record at `call_pc` of the running body (`LaneHelper::CallOutStep`), made by the VM in place
/// over the running frame (`dispatch_fast::vm_operation_step`). Beside lane activations the call-out's owner would be the
/// caller's frame, so the general step makes the activations frames first.
pub(super) unsafe extern "C" fn call_out_step(
    vm: u64,
    residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    let cx = context as usize as *mut quench_runtime::vm::engine_types::LaneContext;
    // SAFETY: the running lane's context; the caller's contract, which both steps share.
    unsafe {
        if (*(*cx).vm).lane_stack.has_frames() {
            crate::dispatch_fast::body_general_step(vm, residual, context, call_pc)
        } else {
            crate::dispatch_fast::vm_operation_step(vm, residual, context, call_pc)
        }
    }
}

/// The value the allocating record at `call_pc` of the running body defines (`LaneHelper::AllocationStep`: an array,
/// constant array, template or string concatenation, `staged::Allocation`), made by the lane's allocator into its
/// destination (`dispatch_fast::lane_allocate_step`); where the allocator declines before any effect, the general step.
pub(super) unsafe extern "C" fn allocation_step(
    vm: u64,
    residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    // SAFETY: the caller's contract, which both steps share.
    match unsafe { crate::dispatch_fast::lane_allocate_step(vm, residual, context, call_pc) } {
        super::LANE_CALL_MISSED => unsafe {
            crate::dispatch_fast::body_general_step(vm, residual, context, call_pc)
        },
        status => status,
    }
}

/// The closure the `MakeClosure` record at `call_pc` of the running body makes (`LaneHelper::ClosureStep`), over the binding
/// environment its frame captures (`Vm::owner_closure`), written to the record's destination; `LANE_CALL_MISSED` for any
/// other record, or where it raised (the error stashed for the general path). Making a closure runs no guest code, so the
/// body goes on in place. A lane activation's closure is its window's environment (`window_environment`), which the
/// general step's frames make for now.
pub(super) unsafe extern "C" fn closure_step(
    vm: u64,
    residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    use quench_runtime::vm::engine_types::LaneContext;
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the running lane's context.
    if unsafe { &*(*cx).vm }.lane_stack.has_frames() {
        return unsafe {
            crate::dispatch_fast::vm_steps::body_general_step(vm, residual, context, call_pc)
        };
    }
    let status = crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's records are the running activation's (`in_innermost_frame`).
        let body = unsafe { &*(*cx).code }
            .function(crate::dispatch_fast::running_function_in_lane(cx) as usize);
        let instruction = body.widened(body.code[call_pc as usize]).without_return();
        let Some((destination, quench_runtime::staged::Allocation::Closure { function })) =
            quench_runtime::staged::Allocation::decode(instruction, &[])
        else {
            return super::LANE_CALL_MISSED;
        };
        // SAFETY: the running lane's context and a record of its body.
        let (ip, frame) = unsafe { ((*cx).base.add(call_pc as usize), (*cx).frame()) };
        let made = crate::dispatch_fast::in_place_in_lane(cx, ip, |vm, code| {
            vm.owner_closure(
                code,
                quench_runtime::vm::var_owner::VarOwner::Frame(frame),
                function,
                call_pc as usize + 1,
            )
        });
        let Some(closure) = made else {
            return super::LANE_CALL_MISSED;
        };
        // The owner's captured locals moved into its environment: the capture caches that named the old slots go.
        crate::dispatch_fast::handler_edges::drop_environment_caches(cx);
        // SAFETY: no guest code ran, so the lane's register file is the activation's still.
        unsafe { (*cx).registers }.set(destination, closure);
        super::LANE_CALL_COMPLETED
    });
    unsafe {
        crate::dispatch_fast::refresh_body_bases(context);
        crate::dispatch_fast::refresh_region_bases_of(context)
    };
    status
}

/// The value step at `call_pc` of the running body (`LaneHelper::ValueStep`: a `Binary`, `Unary` or comparison jump over
/// registers and constants), made by the VM's operator on their values over the running registers, a frame's or an
/// activation's (`value_steps::activation_value_step`), as that step answers; `LANE_CALL_MISSED` for any other record.
pub(super) unsafe extern "C" fn value_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    let cx = context as usize as *mut quench_runtime::vm::engine_types::LaneContext;
    // A comparison jump a pure decision settles runs no guest code and moves nothing, as the general step's first test.
    // SAFETY: the running lane's context.
    if let Some(status) =
        unsafe { crate::dispatch_fast::vm_steps::decided_compare_jump(cx, call_pc) }
    {
        return status;
    }
    let status = crate::dispatch_fast::native_frames::in_innermost_frame(cx, || {
        // SAFETY: the context's records are the running activation's (`in_innermost_frame`).
        let body = unsafe { &*(*cx).code }
            .function(crate::dispatch_fast::running_function_in_lane(cx) as usize);
        let record = body.widened(body.code[call_pc as usize]);
        // SAFETY: the running lane's context, and `record` the record at `call_pc`.
        unsafe { crate::dispatch_fast::value_steps::activation_value_step(cx, call_pc, record) }
            .unwrap_or(super::LANE_CALL_MISSED)
    });
    // SAFETY: the running lane's; the operator may have run guest code, which allocates.
    unsafe {
        crate::dispatch_fast::refresh_body_bases(context);
        crate::dispatch_fast::refresh_region_bases_of(context)
    };
    status
}

/// Whether a loop of `code` has an interpreter kernel (`LoopKernel::recurrence`) that `cheaper`
/// says runs it in fewer instructions than the tier asking: its back jump lands before it, on a
/// header whose loop the kernel takes.
// HAND-WRITTEN [Operation Jump]
// Why: scans rows for a backward Jump by hand and asks the loop kernel for a recurrence to pick the loop tier.
// Delete by: a loop query on the staged Jump row, routed through the tier model pick, should decide whether the kernel is cheaper.
pub(super) fn kernel_loop(
    code: &[WideInstruction],
    constants: &[Value],
    function: &quench_runtime::bytecode::Function,
    live: Option<&RegisterMasks>,
    cheaper: impl Fn(&crate::dispatch_fast::loop_kernel::recur::Recurrence) -> bool,
) -> bool {
    code.iter().enumerate().any(|(backedge, jump)| {
        matches!(
            quench_runtime::staged::Operation::<(), ()>::decode(
                *jump,
                quench_runtime::staged::DecodeContext::EMPTY
            ),
            Some(quench_runtime::staged::Operation::Jump)
        ) && (jump.jump_target() as usize) < backedge
            && crate::dispatch_fast::loop_kernel::LoopKernel::recurrence(
                code,
                constants,
                function,
                (jump.jump_target() as usize, backedge),
                live,
            )
            .is_some_and(|recurrence| cheaper(&recurrence))
    })
}

fn widened(generic: &[LaneExit]) -> Vec<usize> {
    generic
        .iter()
        .filter_map(|exit| match exit {
            LaneExit::At(pc) => Some(*pc),
            _ => None,
        })
        .collect()
}
mod lane_methods;
pub use lane_methods::{CompiledBaseBodyVm, LaneMethodOps2, LaneMethodOps3};

/// A function's base body built for an AOT image (`aot_image::base`): no profile and no folded fact, its
/// calls direct only where the closed world proves their callee (`Callees::proven`), so the run-time
/// addresses it names are its helpers' and its call records', as symbols (`LaneHelpers::Ahead`).
pub(crate) struct ImageBody {
    pub(crate) code: Vec<u8>,
    pub(crate) symbols: Box<[SymbolSite]>,
    /// The code offset of each PC's first row, ascending by PC (`Body::entries`).
    pub(crate) entries: Box<[(u32, usize)]>,
    /// The PCs that take the generic row (`Body::generic`).
    pub(crate) generic: Box<[u32]>,
    /// Each direct call's site PC, proven callee and the record its row reads as planned (`Body::records`).
    pub(crate) calls: Box<[(u32, u32, quench_bjit::call_record::CallRecord)]>,
    /// The registers past the function's own its rows reach (`Body::scratch`), which a publication sizes its frame for.
    pub(crate) scratch: usize,
}

/// The base body of `function` for an AOT image, over the program and its closed-world `facts`.
// HAND-WRITTEN [Meaning BranchTable]
// Why: matches the BranchTable meaning and the base row cover by hand to reject Wasm opcodes that have no base row.
// Delete by: a planned query on the staged BranchTable row should answer coverage, so this per-opcode check in the image builder goes.
pub(crate) fn image_body(program: &ResidualProgram, function: u32) -> Result<ImageBody, String> {
    let _focus = quench_runtime::fallback::focus(program, function, 0);
    let body = program
        .function_get(function as usize)
        .ok_or("no such function")?;
    let code: Vec<WideInstruction> = body.instructions().collect();
    // A dense int `switch` lowers to a `WasmBranchTable`, which the base body plans as a compare tree
    // (`Step::Switch`); every other Wasm opcode is the Wasm tiers'.
    let planned = |instruction: &WideInstruction| {
        quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::BranchTable,
        ) || super::base_region::covers(std::slice::from_ref(instruction))
    };
    if let Some(wasm) = code.iter().find(|instruction| !planned(instruction)) {
        return Err(format!(
            "function {function}: the wasm instruction {:?} has no base row",
            wasm.op()
        ));
    }
    // The base body takes no proven call: its direct rows' image records are not wired (see
    // `image_calls`), and the lane body inlines the calls it proves itself. The base body is the
    // lane body's join target, which needs no call of its own.
    let callees = Callees::default();
    let (length, live) = (code.len(), program.shared_register_root_masks(function));
    let reason = if length == 0 {
        "an empty function"
    } else {
        "no liveness masks"
    };
    let region = LoopRegion::of_whole_function(code, &[], live).ok_or_else(|| {
        format!("function {function} ({length} instructions) has no base span: {reason}")
    })?;
    // An image names no heap value by its address: its constant loads take the immediates alone (`undefined`, `null`, a
    // boolean, a Number), and any other constant is the deleted marker, which no constant row takes (`value_row`).
    let constants: Vec<Value> = program
        .constants
        .iter()
        .map(|constant| super::facts::immediate(constant).unwrap_or(Value::DELETED))
        .collect();
    let known = Known {
        program,
        stitch: &super::tier_policy::STATIC_ROWS.stitch,
        stores: None,
        reads: None,
        adds: None,
        names: None,
        invalidation: None,
        constants: &constants,
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: None,
        globals: None,
        classes: &[],
        shapes: &[],
    };
    let spec = BodySpec {
        function,
        registers: body.registers,
        known,
        realm: None,
        widened: &[],
        seen: &[],
        kinds: &[],
        typed: &[],
    };
    // SAFETY: a proven callee names no entry cell (its record is the image's, `Callees::proven`).
    let built = unsafe { build_body(&region, &spec, &callees, LaneHelpers::Ahead) }?;
    let calls = image_calls(&built)?;
    Ok(ImageBody {
        scratch: built.scratch,
        code: built.code,
        symbols: built.symbols,
        entries: built.entries,
        generic: built.generic,
        calls,
    })
}

/// Each direct row's record with its site and callee: the rows' `Symbol::CallRecord`s in code order are
/// the records in row order (`Body::records`; an image body has no builtin row, whose record names none).
fn image_calls(
    built: &Body,
) -> Result<Box<[(u32, u32, quench_bjit::call_record::CallRecord)]>, String> {
    if !built.records.is_empty() {
        return Err("a base body planned a direct row".into());
    }
    Ok(Box::default())
}

#[cfg(test)]
#[path = "base_body/tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "base_body/forms.rs"]
pub(crate) mod forms;
