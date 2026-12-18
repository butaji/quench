use super::ClosedProgram;
use super::io::ScalarHost;
use super::number::{self, Control};
use super::slot::{Frame, Slot};
use crate::Value;
use crate::staged::Operation;

impl ClosedProgram<'_> {
    pub(crate) fn execute<H: ScalarHost>(&self, host: &mut H) -> Result<Value, H::Error> {
        let function = self.program.function(0);
        let mut frame = Frame::new(
            usize::from(function.registers),
            usize::from(function.locals),
        );
        self.run(&mut frame, host)
    }

    fn run<H: ScalarHost>(&self, frame: &mut Frame, host: &mut H) -> Result<Value, H::Error> {
        let mut pc = 0usize;
        loop {
            let (instruction, row) = self.rows[pc];
            if self.reduce_loop(pc, row, frame) {
                pc = instruction.jump_target() as usize;
                continue;
            }
            match self.step(instruction, row, frame, host)? {
                Control::Next => pc += 1,
                Control::Jump => pc = instruction.jump_target() as usize,
                Control::Branch(take) => pc = branch_target(pc, instruction, take),
                Control::Return(bits) => return Ok(Value::from_bits(bits)),
            }
        }
    }

    fn reduce_loop(&self, pc: usize, row: Operation<u64, ()>, frame: &mut Frame) -> bool {
        let Some(Some(plan)) = self.loops.get(pc) else {
            return false;
        };
        if !matches!(row, Operation::Jump) {
            return false;
        }
        let Some(_) = number::repeat_relational(
            *plan,
            &mut frame.words,
            &self.constants,
            crate::staged::induction::BACK_EDGE_BATCH,
        ) else {
            return false;
        };
        for register in plan.written_registers() {
            frame.registers[register.index()] =
                Slot::Value(Value::from_bits(frame.words[register.index()]));
        }
        true
    }

    fn step<H: ScalarHost>(
        &self,
        instruction: crate::bytecode::WideInstruction,
        row: Operation<u64, ()>,
        frame: &mut Frame,
        host: &mut H,
    ) -> Result<Control, H::Error> {
        if let Some(control) = super::host::dispatch(self.program, frame, row, host)? {
            return Ok(control);
        }
        if let Some(control) = local_row(frame, row) {
            return Ok(control);
        }
        let truth = host_truth(host, frame, row);
        let control = number::execute(row, &mut frame.words, &self.constants, truth);
        if !matches!(control, Control::Return(_)) {
            frame.sync(instruction);
        }
        Ok(control)
    }
}

fn local_row(frame: &mut Frame, row: Operation<u64, ()>) -> Option<Control> {
    match row {
        Operation::Move {
            destination,
            source,
        } => frame.write(destination, frame.registers[source.index()]),
        Operation::LoadLocalPlain { destination, slot } => {
            frame.write(destination, frame.locals[usize::from(slot)])
        }
        Operation::StoreLocalPlain {
            source,
            slot,
            result,
        } => {
            let value = frame.registers[source.index()];
            frame.locals[usize::from(slot)] = value;
            if let Some(result) = result {
                frame.write(result, value);
            }
        }
        _ => return None,
    }
    Some(Control::Next)
}

fn host_truth<H: ScalarHost>(host: &H, frame: &Frame, row: Operation<u64, ()>) -> Option<bool> {
    let Operation::JumpIf { register, .. } = row else {
        return None;
    };
    match frame.registers[register.index()] {
        Slot::ArgumentText(index) => {
            Some(host.argument(index).is_some_and(|text| !text.is_empty()))
        }
        _ => None,
    }
}

fn branch_target(pc: usize, instruction: crate::bytecode::WideInstruction, take: bool) -> usize {
    if take {
        instruction.jump_target() as usize
    } else {
        pc + 1
    }
}
