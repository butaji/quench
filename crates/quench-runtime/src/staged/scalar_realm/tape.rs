use crate::bytecode::{Function, WideInstruction};
use crate::staged::{DecodeContext, Operation};

pub(super) type Row = (WideInstruction, Operation<u64, ()>);

pub(super) struct Decoder<'a> {
    function: &'a Function,
    context: DecodeContext<'a>,
    slots: Vec<Option<Row>>,
}

impl<'a> Decoder<'a> {
    pub(super) fn new(function: &'a Function, context: DecodeContext<'a>) -> Self {
        Self {
            function,
            context,
            slots: vec![None; function.code.len()],
        }
    }

    pub(super) fn get(&mut self, pc: usize) -> Option<Row> {
        if self.slots[pc].is_none() {
            let instruction = self.function.instruction_at(pc);
            self.slots[pc] = Operation::<u64, ()>::decode_projected(
                instruction,
                self.context,
                (|| (), ()),
                true,
            )
            .map(|row| (instruction, row));
        }
        self.slots[pc]
    }

    pub(super) fn finish(mut self) -> Tape {
        // A proof may succeed while an unreachable instruction is undecodable.
        for pc in 0..self.slots.len() {
            if self.get(pc).is_none() {
                return Tape { rows: None };
            }
        }
        Tape {
            rows: self.slots.into_iter().collect(),
        }
    }
}

pub(super) struct Tape {
    rows: Option<Vec<Row>>,
}

impl Tape {
    pub(super) fn rows(&self) -> Option<&[Row]> {
        self.rows.as_deref()
    }
}
