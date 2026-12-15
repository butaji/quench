//! Associate each floating register with the field or row that supplied it.
//! No dynamic value may select a branch, key, callee or storage location.
use super::*;
use crate::staged::CallOperation;

pub(in super::super) struct Recording {
    registers: Vec<Option<Source>>,
    fields: Vec<(Field, Source)>,
    expressions: Vec<Expression>,
}

fn bits(slot: Slot) -> Option<u64> {
    (slot.ty == Type::NUMBER).then_some(())?;
    slot.value.word.as_constant()
}

impl Recording {
    #[cold]
    pub(in super::super) fn new(width: usize) -> Self {
        Self {
            registers: vec![None; width],
            fields: Vec::new(),
            expressions: Vec::new(),
        }
    }

    fn operand(&self, frame: &AbstractFrame, operand: Operand) -> Option<Source> {
        let value = bits(frame.operand_slot(operand)?)?;
        Some(
            operand
                .register_index()
                .and_then(|r| self.registers[(r).index()])
                .unwrap_or(Source::Literal(value)),
        )
    }

    fn push(&mut self, expression: Expression) -> Source {
        let index = self.expressions.len();
        self.expressions.push(expression);
        Source::Result(index)
    }

    #[cold]
    fn field(
        &mut self,
        run: &Run,
        base: Register,
        atom: crate::bytecode::Atom,
    ) -> Option<&mut Source> {
        let Memory::Objects(store) = &run.memory else {
            return None;
        };
        let site = super::super::super::views::single(&run.stage, run.frame.slot(base))?;
        let key = (site, atom);
        if !store.record(site) || !run.stage.objects.definite.contains(&key) {
            return None;
        }
        bits(*run.stage.objects.cells.get(&key)?)?;
        let i = self
            .fields
            .iter()
            .position(|(at, _)| *at == key)
            .unwrap_or_else(|| {
                let index = self.fields.len();
                self.fields.push((key, Source::Input(index)));
                index
            });
        Some(&mut self.fields[i].1)
    }

    fn access(&mut self, run: &Run, row: Row, atom: crate::bytecode::Atom) -> Option<()> {
        match row {
            Row::GetField {
                base, destination, ..
            } => {
                let r = base.register_index()?;
                let site = super::super::super::views::single(&run.stage, run.frame.slot(r))?;
                let value = run.stage.objects.cells.get(&(site, atom))?;
                let input = if value.ty == Type::NUMBER {
                    Some(*self.field(run, r, atom)?)
                } else {
                    None
                };
                self.registers[(destination).index()] = input;
            }
            Row::SetField {
                base: Some(base),
                value,
                ..
            } => {
                let input = self.operand(&run.frame, Operand::register(value))?;
                *self.field(run, base, atom)? = input;
            }
            _ => return None,
        }
        Some(())
    }

    pub(in super::super) fn observe(
        &mut self,
        run: &Run,
        row: Row,
        effect: Option<Effect>,
    ) -> Option<()> {
        if let Some(Effect::Field { atom, .. }) = effect {
            return self.access(run, row, atom);
        }
        let frame = &run.frame;
        let (dst, value) = match row {
            Row::Move {
                source,
                destination,
            } => (destination, self.registers[(source).index()]),
            Row::LoadConst { destination, .. } | Row::LoadCapture { destination, .. } => {
                (destination, None)
            }
            Row::CountedLoop(edge) => {
                let window = edge.window;
                for reg in [window.counter(), window.limit(), window.step()] {
                    singleton(frame.slot(reg))?;
                }
                return Some(());
            }
            Row::Unary { destination, .. } => (destination, None),
            Row::ElementRead {
                destination, key, ..
            } => {
                singleton(frame.operand_slot(key)?)?;
                (destination, None)
            }
            _ => self.compute(frame, row, effect)?,
        };
        self.registers[(dst).index()] = value;
        Some(())
    }

    fn compute(
        &mut self,
        frame: &AbstractFrame,
        row: Row,
        effect: Option<Effect>,
    ) -> Option<(Register, Option<Source>)> {
        Some(match row {
            Row::Number(NumberOperation::Arithmetic(op)) => {
                let [a, b] = [op.left, op.right].map(|arg| self.operand(frame, arg));
                let result = match (a, b) {
                    (Some(a), Some(b)) => Some(self.push(Expression::Pair(op.operation, [a, b]))),
                    (None, None) if op.operation.integral() => None,
                    _ => return None,
                };
                (op.destination, result)
            }
            Row::Call(CallOperation::Site(site)) => {
                let Effect::Math {
                    call: MathCall::Unary(call),
                    first,
                    second: None,
                } = effect?
                else {
                    return None;
                };
                let arg = self.operand(frame, Operand::register(first))?;
                (site.result, Some(self.push(Expression::Unary(call, arg))))
            }
            _ => return None,
        })
    }

    #[cold]
    pub(super) fn close(self, run: &Run, count: usize) -> Option<Cycle> {
        // Bound both the block signature and straight-line code size.
        const MAX_EXPRESSIONS: usize = 1 << 12;
        if self.fields.len() > usize::from(u8::MAX) || self.expressions.len() > MAX_EXPRESSIONS {
            return None;
        }
        let mut fields = Vec::new();
        for (field, next) in self.fields {
            let initial = bits(*run.stage.objects.cells.get(&field)?)?;
            fields.push(Carry {
                field,
                initial,
                next,
                result: Cell::new(0),
            });
        }
        Some(Cycle {
            fields,
            count,
            expressions: self.expressions,
        })
    }
}
