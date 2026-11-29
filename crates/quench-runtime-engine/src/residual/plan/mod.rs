//! The compile-time edge gate of the standalone residual: which programs the S4 backend can prove
//! closed, and the flat object layout, call sites and arena scopes that lowering reads. Every check
//! is here; the lowering trusts the plan and emits no shape, tag or bounds guard.
//!
//! Objects share one slot layout keyed by field atom (`Plan::field_slot`), so a proven field access
//! is one load or store at a fixed offset. Arrays and strings reserve slot 0 for their kind and slot
//! 1 for their length; every other object starts its fields at slot 2.

mod check;

use quench_runtime::bytecode::{Constant, ResidualProgram};
use quench_runtime::compile::aot_facts::{AotFacts, HostOp};

/// Why a program is outside the standalone subset.
#[derive(Clone, Debug)]
pub enum UnsupportedReason {
    OpenWorld,
    Op { function: u32, pc: u32, op: &'static str },
    Source { function: u32, pc: u32, what: &'static str },
    Field { function: u32, pc: u32 },
    Escaping { function: u32 },
    Lowering(String),
}

impl std::fmt::Display for UnsupportedReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OpenWorld => write!(formatter, "the program is not closed"),
            Self::Op { function, pc, op } => write!(formatter, "function {function} pc {pc}: {op} is outside the standalone subset"),
            Self::Source { function, pc, what } => {
                write!(formatter, "function {function} pc {pc}: {what}")
            }
            Self::Field { function, pc } => write!(formatter, "function {function} pc {pc}: the field is outside the object layout"),
            Self::Escaping { function } => write!(formatter, "function {function}: constructs an object that escapes the arena scope"),
            Self::Lowering(message) => write!(formatter, "{message}"),
        }
    }
}

/// The undefined/null sentinel: distinct from the number zero for `== null` and truthiness.
pub const NULL: i32 = i32::MIN;

/// The object layout's kind word, length word and alignment.
pub(super) const KIND_WORD: u32 = 0;
pub(super) const LENGTH_WORD: u32 = 4;
pub(super) const FIRST_FIELD_WORD: u32 = 8;
pub(super) const WORD_BYTES: u32 = 4;
pub(super) const ALIGN: u32 = 8;

/// A construction: the constructor function, a host array/object, and the method handles to copy
/// into the instance before the constructor runs.
#[derive(Clone, Debug)]
pub struct ConstructSite {
    pub class: Option<u32>,
    pub host: Option<HostOp>,
    /// `(field slot, function id)` for each prototype method the class's layout names.
    pub methods: Vec<(u32, u32)>,
}

/// A call: one proven/guessed target, or a closed set the lowering dispatches on the function id.
#[derive(Clone, Debug)]
pub struct CallSite {
    pub target: Option<u32>,
    pub set: Vec<u32>,
}

/// A host call and whether its printed argument is a string.
#[derive(Clone, Copy, Debug)]
pub struct HostSite {
    pub op: HostOp,
    pub string: bool,
}

/// What one function needs from the lowering: its signature, arena scope and per-pc sites.
#[derive(Clone, Debug)]
pub struct FunctionPlan {
    pub params: u16,
    pub registers: u16,
    pub locals: u16,
    /// Whether the function allocates and its objects never escape: save the cursor on entry and
    /// restore it on every return, an O(1) scope reset.
    pub reset: bool,
    constructs: Vec<Option<ConstructSite>>,
    calls: Vec<Option<CallSite>>,
    hosts: Vec<Option<HostSite>>,
}

impl FunctionPlan {
    pub fn construct(&self, pc: u32) -> Option<&ConstructSite> {
        self.constructs.get(pc as usize).and_then(Option::as_ref)
    }

    pub fn call(&self, pc: u32) -> Option<&CallSite> {
        self.calls.get(pc as usize).and_then(Option::as_ref)
    }

    pub fn host(&self, pc: u32) -> Option<HostSite> {
        self.hosts.get(pc as usize).copied().flatten()
    }

