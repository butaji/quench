//! A private backing turns a formerly effectful computation into a
//! closed one. Run the same rows with singleton facts until a return,
//! an undecidable edge or the specialization budget is reached.
use super::{Abstract, AbstractFrame, DecodeContext, Effect, ResidualProgram, Slot, Solved, Type};
use crate::ValueType;
use crate::bytecode::{Operand, Register, WideInstruction};
use crate::staged::abstract_frame::AbstractControl;
use crate::staged::abstract_objects::ViewAccess;
use crate::staged::abstract_stage::{AbstractValue, Site};
use crate::staged::{Concrete, NumberOperation, Operation, Step, step};
use crate::typed_ir::IntRange;

mod calls;
pub(super) use calls::register_call;
mod repeat;
mod scalar;
mod store;
pub use scalar::{Kernel, Reduction};

type Row = Operation<AbstractValue, ()>;
const CALL_DEPTH: usize = 24;
const ROW_BUDGET: usize = 1 << 19;

struct Local {
    backing: Site,
    data: Vec<u8>,
}

impl Local {
    fn access(&mut self, frame: &mut AbstractFrame, op: Row, access: ViewAccess) -> Option<()> {
        let (index, reg) = match op {
            Row::ElementRead {
                key, destination, ..
            } if !access.write() => (key, destination),
            Row::ElementWrite { key, value, .. } if access.write() => {
                (Operand::register(key), value)
            }
            _ => return None,
        };
        let index = singleton(frame.operand_slot(index)?)?;
        let (bits, length) = access.packed_bits()?;
        if self.backing != access.backing()
            || !(1..=length).contains(&index)
            || length.div_ceil(u8::BITS) as usize > self.data.len()
        {
            return None;
        }
        let base = self.data.as_mut_ptr() as u64;
        let mut concrete = Concrete::new();
        let index = u64::from(index);
        if access.write() {
            let slot = frame.slot(reg);
            if slot.ty != Type::language(ValueType::Boolean) {
                return None;
            }
            bits.write(&mut concrete, base, index, slot.presence().known()?);
        } else {
            let bit = bits.read(&mut concrete, base, index);
            frame.slots[(reg).index()] = Slot::of_ints(IntRange::singleton(bit as i32));
        }
        Some(())
    }
}

/// A scratch slot may carry a raw binary64 word or a proven small
/// integer. Keep the original representation when crossing a call.
fn numeric(slot: Slot) -> Option<Slot> {
    if let Some(n) = singleton(slot) {
        return Some(Slot::of_ints(IntRange::singleton(n as i32)));
    }
    (slot.ty == Type::NUMBER && slot.value.word.as_constant().is_some()).then_some(slot)
}

fn singleton(slot: Slot) -> Option<u32> {
    let range = slot.ty.int_range()?;
    (range.fits_int32() && range.min == range.max).then_some(range.min as u32)
}

enum Memory {
    Packed(Local),
    Objects(store::Store),
}

struct Run {
    stage: Abstract,
    frame: AbstractFrame,
    memory: Memory,
}

impl Run {
    #[cold]
    fn start(body: &Solved) -> Option<Self> {
        let Effect::LocalBytes { backing, bytes } = body.before.first()?.as_ref()?.effect? else {
            return None;
        };
        if bytes as usize > ROW_BUDGET {
            return None;
        }
        let entry = body.entries.first()?.as_ref()?;
        let frame = Self::initial(entry);
        Some(Self {
            stage: Abstract::default(),
            frame,
            memory: Memory::Packed(Local {
                backing,
                data: vec![0; bytes as usize],
            }),
        })
    }

    #[cold]
    fn initial(entry: &AbstractFrame) -> AbstractFrame {
        let mut frame = AbstractFrame::new(entry.slots.len(), Slot::ANY);
        frame.constants = entry.constants.clone();
        frame.slots.fill(Slot::ANY);
        for (i, &slot) in entry.slots.iter().enumerate() {
            if let Some(slot) = numeric(slot) {
                frame.slots[i] = slot;
            }
        }
        frame
    }

