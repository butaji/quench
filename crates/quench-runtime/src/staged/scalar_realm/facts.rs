use crate::bytecode::Register;
use crate::staged::abstract_host::HostObject;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fact {
    Number(Option<u32>),
    Scalar,
    Undefined,
    Host(HostObject),
    NumberFunction,
    Unknown,
}

impl Fact {
    pub(super) fn join(self, other: Self) -> Self {
        use Fact::*;
        match (self, other) {
            (a, b) if a == b => a,
            (Number(a), Number(b)) => Number(if a == b { a } else { None }),
            (Number(_), Scalar | Undefined)
            | (Scalar | Undefined, Number(_))
            | (Scalar | Undefined, Scalar | Undefined) => Scalar,
            _ => Unknown,
        }
    }

    pub(super) const fn is_number(self) -> bool {
        matches!(self, Self::Number(_))
    }
    pub(super) const fn is_scalar(self) -> bool {
        matches!(self, Self::Number(_) | Self::Scalar | Self::Undefined)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct State {
    values: Vec<Fact>,
    register_count: usize,
}

impl State {
    pub(super) fn new(registers: usize, locals: usize) -> Self {
        Self {
            values: vec![Fact::Undefined; registers + locals],
            register_count: registers,
        }
    }
    pub(super) fn register(&self, slot: Register) -> Option<Fact> {
        let index = slot.raw() as usize;
        (index < self.register_count).then(|| self.values[index])
    }
    pub(super) fn write_register(&mut self, slot: Register, fact: Fact) -> Option<()> {
        let index = slot.raw() as usize;
        if index >= self.register_count {
            return None;
        }
        self.values[index] = fact;
        Some(())
    }
    pub(super) fn local(&self, slot: u16) -> Option<Fact> {
        self.values
            .get(self.register_count + usize::from(slot))
            .copied()
    }
    pub(super) fn write_local(&mut self, slot: u16, fact: Fact) -> Option<()> {
        *self
            .values
            .get_mut(self.register_count + usize::from(slot))? = fact;
        Some(())
    }
    pub(super) fn join_from(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (held, incoming) in self.values.iter_mut().zip(&other.values) {
            let joined = held.join(*incoming);
            changed |= joined != *held;
            *held = joined;
        }
        changed
    }
}
