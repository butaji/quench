//! Compose pure integer return rows. A captured cell is a symbolic input
//! until the activation that installed its parameter home. Terms cancel
//! only by origin, never by coincident ranges or sample values.
use super::{Abstract, DecodeContext, Effect, ResidualProgram, Solution, Solved, closure};
use crate::bytecode::{Operand, Register, unfold};
use crate::staged::abstract_bindings::ParameterHome;
use crate::staged::abstract_frame::{Slot, Snapshot};
use crate::staged::{Allocation, CallOperation, Invocation, NumberOperation, Operation};
use crate::vm::operations::{NumberArithmetic, binary_operator};

const MAX_TERMS: usize = 2;
const ROW_BUDGET: usize = 32;

type Row = Operation<(), ()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactSum([Operand; 2]);

impl ExactSum {
    /// Reuse a checked sum at a later point of the same straight-line
    /// block. The original instruction may itself overwrite an input.
    pub(super) fn preserved(context: DecodeContext<'_>, code: &[crate::bytecode::WideInstruction],
        rows: &[Option<Snapshot>], before: usize, mut arg: Register) -> Option<Self> {
        for at in (0..before).rev() {
            let ins = code[at];
            if !ins.written_registers().any(|r| r == arg) { continue }
            let row = rows[at].as_ref()?;
            if ins.op() == crate::bytecode::Op::Move && row.effect.is_none() {
                arg = ins.register_b();
                continue
            }
            let operands = crate::staged::abstract_flow::IntegerArithmetic::read(ins, row, context)?.checked_sum()?;
            for input in operands.into_iter().filter_map(Operand::register_index) {
                if code[at..].iter().any(|i| i.written_registers().any(|r| r == input)) { return None }
            }
            return Some(Self(operands))
        }
        None
    }

    pub(in crate::staged) fn operation(self, destination: Register) -> NumberOperation {
        let [a, b] = self.0;
        crate::staged::numeric::int32_binary_operation(binary_operator::Addition, destination, a, b)
            .expect("addition has a numeric row")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Argument(u16),
    Cell(u16),
}

#[derive(Clone, Default)]
struct Form(Vec<(Origin, bool)>);

impl Form {
    #[cold]
    fn input(origin: Origin) -> Self {
        Self(vec![(origin, false)])
    }

    #[cold]
    fn extend(&mut self, rhs: &Self, negate: bool) -> Option<()> {
        for &(origin, negative) in &rhs.0 {
            let sign = negative ^ negate;
            if let Some(i) = self.0.iter().position(|&x| x == (origin, !sign)) {
                self.0.swap_remove(i);
            } else {
                self.0.push((origin, sign));
            }
        }
        // Only keep sums small enough to become a single binary row.
        (self.0.len() <= MAX_TERMS).then_some(())
    }

    fn sum(&self, args: &[Register], row: &Snapshot) -> Option<ExactSum> {
        let [(Origin::Argument(a), false), (Origin::Argument(b), false)] = self.0.as_slice() else {
            return None;
        };
        let [left, right] = [*args.get(*a as usize)?, *args.get(*b as usize)?];
        let x = row.slots.get(left.index())?.integer_range()?;
        let y = row.slots.get(right.index())?.integer_range()?;
        if left.raw().max(right.raw()) > Operand::PAYLOAD_MASK || !x.checked_add(y)?.fits_int32() {
            return None;
        }
        Some(ExactSum([Operand::register(left), Operand::register(right)]))
    }
}

struct Scope<'a> {
    stage: &'a Abstract,
    program: &'a ResidualProgram,
    ctx: DecodeContext<'a>,
    solution: &'a Solution,
}

struct Frame {
    regs: Vec<Option<Form>>,
    cells: Vec<(u16, u16)>,
}

impl Frame {
    #[cold]
    fn cell(&self, slot: u16) -> Form {
        let origin =
            self.cells.iter().find(|&&(id, _)| id == slot).map_or(Origin::Cell(slot), |&(_, p)| Origin::Argument(p));
        Form::input(origin)
    }

    fn read(&self, reg: Register) -> Option<&Form> {
        self.regs.get(reg.index())?.as_ref()
    }

    fn apply(&self, form: Form, args: &[Register]) -> Option<Form> {
        let mut result = Form::default();
        for (origin, negative) in form.0 {
            match origin {
                Origin::Cell(slot) => result.extend(&self.cell(slot), negative)?,
                Origin::Argument(p) => result.extend(self.read(*args.get(p as usize)?)?, negative)?,
            }
        }
        Some(result)
    }

    fn arithmetic(&self, row: &Snapshot, op: crate::staged::numeric::ArithmeticOperation) -> Option<Form> {
        let left = op.left.register_index()?;
        let right = op.right.register_index()?;
        let x = row.slots[left.index()].integer_range()?;
        let y = row.slots[right.index()].integer_range()?;
        let (range, subtract) = match op.operation {
            NumberArithmetic::Add => (x.checked_add(y)?, false),
            NumberArithmetic::Subtract => (x.subtract(y)?, true),
            _ => return None,
        };
        if !range.fits_int32() {
            return None;
        }
        let mut result = self.read(left)?.clone();
        result.extend(self.read(right)?, subtract)?;
        Some(result)
    }
}

