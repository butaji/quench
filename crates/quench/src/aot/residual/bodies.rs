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
    ConstructArguments, ControlFlowLayout, FieldBase, FieldLookup, FieldSite, ImmediateLayout,
    ImmediateRole, Initialized, InitializedSlot, Op, Register, ResidualProgram, Traits,
    WideInstruction,
};
use quench_runtime::compile::aot_facts::truncated;
use quench_runtime::staged::{Allocation, InlineEmpty, Operation};

/// The longest callee unfolded, in bytecodes: the accessors and predicates whose call costs more
/// than their work (`tier_policy::Stitch::max_instructions`' bound for the b-jit stitcher).
const UNFOLD_BYTECODES: usize = 24;

/// The instructions and register count of every function.
#[derive(Clone)]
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
    /// The program function each function is: itself, or for a specialized copy past the program's own, the one
    /// it copies (`Specialized`).
    origin: Vec<u32>,
    /// The specialized copies: each call site (caller, pc) whose callee runs as its own copy, the function past the
    /// program's own at its index; the copies of the closures they make follow.
    clones: Vec<Specialized>,
    /// The program's own functions.
    own: usize,
}

/// A call site whose arguments' kinds differ from the callee's other calls' (`kinds::Out::splits`): the callee
/// runs there as a copy of its own, specialized to the site's kinds (Futamura: one residual per Static input),
/// rather than one function whose parameters join to no kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Specialized {
    pub(super) caller: u32,
    pub(super) pc: u32,
    pub(super) callee: u32,
}

