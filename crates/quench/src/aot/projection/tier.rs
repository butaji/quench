//! AOT as the closed-world `Projection` of the row algebra (`quench_rows`): `Tier::Aot` is the `Emit` projection of a
//! closed program, its one entry `project_program`. The program it takes names each function's control flow over
//! its rows (`regions`); the facts it assumes are the image contract (`ImageContract`), from which the one abstract solver
//! derives every per-point fact the rows fold (`module::object`). A function, a region or a combinator alone is no
//! closed world, so `project` and `project_region` refuse.
use quench_rows::region::{BlockId, Edge, FunctionId, Program, Region};
use quench_rows::{Combinator, Projection, RowRef, Tier};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{ControlFlowLayout, WideInstruction, instruction_successors};
use quench_runtime::vm::native_code::NativeTarget;

/// The fact every AOT residual assumes: the program is the whole world (no `eval`, no code loaded later), so the
/// solve's facts of it hold everywhere it runs.
pub(super) const CLOSED_WORLD: u32 = 0;

/// The image contract: all an AOT residual may assume, and nothing more. An image is the program and the support
/// object (`replay_support`) alone, so it assumes that
/// - the program is the whole world: it constructs no code at run time (`eval`, `new Function`, `with`; the engine
///   image runs those, behind `--engine-for-dynamic-code`), so every fact the closed solve proves of it holds on
///   every run (`CLOSED_WORLD`);
/// - values cross to the support object in the one value encoding (`staged::value_encoding::ValueLayout`), which
///   both include from one file;
/// - the target is the one it is projected for (`NativeTarget`).
///
/// Everything else is a run-time input the residual reads at an edge and never folds: the arguments, the
/// environment, standard input and the clock. The contract is proven once, at the edge (`of`), and is the only
/// facts the projection takes, so a residual cannot assume more than an image guarantees.
pub(super) struct ImageContract {
    _proven: (),
}

impl ImageContract {
    /// The contract of `program`, or why the program is outside it (the dynamic code it runs).
    pub(super) fn of(program: &ResidualProgram) -> Result<Self, String> {
        match program.dynamic_code() {
            Some(construct) => Err(format!("{construct} constructs code at run time: outside the image contract")),
            None => Ok(Self { _proven: () }),
        }
    }
}

impl quench_rows::projection::Facts for ImageContract {
    fn holds(&self, fact: u32) -> bool {
        fact == CLOSED_WORLD
    }
}

/// A projection's plan: the relocatable object of a closed program, which nothing runs. Only the projection builds
/// one (`Aot::project_program`, a pure function of the program, its contract and the target), and only installing
/// it (`image_link::link_object`) makes an executable: the planner writes no file and runs no guest code.
pub(in crate::aot) struct Pending {
    object: Vec<u8>,
}

impl Pending {
    /// The object's bytes, which installation links.
    pub(in crate::aot) fn object(&self) -> &[u8] {
        &self.object
    }
}

/// The AOT projection of `program`, for `target`, its entry script named `path`.
pub(super) struct Aot<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) target: &'a NativeTarget,
    pub(super) path: String,
}

quench_stack::projection!([] Aot<'_> => Emit);

impl Projection for Aot<'_> {
    const TIER: Tier = Tier::Aot;
    /// The plan of the closed program, which only installation (`image_link`) makes an executable.
    type Residual = Pending;
    /// Why the projection refuses the program: the first row or fact it could not project.
    type Refusal = String;

    fn project(&mut self, _rows: &Combinator, _facts: &impl quench_rows::projection::Facts) -> Result<Pending, String> {
        Err("a combinator alone is no closed program".into())
    }

    fn project_region(&mut self, _region: &Region, _facts: &impl quench_rows::projection::Facts) -> Result<Pending, String> {
        Err("a region alone is no closed program".into())
    }

    fn project_program(
        &mut self,
        program: &Program,
        facts: &impl quench_rows::projection::Facts,
    ) -> Result<Pending, String> {
        if !facts.holds(CLOSED_WORLD) {
            return Err("an open world".into());
        }
        if *program != regions(self.program) {
            return Err("a program that is not the closed program's own regions".into());
        }
        super::module::object(self.program, self.target, &self.path).map(|object| Pending { object })
    }
}

/// The closed program's functions as regions of rows: each block the rows of its instructions in order, left by the
/// edge its last instruction takes.
pub(super) fn regions(program: &ResidualProgram) -> Program {
    let regions = (0..program.functions.len()).map(|index| region(program, index)).collect();
    Program { regions, entry: FunctionId(0) }
}

/// Function `index` as a region: its blocks at the projection's leaders (`function::leaders`).
fn region(program: &ResidualProgram, index: usize) -> Region {
    let code: Vec<WideInstruction> = program.function(index).instructions().collect();
    let leaders = super::function::leaders(&code);
    let starts: Vec<usize> = (0..code.len()).filter(|&pc| leaders[pc]).collect();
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
