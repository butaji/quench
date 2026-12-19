//! Wasm compile plans: a function's derived facts, the program analysis context, regions and memory arguments.

use super::*;
/// A step's successors: a branch's taken and fall-through paths.
const BRANCH_SUCCESSORS: usize = 2;

/// A function's derived compilation facts.
pub struct Plan {
    pub(super) params: Vec<quench_runtime::WasmType>,
    pub(super) result: Option<quench_runtime::WasmType>,
    /// Per instruction, `None` when unreachable, else the denotation's operand
    /// fact: `c` for vector memory accesses (effective address), `b` otherwise
    /// (a moved value's kind, a global's binding, an import reference). The
    /// full register states exist only while planning.
    pub(super) operands: Vec<Option<Slot>>,
    /// Per instruction, the second binding slot of a table copy or segment init (`TableOp::bindings`).
    pub(super) seconds: Box<[(u32, Slot)]>,
    /// Per instruction, the registers its state holds as references (`wasm_roots`).
    pub(super) references: Box<[(u32, Box<[Register]>)]>,
    /// Per instruction, the operand registers of an allocating GC step (`allocating_reads`) with their kinds.
    pub(super) gc_reads: Box<[(u32, Box<[(Register, Kind)]>)]>,
    /// The frame's registers: a local is the register past them (`local_register`).
    pub(super) registers: u16,
    /// Per instruction, the catch a raise there enters (`wasm_catch::catch_frame`).
    pub(super) catches: Box<[(u32, wasm_catch::Catch)]>,
}

impl Plan {
    /// The plan as its callers see it: only the function being compiled
    /// holds its per-instruction facts.
    pub(super) fn interface(&self) -> Self {
        Self {
            params: self.params.clone(),
            result: self.result,
            operands: Vec::new(),
            seconds: Box::default(),
            references: Box::default(),
            gc_reads: Box::default(),
            registers: self.registers,
            catches: Box::default(),
        }
    }

    pub(super) fn reachable(&self, pc: usize) -> bool {
        self.operands[pc].is_some()
    }

    /// The selected operand fact of reachable instruction `pc`.
    pub(super) fn operand(&self, pc: usize) -> Slot {
        self.operands[pc].expect("reachable")
    }

    pub(super) fn second(&self, pc: usize) -> Option<Slot> {
        sparse_find(&self.seconds, pc).copied()
    }

    pub(super) fn references(&self, pc: usize) -> &[Register] {
        sparse_find(&self.references, pc).map_or(&[], Box::as_ref)
    }

    pub(super) fn gc_reads(&self, pc: usize) -> &[(Register, Kind)] {
        sparse_find(&self.gc_reads, pc).map_or(&[], Box::as_ref)
    }

    pub(super) fn catch_at(&self, pc: usize) -> Option<wasm_catch::Catch> {
        sparse_find(&self.catches, pc).copied()
    }
}

pub(super) fn sparse_find<T>(entries: &[(u32, T)], pc: usize) -> Option<&T> {
    if entries.is_empty() {
        return None;
    }
    let key = u32::try_from(pc).ok()?;
    let idx = entries.binary_search_by_key(&key, |&(entry_pc, _)| entry_pc).ok()?;
    Some(&entries[idx].1)
}

pub(super) fn successors(
    function: &Function,
    pc: usize,
    instruction: WideInstruction,
) -> Vec<usize> {
    let mut successors = Vec::with_capacity(BRANCH_SUCCESSORS);
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |successor| {
        if successor < function.code.len() {
            successors.push(successor);
        }
    });
    successors
}

/// The analysis context shared by every function of a program.
pub(super) struct Analysis<'a> {
    pub(super) vm: &'a Vm,
    pub(super) program: ProgramId,
    pub(super) code: &'a ResidualProgram,
    pub(super) env: Value,
    /// Whether imported calls may compile: a callee may grow memory, which
    /// moves an unguarded memory's bytes.
    pub(super) callouts: bool,
    /// `unreachable` is enabled only for a bounded, explicitly selected root
    /// experiment until its compile-time memory cost is measured.
    pub(super) experimental_root_compilation: bool,
    /// A root-only function may call out only while callouts are safe for its
    /// current memory view. A VM callee can grow unguarded memory.
    pub(super) root_only: bool,
    /// Rejection reasons exist only for explicit diagnostic runs.
    pub(super) compile_rejections: Option<&'a std::cell::RefCell<Vec<Option<String>>>>,
    /// Whether bodies unroll their innermost loops (`program_unrolls`), decided once the
    /// plans have read every record and before any body is built.
    pub(super) unrolls: bool,
    /// The defined functions that may grow the memory (`wasm_growth`); empty until the module's
    /// memory is known, and a function past its bound is taken to grow it.
    pub(super) grows_memory: quench_runtime::bitset::BitSet,
    /// The module's binding types by environment slot where the plan has no instance (an image's), which
    /// the plan then reads in place of `env`'s cells (`binding`).
    pub(super) declared: Option<&'a [quench_runtime::WasmBindingType]>,
}

