//! Each function's instructions as the analysis and the emitter read them (`kinds`, `emit`): its
//! own, or with every call of a small leaf closure unfolded in place. A callee the analysis names
//! at a call is a Static fact of the closed program (`Val::Closure`), so its call folds
//! (`quench_runtime::bytecode::unfold`, the one unfolding every tier takes): its instructions run
//! in a window of registers above the caller's, its parameters and `this` the caller's values,
//! and the analysis solves them in the caller, with the caller's kinds (Futamura: the callee is
//! specialized to its call site). The decision is `inline`'s query over the callee facts. One unfolding splices each
//! callee with its own calls already unfolded (`splice`): no cycle unfolds (`inline::inlines`), so it terminates.
//!
//! The parts of the instructions live in children: `copies` (the closures a copy makes), `index` (the facts each
//! function's code states), `threading` (the truthiness jumps threaded through their re-tests), `layout` (the nested
//! reads split and the unfolded code relocated), and `rewrite` (the rewrites of a function's code once solved).
use quench_runtime::bytecode::{
    FieldSite, Initialized, InitializedSlot, ResidualProgram, Traits, WideInstruction,
};
use quench_runtime::compile::aot_facts::truncated;

mod copies;
mod index;
mod layout;
mod rewrite;
mod threading;

pub(super) use index::is_literal;
pub(super) use layout::{relocate, retargeted};
use copies::{copy_closures, copy_sources};
use index::{literals, Index};

/// The instructions and register count of every function.
#[derive(Clone)]
pub(super) struct Bodies {
    code: Vec<Vec<WideInstruction>>,
    /// Per function and instruction, the program function and pc the instruction is (`site`): a copy's and an unfolded
    /// callee's instructions keep their program's, so a call names its source.
    sites: Vec<Vec<ProgramPc>>,
    registers: Vec<u16>,
    /// Per function and instruction, whether every use of its integer value truncates (`aot_facts::truncated`).
    truncated: Vec<quench_runtime::bitset::BitSet>,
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
        if !copies.iter().any(|copy| {
            (copy.callee, copy.maker, copy.group) == (site.callee, site.maker, site.group)
        }) {
            copies.push(*site);
        }
    }
    copies
}

/// Each of the program functions `origin` names: its definitely initialized locals and its register count.
fn function_facts(program: &ResidualProgram, origin: &[u32]) -> (Vec<Initialized>, Vec<u16>) {
    let initialized = origin
        .iter()
        .map(|&index| {
            program
                .function(index as usize)
                .initialized_locals(&program.superinstructions)
        })
        .collect();
    let registers = origin
        .iter()
        .map(|&index| program.function(index as usize).registers)
        .collect();
    (initialized, registers)
}

impl Bodies {
    /// The program's own instructions, and a copy of a callee per site of `clones`, with a copy of each closure the
    /// copy makes (a class a maker builds is the maker's own: each copy makes its own, `copied`).
    pub(super) fn of(program: &ResidualProgram, clones: &[Specialized]) -> Self {
        let own = program.function_count();
        let field_sites: Vec<FieldSite> = program.field_sites.iter().copied().collect();
        let body = |index: u32| layout::body_of(program, &field_sites, index);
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
        let makers = copy_closures(own, &mut code, &mut sites, &mut origin, &body);
        let sources = copy_sources(&copies, &origin, &makers);
        let literal_sites = literals(&code);
        let truncations = code.iter().map(|code| truncated(code)).collect();
        let indices = code.iter().map(|code| Index::of(code)).collect();
        let (initialized, registers) = function_facts(program, &origin);
        Self {
            makers,
            sources,
            origin,
            sites,
            clones: clones.to_vec(),
            copies,
            own,
            overwrites: Vec::new(),
            argc,
            literals: literal_sites,
            truncated: truncations,
            index: indices,
            initialized,
            code,
            registers,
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
        (self.own..self.own + self.copies.len())
            .zip(self.sources.iter().map(|source| *source as usize))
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
            (
                clone.caller,
                clone.pc as usize,
                Some((clone.callee, clone.maker)),
            ) == (caller, pc, target)
        }) else {
            return callee;
        };
        self.copies
            .iter()
            .position(|copy| {
                (copy.callee, copy.maker, copy.group) == (site.callee, site.maker, site.group)
            })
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

    /// The program function and pc of each instruction of `function`'s code (`site`).
    pub(super) fn sites(&self, function: u32) -> &[ProgramPc] {
        &self.sites[function as usize]
    }

    /// Whether a call site of `function` calls a copy of its callee (`Specialized::caller`).
    pub(super) fn calls_a_copy(&self, function: u32) -> bool {
        self.clones.iter().any(|clone| clone.caller == function)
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

    /// Whether `function` holds a `for-in`, whose object each call site may pass of its own literal (`enumerate`).
    pub(super) fn enumerates(&self, function: u32) -> bool {
        self.code[function as usize]
            .iter()
            .any(|i| quench_runtime::staged::meaning_residual::is_for_in_start_opcode(*i))
    }

    /// The function and pc of the object literal whose class is `class` (`literal_class`).
    pub(super) fn literal_site(&self, class: u32) -> Option<(u32, u32)> {
        self.literals
            .get((class as usize).checked_sub(self.code.len())?)
            .copied()
    }

    /// The classes of the program: a constructor's per function, then a literal's per site.
    pub(super) fn classes(&self) -> usize {
        self.code.len() + self.literals.len()
    }

    pub(super) fn registers(&self, function: u32) -> usize {
        usize::from(self.registers[function as usize])
    }

    /// These bodies with the literal fields `overwrites` names held dead (`overwritten`).
    pub(super) fn overwriting(mut self, overwrites: &[super::overwritten::Overwritten]) -> Self {
        self.overwrites = overwrites.to_vec();
        self
    }

    /// Whether literal `site` of `function` defines field `atom` only for a callee to overwrite it first.
    pub(super) fn overwritten(&self, function: u32, site: usize, atom: u32) -> bool {
        self.overwrites
            .iter()
            .any(|o| (o.function, o.site as usize) == (function, site) && o.atoms.contains(&atom))
    }
}
