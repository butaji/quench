//! AOT as the closed-world `Projection` of the row algebra (`quench_rows`): `Tier::Aot` is the `Emit` projection of a
//! closed program, its one entry `project_program`. The program it takes names each function's control flow over
//! its rows (`regions`); the facts it assumes are the closed world (`ClosedWorld`), from which the one abstract solver
//! derives every per-point fact the rows fold (`module::object`). A function, a region or a combinator alone is no
//! closed world, so `project` and `project_region` refuse.
use quench_rows::region::{BlockId, Edge, FunctionId, Program, Region};
use quench_rows::{Combinator, Projection, RowRef, Tier};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{ControlFlowLayout, WideInstruction, instruction_successors};
use quench_runtime::vm::jit_backend::NativeTarget;

/// The fact every AOT residual assumes: the program is the whole world (no `eval`, no code loaded later), so the
/// solve's facts of it hold everywhere it runs.
pub(super) const CLOSED_WORLD: u32 = 0;

/// The facts of a closed program: the closed world itself, at every point.
struct ClosedWorld;

impl quench_rows::projection::Facts for ClosedWorld {
    fn holds(&self, fact: u32) -> bool {
        fact == CLOSED_WORLD
    }
}

/// Derive the graph once and lend it to the projection for the lifetime of its source.
pub(super) fn project_closed(
    program: &ResidualProgram,
    target: &NativeTarget,
    path: &str,
) -> super::Built {
    let graph = regions(program);
    let mut aot = Aot { program, graph: &graph, target, path };
    aot.project_program(&graph, &ClosedWorld)
}

struct Aot<'a> {
    program: &'a ResidualProgram,
    graph: &'a Program,
    target: &'a NativeTarget,
    path: &'a str,
}

quench_stack::projection!([] Aot<'_> => Emit);

impl Projection for Aot<'_> {
    const TIER: Tier = Tier::Aot;
    /// The relocatable object of the closed program, which `image_link` links to an image.
    type Residual = Vec<u8>;
    /// Why the projection refuses the program: the first row or fact it could not project.
    type Refusal = String;

    fn project(&mut self, _rows: &Combinator, _facts: &impl quench_rows::projection::Facts) -> Result<Vec<u8>, String> {
        Err("a combinator alone is no closed program".into())
    }

    fn project_region(&mut self, _region: &Region, _facts: &impl quench_rows::projection::Facts) -> Result<Vec<u8>, String> {
        Err("a region alone is no closed program".into())
    }

    fn project_program(
        &mut self,
        program: &Program,
        facts: &impl quench_rows::projection::Facts,
    ) -> Result<Vec<u8>, String> {
        if !facts.holds(CLOSED_WORLD) {
            return Err("an open world".into());
        }
        if !std::ptr::eq(program, self.graph) && program != self.graph {
            return Err("a program that is not the closed program's own regions".into());
        }
        super::module::object(self.program, self.target, self.path)
    }
}

/// The closed program's functions as regions of rows: each block the rows of its instructions in order, left by the
/// edge its last instruction takes.
fn regions(program: &ResidualProgram) -> Program {
    let regions = (0..program.functions.len()).map(|index| region(program, index)).collect();
    Program { regions, entry: FunctionId(0) }
}

/// Function `index` as a region: its blocks at the projection's leaders (`function::leaders`).
fn region(program: &ResidualProgram, index: usize) -> Region {
    let code: Vec<WideInstruction> = program.function(index).instructions().collect();
    let leaders = super::function::leaders(&code);
    let starts: Vec<usize> = leaders.iter().take_while(|&pc| pc < code.len()).collect();
    let block_of = |pc: usize| BlockId(starts.partition_point(|&start| start <= pc).saturating_sub(1) as u32);
    let mut region = Region { blocks: Vec::new(), edges: Vec::new() };
    for (at, &start) in starts.iter().enumerate() {
        let end = starts.get(at + 1).copied().unwrap_or(code.len());
        let rows = code[start..end]
            .iter()
            .map(|instruction| Combinator::leaf(RowRef::new(instruction.op() as u16, 0)))
            .fold(Combinator::id(), Combinator::seq);
        region.push(rows, edge(&code, end - 1, block_of));
    }
    region
}

/// The edge instruction `pc`, a block's last, leaves it by.
fn edge(code: &[WideInstruction], pc: usize, block_of: impl Fn(usize) -> BlockId) -> Edge {
    let instruction = code[pc];
    let successors = instruction_successors(pc, instruction);
    match (instruction.op().control_flow_layout(), successors.as_slice()) {
        _ if instruction.returns_from_frame() => Edge::Return,
        (ControlFlowLayout::ConditionalJump, _) => Edge::Branch {
            taken: block_of(instruction.jump_target() as usize),
            other: block_of(pc + 1),
        },
        (ControlFlowLayout::BranchTable, [targets @ .., default]) => Edge::Switch {
            targets: targets.iter().map(|&target| block_of(target)).collect(),
            default: block_of(*default),
        },
        (_, []) => Edge::Exit,
        (_, [next, ..]) => Edge::Goto(block_of(*next)),
    }
}
