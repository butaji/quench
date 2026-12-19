use super::ClosedProgram;
use super::io::ScalarHost;
use super::number::{self, Control};
use super::slot::{Frame, Slot};
use crate::Value;
use crate::staged::Operation;

impl ClosedProgram<'_, super::Module> {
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
        let Some(Some(plan)) = self.projection.loops.get(pc) else {
            return false;
        };
        if !matches!(row, Operation::Jump) {
            return false;
        }
        let Some(_) = number::repeat_relational(
            *plan,
            &mut frame.words,
            &self.projection.constants,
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
        let control = number::execute(row, &mut frame.words, &self.projection.constants, truth);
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

impl ClosedProgram<'_, super::Bare> {
    pub(crate) fn execute_lua<H: super::io::BareScalarHost>(
        &self,
        host: &mut H,
    ) -> Result<(), H::Error> {
        let function = self.program.function(0);
        let mut frame = Frame::new(
            usize::from(function.registers),
            usize::from(function.locals),
        );
        frame.registers.fill(Slot::Nil);
        frame.locals.fill(Slot::Nil);
        let mut pc = 0usize;
        loop {
            let (instruction, row) = self.rows[pc];
            let control = match self.reduce_counted_add(pc, row, &mut frame) {
                Some(control) => control,
                None => self.step_lua(instruction, row, &mut frame, host)?,
            };
            match control {
                Control::Next => pc += 1,
                Control::Jump => pc = instruction.jump_target() as usize,
                Control::Branch(take) => pc = branch_target(pc, instruction, take),
                Control::Return(_) => return Ok(()),
            }
        }
    }
}

impl ClosedProgram<'_, super::Bare> {
    fn reduce_counted_add(
        &self,
        pc: usize,
        row: Operation<u64, ()>,
        frame: &mut Frame,
    ) -> Option<Control> {
        if !matches!(
            row,
            Operation::CountedLoop(crate::staged::CountedLoop {
                phase: crate::staged::LoopPhase::Step { .. },
                ..
            })
        ) {
            return None;
        }
        let plan = self.projection.counted_adds.get(pc)?.as_ref()?;
        let key = plan.window.counter().index();
        let state = frame.loop_states.get(key)?.as_ref().copied()?;
        let Slot::Number(sum) = frame.registers[plan.sum.index()] else {
            return None;
        };
        let result = super::exact::repeat_counted_add(
            state,
            sum,
            plan.delta,
            crate::staged::induction::BACK_EDGE_BATCH,
        )?;
        frame.loop_states[key] = Some(result.state);
        frame.write(plan.window.counter(), Slot::Number(result.state.counter));
        frame.write(plan.visible, Slot::Number(result.state.counter));
        frame.write(plan.sum, Slot::Number(result.sum));
        Some(Control::Branch(result.continues))
    }
}

impl ClosedProgram<'_, super::Bare> {
    fn step_lua<H: super::io::BareScalarHost>(
        &self,
        instruction: crate::bytecode::WideInstruction,
        row: Operation<u64, ()>,
        frame: &mut Frame,
        host: &mut H,
    ) -> Result<Control, H::Error> {
        if let Some(control) = super::host::dispatch_lua(
            self.program,
            self.projection.lua_parser,
            frame,
            row,
            &self.projection.lua_constants,
            host,
        )? {
            return Ok(control);
        }
        Ok(self.step_lua_row(instruction, row, frame))
    }

    fn step_lua_row(
        &self,
        instruction: crate::bytecode::WideInstruction,
        row: Operation<u64, ()>,
        frame: &mut Frame,
    ) -> Control {
        if let Some(control) =
            local_lua_row(instruction, row, frame, &self.projection.lua_constants)
        {
            return control;
        }
        let control = exact_lua_row(row, frame, &self.projection.lua_constants);
        frame.sync_lua(instruction);
        control
    }
}

fn local_lua_row(
    instruction: crate::bytecode::WideInstruction,
    row: Operation<u64, ()>,
    frame: &mut Frame,
    constants: &[Option<super::exact::ExactNumber>],
) -> Option<Control> {
    match row {
        Operation::Move {
            destination,
            source,
        } => {
            frame.write(destination, frame.registers[source.index()]);
        }
        Operation::LoadConst { destination, .. } => {
            frame.write(destination, lua_constant(instruction, constants)?);
        }
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } => {
            local_lua_environment(row, frame)?;
        }
        _ => return None,
    }
    Some(Control::Next)
}

