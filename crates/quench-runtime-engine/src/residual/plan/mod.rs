//! The compile-time edge gate of the standalone residual: which programs the S4 backend can prove
//! closed, and the flat layouts, field sites and arena scopes that lowering reads. Every check is
//! here; the lowering trusts the plan and emits no shape, tag or bounds guard.
//!
//! The subset is deliberately small: int32 values and 32-bit arena handles, closed constructors and
//! their fields, direct calls to proven functions, fused branches and loops, and printing an int.
//! Anything else is `UnsupportedReason`, which the compiler turns into the runtime-linked Core image.

mod check;

use quench_runtime::bytecode::{Constant, ResidualProgram};
use quench_runtime::compile::aot_facts::{AotFacts, HostOp};

/// Why a program is outside the standalone subset.
#[derive(Clone, Debug)]
pub enum UnsupportedReason {
    OpenWorld,
    Op {
        function: u32,
        pc: u32,
        op: &'static str,
    },
    Source {
        function: u32,
        pc: u32,
        what: &'static str,
    },
    Field {
        function: u32,
        pc: u32,
    },
    Escaping {
        function: u32,
    },
    Lowering(String),
}

impl std::fmt::Display for UnsupportedReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OpenWorld => write!(formatter, "the program is not closed"),
            Self::Op { function, pc, op } => write!(
                formatter,
                "function {function} pc {pc}: {op} is outside the standalone subset"
            ),
            Self::Source { function, pc, what } => {
                write!(formatter, "function {function} pc {pc}: {what}")
            }
            Self::Field { function, pc } => write!(
                formatter,
                "function {function} pc {pc}: the field's owner or layout is unproven"
            ),
            Self::Escaping { function } => write!(
                formatter,
                "function {function}: constructs an object that escapes the arena scope"
            ),
            Self::Lowering(message) => write!(formatter, "{message}"),
        }
    }
}

/// One closed class's flat layout: a tag word, then each field at a fixed offset.
#[derive(Clone, Debug)]
pub(super) struct ClassLayout {
    pub(super) size: u32,
    /// Fields sorted by atom, so a lookup is a binary search over a flat array.
    pub(super) fields: Vec<FieldLayout>,
}

/// A field's atom, byte offset and whether it holds an object handle.
#[derive(Clone, Copy, Debug)]
pub(super) struct FieldLayout {
    pub(super) atom: u32,
    pub(super) offset: u32,
    pub(super) handle: bool,
}

/// A field read or store: the byte offset and whether the field holds an object handle.
#[derive(Clone, Copy, Debug)]
pub struct FieldSite {
    pub offset: u32,
    pub handle: bool,
}

/// A construction: the constructor function and the class size.
#[derive(Clone, Copy, Debug)]
pub struct ConstructSite {
    pub class: u32,
    pub size: u32,
}

/// What one function needs from the lowering: its signature, arena scope and per-pc sites.
#[derive(Clone, Debug)]
pub struct FunctionPlan {
    pub params: u16,
    pub registers: u16,
    /// Whether the function allocates and its objects never escape: save the cursor on entry and
    /// restore it on every return, an O(1) scope reset.
    pub reset: bool,
    fields: Vec<Option<FieldSite>>,
    constructs: Vec<Option<ConstructSite>>,
    calls: Vec<Option<u32>>,
    hosts: Vec<Option<HostOp>>,
}

impl FunctionPlan {
    pub fn field(&self, pc: u32) -> Option<FieldSite> {
        self.fields.get(pc as usize).copied().flatten()
    }

    pub fn construct(&self, pc: u32) -> Option<ConstructSite> {
        self.constructs.get(pc as usize).copied().flatten()
    }

    pub fn call(&self, pc: u32) -> Option<u32> {
        self.calls.get(pc as usize).copied().flatten()
    }

    pub fn host(&self, pc: u32) -> Option<HostOp> {
        self.hosts.get(pc as usize).copied().flatten()
    }

    /// Whether the function calls a known host operation, so the module needs its import.
    pub fn has_hosts(&self) -> bool {
        self.hosts.iter().any(Option::is_some)
    }
}

/// The proven standalone program: one plan per function and the sorted atom sets lowering reads.
pub struct Plan {
    pub functions: Vec<FunctionPlan>,
    pub globals: Vec<u32>,
    /// The globals a non-entry function reads or writes; the entry keeps the others in SSA variables.
    pub shared_globals: Vec<u32>,
    pub closure_globals: Vec<u32>,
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
}

/// Whether `atom` is in the sorted set `atoms`.
pub(super) fn contains(atoms: &[u32], atom: u32) -> bool {
    atoms.binary_search(&atom).is_ok()
}

/// The plan of `program` from the canonical facts, or why it is outside the subset.
pub fn plan(program: &ResidualProgram, facts: &AotFacts) -> Result<Plan, UnsupportedReason> {
    if quench_runtime::compile::aot_facts::world(program)
        != quench_runtime::compile::aot_facts::World::Closed
    {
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
        if pair[0].op() == quench_runtime::bytecode::Op::MakeClosure
            && pair[1].op() == quench_runtime::bytecode::Op::StoreName
        {
            globals.push(pair[1].atom_index());
        }
    }
    globals.sort_unstable();
    globals.dedup();
    globals
}

/// The two instructions a closure global is (`MakeClosure; StoreName`).
const CLOSURE_STORE: usize = 2;

/// The int32 value of constant `index`: a Number, Null/Undefined (0) or Boolean.
pub(super) fn constant(program: &ResidualProgram, index: u32) -> Option<i32> {
    match program.constants.get(index as usize)? {
        Constant::Number(value) => exact_int32(*value),
        Constant::Null | Constant::Undefined => Some(0),
        Constant::Boolean(value) => Some(i32::from(*value)),
        _ => None,
    }
}

/// The exact int32 a Number constant is, if it is one.
fn exact_int32(value: f64) -> Option<i32> {
    (value.is_finite()
        && value.fract() == 0.0
        && value >= i32::MIN as f64
        && value <= i32::MAX as f64)
        .then_some(value as i32)
}
