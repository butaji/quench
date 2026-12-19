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

pub(super) fn dispatch_lua<H: super::io::BareScalarHost>(
    program: &ResidualProgram,
    parser: &'static crate::staged::host_rows::NumberParser,
    frame: &mut Frame,
    row: Operation<u64, ()>,
    constants: &[Option<super::exact::ExactNumber>],
    host: &mut H,
) -> Result<Option<Control>, H::Error> {
    let control = match row {
        Operation::LoadName {
            destination,
            atom,
            receiver: None,
            ..
        } => load_lua_name(program, frame, atom.index(), destination, parser),
        Operation::GetField {
            base,
            lookup: FieldLookup::Atom { atom, .. },
            destination,
        } => get_lua_field(
            program,
            frame,
            base.register_index().expect("proved register base"),
            atom.index(),
            destination,
            parser,
        ),
        Operation::ElementRead {
            base,
            key,
            destination,
        } => lua_argument(frame, base, key, destination, constants, host),
        Operation::Call(CallOperation::Site(invocation)) => {
            return call_lua(program, frame, invocation, host).map(Some);
        }
        _ => return Ok(None),
    };
    Ok(Some(control))
}

fn load_lua_name(
    program: &ResidualProgram,
    frame: &mut Frame,
    atom: usize,
    destination: crate::bytecode::Register,
    parser: &'static crate::staged::host_rows::NumberParser,
) -> Control {
    let slot = match program.atoms.get(atom).expect("preproved Lua global") {
        "_G" => Slot::Globals,
        "arg" => Slot::Arguments,
        "tonumber" => Slot::LuaCall(super::slot::LuaCall::ParseNumber(parser)),
        "print" => Slot::LuaCall(super::slot::LuaCall::Print),
        _ => unreachable!("preproved Lua global"),
    };
    frame.write(destination, slot);
    Control::Next
}

fn get_lua_field(
    program: &ResidualProgram,
    frame: &mut Frame,
    base: crate::bytecode::Register,
    atom: usize,
    destination: crate::bytecode::Register,
    parser: &'static crate::staged::host_rows::NumberParser,
) -> Control {
    debug_assert!(matches!(frame.registers[base.index()], Slot::Globals));
    let slot = match program.atoms.get(atom).expect("preproved Lua field") {
        "arg" => Slot::Arguments,
        "tonumber" => Slot::LuaCall(super::slot::LuaCall::ParseNumber(parser)),
        "print" => Slot::LuaCall(super::slot::LuaCall::Print),
        _ => unreachable!("preproved Lua field"),
    };
    frame.write(destination, slot);
    Control::Next
}

fn lua_argument<H: super::io::BareScalarHost>(
    frame: &mut Frame,
    base: crate::bytecode::Register,
    key: crate::bytecode::Operand,
    destination: crate::bytecode::Register,
    constants: &[Option<super::exact::ExactNumber>],
    host: &H,
) -> Control {
    debug_assert!(matches!(frame.registers[base.index()], Slot::Arguments));
    let index = frame
        .read_lua_operand(key, constants)
        .and_then(argument_index);
    let value = index
        .filter(|&index| host.argument(index).is_some())
        .map_or(Slot::Nil, Slot::LuaArgument);
    frame.write(destination, value);
    Control::Next
}

fn argument_index(slot: Slot) -> Option<i64> {
    match slot {
        Slot::Number(super::exact::ExactNumber::Int(index)) => Some(index),
        Slot::Number(super::exact::ExactNumber::Float(index))
            if index.is_finite()
                && index.fract() == 0.0
                && index >= i64::MIN as f64
                && index < 9_223_372_036_854_775_808.0 =>
        {
            Some(index as i64)
        }
        _ => None,
    }
}

fn call_lua<H: super::io::BareScalarHost>(
    program: &ResidualProgram,
    frame: &mut Frame,
    invocation: Invocation,
    host: &mut H,
) -> Result<Control, H::Error> {
    let (callee, receiver, argument) = lua_call_operands(program, frame, invocation);
    let result = lua_call_value(callee, receiver, argument, host)?;
    frame.write(invocation.result, result);
    Ok(Control::Next)
}

fn lua_call_operands(
    program: &ResidualProgram,
    frame: &Frame,
    invocation: Invocation,
) -> (Slot, Slot, Option<Slot>) {
    let (Callee::Register(callee), Receiver::Register(receiver)) =
        (invocation.callee, invocation.receiver)
    else {
        unreachable!("preproved Lua call registers")
    };
    let mut arguments = invocation.arguments.registers(&program.method_arguments);
    let argument = arguments
        .next()
        .map(|register| frame.registers[register.index()]);
    assert!(arguments.next().is_none());
    (
        frame.registers[callee.index()],
        frame.registers[receiver.index()],
        argument,
    )
}

fn lua_call_value<H: super::io::BareScalarHost>(
    callee: Slot,
    receiver: Slot,
    argument: Option<Slot>,
    host: &mut H,
) -> Result<Slot, H::Error> {
    let result = match (callee, receiver, argument) {
        (
            Slot::LuaCall(super::slot::LuaCall::ParseNumber(parser)),
            _,
            Some(Slot::LuaArgument(index)),
        ) => host
            .parse_number(index, parser)?
            .map_or(Slot::Nil, Slot::Number),
        (Slot::LuaCall(super::slot::LuaCall::ParseNumber(_)), _, Some(Slot::Nil)) => Slot::Nil,
        (Slot::LuaCall(super::slot::LuaCall::ParseNumber(_)), _, Some(Slot::Number(value))) => {
            Slot::Number(value)
        }
        (Slot::LuaCall(super::slot::LuaCall::Print), _, Some(Slot::Number(value))) => {
            host.write_lua_number(value)?;
            Slot::Nil
        }
        _ => unreachable!("preproved Lua call shape"),
    };
    Ok(result)
}
