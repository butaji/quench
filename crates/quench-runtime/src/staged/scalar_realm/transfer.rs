use super::bare::{self, Entry};
use super::facts::*;
use crate::bytecode::{
    Constant as BytecodeConstant, Operand, OperandRef, Register, ResidualProgram,
};
use crate::staged::{
    CallOperation, Callee, Comparison, Constant, FieldLookup, Invocation, NumberOperation,
    Operation, Receiver, abstract_host::HostObject,
};

pub(super) fn validate(
    program: &ResidualProgram,
    row: Operation<u64, ()>,
    state: &mut State,
    entry: Entry<'_>,
) -> Option<()> {
    match row {
        Operation::Jump => Some(()),
        Operation::JumpIf { register, .. } => jump_if(state, register, entry),
        Operation::CompareJump {
            comparison,
            left,
            right,
            ..
        } => compare_jump(program, state, comparison, left, right),
        Operation::Return { source } => return_value(state, source, entry),
        row => transfer_effect(program, row, state, entry),
    }
}

fn transfer_effect(
    program: &ResidualProgram,
    row: Operation<u64, ()>,
    state: &mut State,
    entry: Entry<'_>,
) -> Option<()> {
    match row {
        Operation::Nop | Operation::Safepoint { .. } | Operation::BackEdge { .. } => {}
        Operation::LoadConst { .. }
        | Operation::Move { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. } => transfer_local(row, state)?,
        Operation::LoadEnvLocal { .. }
        | Operation::StoreEnvLocal { .. }
        | Operation::CountedLoop(_) => {
            if !matches!(entry, Entry::Bare { .. }) {
                return None;
            }
            bare::special_row(row, state)?;
        }
        Operation::LoadName { .. } | Operation::GetField { .. } | Operation::ElementRead { .. } => {
            transfer_host(program, row, state, entry)?;
        }
        Operation::Call(CallOperation::Site(invocation)) => {
            let result = call_result(program, state, invocation, entry)?;
            write(state, invocation.result, result)?;
        }
        Operation::Number(operation) => number_result(program, state, operation)?,
        Operation::LogicalNot {
            destination,
            source,
            ..
        } => logical_not(state, destination, source)?,
        Operation::Void { destination } => write(state, destination, Fact::Undefined)?,
        _ => return None,
    }
    Some(())
}

fn transfer_local(row: Operation<u64, ()>, state: &mut State) -> Option<()> {
    match row {
        Operation::LoadConst {
            destination,
            constant,
        } => load_const(state, destination, constant.value),
        Operation::Move {
            destination,
            source,
        } => copy_register(state, destination, source),
        Operation::LoadLocalPlain { destination, slot } => load_local(state, destination, slot),
        Operation::StoreLocalPlain {
            source,
            slot,
            result,
        } => store_local(state, source, slot, result),
        _ => None,
    }
}

fn transfer_host(
    program: &ResidualProgram,
    row: Operation<u64, ()>,
    state: &mut State,
    entry: Entry<'_>,
) -> Option<()> {
    match row {
        Operation::LoadName {
            destination,
            atom,
            receiver,
            ..
        } => load_name(program, state, destination, atom, receiver, entry),
        Operation::GetField {
            base,
            lookup:
                FieldLookup::Atom {
                    atom,
                    base: lookup_base,
                    ..
                },
            destination,
        } if base == lookup_base => get_field(program, state, base, atom, destination, entry),
        Operation::ElementRead {
            base,
            key,
            destination,
        } => argv_read(program, state, base, key, destination),
        _ => None,
    }
}

fn load_const(state: &mut State, destination: Register, value: crate::Value) -> Option<()> {
    write(state, destination, constant_fact(value)?)
}

fn copy_register(state: &mut State, destination: Register, source: Register) -> Option<()> {
    write(state, destination, read_register(state, source)?)
}

fn load_local(state: &mut State, destination: Register, slot: u16) -> Option<()> {
    write(state, destination, state.local(slot)?)
}

fn store_local(
    state: &mut State,
    source: Register,
    slot: u16,
    result: Option<Register>,
) -> Option<()> {
    let value = read_register(state, source)?;
    state.write_local(slot, value)?;
    if let Some(result) = result {
        write(state, result, value)?;
    }
    Some(())
}