impl<'a> Analysis<'a> {
    /// The plan of program `program` (`code`) over the instance environment `env`: callouts compile, no
    /// root experiment, no diagnostics, no unrolling, growth unknown, bindings read from `env`.
    #[quench_macros::test_visible]
    pub(super) fn new(
        vm: &'a Vm,
        program: ProgramId,
        code: &'a ResidualProgram,
        env: Value,
    ) -> Self {
        Self {
            vm,
            program,
            code,
            env,
            callouts: true,
            experimental_root_compilation: false,
            root_only: false,
            compile_rejections: None,
            unrolls: false,
            grows_memory: quench_runtime::bitset::BitSet::default(),
            declared: None,
        }
    }
}

/// Checks the lane fields of `instruction` fit, only a return leaves the frame, and the memory
/// register is read only by the steps that name a memory.
pub(super) fn wasm_step_admitted(
    function: &Function,
    instruction: WideInstruction,
    step: Step,
    memory_register: Option<Register>,
) -> Option<()> {
    let fits = crate::compiled::lane_words::fields_fit_in_lane(instruction, function);
    let leaves = instruction.returns_from_frame() && !step.returns();
    let reads = memory_register.is_some_and(|register| {
        !step.reads_memory() && reads_register(instruction, register, step)
    });
    (fits && !leaves && !reads).then_some(())
}

/// Whether `instruction` reads `register` through a field `step` does not leave unread.
fn reads_register(instruction: WideInstruction, register: Register, step: Step) -> bool {
    let op = instruction.op();
    quench_runtime::bytecode::InstructionField::ALL
        .iter()
        .any(|field| {
            op.field_layout(*field).reads_register()
                && Register::from_raw(instruction.field_value(*field)) == register
                && !step.leaves_unread(*field)
        })
}

/// Disjoint state compiled code accesses: an access to one never aliases an
/// access to another, so loads of one survive stores to the other.
#[derive(Clone, Copy, Debug)]
pub(super) enum Region {
    /// The instance's linear memory.
    LinearMemory,
    /// Global values, which live in heap cells.
    Globals,
}

impl Region {
    pub(super) const ALL: [Self; 2] = [Self::LinearMemory, Self::Globals];
    pub(super) const COUNT: usize = Self::ALL.len();
}

/// Flags of a load of context state fixed for the whole call (the stack
/// limit, the callout, global addresses): it may be reused and hoisted.
pub(super) fn invariant() -> MemFlagsData {
    MemFlagsData::trusted().with_readonly().with_can_move()
}

/// The memory facts a compiled call passes after the context: the base
/// unless the program fixes it as a constant, and the length unless the
/// guard bounds accesses. One program's functions share them.
#[derive(Clone, Copy)]
#[quench_macros::test_visible]
pub(super) struct MemoryArguments {
    pub(super) base: bool,
    pub(super) length: bool,
}

impl MemoryArguments {
    #[inline]
    pub(super) fn of(fixed_base: Option<i32>, guarded: bool) -> Self {
        Self {
            base: fixed_base.is_none(),
            length: !guarded,
        }
    }

    /// Arguments of every direct or table-bound entry, in body ABI order.
    pub(super) fn arguments(
        self,
        context: ir::Value,
        base: ir::Value,
        length: ir::Value,
        inputs: impl IntoIterator<Item = ir::Value>,
    ) -> Vec<ir::Value> {
        std::iter::once(context)
            .chain(self.select(base, length))
            .chain(inputs)
            .collect()
    }

    /// The passed ones of `base` and `length`, in parameter order.
    pub(super) fn select(
        self,
        base: ir::Value,
        length: ir::Value,
    ) -> impl Iterator<Item = ir::Value> {
        [self.base.then_some(base), self.length.then_some(length)]
            .into_iter()
            .flatten()
    }

    pub(super) fn count(self) -> usize {
        usize::from(self.base) + usize::from(self.length)
    }
}

/// The calling convention of compiled Wasm bodies and of the calls between them. `Tail` makes a
/// flagged call a true tail call (`return_call` / `return_call_indirect`, which Cranelift allows
/// only between functions of one convention that supports tail calls). The entry trampoline
/// (`build_entry`) keeps the default convention and calls its body with this one; the callouts
/// into the VM keep the default, as they call Rust. With `unwind_info` on (the u-jit's setting),
/// `Tail` saves the SystemV callee-saved registers, so a SystemV caller of a body is unaffected.
pub(super) const BODY_CALL_CONV: quench_emit::codegen::isa::CallConv =
    quench_emit::codegen::isa::CallConv::Tail;

/// The internal signature of a compiled function: the context, the memory
/// arguments, then the Wasm parameters.
pub(super) fn internal_signature(
    memory: MemoryArguments,
    plan_params: &[quench_runtime::WasmType],
    result: Option<quench_runtime::WasmType>,
    call_conv: quench_emit::codegen::isa::CallConv,
) -> Signature {
    let params = (0..1 + memory.count())
        .map(|_| types::I64)
        .chain(
            plan_params
                .iter()
                .map(|ty| Kind::of(*ty).expect("planned").ir()),
        )
        .collect::<Vec<_>>();
    let returns = std::iter::once(types::I64)
        .chain(result.map(|ty| Kind::of(ty).expect("planned").ir()))
        .collect::<Vec<_>>();
    quench_emit::call_signature::typed_signature(call_conv, &params, &returns)
}
