//! Each function's instructions as the analysis and the emitter read them (`kinds`, `emit`): its
//! own, or with every call of a small leaf closure unfolded in place. A callee the analysis names
//! at a call is a Static fact of the closed program (`Val::Closure`), so its call folds
//! (`quench_runtime::bytecode::unfold`, the one unfolding every tier takes): its instructions run
//! in a window of registers above the caller's, its parameters and `this` the caller's values,
//! and the analysis solves them in the caller, with the caller's kinds (Futamura: the callee is
//! specialized to its call site). The decision is `inline`'s query over the callee facts; the rounds are bounded by
//! `tier_policy::RESIDUAL_UNFOLD_ROUNDS`, so it terminates.
#[path = "bodies/folding.rs"]
mod folding;
#[path = "bodies/index.rs"]
mod index;
#[path = "bodies/nested.rs"]
mod nested;
#[path = "bodies/relocate.rs"]
mod relocate;
#[path = "bodies/splice.rs"]
mod splice;
#[path = "bodies/threading.rs"]
mod threading;

use super::inline::CalleeFacts;
use super::kinds::Analysis;
use folding::fold_capture;
use index::Index;
use nested::{nested_pieces, nested_reads};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::unfold;
use quench_runtime::bytecode::{
    ConstructArguments, FieldSite, ImmediateLayout, ImmediateRole, Initialized, InitializedSlot,
    ResidualProgram, Traits, WideInstruction,
};
use quench_runtime::compile::aot_facts::truncated;
use quench_runtime::staged::{Allocation, InlineEmpty};
use relocate::relocate;
use splice::splice;
use threading::threaded;

/// The instructions and register count of every function.
#[derive(Clone)]
pub(super) struct Bodies {
    code: Vec<Vec<WideInstruction>>,
    /// Per function and instruction, the program function and pc the instruction is (`site`): a copy's and an unfolded
    /// callee's instructions keep their program's, so a call names its source.
    sites: Vec<Vec<ProgramPc>>,
    registers: Vec<u16>,
    /// Per function, the instructions whose every use of their integer value truncates (`aot_facts::truncated`).
    truncated: Vec<BitSet>,
    /// Per function, the facts of its code the analysis reads per instruction (`Index`), kept with the code.
    index: Vec<Index>,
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
    /// The specialized copies: each call site (caller, pc) whose callee runs as its own copy of its group
    /// (`Specialized::group`), the function past the program's own at its index; the copies of the closures they make
    /// follow.
    clones: Vec<Specialized>,
    /// The distinct copies of `clones`, one per (callee, group), in index order (`callee` past the program's own).
    copies: Vec<Specialized>,
    /// Per function, the argument count its calls all pass when they pass one (`unroll::Shape`): a copy's count.
    argc: Vec<Option<u16>>,
    /// The program's own functions.
    own: usize,
    /// Whether the last unfolding spliced a callee that makes a call: its call is a new call site the next round may
    /// unfold (`kinds::analyze`).
    exposes_calls: bool,
}

/// The program function and instruction (pc) an instruction of a residual function's code is.
pub(super) type ProgramPc = (u32, u32);

/// A call site whose arguments' kinds differ from the callee's other calls' (`kinds::Out::splits`): the callee
/// runs there as a copy of its own, specialized to the kinds of its group, rather than one function whose parameters
/// join to no kind. The sites of one group share the copy; `group` is the first site of the group, which names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Specialized {
    pub(super) caller: u32,
    pub(super) pc: u32,
    pub(super) callee: u32,
    pub(super) group: (u32, u32),
    /// The argument count the copy's calls pass, when the callee reads its arguments (`group`'s count); else `None`.
    pub(super) argc: Option<u16>,
}

/// The distinct copies `sites` need: one per (callee, group).
pub(super) fn copies_of(sites: &[Specialized]) -> Vec<Specialized> {
    let mut copies: Vec<Specialized> = Vec::new();
    for site in sites {
        if !copies
            .iter()
            .any(|copy| (copy.callee, copy.group) == (site.callee, site.group))
        {
            copies.push(*site);
        }
    }
    copies
}