fn load_name(
    program: &ResidualProgram,
    state: &mut State,
    destination: Register,
    atom: crate::bytecode::Atom,
    receiver: Option<Register>,
    entry: Entry<'_>,
) -> Option<()> {
    let name = program.atoms.get(atom.index())?;
    let kind = match entry {
        Entry::Module => match name {
            "Number" => Fact::NumberFunction,
            _ => Fact::Host(crate::staged::abstract_host::named_global(name)?),
        },
        Entry::Bare { host, alias } => Fact::Host(bare::global(host, alias, name)?),
    };
    write(state, destination, kind)?;
    match (kind, receiver) {
        (Fact::NumberFunction, Some(receiver)) => write(state, receiver, Fact::Undefined),
        (Fact::NumberFunction, None) => None,
        (_, None) => Some(()),
        (_, Some(_)) => None,
    }
}

fn get_field(
    program: &ResidualProgram,
    state: &mut State,
    base: crate::bytecode::FieldBase,
    atom: crate::bytecode::Atom,
    destination: Register,
    entry: Entry<'_>,
) -> Option<()> {
    let Fact::Host(owner) = read_register(state, base.register_index()?)? else {
        return None;
    };
    let name = program.atoms.get(atom.index())?;
    let object = match (owner, entry) {
        (HostObject::Globals, Entry::Bare { host, alias }) => bare::global(host, alias, name)?,
        _ => owner.named_member(name)?,
    };
    write(state, destination, Fact::Host(object))
}

fn argv_read(
    program: &ResidualProgram,
    state: &mut State,
    base: Register,
    key: Operand,
    destination: Register,
) -> Option<()> {
    if !matches!(
        read_register(state, base)?,
        Fact::Host(HostObject::Arguments | HostObject::ScriptArguments)
    ) || !nonnegative_index(program, state, key)?
    {
        return None;
    }
    let value = match read_register(state, base)? {
        Fact::Host(HostObject::Arguments) => Fact::Scalar,
        Fact::Host(HostObject::ScriptArguments) => Fact::ArgumentTextOrUndefined,
        _ => return None,
    };
    write(state, destination, value)
}

fn logical_not(state: &mut State, destination: Register, source: Register) -> Option<()> {
    if !read_register(state, source)?.is_scalar() {
        return None;
    }
    write(state, destination, Fact::Scalar)
}

fn jump_if(state: &State, register: Register, entry: Entry<'_>) -> Option<()> {
    let fact = read_register(state, register)?;
    (fact.is_scalar() || matches!(entry, Entry::Bare { .. }) && matches!(fact, Fact::Host(_)))
        .then_some(())
}

fn compare_jump(
    program: &ResidualProgram,
    state: &State,
    comparison: Comparison,
    left: Operand,
    right: Operand,
) -> Option<()> {
    safe_comparison(
        comparison,
        operand_fact(program, state, left)?,
        operand_fact(program, state, right)?,
    )
    .then_some(())
}

fn return_value(state: &State, source: Register, entry: Entry<'_>) -> Option<()> {
    let value = read_register(state, source)?;
    match entry {
        Entry::Module => value.is_scalar().then_some(()),
        Entry::Bare { .. } => (value == Fact::Undefined).then_some(()),
    }
}

pub(super) fn typed_constant(program: &ResidualProgram, index: usize) -> Option<Constant> {
    let value = match program.constants.get(index)? {
        BytecodeConstant::Number(value) | BytecodeConstant::Float64(value) => {
            crate::Value::number(*value)
        }
        BytecodeConstant::ExactInt64(value) => crate::Value::number(*value as f64),
        BytecodeConstant::Boolean(value) => crate::Value::boolean(*value),
        BytecodeConstant::Null => crate::Value::NULL,
        BytecodeConstant::Undefined => crate::Value::UNDEFINED,
        _ => return None,
    };
    Some(Constant::untyped(value))
}

fn constant_fact(value: crate::Value) -> Option<Fact> {
    Some(if let Some(number) = value.as_number() {
        let index = (number >= 0.0 && number <= u32::MAX as f64 && number.fract() == 0.0)
            .then_some(number as u32);
        Fact::Number(index)
    } else if value.as_bool().is_some() {
        Fact::Scalar
    } else if value.is_null() {
        Fact::Scalar
    } else if value.is_undefined() {
        Fact::Undefined
    } else {
        return None;
    })
}

fn read_register(state: &State, register: Register) -> Option<Fact> {
    state.register(register)
}

