//! Each function's instructions as the analysis and the emitter read them (`kinds`, `emit`): its
//! own, or with every call of a small leaf closure unfolded in place. A callee the analysis names
//! at a call is a Static fact of the closed program (`Val::Closure`), so its call folds
//! (`quench_runtime::bytecode::unfold`, the one unfolding every tier takes): its instructions run
//! in a window of registers above the caller's, its parameters and `this` the caller's values,
//! and the analysis solves them in the caller, with the caller's kinds (Futamura: the callee is
//! specialized to its call site). The decision is `inline`'s query over the callee facts; the rounds are bounded by
//! `tier_policy::RESIDUAL_UNFOLD_ROUNDS`, so it terminates.
use super::inline::{self, CalleeFacts, SiteFact};
use super::kinds::{Analysis, Val};
use quench_runtime::bytecode::unfold::{self, Body, Site, Unfolded};
use quench_runtime::bytecode::{
    ConstructArguments, ControlFlowLayout, FieldBase, FieldLookup, FieldSite, ImmediateLayout,
    ImmediateRole, Initialized, InitializedSlot, Register, ResidualProgram, Traits,
    WideInstruction, RETURN_REGISTER,
};
use quench_runtime::compile::aot_facts::truncated;
use quench_runtime::staged::meaning;
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_forwarding_call_opcode, is_make_closure_opcode,
};
use quench_runtime::staged::{Allocation, InlineEmpty, Operation};

/// The instructions and register count of every function.
#[derive(Clone)]
pub(super) struct Bodies {
    code: Vec<Vec<WideInstruction>>,
    /// Per function and instruction, the program function and pc the instruction is (`site`): a copy's and an unfolded
    /// callee's instructions keep their program's, so a call names its source.
    sites: Vec<Vec<ProgramPc>>,
    registers: Vec<u16>,
    /// Per function and instruction, whether every use of its integer value truncates (`aot_facts::truncated`).
    truncated: Vec<Vec<bool>>,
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
    /// Per function, the copy whose making of it the function is, for a closure a copy makes (`copied`).
    makers: Vec<Option<u32>>,
    /// Per copy, the function it copies: the program function, or the closure copy its `maker` made.
    sources: Vec<u32>,
    /// The program's own functions.
    own: usize,
    /// Whether the last unfolding spliced a callee that makes a call: its call is a new call site the next round may
    /// unfold (`kinds::analyze`).
    exposes_calls: bool,
    /// The literal fields a callee overwrites before any read (`overwritten`): dead stores, defined but never written.
    overwrites: Vec<super::overwritten::Overwritten>,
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
    /// Where the copied function is a closure a copy makes: that copy, past the program's own, whose closure of
    /// `callee` it is (`Bodies::split_target`). Closure copies follow every copy, so their own indices move as
    /// copies are added; the maker and program function name one across rounds.
    pub(super) maker: Option<u32>,
}

