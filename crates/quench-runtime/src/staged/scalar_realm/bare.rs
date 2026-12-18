use super::facts::{Fact, State};
use crate::bytecode::Register;
use crate::staged::{Callee, Invocation, Receiver, TruthRule, abstract_host::HostObject};

#[derive(Clone, Copy)]
pub(super) enum Entry<'a> {
    Module,
    Bare {
        host: &'a dyn crate::Host,
        alias: &'static str,
    },
}

pub(super) fn global(host: &dyn crate::Host, alias: &str, name: &str) -> Option<HostObject> {
    if alias == name {
        return Some(HostObject::Globals);
    }
    if host.script_arguments() == Some(name) {
        return Some(HostObject::ScriptArguments);
    }
    let globals = crate::HostGlobals::for_host(host);
    let binding = globals.iter().find(|binding| binding.key() == name)?;
    let id = binding.id();
    let row = host.function_row(id.0 as usize)?;
    matches!(
        row,
        crate::staged::host_rows::HostRow::ParseNumber(_)
            | crate::staged::host_rows::HostRow::AsciiOrIntegerLine
    )
    .then_some(HostObject::Operation(id.0, row))
}

pub(super) fn environment_local(
    row: crate::staged::Operation<u64, ()>,
    state: &mut State,
) -> Option<()> {
    match row {
        crate::staged::Operation::LoadEnvLocal {
            destination,
            slot: 0,
        } => {
            let value = state.local(0)?;
            (value == Fact::Host(HostObject::Globals))
                .then(|| state.write_register(destination, value))?
        }
        crate::staged::Operation::StoreEnvLocal {
            source,
            slot: 0,
            result,
            ..
        } => {
            let value = state.register(source)?;
            if value != Fact::Host(HostObject::Globals) || state.local(0)? != Fact::Undefined {
                return None;
            }
            state.write_local(0, value)?;
            result.map_or(Some(()), |register| state.write_register(register, value))
        }
        _ => None,
    }
}

pub(super) fn counted_loop(state: &mut State, edge: crate::staged::CountedLoop) -> Option<()> {
    let registers = edge.window.registers();
    let checked = match edge.phase {
        crate::staged::LoopPhase::Prep => &registers[..3],
        crate::staged::LoopPhase::Step { .. } => &registers[..],
    };
    if checked
        .iter()
        .any(|&r| !state.register(r).is_some_and(Fact::is_number))
    {
        return None;
    }
    for register in registers {
        state.write_register(register, Fact::Number(None))?;
    }
    if let crate::staged::LoopPhase::Step { register } = edge.phase {
        state.write_register(register, Fact::Number(None))?;
    }
    Some(())
}

pub(super) fn special_row(row: crate::staged::Operation<u64, ()>, state: &mut State) -> Option<()> {
    match row {
        crate::staged::Operation::LoadEnvLocal { .. }
        | crate::staged::Operation::StoreEnvLocal { .. } => environment_local(row, state),
        crate::staged::Operation::CountedLoop(edge) => counted_loop(state, edge),
        _ => None,
    }
}

pub(super) fn call_result(
    state: &State,
    invocation: Invocation,
    first: Option<Fact>,
) -> Option<Fact> {
    let (Callee::Register(callee), Receiver::Register(receiver)) =
        (invocation.callee, invocation.receiver)
    else {
        return None;
    };
    if state.register(receiver)? != Fact::Undefined {
        return None;
    }
    match state.register(callee)? {
        Fact::Host(HostObject::Operation(_, crate::staged::host_rows::HostRow::ParseNumber(_)))
            if first.is_some_and(|fact| {
                matches!(
                    fact,
                    Fact::ArgumentText | Fact::ArgumentTextOrUndefined | Fact::Number(_)
                )
            }) =>
        {
            Some(if first.is_some_and(Fact::is_number) {
                Fact::Number(None)
            } else {
                Fact::NumberOrUndefined
            })
        }
        Fact::Host(HostObject::Operation(
            _,
            crate::staged::host_rows::HostRow::AsciiOrIntegerLine,
        )) if first.is_some_and(Fact::is_number) => Some(Fact::Undefined),
        _ => None,
    }
}

pub(super) fn refine_branch(
    state: &mut State,
    register: Register,
    truth: TruthRule,
    truthy: bool,
) -> bool {
    if truth != TruthRule::NullishOrFalse {
        return true;
    }
    let Some(fact) = state.register(register) else {
        return false;
    };
    let refined = match (fact, truthy) {
        (Fact::NumberOrUndefined, true) => Fact::Number(None),
        (Fact::NumberOrUndefined, false) | (Fact::ArgumentTextOrUndefined, false) => {
            Fact::Undefined
        }
        (Fact::ArgumentTextOrUndefined, true) => Fact::ArgumentText,
        (Fact::ArgumentText | Fact::Host(_), true) => fact,
        (Fact::ArgumentText | Fact::Host(_), false) | (Fact::Undefined, true) => return false,
        (Fact::Undefined, false) => fact,
        _ => return true,
    };
    state.write_register(register, refined).is_some()
}