    /// Whether the function calls a known host operation, so the module needs its import.
    pub fn has_hosts(&self) -> bool {
        self.hosts.iter().any(Option::is_some)
    }
}

/// The proven standalone program: one plan per function, the sorted atom sets and the object layout.
pub struct Plan {
    pub functions: Vec<FunctionPlan>,
    pub globals: Vec<u32>,
    /// The globals a non-entry function reads or writes; the entry keeps the others in SSA variables.
    pub shared_globals: Vec<u32>,
    pub closure_globals: Vec<u32>,
    /// Field atoms and their slot, sorted by atom; slot 1 is the reserved length word.
    field_slots: Vec<(u32, u32)>,
    pub object_bytes: u32,
    /// The environment slot count captures read.
    pub env_slots: u32,
    /// The global atom each script environment slot names, where one does.
    env_atoms: Vec<Option<u32>>,
    /// Whether any construction needs the bump arena.
    pub arena: bool,
}

impl Plan {
    pub fn is_global(&self, atom: u32) -> bool {
        contains(&self.globals, atom)
    }

    pub fn is_shared(&self, atom: u32) -> bool {
        contains(&self.shared_globals, atom)
    }

    /// The global atom an environment slot names, where the script has one.
    pub fn env_atom(&self, slot: u32) -> Option<u32> {
        self.env_atoms.get(slot as usize).copied().flatten()
    }

    /// The byte offset of `atom`'s slot in every object, where the layout has the name.
    pub fn field_offset(&self, atom: u32) -> Option<u32> {
        self.field_slots.binary_search_by_key(&atom, |(name, _)| *name).ok().map(|index| WORD_BYTES * self.field_slots[index].1)
    }
}

/// Whether `atom` is in the sorted set `atoms`.
pub(super) fn contains(atoms: &[u32], atom: u32) -> bool {
    atoms.binary_search(&atom).is_ok()
}

/// The plan of `program` from the canonical facts, or why it is outside the subset.
pub fn plan(program: &ResidualProgram, facts: &AotFacts) -> Result<Plan, UnsupportedReason> {
    if quench_runtime::compile::aot_facts::world(program) != quench_runtime::compile::aot_facts::World::Closed {
        return Err(UnsupportedReason::OpenWorld);
    }
    let closure_globals = closure_globals(program);
    check::check(program, facts, closure_globals)
}

/// The root globals `MakeClosure; StoreName` gives a function, sorted for binary search.
fn closure_globals(program: &ResidualProgram) -> Vec<u32> {
    let mut globals = Vec::new();
    let Some(root) = program.function_get(0) else {
        return globals;
    };
    let code: Vec<_> = root.instructions().collect();
    for pair in code.windows(CLOSURE_STORE) {
        if pair[0].op() == quench_runtime::bytecode::Op::MakeClosure && pair[1].op() == quench_runtime::bytecode::Op::StoreName {
            globals.push(pair[1].atom_index());
        }
    }
    globals.sort_unstable();
    globals.dedup();
    globals
}

/// The global atom each script local slot names.
fn env_atoms(program: &ResidualProgram) -> Vec<Option<u32>> {
    program.function(0).local_atoms.iter().map(|atom| Some(*atom)).collect()
}

/// The two instructions a closure global is (`MakeClosure; StoreName`).
const CLOSURE_STORE: usize = 2;

/// The int32 value of constant `index`: a Number, Null/Undefined (0) or Boolean.
pub(super) fn constant(program: &ResidualProgram, index: u32) -> Option<i32> {
    match program.constants.get(index as usize)? {
        Constant::Number(value) => exact_int32(*value),
        Constant::Null | Constant::Undefined => Some(NULL),
        Constant::Boolean(value) => Some(i32::from(*value)),
        _ => None,
    }
}

/// The exact int32 a Number constant is, if it is one.
fn exact_int32(value: f64) -> Option<i32> {
    (value.is_finite() && value.fract() == 0.0 && value >= i32::MIN as f64 && value <= i32::MAX as f64).then_some(value as i32)
}