/// The distinct copies `sites` need: one per (callee, maker, group).
pub(super) fn copies_of(sites: &[Specialized]) -> Vec<Specialized> {
    let mut copies: Vec<Specialized> = Vec::new();
    for site in sites {
        if !copies.iter().any(|copy| (copy.callee, copy.maker, copy.group) == (site.callee, site.maker, site.group)) {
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
        let field_sites: Vec<FieldSite> = program.field_sites.iter().copied().collect();
        let body = |index: u32| body_of(program, &field_sites, index);
        let copies = copies_of(clones);
        // The program's own functions have no count; a copy's is its group's, and a closure's copy (past the copies) none.
        let argc: Vec<Option<u16>> = std::iter::repeat(None)
            .take(own)
            .chain(copies.iter().map(|copy| copy.argc))
            .collect();
        let mut origin: Vec<u32> = (0..own as u32)
            .chain(copies.iter().map(|copy| copy.callee))
            .collect();
        let (mut code, mut sites): (Vec<Vec<WideInstruction>>, Vec<Vec<ProgramPc>>) =
            origin.iter().map(|index| body(*index)).unzip();
        let mut at = own;
        let mut makers: Vec<Option<u32>> = vec![None; origin.len()];
        while at < code.len() {
            copied(&mut code[at], &mut origin);
            makers.resize(origin.len(), Some(at as u32));
            code.resize_with(origin.len(), Vec::new);
            sites.resize_with(origin.len(), Vec::new);
            for copy in at + 1..origin.len() {
                if code[copy].is_empty() {
                    (code[copy], sites[copy]) = body(origin[copy]);
                }
            }
            at += 1;
        }
        let functions = origin.iter().map(|index| *index as usize);
        let sources = copies
            .iter()
            .map(|copy| match copy.maker {
                Some(maker) => (0..origin.len())
                    .find(|at| origin[*at] == copy.callee && makers[*at] == Some(maker))
                    .map_or(copy.callee, |at| at as u32),
                None => copy.callee,
            })
            .collect();
        Self {
            makers,
            sources,
            origin: origin.clone(),
            sites,
            clones: clones.to_vec(),
            copies,
            own,
            exposes_calls: false,
            overwrites: Vec::new(),
            argc,
            literals: literals(&code),
            truncated: code.iter().map(|code| truncated(code)).collect(),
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

    /// Whether `splits` names a call site these bodies run as no copy of (`clones`).
    pub(super) fn lacks_copy(&self, splits: &[Specialized]) -> bool {
        splits.iter().any(|split| !self.clones.contains(split))
    }

    /// Each specialized copy (`copies`, not the closures a copy makes) with the function it copies.
    pub(super) fn copy_origins(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.own..self.own + self.copies.len()).zip(self.sources.iter().map(|source| *source as usize))
    }

    /// How a split names `function` (`Specialized::callee`, `maker`): a program function itself, a closure
    /// a copy makes by its program function and maker; `None` for a copy, or a closure a closure copy makes.
    pub(super) fn split_target(&self, function: u32) -> Option<(u32, Option<u32>)> {
        match self.makers.get(function as usize)? {
            _ if (function as usize) < self.own => Some((function, None)),
            Some(maker) if (*maker as usize) < self.own + self.copies.len() => {
                Some((self.origin[function as usize], Some(*maker)))
            }
            _ => None,
        }
    }

    /// The function a call at (`caller`, `pc`) of `callee` runs: the site's copy where it has one.
    pub(super) fn callee(&self, caller: u32, pc: usize, callee: u32) -> u32 {
        let target = self.split_target(callee);
        let Some(site) = self.clones.iter().find(|clone| {
            (clone.caller, clone.pc as usize, Some((clone.callee, clone.maker))) == (caller, pc, target)
        }) else {
            return callee;
        };
        self.copies
            .iter()
            .position(|copy| (copy.callee, copy.maker, copy.group) == (site.callee, site.maker, site.group))
            .map_or(callee, |at| (self.own + at) as u32)
    }

    /// Whether `function` may run as a copy of its own (`Specialized`): it catches nothing, and its captures are all
    /// static (`static_capture`), so a copy needs no environment of its own. A closure it makes is copied with it.
    pub(super) fn specializable(&self, program: &ResidualProgram, function: u32, facts: &super::heap::Facts) -> bool {
        program.function(self.origin(function)).handlers.is_empty()
            && self.code(function).iter().all(|instruction| {
                let traits = instruction.op().traits();
                (!traits.has(Traits::CAPTURE_LOAD) || self.static_capture(function, *instruction, facts))
                    && !traits.has(Traits::CAPTURE_STORE)
                    && !traits.has(Traits::ENV_LOCAL_ACCESS)
            })
    }

    /// Whether a bound closure's `function` may run as a copy of its own: it catches nothing and writes no capture or
    /// environment local, so the copy reads its captures through the record its calls pass, the closure's own.
    pub(super) fn bound_specializable(&self, program: &ResidualProgram, function: u32) -> bool {
        program.function(self.origin(function)).handlers.is_empty()
            && self.code(function).iter().all(|instruction| {
                let traits = instruction.op().traits();
                !traits.has(Traits::CAPTURE_STORE) && !traits.has(Traits::ENV_LOCAL_ACCESS)
            })
    }

    /// Whether the capture `instruction` of `function` reads is static: its slot holds one closure, joined over every
    /// store the analysis made, and no capture store anywhere writes that slot (a store past the declaration). Its
    /// load is then that closure in every activation, so a copy reads it without the environment.
    fn static_capture(&self, function: u32, instruction: WideInstruction, facts: &super::heap::Facts) -> bool {
        let slot = instruction.capture_slot();
        let Some(&owner) = super::heap::scopes(facts, function, instruction.capture_depth()).last() else {
            return false;
        };
        let closure = facts.env.get(owner as usize).and_then(|locals| locals.get(usize::from(slot)));
        let stored = (0..self.count() as u32).any(|other| {
            self.code(other).iter().any(|store| {
                store.op().traits().has(Traits::CAPTURE_STORE)
                    && store.capture_slot() == slot
                    && super::heap::scopes(facts, other, store.capture_depth()).last() == Some(&owner)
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

    /// Whether `function`'s code reads its arguments (`reads_arguments`).
    pub(super) fn reads_arguments(&self, function: u32) -> bool {
        self.index[function as usize].reads_arguments
    }

    /// The closures `function`'s code makes, by function index.
    pub(super) fn made(&self, function: u32) -> &[u32] {
        &self.index[function as usize].made
    }

    /// The fields of `this` `function`'s code reads or writes by name, sorted (`heap::this_fields`).
    pub(super) fn this_fields(&self, function: u32) -> &[u32] {
        &self.index[function as usize].this_fields
    }

    /// Whether the instruction at `pc` of `function` reads a field of `this` before anything may write it
    /// (`fresh_this::reads`).
    pub(super) fn reads_fresh_this(&self, function: u32, pc: usize) -> bool {
        self.index[function as usize].fresh_this.contains(pc)
    }

    /// Whether control lands on `pc` of `function` other than by falling through (`landed`).
    pub(super) fn lands(&self, function: u32, pc: usize) -> bool {
        self.index[function as usize].landed.contains(pc)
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

    /// Whether `function` holds a `for-in`, whose object each call site may pass of its own literal (`enumerate`).
    pub(super) fn enumerates(&self, function: u32) -> bool {
        self.code[function as usize].iter().any(|i| quench_runtime::staged::meaning_residual::is_for_in_start_opcode(*i))
    }

    /// The function and pc of the object literal whose class is `class` (`literal_class`).
    pub(super) fn literal_site(&self, class: u32) -> Option<(u32, u32)> {
        self.literals.get((class as usize).checked_sub(self.code.len())?).copied()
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
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
                self.sites[function] = sites;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    /// These bodies with each `for-in` a solve proved enumerates a literal's keys unrolled (`enumerate`), as `unrolled`
    /// leaves them; a function with handlers keeps its loops, whose pcs its handlers' ranges name.
    pub(super) fn enumerated(mut self, program: &mut ResidualProgram, enumerations: &[super::enumerate::Enumeration]) -> Self {
        for function in 0..self.code.len() {
            if self.shape(program, function).guarded {
                continue;
            }
            let code = (self.code[function].as_slice(), self.sites[function].as_slice());
            if let Some((code, sites)) = super::enumerate::enumerated(program, code, function as u32, enumerations) {
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
                self.sites[function] = sites;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    /// These bodies with the literal fields `overwrites` names held dead (`overwritten`).
    pub(super) fn overwriting(mut self, overwrites: &[super::overwritten::Overwritten]) -> Self {
        self.overwrites = overwrites.to_vec();
        self
    }

    /// Whether literal `site` of `function` defines field `atom` only for a callee to overwrite it first.
    pub(super) fn overwritten(&self, function: u32, site: usize, atom: u32) -> bool {
        self.overwrites.iter().any(|o| (o.function, o.site as usize) == (function, site) && o.atoms.contains(&atom))
    }

    /// These bodies with each `split` of constants folded to its pieces (`split_fold`).
    pub(super) fn split_folded(mut self, program: &mut ResidualProgram) -> Self {
        for function in 0..self.code.len() {
            if let Some(code) = super::split_fold::folded(program, &self.code[function]) {
                self.truncated[function] = truncated(&code);
                self.index[function] = Index::of(&code);
                self.code[function] = code;
            }
        }
        self.literals = literals(&self.code);
        self
    }

    fn shape(&self, program: &ResidualProgram, function: usize) -> super::unroll::Shape {
        super::unroll::Shape {
            registers: self.registers[function],
            argc: self.argc.get(function).copied().flatten(),
            guarded: !program.function(self.origin[function] as usize).handlers.is_empty(),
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
                bodies.truncated[function as usize] = truncated(&code);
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

/// What one function's code states that the analysis reads per instruction: fixed once the code is, so computed once.
#[derive(Clone)]
struct Index {
    /// The captures the code reads or writes (`heap::captures`).
    captures: Vec<(u16, u16)>,
    /// The fields of `this` the code reads or writes by name (`heap::this_fields`), sorted.
    this_fields: Vec<u32>,
    /// Per pc, whether control lands there other than by falling through (`landed`).
    landed: quench_runtime::bitset::BitSet,
    /// Whether the code reads its arguments (`reads_arguments`).
    reads_arguments: bool,
    /// The closures the code makes, by function index (`MakeClosure`'s immediate).
    made: Vec<u32>,
    /// Per pc, whether it reads a field of `this` before anything may write it (`fresh_this::reads`).
    fresh_this: quench_runtime::bitset::BitSet,
}

impl Index {
    fn of(code: &[WideInstruction]) -> Self {
        let landed = landed(code);
        Self {
            captures: super::heap::captures(code),
            this_fields: super::heap::this_fields(code),
            fresh_this: super::fresh_this::reads(code, &landed),
            landed,
            reads_arguments: reads_arguments(code),
            made: code.iter().filter(|instruction| is_make_closure_opcode(**instruction)).map(|instruction| instruction.imm()).collect(),
        }
    }
}

/// Whether `code` reads its arguments (`ArgumentsLength`, `ArgumentGet`, a call that forwards them), so its count is a
/// fact of each copy.
fn reads_arguments(code: &[WideInstruction]) -> bool {
    code.iter().any(|instruction| {
        is_arguments_length_opcode(*instruction)
            || is_argument_get_opcode(*instruction)
            || is_forwarding_call_opcode(*instruction)
    })
}

/// Per pc of `code` (and the pc past its end), whether some edge other than a fall-through lands there.
fn landed(code: &[WideInstruction]) -> quench_runtime::bitset::BitSet {
    let mut landed = quench_runtime::bitset::BitSet::new(code.len() + 1);
    for (from, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(from, *instruction, |to| {
            if to != from + 1 {
                landed.checked_insert(to);
            }
        });
    }
    landed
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
    let landed = landed(&code);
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
            || landed.contains(pc)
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

/// `function`'s instructions with its unfoldable calls unfolded, its registers with their windows, and whether an
/// unfolded callee makes a call; `None` where none unfolds.
fn splice(
    program: &ResidualProgram,
    analysis: &Analysis,
    facts: &CalleeFacts,
    function: u32,
) -> Option<(Vec<WideInstruction>, Vec<ProgramPc>, u16, bool)> {
    let kinds = analysis.functions.get(function as usize)?.as_ref()?;
    if !spliceable(program, analysis, function) {
        return None;
    }
    let code = analysis.bodies.code(function);
    let mut top = analysis.bodies.registers(function) as u16;
    let mut unfolded: Vec<Option<(Vec<WideInstruction>, Vec<ProgramPc>)>> = vec![None; code.len()];
    let mut exposes = false;
    for (pc, instruction) in code.iter().enumerate() {
        let Some(state) = kinds.states.get(pc).and_then(Option::as_ref) else {
            continue;
        };
        let Some(planned) = call_site(facts, state, *instruction, top) else {
            continue;
        };
        if let Some(done) = unfold_planned(program, analysis, function, &planned) {
            top += done.registers;
            let call = analysis.bodies.site(function, pc);
            let sites = unfolded_sites(analysis, &planned, &done, call);
            unfolded[pc] = Some((done.code, sites));
            exposes |= makes_call(analysis.bodies.code(planned.callee));
        }
    }
    unfolded.iter().any(Option::is_some).then(|| {
        let sites = &analysis.bodies.sites[function as usize];
        let (code, sites) = relocate(code, sites, &unfolded);
        (code, sites, top, exposes)
    })
}

/// The sites of an unfolding's instructions: each the callee's instruction it is (`Unfolded::origin`), a parameter copy
/// the call's own site (it runs before the callee and calls nothing), and the returning instruction the call's.
fn unfolded_sites(
    analysis: &Analysis,
    planned: &Planned,
    done: &Unfolded,
    call: ProgramPc,
) -> Vec<ProgramPc> {
    let mut sites: Vec<ProgramPc> = done
        .origin
        .iter()
        .map(|origin| origin.map_or(call, |pc| analysis.bodies.site(planned.callee, pc as usize)))
        .collect();
    sites.resize(done.code.len(), call);
    sites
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

/// The pieces of each nested read `split` names (`nested_reads`) of the function `index`'s code, each piece at the
/// read's own site.
fn nested_pieces(
    index: u32,
    split: Vec<Option<Vec<WideInstruction>>>,
) -> Vec<Option<(Vec<WideInstruction>, Vec<ProgramPc>)>> {
    split
        .into_iter()
        .enumerate()
        .map(|(pc, pieces)| {
            pieces.map(|pieces| {
                let sites = vec![(index, pc as u32); pieces.len()];
                (pieces, sites)
            })
        })
        .collect()
}

/// Whether `function` may be spliced: it catches nothing (its handlers' ranges name its own pcs) and has no branch table.
fn spliceable(program: &ResidualProgram, analysis: &Analysis, function: u32) -> bool {
    program
        .function(analysis.bodies.origin(function))
        .handlers
        .is_empty()
        && !analysis.bodies.code(function).iter().any(|instruction| {
            instruction.op().control_flow_layout() == ControlFlowLayout::BranchTable
        })
}

/// Whether `code` makes a call: the calls an unfolding exposes to the next round.
fn makes_call(code: &[WideInstruction]) -> bool {
    code.iter()
        .any(|instruction| quench_runtime::staged::meaning_residual::is_call_opcode(*instruction))
}

/// A call `splice` unfolds: its callee, the site it unfolds at, and whether the call returns its value (the
/// unfolding then ends by returning it, as the call did).
struct Planned {
    callee: u32,
    site: Site,
    returning: bool,
}

/// The callee of the call `instruction` at which `inline` unfolds it into the window at `base`.
// HAND-WRITTEN [op Call; dispatches per opcode or row]
// Why: decides by hand which call sites the residual compiler splices, from the call's flags and its state.
// Delete by: a call-site query on the staged Call row (its result flags and its callee fact), replacing the flag match.
fn call_site(
    facts: &CalleeFacts,
    state: &[Val],
    instruction: WideInstruction,
    base: Register,
) -> Option<Planned> {
    let returning = match instruction.result_flags() {
        0 => false,
        RETURN_REGISTER => true,
        _ => return None,
    };
    if ImmediateLayout::direct_eval(instruction.imm()) {
        return None;
    }
    let callee = inline::closure_callee(instruction, state)?;
    let receiver = state.get(usize::from(instruction.register_c()))?;
    let fact = SiteFact {
        callee,
        receiver_is_pointer: receiver.is_pointer(),
    };
    inline::inlines(facts, &fact).then(|| Planned {
        callee,
        returning,
        site: Site {
            result: instruction.result_register(),
            this: instruction.register_c(),
            window: ImmediateLayout::call_window_base(instruction.imm()),
            argc: ImmediateLayout::argument_count(instruction.imm()),
            base,
        },
    })
}

/// `planned`'s callee unfolded at its site, with the callee's own return of its value at the end where the call returns
/// it; `None` where the callee does not unfold there.
fn unfold_planned(
    program: &ResidualProgram,
    analysis: &Analysis,
    caller: u32,
    planned: &Planned,
) -> Option<Unfolded> {
    let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(planned.callee)));
    let code = inline::entry_captures(analysis, caller, planned.callee)?;
    let body = Body {
        code: &code,
        registers: analysis.bodies.registers(planned.callee) as u16,
        homes: &homes,
    };
    let mut done = unfold::unfold(body, planned.site).ok()?;
    if planned.returning {
        done.code.push(meaning::return_instruction(planned.site.result));
    }
    Some(done)
}

/// Where each instruction of a code starts once `unfolded` is spliced in (its length, where it is one), then the
/// length of the whole.
fn starts_of(unfolded: &[Option<(Vec<WideInstruction>, Vec<ProgramPc>)>]) -> Vec<u32> {
    let mut starts = Vec::with_capacity(unfolded.len() + 1);
    let mut at = 0u32;
    for at_pc in unfolded {
        starts.push(at);
        at += at_pc.as_ref().map_or(1, |(done, _)| done.len() as u32);
    }
    starts.push(at);
    starts
}

/// `instruction` with its jump target (its immediate, where it is a jump) moved by `target`.
pub(super) fn retargeted(instruction: WideInstruction, target: &dyn Fn(u32) -> u32) -> WideInstruction {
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

/// `code` with each instruction `unfolded` names replaced by its unfolding, every jump target moved to where its
/// instruction now starts (an unfolding's local targets by where it starts).
fn relocate(
    code: &[WideInstruction],
    sites: &[ProgramPc],
    unfolded: &[Option<(Vec<WideInstruction>, Vec<ProgramPc>)>],
) -> (Vec<WideInstruction>, Vec<ProgramPc>) {
    let starts = starts_of(unfolded);
    let length = starts[code.len()] as usize;
    let mut out = Vec::with_capacity(length);
    let mut out_sites = Vec::with_capacity(length);
    for (pc, instruction) in code.iter().enumerate() {
        match &unfolded[pc] {
            Some((done, done_sites)) => {
                out.extend(
                    done.iter()
                        .map(|inner| retargeted(*inner, &|local| starts[pc] + local)),
                );
                out_sites.extend_from_slice(done_sites);
            }
            None => {
                out.push(retargeted(*instruction, &|target| starts[target as usize]));
                out_sites.push(sites[pc]);
            }
        }
    }
    (out, out_sites)
}
