//! Each function's instructions as the analysis and the emitter read them (`kinds`, `emit`): its
//! own, or with every call of a small leaf closure unfolded in place. A callee the analysis names
//! at a call is a Static fact of the closed program (`Val::Closure`), so its call folds
//! (`quench_runtime::bytecode::unfold`, the one unfolding every tier takes): its instructions run
//! in a window of registers above the caller's, its parameters and `this` the caller's values,
//! and the analysis solves them in the caller, with the caller's kinds (Futamura: the callee is
//! specialized to its call site). Bounded by `UNFOLD_BYTECODES` and to leaves, so it terminates.
use super::kinds::{Analysis, Val};
use quench_runtime::bytecode::unfold::{self, Body, Site};
use quench_runtime::bytecode::{
    ControlFlowLayout, FieldBase, FieldLookup, FieldSite, ImmediateLayout, ImmediateRole,
    Initialized, InitializedSlot, Op, Register, ResidualProgram, Traits, WideInstruction,
};
use quench_runtime::compile::aot_facts::truncated;
use quench_runtime::staged::{Allocation, InlineEmpty};

/// The longest callee unfolded, in bytecodes: the accessors and predicates whose call costs more
/// than their work (`tier_policy::Stitch::max_instructions`' bound for the b-jit stitcher).
const UNFOLD_BYTECODES: usize = 24;

/// The instructions and register count of every function.
pub(super) struct Bodies {
    code: Vec<Vec<WideInstruction>>,
    registers: Vec<u16>,
    /// Per function and instruction, whether every use of its integer value truncates (`aot_facts::truncated`).
    truncated: Vec<Vec<bool>>,
    /// Per function, the local slots initialized before every read (`bytecode::Initialized`), proven at the edge
    /// on its own instructions; an unfolding adds no local access (`unfold` declines a callee with locals), so
    /// the fact holds of its unfolded body too.
    initialized: Vec<Initialized>,
    /// Each empty object literal's site (function, pc), in program order: its class is the one past every function's
    /// at its index (`literal_class`), so a literal is an object of a class the analysis solves as a constructor's.
    literals: Vec<(u32, u32)>,
}

impl Bodies {
    /// The program's own instructions.
    pub(super) fn of(program: &ResidualProgram) -> Self {
        let functions = 0..program.function_count();
        let sites: Vec<FieldSite> = program.field_sites.iter().copied().collect();
        let code: Vec<Vec<WideInstruction>> = functions
            .clone()
            .map(|index| {
                let code: Vec<WideInstruction> = program.function(index).instructions().collect();
                match nested_reads(&code, &sites) {
                    Some(split) => relocate(&code, &split),
                    None => code,
                }
            })
            .collect();
        Self {
            literals: literals(&code),
            truncated: code.iter().map(|code| truncated(code)).collect(),
            initialized: functions
                .clone()
                .map(|index| {
                    program
                        .function(index)
                        .initialized_locals(&program.superinstructions)
                })
                .collect(),
            code,
            registers: functions
                .map(|index| program.function(index).registers)
                .collect(),
        }
    }

    pub(super) fn code(&self, function: u32) -> &[WideInstruction] {
        &self.code[function as usize]
    }

    /// Whether every use of the integer value the instruction at `pc` of `function` defines applies ToInt32.
    pub(super) fn truncated(&self, function: u32, pc: usize) -> bool {
        self.truncated[function as usize]
            .get(pc)
            .copied()
            .unwrap_or(false)
    }

    /// The definite-initialization fact of local `slot` of `function`, where it holds.
    pub(super) fn initialized(&self, function: u32, slot: u16) -> Option<InitializedSlot> {
        self.initialized[function as usize].slot(slot)
    }

    /// The class of the empty object literal the instruction at `pc` of `function` builds.
    pub(super) fn literal_class(&self, function: u32, pc: usize) -> Option<u32> {
        let at = self
            .literals
            .iter()
            .position(|site| *site == (function, pc as u32))?;
        Some((self.code.len() + at) as u32)
    }