impl Bodies {
    /// The program's own instructions, and a copy of a callee per site of `clones`, with a copy of each closure the
    /// copy makes (a class a maker builds is the maker's own: each copy makes its own, `copied`).
    pub(super) fn of(program: &ResidualProgram, clones: &[Specialized]) -> Self {
        let own = program.function_count();
        let copies = copies_of(clones);
        // The program's own functions have no count; a copy's is its group's, and a closure's copy (past the copies) none.
        let argc: Vec<Option<u16>> = std::iter::repeat(None)
            .take(own)
            .chain(copies.iter().map(|copy| copy.argc))
            .collect();
        let (code, sites, origin) = instantiate(program, own, &copies);
        let functions = origin.iter().map(|index| *index as usize);
        Self {
            origin: origin.clone(),
            sites,
            clones: clones.to_vec(),
            copies,
            own,
            exposes_calls: false,
            argc,
            literals: literals(&code),
            truncated: code.iter().map(|code| truncation_set(code)).collect(),
            index: code.iter().map(|code| Index::of(code)).collect(),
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

    /// Each specialized copy (`copies`, not the closures a copy makes) with the program function it copies.
    pub(super) fn copy_origins(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.own..self.own + self.copies.len())
            .map(|function| (function, self.origin(function as u32)))
    }

    /// The function a call at (`caller`, `pc`) of `callee` runs: the site's copy where it has one.
    pub(super) fn callee(&self, caller: u32, pc: usize, callee: u32) -> u32 {
        let Some(site) = self
            .clones
            .iter()
            .find(|clone| (clone.caller, clone.pc as usize, clone.callee) == (caller, pc, callee))
        else {
            return callee;
        };
        self.copies
            .iter()
            .position(|copy| (copy.callee, copy.group) == (site.callee, site.group))
            .map_or(callee, |at| (self.own + at) as u32)
    }

    /// Whether `function` may run as a copy of its own (`Specialized`): it catches nothing, and its captures are all
    /// static (`static_capture`), so a copy needs no environment of its own. A closure it makes is copied with it.
    pub(super) fn specializable(
        &self,
        program: &ResidualProgram,
        function: u32,
        facts: &super::heap::Facts,
    ) -> bool {
        program.function(self.origin(function)).handlers.is_empty()
            && self.code(function).iter().all(|instruction| {
                let traits = instruction.op().traits();
                (!traits.has(Traits::CAPTURE_LOAD)
                    || self.static_capture(function, *instruction, facts))
                    && !traits.has(Traits::CAPTURE_STORE)
                    && !traits.has(Traits::ENV_LOCAL_ACCESS)
            })
    }

    /// Whether the capture `instruction` of `function` reads is static: its slot holds one closure, joined over every
    /// store the analysis made, and no capture store anywhere writes that slot (a store past the declaration). Its
    /// load is then that closure in every activation, so a copy reads it without the environment.
    fn static_capture(
        &self,
        function: u32,
        instruction: WideInstruction,
        facts: &super::heap::Facts,
    ) -> bool {
        let slot = instruction.capture_slot();
        let Some(&owner) = super::heap::scopes(facts, function, instruction.capture_depth()).last()
        else {
            return false;
        };
        let closure = facts
            .env
            .get(owner as usize)
            .and_then(|locals| locals.get(usize::from(slot)));
        let stored = (0..self.count() as u32).any(|other| {
            self.code(other).iter().any(|store| {
                store.op().traits().has(Traits::CAPTURE_STORE)
                    && store.capture_slot() == slot
                    && super::heap::scopes(facts, other, store.capture_depth()).last()
                        == Some(&owner)
            })
        });
        matches!(closure, Some(super::kinds::Val::Closure(_))) && !stored
    }

    pub(super) fn code(&self, function: u32) -> &[WideInstruction] {
        &self.code[function as usize]
    }

    /// The program function and pc of the instruction at `pc` of `function`'s code.
    pub(super) fn site(&self, function: u32, pc: usize) -> ProgramPc {
        self.sites[function as usize][pc]
    }

    /// The captures `function`'s code reads or writes, as (depth, slot), each once, in order (`heap::captures`).
    pub(super) fn captures(&self, function: u32) -> &[(u16, u16)] {
        &self.index[function as usize].captures
    }

    /// The fields of `this` `function`'s code reads or writes by name, sorted (`heap::this_fields`).
    pub(super) fn this_fields(&self, function: u32) -> &[u32] {
        &self.index[function as usize].this_fields
    }

    /// Whether control lands on `pc` of `function` other than by falling through (`landed`).
    pub(super) fn lands(&self, function: u32, pc: usize) -> bool {
        self.index[function as usize].landed.contains(pc)
    }

    /// Whether every use of the integer value the instruction at `pc` of `function` defines applies ToInt32.
    pub(super) fn truncated(&self, function: u32, pc: usize) -> bool {
        self.truncated[function as usize].contains(pc)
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

    /// `analysis`'s bodies with each capture read of a binding every store fills with one int32 constant folded to
    /// the load of the constant (`fold_capture`): fact elimination, so the read costs nothing and a small method that
    /// reads a module's constants is a leaf that unfolds (`leaf`). `None` where no read folds.
    pub(super) fn folded(program: &mut ResidualProgram, analysis: &Analysis) -> Option<Self> {
        let mut bodies = analysis.bodies.clone();
        let mut any = false;
        for function in 0..bodies.code.len() {
            for pc in 0..bodies.code[function].len() {
                let instruction = bodies.code[function][pc];
                if let Some(folded) = fold_capture(program, analysis, function as u32, instruction)
                {
                    bodies.code[function][pc] = folded;
                    any = true;
                }
            }
        }
        if any {
            bodies.truncated = bodies
                .code
                .iter()
                .map(|code| truncation_set(code))
                .collect();
            bodies.index = bodies.code.iter().map(|code| Index::of(code)).collect();
        }
        any.then_some(bodies)
    }

    /// These bodies with each loop whose trip count is static unrolled (`unroll`): a function that changes gets its sites,
    /// truncation and index again, and the literals are those of the code it now has.
    pub(super) fn unrolled(mut self, program: &mut ResidualProgram) -> Self {
        for function in 0..self.code.len() {
            let shape = self.shape(program, function);
            let unrolled = super::unroll::unrolled(
                program,
                &self.code[function],
                &self.sites[function],
                shape,
            );
            if let Some((code, sites)) = unrolled {
                self.truncated[function] = truncation_set(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
                self.sites[function] = sites;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    fn shape(&self, program: &ResidualProgram, function: usize) -> super::unroll::Shape {
        super::unroll::Shape {
            registers: self.registers[function],
            argc: self.argc.get(function).copied().flatten(),
            guarded: !program
                .function(self.origin[function] as usize)
                .handlers
                .is_empty(),
        }
    }

    /// These bodies with each call `analysis` names a small leaf closure at unfolded; `None` where no call unfolds.
    /// A function that holds a specialized call site keeps its own instructions, so the site's pc still names it.
    /// Whether the last unfolding spliced a callee that makes a call (`exposes_calls`).
    pub(super) fn exposes_calls(&self) -> bool {
        self.exposes_calls
    }

    pub(super) fn unfolded(program: &ResidualProgram, analysis: &Analysis) -> Option<Self> {
        let mut bodies = analysis.bodies.clone();
        bodies.exposes_calls = false;
        let facts = CalleeFacts::of(program, analysis);
        let mut any = false;
        for function in 0..program.function_count() as u32 {
            if bodies.clones.iter().any(|clone| clone.caller == function) {
                continue;
            }
            if let Some((code, sites, registers, exposes)) =
                splice(program, analysis, &facts, function)
            {
                bodies.truncated[function as usize] = truncation_set(&code);
                bodies.index[function as usize] = Index::of(&code);
                bodies.code[function as usize] = code;
                bodies.sites[function as usize] = sites;
                bodies.registers[function as usize] = registers;
                bodies.exposes_calls |= exposes;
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

/// The program's own functions' instructions and sites, then `copies` (`body_of`), with each closure a copy makes
/// copied (`copied`), as `(code, sites, origin)`.
fn instantiate(
    program: &ResidualProgram,
    own: usize,
    copies: &[Specialized],
) -> (Vec<Vec<WideInstruction>>, Vec<Vec<ProgramPc>>, Vec<u32>) {
    let field_sites: Vec<FieldSite> = program.field_sites.iter().copied().collect();
    let body = |index: u32| body_of(program, &field_sites, index);
    let mut origin: Vec<u32> = (0..own as u32)
        .chain(copies.iter().map(|copy| copy.callee))
        .collect();
    let (mut code, mut sites): (Vec<Vec<WideInstruction>>, Vec<Vec<ProgramPc>>) =
        origin.iter().map(|index| body(*index)).unzip();
    let mut at = own;
    while at < code.len() {
        copied(&mut code[at], &mut origin);
        code.resize_with(origin.len(), Vec::new);
        sites.resize_with(origin.len(), Vec::new);
        for copy in at + 1..origin.len() {
            if code[copy].is_empty() {
                (code[copy], sites[copy]) = body(origin[copy]);
            }
        }
        at += 1;
    }
    (code, sites, origin)
}

/// Whether `instruction` makes an object literal: an object literal, or a construction of no arguments, which is one
/// where it constructs the intrinsic `Object` (`heap::construct`).
pub(super) fn is_literal(instruction: WideInstruction) -> bool {
    if instruction.op().immediate_layout() == ImmediateLayout::ConstructCountAndFlags
        && matches!(instruction.construct_arguments(), ConstructArguments::Registers(window) if window.count == 0)
    {
        return true;
    }
    let Some((_, allocation)) = Allocation::decode(instruction, &[]) else {
        return false;
    };
    allocation.inline_empty() == Some(InlineEmpty::Object)
        || matches!(
            allocation,
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
        )
}

/// The instructions of `code` whose integer value every use truncates (`aot_facts::truncated`), as a set of pcs.
fn truncation_set(code: &[WideInstruction]) -> BitSet {
    let flags = truncated(code);
    BitSet::from_fn(code.len(), |pc| flags[pc])
}

/// The site (function, pc) of each object literal of `code`, in program order (`is_literal`).
fn literals(code: &[Vec<WideInstruction>]) -> Vec<(u32, u32)> {
    code.iter()
        .enumerate()
        .flat_map(|(function, code)| {
            code.iter()
                .enumerate()
                .filter_map(move |(pc, instruction)| {
                    is_literal(*instruction).then_some((function as u32, pc as u32))
                })
        })
        .collect()
}

/// The instructions and sites of program function `index`: its nested reads split (`nested_reads`), then threaded.
fn body_of(
    program: &ResidualProgram,
    field_sites: &[FieldSite],
    index: u32,
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    let code: Vec<WideInstruction> = program.function(index as usize).instructions().collect();
    let sites: Vec<ProgramPc> = (0..code.len()).map(|pc| (index, pc as u32)).collect();
    let (code, sites) = match nested_reads(&code, field_sites) {
        Some(split) => relocate(&code, &sites, &nested_pieces(index, split)),
        None => (code, sites),
    };
    (threaded(code), sites)
}

/// `instruction` with its jump target (its immediate, where it is a jump) moved by `target`.
pub(super) fn retargeted(
    instruction: WideInstruction,
    target: &dyn Fn(u32) -> u32,
) -> WideInstruction {
    match instruction.op().immediate_role() {
        ImmediateRole::JumpTarget => WideInstruction::new(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            target(instruction.imm()),
        ),
        _ => instruction,
    }
}