impl Bodies {
    /// The program's own instructions, and a copy of a callee per site of `clones`, with a copy of each closure the
    /// copy makes (a class a maker builds is the maker's own: each copy makes its own, `copied`).
    pub(super) fn of(program: &ResidualProgram, clones: &[Specialized]) -> Self {
        let own = program.function_count();
        let sites: Vec<FieldSite> = program.field_sites.iter().copied().collect();
        let body = |index: u32| {
            let code: Vec<WideInstruction> =
                program.function(index as usize).instructions().collect();
            let code = match nested_reads(&code, &sites) {
                Some(split) => relocate(&code, &split),
                None => code,
            };
            threaded(code)
        };
        let mut origin: Vec<u32> = (0..own as u32)
            .chain(clones.iter().map(|clone| clone.callee))
            .collect();
        let mut code: Vec<Vec<WideInstruction>> = origin.iter().map(|index| body(*index)).collect();
        let mut at = own;
        while at < code.len() {
            copied(&mut code[at], &mut origin);
            code.resize_with(origin.len(), Vec::new);
            for copy in at + 1..origin.len() {
                if code[copy].is_empty() {
                    code[copy] = body(origin[copy]);
                }
            }
            at += 1;
        }
        let functions = origin.iter().map(|index| *index as usize);
        Self {
            origin: origin.clone(),
            clones: clones.to_vec(),
            own,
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

    /// The functions: the program's own, then the copies.
    pub(super) fn count(&self) -> usize {
        self.code.len()
    }

    /// The program function `function` is (itself, or the one a copy copies).
    pub(super) fn origin(&self, function: u32) -> usize {
        self.origin[function as usize] as usize
    }

    /// The function a call at (`caller`, `pc`) of `callee` runs: the site's copy where it has one.
    pub(super) fn callee(&self, caller: u32, pc: usize, callee: u32) -> u32 {
        self.clones
            .iter()
            .position(|clone| {
                (clone.caller, clone.pc as usize, clone.callee) == (caller, pc, callee)
            })
            .map_or(callee, |at| (self.own + at) as u32)
    }

    /// Whether `function` may run as a copy of its own (`Specialized`): it captures nothing, so a copy needs no
    /// environment but its own, and it catches nothing. A closure it makes is copied with it (`copied`).
    pub(super) fn specializable(&self, program: &ResidualProgram, function: u32) -> bool {
        program.function(self.origin(function)).handlers.is_empty()
            && self.code(function).iter().all(|instruction| {
                let traits = instruction.op().traits();
                !traits.has(Traits::CAPTURE_LOAD)
                    && !traits.has(Traits::CAPTURE_STORE)
                    && !traits.has(Traits::ENV_LOCAL_ACCESS)
            })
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

    /// `analysis`'s bodies with each capture read of a binding every store fills with one int32 constant (the
    /// environment's kind, joined over every store, is that one value) as the load of the constant
    /// (`unfold::constant_capture`): fact elimination, so the read costs nothing and a small method that reads a
    /// module's constants is a leaf that unfolds (`leaf`). A constant the table lacks (`~4`) joins it. `None` where no
    /// read folds.
    pub(super) fn folded(program: &mut ResidualProgram, analysis: &Analysis) -> Option<Self> {
        let mut bodies = analysis.bodies.clone();
        let mut any = false;
        for function in 0..bodies.code.len() {
            for pc in 0..bodies.code[function].len() {
                let instruction = bodies.code[function][pc];
                if !instruction.op().traits().has(Traits::CAPTURE_LOAD) {
                    continue;
                }
                let scopes = super::heap::scopes(
                    &analysis.facts,
                    function as u32,
                    instruction.capture_depth(),
                );
                let kind = scopes.last().and_then(|scope| {
                    analysis
                        .facts
                        .env
                        .get(*scope as usize)?
                        .get(usize::from(instruction.capture_slot()))
                });
                let Some(Val::Int(range)) = kind else {
                    continue;
                };
                if range.min != range.max {
                    continue;
                }
                if let Some(folded) = program
                    .number_constant(range.min as f64)
                    .and_then(|at| unfold::constant_capture(instruction, at))
                {
                    bodies.code[function][pc] = folded;
                    any = true;
                }
            }
        }
        if any {
            bodies.truncated = bodies.code.iter().map(|code| truncated(code)).collect();
        }
        any.then_some(bodies)
    }

    /// These bodies with each call `analysis` names a small leaf closure at unfolded; `None` where no call unfolds.
    /// A function that holds a specialized call site keeps its own instructions, so the site's pc still names it.
    pub(super) fn unfolded(program: &ResidualProgram, analysis: &Analysis) -> Option<Self> {
        let mut bodies = analysis.bodies.clone();
        let mut any = false;
        for function in 0..program.function_count() as u32 {
            if bodies.clones.iter().any(|clone| clone.caller == function) {
                continue;
            }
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

/// `code`, a copy's instructions, with each closure it makes made of a copy of that closure's function, appended to
/// `origin` (the program function it copies) for the caller to fill: the copy's classes are its own, as Futamura's
/// residual of a maker specialized to one site holds its own closures.
fn copied(code: &mut [WideInstruction], origin: &mut Vec<u32>) {
    for instruction in code.iter_mut() {
        let Some((_, Allocation::Closure { function })) = Allocation::decode(*instruction, &[])
        else {
            continue;
        };
        if let Some(copy) = unfold::closure_of(*instruction, origin.len() as u32) {
            origin.push(function);
            *instruction = copy;
        }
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

/// `code` with each truthiness jump threaded through a re-test it lands on: where the jump's register was just read
/// from a local or capture, and its target reads the same one again and tests that, the jump's edge already decides
/// the test. The edge goes to a copy of the read followed by a jump to the decided successor, appended past the code
/// (no instruction moves), so the analysis sees each path's own facts there rather than their join
/// (`while (f || i < n) { if (f) ... else a[i] }`: the `else` is reached only where `i < n` held).
fn threaded(mut code: Vec<WideInstruction>) -> Vec<WideInstruction> {
    let read = |instruction: WideInstruction| {
        let traits = instruction.op().traits();
        if traits.has(Traits::CAPTURE_LOAD) {
            Some((0u8, instruction.capture_depth(), instruction.capture_slot()))
        } else if traits.has(Traits::FRAME_LOCAL_LOAD) {
            Some((1, 0, quench_runtime::staged::window_slot(instruction.imm())))
        } else {
            None
        }
    };
    let tests =
        |instruction: WideInstruction| instruction.op().traits().has(Traits::TRUTHINESS_JUMP);
    // Where control lands other than by falling through: a jump's register is its read only where none lands on it.
    let mut landed = vec![false; code.len() + 1];
    for (from, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(from, *instruction, |to| {
            if to != from + 1 {
                if let Some(mark) = landed.get_mut(to) {
                    *mark = true;
                }
            }
        });
    }
    let truthy = |jump: WideInstruction| jump.op().traits().has(Traits::JUMPS_ON_TRUE);
    // A jump landing on a test of its own register: the edge decides the test, so it goes where the test would.
    for pc in 0..code.len() {
        let jump = code[pc];
        if !tests(jump) {
            continue;
        }
        let target = jump.jump_target() as usize;
        match code.get(target).copied() {
            Some(test) if tests(test) && test.register_a() == jump.register_a() => {
                let decided = if truthy(jump) == truthy(test) {
                    test.jump_target()
                } else {
                    target as u32 + 1
                };
                code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), decided);
            }
            _ => {}
        }
    }
    for pc in 1..code.len() {
        let (jump, before) = (code[pc], code[pc - 1]);
        if !tests(jump)
            || landed[pc]
            || read(before).is_none()
            || before.result_register() != jump.register_a()
        {
            continue;
        }
        let target = jump.jump_target() as usize;
        let (Some(load), Some(test)) = (code.get(target).copied(), code.get(target + 1).copied())
        else {
            continue;
        };
        if read(load) != read(before) || !tests(test) || test.register_a() != load.result_register()
        {
            continue;
        }
        let taken = truthy(jump) == truthy(test);
        let decided = if taken {
            test.jump_target()
        } else {
            target as u32 + 2
        };
        let copy = code.len() as u32;
        code.push(load);
        code.push(Operation::<u64, ()>::encode_jump(decided));
        code[pc] = WideInstruction::new(jump.op(), jump.a(), jump.b(), jump.c(), copy);
    }
    code
}

/// The site (function, pc) of each object literal of `code`, in program order: an object literal, or a construction
/// of no arguments, which is one where it constructs the intrinsic `Object` (`heap::construct`).
fn literals(code: &[Vec<WideInstruction>]) -> Vec<(u32, u32)> {
    code.iter()
        .enumerate()
        .flat_map(|(function, code)| {
            code.iter()
                .enumerate()
                .filter_map(move |(pc, instruction)| {
                    if instruction.op().immediate_layout() == ImmediateLayout::ConstructCountAndFlags
                        && matches!(instruction.construct_arguments(), ConstructArguments::Registers(window) if window.count == 0)
                    {
                        return Some((function as u32, pc as u32));
                    }
                    let (_, allocation) = Allocation::decode(*instruction, &[])?;
                    let object = allocation.inline_empty() == Some(InlineEmpty::Object)
                        || matches!(
                            allocation,
                            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
                        );
                    object.then_some((function as u32, pc as u32))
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
    // A function that catches keeps its own pcs: its handlers' ranges name them.
    if !program
        .function(analysis.bodies.origin(function))
        .handlers
        .is_empty()
    {
        return None;
    }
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
        if let Some((callee, site)) =
            call_site(program, analysis, function, state, *instruction, top)
        {
            let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(callee)));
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
// HAND-WRITTEN [op Call; dispatches per opcode or row]
// Why: matches the Call operation and its flags to build a call site for leaf inlining, deciding the site by hand.
// Delete by: decode the Call row with Operation decode, and let a staged row answer its inlining site.
fn call_site(
    program: &ResidualProgram,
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
    leaf(program, analysis, function, *callee, receiver).then(|| {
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

/// Whether `callee` unfolds into `function` with `receiver` its `this`: a leaf (it constructs, allocates and captures
/// nothing, so it owns no objects and names no environment; a call it makes is the caller's own, over the renamed
/// window) of at most `UNFOLD_BYTECODES`, other than the
/// program's entry and `function` itself, whose `this`, where it reads it, is the receiver object (a sloppy callee binds
/// a primitive or `undefined` receiver otherwise; an arrow's is lexical).
// HAND-WRITTEN [op Call; op LoadCapture; op LoadThis; op SetFieldStrict; op SetThisField; op SetThisFieldStrict; dispatches per opcode or row]
// Why: matches the callee body operations for this reads and unfolding, deciding by hand whether a call is a leaf.
// Delete by: a reads query on the staged row (staged/effects.rs) for this reads and an inlinable check replace these matches.
fn leaf(
    program: &ResidualProgram,
    analysis: &Analysis,
    function: u32,
    callee: u32,
    receiver: &Val,
) -> bool {
    let code = analysis.bodies.code(callee);
    let op_unfolds = |op: Op| {
        matches!(
            op,
            Op::LoadThis | Op::SetFieldStrict | Op::SetThisFieldStrict
        ) || op.traits().has(Traits::INLINABLE) && op != Op::LoadCapture
    };
    let reads_this = code.iter().any(|instruction| matches!(instruction.op(), Op::LoadThis | Op::SetThisField | Op::SetThisFieldStrict)
        || instruction.field_lookup().is_some_and(|lookup| matches!(lookup, quench_runtime::bytecode::FieldLookup::Atom { base, .. } if base == quench_runtime::bytecode::FieldBase::THIS)));
    // A callee that catches keeps its own frame: its handlers' ranges name its own pcs, and a fault in it is its own.
    callee != analysis.entry
        && callee != function
        && program
            .function(analysis.bodies.origin(callee))
            .handlers
            .is_empty()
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