    /// The classes of the program: a constructor's per function, then a literal's per site.
    pub(super) fn classes(&self) -> usize {
        self.code.len() + self.literals.len()
    }

    pub(super) fn registers(&self, function: u32) -> usize {
        usize::from(self.registers[function as usize])
    }

    /// These bodies with each call `analysis` names a small leaf closure at unfolded; `None` where no call unfolds.
    pub(super) fn unfolded(program: &ResidualProgram, analysis: &Analysis) -> Option<Self> {
        let mut bodies = Self::of(program);
        let mut any = false;
        for function in 0..program.function_count() as u32 {
            if let Some((code, registers)) = splice(program, analysis, function) {
                bodies.truncated[function as usize] = truncated(&code);
                bodies.code[function as usize] = code;
                bodies.registers[function as usize] = registers;
                any = true;
            }
        }
        bodies.literals = literals(&bodies.code);
        any.then_some(bodies)
    }
}

/// Each nested named read of `code` (`this.a.b`, one instruction over a `FieldSite`) as its two named reads, the
/// second from the register the first writes; `None` where `code` has none. A nested site is a fusion of the
/// interpreter's dispatch; the analysis reads each step's object, so it takes the steps the fusion stands for.
fn nested_reads(
    code: &[WideInstruction],
    sites: &[FieldSite],
) -> Option<Vec<Option<Vec<WideInstruction>>>> {
    let split: Vec<Option<Vec<WideInstruction>>> = code
        .iter()
        .map(|instruction| {
            if !quench_runtime::staged::reads_named_field(instruction.op()) {
                return None;
            }
            let Some(FieldLookup::Site(index)) = instruction.field_lookup() else {
                return None;
            };
            let site = sites.get(index)?;
            let ((first, first_cache), Some((second, second_cache)), None) =
                (site.first, site.second, site.sink)
            else {
                return None;
            };
            let target = instruction.result_register();
            Some(vec![
                WideInstruction::new(instruction.op(), target, site.base.0, first_cache, first),
                WideInstruction::new(
                    instruction.op(),
                    instruction.a(),
                    FieldBase::register(target).0,
                    second_cache,
                    second,
                ),
            ])
        })
        .collect();
    split.iter().any(Option::is_some).then_some(split)
}

/// The site (function, pc) of each empty object literal of `code`, in program order.
fn literals(code: &[Vec<WideInstruction>]) -> Vec<(u32, u32)> {
    code.iter()
        .enumerate()
        .flat_map(|(function, code)| {
            code.iter()
                .enumerate()
                .filter_map(move |(pc, instruction)| {
                    let (_, allocation) = Allocation::decode(*instruction, &[])?;
                    (allocation.inline_empty() == Some(InlineEmpty::Object))
                        .then_some((function as u32, pc as u32))
                })
        })
        .collect()
}

/// `function`'s instructions with its unfoldable calls unfolded, and its registers with their windows; `None` where none unfolds.
fn splice(
    program: &ResidualProgram,
    analysis: &Analysis,
    function: u32,
) -> Option<(Vec<WideInstruction>, u16)> {
    let kinds = analysis.functions.get(function as usize)?.as_ref()?;
    let code = analysis.bodies.code(function);
    if code
        .iter()
        .any(|instruction| instruction.op().control_flow_layout() == ControlFlowLayout::BranchTable)
    {
        return None;
    }
    let mut top = analysis.bodies.registers(function) as u16;
    let mut unfolded: Vec<Option<Vec<WideInstruction>>> = vec![None; code.len()];
    for (pc, instruction) in code.iter().enumerate() {
        let Some(state) = kinds.states.get(pc).and_then(Option::as_ref) else {
            continue;
        };
        if let Some((callee, site)) = call_site(analysis, function, state, *instruction, top) {
            let homes = unfold::parameter_homes(program.function(callee as usize));
            let callee_code = analysis.bodies.code(callee);
            let body = Body {
                code: callee_code,
                registers: analysis.bodies.registers(callee) as u16,
                homes: &homes,
            };
            if let Ok(done) = unfold::unfold(body, site) {
                top += done.registers;
                unfolded[pc] = Some(done.code);
            }
        }
    }
    unfolded
        .iter()
        .any(Option::is_some)
        .then(|| (relocate(code, &unfolded), top))
}