fn write(state: &mut State, register: Register, value: Fact) -> Option<()> {
    state.write_register(register, value)
}

fn operand_fact(program: &ResidualProgram, state: &State, operand: Operand) -> Option<Fact> {
    match operand.decode()? {
        OperandRef::Register(register) => read_register(state, register),
        OperandRef::Constant(index) => {
            constant_fact(typed_constant(program, index as usize)?.value)
        }
        OperandRef::Local(slot) => state.local(slot),
        OperandRef::Field(_) => None,
    }
}

fn nonnegative_index(program: &ResidualProgram, state: &State, operand: Operand) -> Option<bool> {
    let fact = operand_fact(program, state, operand)?;
    Some(matches!(fact, Fact::Number(Some(_))))
}

fn call_result(
    program: &ResidualProgram,
    state: &State,
    invocation: Invocation,
    entry: Entry<'_>,
) -> Option<Fact> {
    if invocation.returns || invocation.forwards {
        return None;
    }
    let first = single_argument(program, state, invocation)?;
    match entry {
        Entry::Module => module_call_result(state, invocation, first),
        Entry::Bare { .. } => bare::call_result(state, invocation, first),
    }
}

fn single_argument(
    program: &ResidualProgram,
    state: &State,
    invocation: Invocation,
) -> Option<Option<Fact>> {
    let mut arguments = invocation.arguments.registers(&program.method_arguments);
    let first = match arguments.next() {
        Some(register) => Some(read_register(state, register)?),
        None => None,
    };
    arguments.next().is_none().then_some(first)
}

fn module_call_result(state: &State, invocation: Invocation, first: Option<Fact>) -> Option<Fact> {
    match (invocation.callee, invocation.receiver) {
        (Callee::Register(callee), Receiver::Register(receiver))
            if read_register(state, callee)? == Fact::NumberFunction
                && read_register(state, receiver)? == Fact::Undefined
                && first.is_none_or(Fact::is_scalar) =>
        {
            Some(Fact::Number(None))
        }
        (Callee::Register(callee), Receiver::Register(receiver))
            if read_register(state, callee)? == Fact::Host(HostObject::ConsoleLog)
                && read_register(state, receiver)? == Fact::Host(HostObject::Console)
                && first.is_some_and(Fact::is_number) =>
        {
            Some(Fact::Undefined)
        }
        _ => None,
    }
}

pub(super) fn refine_branch(
    state: &mut State,
    register: Register,
    truth: crate::staged::TruthRule,
    truthy: bool,
) -> bool {
    bare::refine_branch(state, register, truth, truthy)
}

fn number_result(
    program: &ResidualProgram,
    state: &mut State,
    operation: NumberOperation,
) -> Option<()> {
    match operation {
        NumberOperation::Arithmetic(op) => {
            require_numbers(program, state, op.left, op.right)?;
            write(state, op.destination, Fact::Number(None))
        }
        NumberOperation::RelationValue(op) => {
            require_numbers(program, state, op.left, op.right)?;
            write(state, op.destination, Fact::Scalar)
        }
        NumberOperation::IncDec(op) => {
            if !read_register(state, op.source)?.is_number() {
                return None;
            }
            write(state, op.destination, Fact::Number(None))
        }
        NumberOperation::Unary(op) => {
            if !operand_fact(program, state, op.source)?.is_number() {
                return None;
            }
            write(state, op.destination, Fact::Number(None))
        }
        NumberOperation::ToNumeric(op) => {
            if !read_register(state, op.source)?.is_number() {
                return None;
            }
            write(state, op.destination, Fact::Number(None))
        }
        _ => None,
    }
}

fn require_numbers(
    program: &ResidualProgram,
    state: &State,
    left: Operand,
    right: Operand,
) -> Option<()> {
    (operand_fact(program, state, left)?.is_number()
        && operand_fact(program, state, right)?.is_number())
    .then_some(())
}

fn safe_comparison(comparison: Comparison, left: Fact, right: Fact) -> bool {
    match comparison {
        Comparison::Relation { .. } | Comparison::Bitwise(_) => {
            left.is_number() && right.is_number()
        }
        Comparison::Equality { .. } | Comparison::ValueEquality { .. } => {
            left.is_scalar() && right.is_scalar()
        }
        Comparison::Nullish { .. } | Comparison::Boolean { .. } => {
            left.is_scalar() && right.is_scalar()
        }
        _ => false,
    }
}
