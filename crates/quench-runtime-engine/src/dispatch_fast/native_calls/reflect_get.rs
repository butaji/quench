//! The `Reflect.get` call site: its continuation reads the property along the ordinary chain, and its handler.

use super::*;
use crate::dispatch_fast::getters::{GetterMemo, LaneGetter};
use quench_runtime::staged::call_getter::step_getter_call_of;
use quench_runtime::vm::object_get::ordinary_chain::ChainRead;

/// The window register a reflected get's receiver sits in, after its target and key.
const REFLECT_GET_RECEIVER: usize = 2;

/// The continuation of `Reflect.get`'s call at `ip` (`reflect_get_miss`), read once along an ordinary chain
/// (`Vm::reflect_chain_read`): a data value or an absent key completes the call in place, an accessor
/// with a getter is that getter's activation with the receiver argument as `this` (`step_getter_call_of`
/// over `LaneGetter`), whose completion is the call's value; any other call is the native's
/// (`native_call_value_in_lane`).
fn reflect_get_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the window is registers of the running function, read before anything runs.
    let window = unsafe { call_window_in_lane(r, i) };
    if concrete_returns_callee_completion(Register::from_raw(i.a)) && !returning_call_admitted(cx) {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    let read = match window {
        [target, key, ..] => vm.reflect_chain_read(*target, *key).map(|read| {
            (
                read,
                window.get(REFLECT_GET_RECEIVER).copied().unwrap_or(*target),
            )
        }),
        _ => None,
    };
    match read {
        Some((ChainRead::Value(value), _)) => native_complete_in_lane(cx, ip, i, Some(value)),
        Some((ChainRead::Absent, _)) => native_complete_in_lane(cx, ip, i, Some(Value::UNDEFINED)),
        Some((ChainRead::Getter(Some(getter)), receiver)) if !getter.is_undefined() => {
            // A call's getter completes only through its activation: no answer in place, none memoized.
            let mut call = LaneGetter::new(cx, (r, ip), i, GetterMemo::Off);
            match step_getter_call_of(&mut read_stage(cx), &mut call, getter, receiver, false) {
                Ok((registers, base)) => Resumed::At(registers, base, Carried::script(cx)),
                Err(next) => Resumed::Exit(next),
            }
        }
        _ => native_call_value_in_lane(cx, r, ip, i, Native::ReflectGet).map_or_else(
            |resumed| resumed,
            |value| native_complete_in_lane(cx, ip, i, value),
        ),
    }
}

miss_projection! {
    /// `native_call_miss` of `Reflect.get`: the call's continuation (`reflect_get_resumed`).
    #[inline(never)]
    pub(crate) fn reflect_get_miss<>(cx, r, ip, i, view) chain [
        resume reflect_get_resumed(cx, r, ip, i)
    ]
}

/// The handler of a `Reflect.get` call site (`native_call_miss`'s sibling).
pub(crate) fn reflect_get_call_handler() -> LaneRow {
    protocol_handler::<
        { quench_runtime::bytecode::index::CALL },
        ACC_NONE,
        { protocol_family::LEAF_CALL | REFLECT_GET_KIND as u16 },
    >()
}