/// The callee and site of a call at which a small leaf closure unfolds.
fn call_site(
    analysis: &Analysis,
    function: u32,
    state: &[Val],
    instruction: WideInstruction,
    base: Register,
) -> Option<(u32, Site)> {
    if instruction.op() != Op::Call
        || instruction.result_flags() != 0
        || ImmediateLayout::direct_eval(instruction.imm())
    {
        return None;
    }
    let Val::Closure(callee) = state.get(usize::from(instruction.register_b()))? else {
        return None;
    };
    let receiver = state.get(usize::from(instruction.register_c()))?;
    leaf(analysis, function, *callee, receiver).then(|| {
        (
            *callee,
            Site {
                result: instruction.result_register(),
                this: instruction.register_c(),
                window: ImmediateLayout::call_window_base(instruction.imm()),
                argc: ImmediateLayout::argument_count(instruction.imm()),
                base,
            },
        )
    })
}

/// Whether `callee` unfolds into `function` with `receiver` its `this`: a leaf (it calls, constructs, allocates and
/// captures nothing, so it owns no objects and names no environment) of at most `UNFOLD_BYTECODES`, other than the
/// program's entry and `function` itself, whose `this`, where it reads it, is the receiver object (a sloppy callee binds
/// a primitive or `undefined` receiver otherwise; an arrow's is lexical).
fn leaf(analysis: &Analysis, function: u32, callee: u32, receiver: &Val) -> bool {
    let code = analysis.bodies.code(callee);
    let op_unfolds = |op: Op| {
        matches!(
            op,
            Op::LoadThis | Op::SetFieldStrict | Op::SetThisFieldStrict
        ) || op.traits().has(Traits::INLINABLE) && !matches!(op, Op::Call | Op::LoadCapture)
    };
    let reads_this = code.iter().any(|instruction| matches!(instruction.op(), Op::LoadThis | Op::SetThisField | Op::SetThisFieldStrict)
        || instruction.field_lookup().is_some_and(|lookup| matches!(lookup, quench_runtime::bytecode::FieldLookup::Atom { base, .. } if base == quench_runtime::bytecode::FieldBase::THIS)));
    callee != analysis.entry
        && callee != function
        && code.len() <= UNFOLD_BYTECODES
        && code.iter().all(|instruction| op_unfolds(instruction.op()))
        && (!reads_this || receiver.is_pointer())
}

/// `code` with each instruction `unfolded` names replaced by its unfolding, every jump target moved to where its
/// instruction now starts (an unfolding's local targets by where it starts).
fn relocate(
    code: &[WideInstruction],
    unfolded: &[Option<Vec<WideInstruction>>],
) -> Vec<WideInstruction> {
    let mut starts = Vec::with_capacity(code.len() + 1);
    let mut at = 0u32;
    for at_pc in unfolded {
        starts.push(at);
        at += at_pc.as_ref().map_or(1, |done| done.len() as u32);
    }
    starts.push(at);
    let retarget = |instruction: WideInstruction, target: &dyn Fn(u32) -> u32| match instruction
        .op()
        .immediate_role()
    {
        ImmediateRole::JumpTarget => WideInstruction::new(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            target(instruction.imm()),
        ),
        _ => instruction,
    };
    let mut out = Vec::with_capacity(at as usize);
    for (pc, instruction) in code.iter().enumerate() {
        match &unfolded[pc] {
            Some(done) => out.extend(
                done.iter()
                    .map(|inner| retarget(*inner, &|local| starts[pc] + local)),
            ),
            None => out.push(retarget(*instruction, &|target| starts[target as usize])),
        }
    }
    out
}