    fn prepare(&mut self, row: &Row, effect: Option<Effect>, pc: usize) -> Option<()> {
        if admitted(row, effect, pc) {
            return Some(());
        }
        let Memory::Objects(store) = &mut self.memory else {
            return None;
        };
        match (row, effect) {
            (Row::GetField { .. } | Row::SetField { .. }, Some(Effect::Field { atom, .. })) => {
                store.field(&mut self.stage, &self.frame, row, atom)
            }
            (Row::JumpIf { register, .. }, None) => {
                self.frame.slot(*register).presence().known().map(|_| ())
            }
            (Row::Allocate { allocation, .. }, None | Some(Effect::EmptyRecord(_))) => {
                store.fresh(&self.stage, &mut self.frame, *allocation)
            }
            (
                Row::Binary {
                    operator,
                    left,
                    right,
                    ..
                },
                None,
            ) if matches!(
                crate::staged::Comparison::of_operator(*operator),
                crate::staged::Comparison::ValueEquality { .. }
            ) =>
            {
                numeric(self.frame.operand_slot(*left)?)?;
                numeric(self.frame.operand_slot(*right)?)?;
                Some(())
            }
            (Row::ElementRead { .. } | Row::ElementWrite { .. }, Some(Effect::Element { .. }))
            | (_, None) => store.prepare(&mut self.stage, &self.frame, row),
            _ => None,
        }
    }

    fn advance(&mut self, row: Row, effect: Option<Effect>) -> Option<Option<AbstractControl>> {
        if let Some(Effect::LocalElement(access)) = effect {
            let Memory::Packed(local) = &mut self.memory else {
                return None;
            };
            local.access(&mut self.frame, row, access)?;
            return Some(None);
        }
        let row = self.checked(row)?;
        let frame = &mut self.frame;
        frame.refinements.clear();
        frame.bounds.clear();
        frame.effect = None;
        frame.compared = crate::staged::abstract_frame::NOTHING_COMPARED;
        self.stage.take_pending();
        let control = match step(&mut self.stage, frame, row) {
            Step::Value(_) => None,
            Step::Control(control) => Some(control),
            Step::Unresolved => return None,
        };
        if self.stage.missed()
            || self.stage.escaped()
            || !matches!(
                frame.effect,
                None | Some(Effect::Branch(_) | Effect::Field { .. } | Effect::Element { .. } | Effect::EmptyRecord(_))
            )
        {
            return None;
        }
        if let Memory::Objects(store) = &mut self.memory {
            store.refine(frame);
        }
        Some(control)
    }

    /// Both inputs must be known. The integer row exits on overflow,
    /// so the successor exists only when the result fits too.
    fn checked(&self, row: Row) -> Option<Row> {
        if let Row::CompareJump { left, right, .. } = &row {
            for operand in [*left, *right] {
                singleton(self.frame.operand_slot(operand)?)?;
            }
        }
        if let Row::CountedLoop(edge) = &row {
            let range = edge.window;
            for register in [range.counter(), range.limit(), range.step()] {
                singleton(self.frame.slot(register))?;
            }
        }
        self.checked_number(row)
    }

    fn checked_number(&self, row: Row) -> Option<Row> {
        if let Row::Number(NumberOperation::Arithmetic(op)) = &row {
            let a = numeric(self.frame.operand_slot(op.left)?)?;
            let b = numeric(self.frame.operand_slot(op.right)?)?;
            if a.ty == Type::NUMBER || b.ty == Type::NUMBER || !op.operation.integral() {
                return Some(row);
            }
        }
        let Row::Number(op) = row else {
            return Some(row);
        };
        let operands = match op {
            NumberOperation::Arithmetic(pair) if pair.operation.integral() => {
                [pair.left, pair.right]
            }
            NumberOperation::Bitwise(pair) => [pair.left, pair.right],
            NumberOperation::Remainder(pair) => [pair.left, pair.right],
            _ => return None,
        };
        for operand in operands {
            singleton(self.frame.operand_slot(operand)?)?;
        }
        Some(Row::Number(op.by_facts(|_| true, None)))
    }

    fn result(&self, register: Register) -> Option<Slot> {
        let slot = self.frame.slot(register);
        if slot.ty == Type::language(ValueType::Boolean) {
            slot.presence().known()?;
            return Some(slot);
        }
        if slot.ty == Type::UNDEFINED || super::views::single(&self.stage, slot).is_some() {
            return Some(slot);
        }
        numeric(slot)
    }
}

fn admitted(row: &Row, effect: Option<Effect>, pc: usize) -> bool {
    match effect {
        Some(Effect::LocalBytes { .. }) => pc == 0 && matches!(row, Row::LoadConst { .. }),
        Some(Effect::LocalElement(_)) => true,
        Some(Effect::Branch(_)) => matches!(row, Row::JumpIf { .. } | Row::CompareJump { .. }),
        Some(Effect::Predicate(_)) => matches!(row, Row::JumpIf { .. }),
        None => matches!(
            row,
            Row::LoadConst { .. }
                | Row::Move { .. }
                | Row::Number(_)
                | Row::Equality { .. }
                | Row::CountedLoop(_)
                | Row::Jump
                | Row::CompareJump { .. }
                | Row::Return { .. }
        ),
        _ => false,
    }
}