fn local_lua_environment(row: Operation<u64, ()>, frame: &mut Frame) -> Option<()> {
    match row {
        Operation::LoadEnvLocal {
            destination,
            slot: 0,
        } => frame.write(destination, frame.locals[0]),
        Operation::StoreEnvLocal {
            source,
            slot: 0,
            result,
            ..
        } => {
            let value = frame.registers[source.index()];
            frame.locals[0] = value;
            if let Some(result) = result {
                frame.write(result, value);
            }
        }
        _ => return None,
    }
    Some(())
}

fn lua_constant(
    instruction: crate::bytecode::WideInstruction,
    constants: &[Option<super::exact::ExactNumber>],
) -> Option<Slot> {
    constants
        .get(instruction.constant_index())
        .copied()
        .map(|value| value.map_or(Slot::Nil, Slot::Number))
}

fn exact_lua_row(
    row: Operation<u64, ()>,
    frame: &mut Frame,
    constants: &[Option<super::exact::ExactNumber>],
) -> Control {
    match row {
        Operation::Number(crate::staged::NumberOperation::Arithmetic(op)) => {
            let (Some(Slot::Number(left)), Some(Slot::Number(right))) = (
                frame.read_lua_operand(op.left, constants),
                frame.read_lua_operand(op.right, constants),
            ) else {
                unreachable!("preproved exact arithmetic operands")
            };
            frame.write(op.destination, Slot::Number(super::exact::add(left, right)));
            Control::Next
        }
        Operation::Number(crate::staged::NumberOperation::IncDec(op)) => {
            let Slot::Number(value) = frame.registers[op.source.index()] else {
                unreachable!("preproved exact increment source")
            };
            let delta = if op.decrement { -1 } else { 1 };
            frame.write(
                op.destination,
                Slot::Number(super::exact::add(
                    value,
                    super::exact::ExactNumber::Int(delta),
                )),
            );
            Control::Next
        }
        Operation::CountedLoop(edge) => counted_loop(edge, frame),
        Operation::Jump => Control::Jump,
        Operation::JumpIf {
            register, taken, ..
        } => Control::Branch(lua_truth(frame.registers[register.index()]) == taken),
        Operation::Nop => Control::Next,
        Operation::Return { .. } => Control::Return(0),
        _ => unreachable!("closed Lua plan admitted unsupported row"),
    }
}

fn counted_loop(edge: crate::staged::CountedLoop, frame: &mut Frame) -> Control {
    use crate::staged::LoopPhase;
    let registers = edge.window.registers();
    let key = registers[0].index();
    match edge.phase {
        LoopPhase::Prep => {
            let (Some(Slot::Number(init)), Some(Slot::Number(limit)), Some(Slot::Number(step))) = (
                frame.registers.get(registers[0].index()).copied(),
                frame.registers.get(registers[1].index()).copied(),
                frame.registers.get(registers[2].index()).copied(),
            ) else {
                unreachable!("preproved exact loop inputs")
            };
            match super::exact::prepare_loop(init, limit, step) {
                Ok(super::exact::ExactLoopPrep::Skip) => {
                    frame.loop_states[key] = None;
                    Control::Branch(true)
                }
                Ok(super::exact::ExactLoopPrep::Run(state)) => {
                    frame.loop_states[key] = Some(state);
                    frame.write(registers[0], Slot::Number(state.counter));
                    Control::Branch(false)
                }
                Err(super::exact::ExactLoopError::ZeroStep) => {
                    unreachable!("static proof excludes zero loop step")
                }
            }
        }
        LoopPhase::Step { register } => {
            let Some(state) = frame.loop_states.get_mut(key).and_then(Option::as_mut) else {
                unreachable!("step is reached only after loop preparation")
            };
            let continues = super::exact::advance_loop(state);
            let counter = state.counter;
            frame.write(registers[0], Slot::Number(counter));
            frame.write(register, Slot::Number(counter));
            Control::Branch(continues)
        }
    }
}

fn lua_truth(value: Slot) -> bool {
    match value {
        Slot::Nil => false,
        Slot::Value(value) => {
            !value.is_undefined() && !value.is_null() && value.as_bool() != Some(false)
        }
        _ => true,
    }
}
