//! Test-only rows, tables and projections, shared by the law and lifecycle tests. `Relabel` is a real projection, not
//! an identity: it renames every leaf's opcode, so the functor laws it is checked against are not vacuous. It is
//! sealed the way every projection is: through `quench_stack::projection!`, never a hand-written `Sealed`.

use core::convert::Infallible;

use quench_edge::{Observed, SiteFact, prove_site};

use crate::algebra::{Algebra, map};
use crate::binding::{Dep, Generation, Stable, Stamp, Static};
use crate::projection::{Facts, Projection};
use crate::combinator::{Test, Trip};
use crate::region::{FunctionId, Program, Region};
use crate::snapshot::{Proof, ProvenFact, Snapshot};
use crate::{Combinator, Ir, Effects, RowRef, RowTable, Tier};

/// Opcode 3 writes the heap, 4 reads it, the rest are pure; a call costs 10, a guard 2.
pub struct Table;

impl RowTable for Table {
    fn cost(&self, row: RowRef) -> Ir {
        Ir::measured(u64::from(row.op))
    }
    fn effects(&self, row: RowRef) -> Effects {
        match row.op {
            3 => Effects::WRITES_HEAP,
            4 => Effects::READS_HEAP,
            _ => Effects::PURE,
        }
    }
    fn guard_cost(&self, _: u32) -> Ir {
        Ir::measured(2)
    }
    fn call_cost(&self) -> Ir {
        Ir::measured(10)
    }
}

pub fn leaf(op: u16) -> Combinator {
    Combinator::leaf(RowRef::new(op, 0))
}

/// A facts source that proves nothing.
pub struct NoFacts;

impl Facts for NoFacts {
    fn holds(&self, _: ProvenFact) -> bool {
        false
    }
}

/// A one-function program whose only region is `rows`.
pub fn program(rows: Combinator) -> Program {
    Program { regions: vec![Region::straight(rows)], entry: FunctionId::from_raw(0) }
}

/// The one straight-line block of a residual made by `Relabel::project`.
pub fn body(residual: &Program) -> Combinator {
    residual.region(FunctionId::from_raw(0)).blocks[0].clone()
}

/// The algebra that renames every leaf's opcode and keeps every composition form: a functor over `Combinator`.
struct Renumber;

impl Algebra for Renumber {
    type Code = Combinator;
    fn row(&mut self, row: RowRef) -> Combinator {
        Combinator::leaf(RowRef::new(row.op.wrapping_add(1), row.form))
    }
    fn id(&mut self) -> Combinator {
        Combinator::id()
    }
    fn seq(&mut self, first: Combinator, then: Combinator) -> Combinator {
        Combinator::seq(first, then)
    }
    fn leave(&mut self) -> Combinator {
        Combinator::Leave
    }
    fn branch(&mut self, test: Test, taken: Combinator, other: Combinator) -> Combinator {
        Combinator::branch(test, taken, other)
    }
    fn loop_(&mut self, trip: Trip, body: Combinator) -> Combinator {
        Combinator::loop_(trip, body)
    }
    fn call(&mut self, function: FunctionId) -> Combinator {
        Combinator::call(function)
    }
}

/// `rows` with every leaf's opcode renamed: the `Renumber` image of the term.
pub fn relabel(rows: &Combinator) -> Combinator {
    map(&mut Renumber, rows)
}

fn relabel_region(region: &Region) -> Region {
    Region { blocks: region.blocks.iter().map(relabel).collect(), edges: region.edges.clone() }
}

/// The projection under test: residuals are whole programs, so every entry point has one type to return.
pub struct Relabel;

quench_stack::projection!(Relabel => Concrete);

impl Projection for Relabel {
    type Program = Program;
    const TIER: Tier = Tier::Interp;
    type Residual = Program;
    type Refusal = Infallible;

    fn project(&mut self, rows: &Combinator, _: &impl Facts) -> Result<Program, Infallible> {
        Ok(program(relabel(rows)))
    }
    fn project_region(&mut self, region: &Region, _: &impl Facts) -> Result<Program, Infallible> {
        Ok(Program { regions: vec![relabel_region(region)], entry: FunctionId::from_raw(0) })
    }
    fn project_program(&mut self, program: &Program, _: &impl Facts) -> Result<Program, Infallible> {
        let regions = program.regions.iter().map(relabel_region).collect();
        Ok(Program { regions, entry: program.entry })
    }
}

/// `rows` projected by `Relabel`, then its body.
pub fn project(rows: &Combinator) -> Combinator {
    let mut relabel = Relabel;
    let Ok(residual) = relabel.project(rows, &NoFacts);
    body(&residual)
}

/// A plan the cost model admits: hot enough to pay for its compile and crossings.
pub fn admitted() -> crate::admission::Admitted {
    crate::admission::admit(&profitable(), &mut crate::admission::CodeBudget(1 << 16)).expect("profitable")
}

/// The cost of a hot plan: admitted under any budget of `1 << 16` code bytes.
pub fn profitable() -> crate::admission::Admission {
    crate::admission::Admission {
        remaining: crate::cost::Runs::measured(1_000),
        saving: Ir::measured(100),
        compile: Ir::measured(1_000),
        publish: Ir::measured(100),
        entry: Ir::measured(1),
        exit: Ir::measured(1),
        invalidation: Ir::measured(100),
        code: 64,
    }
}

/// A snapshot with one stable value (4, under `dep` at `generation`) and the proof that the target 4 is 4. Its stamps
/// are `(dep, generation)` once each.
pub fn observed(dep: Dep, generation: Generation) -> Snapshot {
    let stable = Stable::lift(Static::new(4), dep, generation);
    let proven = prove_site(SiteFact::Target(4), Observed::Target(4)).expect("target 4 is 4");
    let stamp = Stamp { dependency: dep, generation };
    Snapshot::new(Vec::new(), vec![stable], Vec::new(), vec![Proof::new(&proven, stamp)])
}
