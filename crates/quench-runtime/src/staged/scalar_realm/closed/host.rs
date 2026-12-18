use super::io::{HostCallKind, ScalarHost, ScalarValue};
use super::number::Control;
use super::slot::{Frame, Slot};
use crate::Value;
use crate::bytecode::ResidualProgram;
use crate::staged::{CallOperation, Callee, FieldLookup, Invocation, Operation, Receiver};

pub(super) fn dispatch<H: ScalarHost>(
    program: &ResidualProgram,
    frame: &mut Frame,
    row: Operation<u64, ()>,
    host: &mut H,
) -> Result<Option<Control>, H::Error> {
    let control = match row {
        Operation::LoadName {
            destination,
            atom,
            receiver,
            ..
        } => load_name(program, frame, atom.index(), destination, receiver),
        Operation::GetField {
            base,
            lookup: FieldLookup::Atom { atom, .. },
            destination,
        } => get_field(
            program,
            frame,
            base.register_index().expect("proved base register"),
            atom.index(),
            destination,
        ),
        Operation::ElementRead {
            base,
            key,
            destination,
        } => element_read(program, frame, base, key, destination, host),
        Operation::Call(CallOperation::Site(invocation)) => call(program, frame, invocation, host)?,
        _ => return Ok(None),
    };
    Ok(Some(control))
}

fn load_name(
    program: &ResidualProgram,
    frame: &mut Frame,
    atom: usize,
    destination: crate::bytecode::Register,
    receiver: Option<crate::bytecode::Register>,
) -> Control {
    let value = match program.atoms.get(atom).expect("prechecked atom") {
        "Number" => Slot::HostCall(HostCallKind::Number),
        "process" => Slot::Process,
        "console" => Slot::Console,
        _ => unreachable!("prechecked closed global"),
    };
    frame.write(destination, value);
    if let Some(receiver) = receiver {
        frame.write(receiver, Slot::Value(Value::UNDEFINED));
    }
    Control::Next
}

fn get_field(
    program: &ResidualProgram,
    frame: &mut Frame,
    base: crate::bytecode::Register,
    atom: usize,
    destination: crate::bytecode::Register,
) -> Control {
    let name = program.atoms.get(atom).expect("prechecked atom");
    let value = match (frame.registers[base.index()], name) {
        (Slot::Process, "argv") => Slot::Arguments,
        (Slot::Console, "log") => Slot::HostCall(HostCallKind::ConsoleLog),
        _ => unreachable!("proved closed host field"),
    };
    frame.write(destination, value);
    Control::Next
}

fn element_read<H: ScalarHost>(
    program: &ResidualProgram,
    frame: &mut Frame,
    base: crate::bytecode::Register,
    key: crate::bytecode::Operand,
    destination: crate::bytecode::Register,
    host: &H,
) -> Control {
    debug_assert!(matches!(frame.registers[base.index()], Slot::Arguments));
    let Some(Slot::Value(index)) = frame.read_operand(key, program) else {
        unreachable!("proved argv index")
    };
    let value = argument(host, index).map_or(Slot::Value(Value::UNDEFINED), Slot::ArgumentText);
    frame.write(destination, value);
    Control::Next
}

fn argument<H: ScalarHost>(host: &H, index: Value) -> Option<u32> {
    let index = nonnegative_index(index)?;
    host.argument(index).map(|_| index)
}

fn nonnegative_index(value: Value) -> Option<u32> {
    if let Some(integer) = value.as_int() {
        return u32::try_from(integer).ok();
    }
    let number = value.as_number()?;
    (number >= 0.0 && number <= u32::MAX as f64 && number.fract() == 0.0).then_some(number as u32)
}

fn call<H: ScalarHost>(
    program: &ResidualProgram,
    frame: &mut Frame,
    invocation: Invocation,
    host: &mut H,
) -> Result<Control, H::Error> {
    let (Callee::Register(callee), Receiver::Register(receiver)) =
        (invocation.callee, invocation.receiver)
    else {
        unreachable!("prechecked call registers")
    };
    let mut arguments = invocation.arguments.registers(&program.method_arguments);
    let argument = arguments
        .next()
        .map(|register| frame.registers[register.index()]);
    assert!(arguments.next().is_none());
    let result = call_host(
        frame.registers[callee.index()],
        frame.registers[receiver.index()],
        argument,
        host,
    )?;
    frame.write(invocation.result, Slot::Value(result));
    Ok(Control::Next)
}

fn call_host<H: ScalarHost>(
    callee: Slot,
    receiver: Slot,
    argument: Option<Slot>,
    host: &mut H,
) -> Result<Value, H::Error> {
    match (callee, receiver, argument) {
        (Slot::HostCall(HostCallKind::Number), Slot::Value(value), None)
            if value.is_undefined() =>
        {
            host.coerce(HostCallKind::Number, ScalarValue::NoArgument)
        }
        (Slot::HostCall(HostCallKind::Number), Slot::Value(value), Some(argument))
            if value.is_undefined() =>
        {
            host.coerce(HostCallKind::Number, argument.into())
        }
        (Slot::HostCall(HostCallKind::ConsoleLog), Slot::Console, Some(Slot::Value(value)))
            if value.as_number().is_some() =>
        {
            host.write_line(value)?;
            Ok(Value::UNDEFINED)
        }
        _ => unreachable!("proved closed host call"),
    }
}

impl From<Slot> for ScalarValue {
    fn from(slot: Slot) -> Self {
        match slot {
            Slot::Value(value) => Self::Guest(value),
            Slot::ArgumentText(index) => Self::ArgumentText(index),
            Slot::HostCall(kind) => Self::HostCall(kind),
            _ => Self::Guest(Value::UNDEFINED),
        }
    }
}