/// The initial fixpoint is an upper bound on every entry. A summary
/// shared by several versions does not supply a unique source proof.
#[cold]
fn constants<R: Reduction>(execution: calls::Execution<'_>) -> Vec<(usize, Slot)> {
    let solution = execution.solution;
    let mut budget = ROW_BUDGET;
    let mut words = scalar::BUDGET;
    let mut proved = Vec::new();
    for (index, body) in solution.solved.iter().enumerate() {
        if budget == 0 {
            break;
        }
        let Some(body) = body else { continue };
        if !execution.unique(index, body) {
            continue;
        }
        if let Some(slot) = execution.scalar::<R>(body, &mut words) {
            proved.push((index, slot));
            continue;
        }
        let Some(mut run) = execution.start(body) else {
            continue;
        };
        if let Some(slot) =
            execution.evaluate::<R>(&mut run, index, CALL_DEPTH, &mut budget, &mut words, None)
            && (singleton(slot).is_some() || slot.ty == Type::language(ValueType::Boolean))
            && run.memory.private(execution.facts, solution, index)
        {
            proved.push((index, slot));
        }
    }
    proved
}

/// Narrow the same solver with the proven scalar summaries. The initial
/// store remains unchanged unless a closed result was found.
#[cold]
pub(super) fn narrow<R: Reduction>(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
    initial: super::Solution,
) -> super::Solution {
    if stage.bare.is_none() || stage.escaped() || !stage.closed() {
        return initial;
    }
    let execution = calls::Execution {
        facts: stage,
        program,
        context,
        solution: &initial,
    };
    let constants = constants::<R>(execution);
    if constants.is_empty() {
        return initial;
    }
    fresh_solve(stage, program, context, entry, constants)
}

/// The program solved again in a fresh stage with the proven `constants` of its calls fixed, which replaces
/// `stage`. The calls `constants` name are then replaced by their results.
#[cold]
fn fresh_solve(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
    constants: Vec<(usize, Slot)>,
) -> super::Solution {
    let mut fresh = Abstract::default();
    fresh.bare.clone_from(&stage.bare);
    fresh.host_names.clone_from(&stage.host_names);
    let mut calls = super::Calls::new(program.functions.len(), true);
    calls.fixed.clone_from(&constants);
    let mut next = super::propagate(
        &mut fresh,
        &super::ProgramSet::single(program, context),
        entry,
        calls,
    );
    super::sequences::scalarize(&mut fresh, program, context, &next.bodies, &mut next.solved);
    replace_calls(program, context, &mut next.solved, &constants);
    if !fresh.escaped() {
        next.retain_called(&fresh);
    }
    *stage = fresh;
    next
}

/// Only a plain, single-result call can disappear. Construction and
/// forwarding preserve their own invocation protocols.
#[cold]
fn replace_calls(
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    solved: &mut [Option<Solved>],
    fixed: &[(usize, Slot)],
) {
    for body in solved.iter_mut().flatten() {
        let function = program.function(body.source as usize);
        for (pc, before) in body.before.iter_mut().enumerate() {
            let Some(row) = before else { continue };
            let Some(Effect::Direct(target)) = row.effect else {
                continue;
            };
            if crate::staged::Invocation::of(function.instruction_at(pc), context)
                .and_then(calls::register_call)
                .is_none()
            {
                continue;
            }
            let Ok(i) = fixed.binary_search_by_key(&(target as usize), |item| item.0) else {
                continue;
            };
            let slot = fixed[i].1;
            let value = if slot.ty == Type::language(ValueType::Boolean) {
                slot.presence().known().map(crate::Value::boolean)
            } else {
                crate::staged::abstract_host::numbers::exact_number(slot)
            };
            if let Some(value) = value {
                row.effect = Some(Effect::Constant(value));
            }
        }
    }
}

impl Memory {
    /// A field may outlive the call. Erase it only if every observer
    /// belongs to this execution and every helper enters through it.
    #[cold]
    fn private(&self, stage: &Abstract, solution: &super::Solution, root: usize) -> bool {
        let Self::Objects(store) = self else {
            return true;
        };
        let Some(entry) = solution.solved[root]
            .as_ref()
            .and_then(|b| b.entries[0].as_ref())
        else {
            return false;
        };
        let Some(receiver) = super::views::single(stage, entry.slot(Register::from_raw(0))) else {
            return false;
        };
        let inside = |body| store.visited.contains(body);
        let confined = |body: usize| {
            body == root
                || (body != solution.entry
                    && solution.callers[body]
                        .iter()
                        .all(|&caller| inside(caller as usize)))
        };
        !stage.objects.released.contains(receiver as usize)
            && store.visited.iter().all(confined)
            && store.writes.iter().all(|atom| {
                solution
                    .readers
                    .observers(receiver, crate::bytecode::Atom::from_raw(atom as u32))
                    .all(inside)
            })
    }
}