impl Scope<'_> {
    #[cold]
    fn frame(&self, body: &Solved) -> Option<Frame> {
        let f = self.program.function(body.source as usize);
        if !super::tails::transparent(self.program, body) {
            return None;
        }
        let mut regs = vec![None; usize::from(f.registers)];
        let mut cells = Vec::new();
        for (p, r) in unfold::parameter_homes(f) {
            regs[r.index()] = Some(Form::input(Origin::Argument(p)));
        }
        for p in 0..f.params {
            match self.stage.bindings().homes.get(&(body.source, p)) {
                Some(ParameterHome::Register(r)) => regs[r.index()] = Some(Form::input(Origin::Argument(p))),
                Some(ParameterHome::Cell(slot)) => cells.push((*slot, p)),
                Some(ParameterHome::Unused) | None => {}
            }
        }
        Some(Frame { regs, cells })
    }

    #[cold]
    fn arguments(&self, site: Invocation) -> Option<Vec<Register>> {
        super::closed::register_call(site)?;
        Some(site.arguments.registers(&self.program.method_arguments).collect())
    }

    #[cold]
    fn prove(&self, target: u32, budget: &mut usize) -> Option<Form> {
        let body = self.solution.solved.get(target as usize)?.as_ref()?;
        let source = self.solution.bodies[body.source as usize].as_ref()?;
        let block = source.blocks.ranges.first()?;
        *budget = budget.checked_sub(block.len())?;
        let mut frame = self.frame(body)?;
        for pc in block.clone() {
            let ins = source.code[pc];
            let row = body.before[pc].as_ref()?;
            if ins.writes_current_this() || ins.writes_numeric_local() {
                return None;
            }
            let plain = Row::completion_split(ins)?.0;
            let op = Row::decode_projected(plain, self.ctx, (|| (), ()), false)?;
            if matches!(row.effect, Some(Effect::Virtual)) {
                if ins.returns_from_frame() || !matches!(op, Row::LoadEnvLocal { .. } | Row::LoadLocalPlain { .. }) {
                    return None;
                }
                continue;
            }
            let op = op.project_with(row.arguments, row.effect);
            if let Row::Return { source } = op {
                return frame.read(source).cloned();
            }
            let (dst, value) = self.step(&frame, op, row, budget)?;
            if ins.returns_from_frame() {
                return value;
            }
            *frame.regs.get_mut(dst.index())? = value;
        }
        None
    }

    fn step(&self, frame: &Frame, op: Row, row: &Snapshot, budget: &mut usize) -> Option<(Register, Option<Form>)> {
        let (dst, value) = match (op, row.effect) {
            (Row::Number(NumberOperation::Arithmetic(op)), None) => (op.destination, Some(frame.arithmetic(row, op)?)),
            (Row::Call(CallOperation::Site(site)), Some(Effect::Direct(target))) => {
                let args = self.arguments(site)?;
                (site.result, Some(frame.apply(self.prove(target, budget)?, &args)?))
            }
            _ => return self.transfer(frame, op, row.effect),
        };
        Some((dst, value))
    }

    // A statically known closure carries no numeric term. Clear its
    // destination so a previous occupant cannot become a later input.
    fn binding(&self, frame: &Frame, dst: Register, slot: u16, value: Slot) -> Option<(Register, Option<Form>)> {
        if value.integer_range().is_some() {
            return Some((dst, Some(frame.cell(slot))));
        }
        closure(self.stage, value)?;
        Some((dst, None))
    }

    fn transfer(&self, frame: &Frame, op: Row, effect: Option<Effect>) -> Option<(Register, Option<Form>)> {
        Some(match (op, effect) {
            (Row::Move { destination, source }, None | Some(Effect::Alias(_))) => {
                (destination, frame.read(source).cloned())
            }
            (
                Row::LoadCapture { destination, .. } | Row::LoadEnvLocal { destination, .. },
                Some(Effect::Environment { slot, value, write: false }),
            ) => {
                self.binding(frame, destination, slot, value)?
            }
            (Row::Allocate { destination, allocation: Allocation::Closure { .. }, .. }, None) => (destination, None),
            _ => return None,
        })
    }

    fn edit(&self, body: &Solved, pc: usize) -> Option<ExactSum> {
        let row = body.before[pc].as_ref()?;
        let Effect::Direct(target) = row.effect? else {
            return None;
        };
        let ins = self.solution.bodies[body.source as usize].as_ref()?.code[pc];
        let op = Row::decode_projected(ins, self.ctx, (|| (), ()), false)?.project_with(row.arguments, row.effect);
        let Row::Call(CallOperation::Site(site)) = op else {
            return None;
        };
        if site.returns || ins.returns_from_frame() || ins.writes_current_this() {
            return None;
        }
        let args = self.arguments(site)?;
        let mut budget = ROW_BUDGET;
        self.prove(target, &mut budget)?.sum(&args, row)
    }
}

#[cold]
pub(super) fn compose(stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, solution: &mut Solution) {
    if !stage.closed() || stage.escaped() || stage.bindings_escaped() {
        return;
    }
    let scope = Scope { stage, program, ctx, solution };
    let mut edits = Vec::new();
    for (index, body) in solution.solved.iter().enumerate() {
        let Some(body) = body else { continue };
        if !body.edge_checks.is_empty() {
            continue;
        }
        for pc in 0..body.before.len() {
            if let Some(sum) = scope.edit(body, pc) {
                edits.push((index, pc, sum))
            }
        }
    }
    for (index, pc, sum) in edits {
        let row = solution.solved[index].as_mut().unwrap().before[pc].as_mut().unwrap();
        row.effect = Some(Effect::Sum(sum));
    }
}
