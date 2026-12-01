//! Rewrites of a function's local accesses to its environment, once its layout is decided.

use super::*;

/// The environment twin of a relocatable frame-local access, `LoadLocal` or `StoreLocal`.
fn env_local_twin(access: Op) -> Op {
    if access.traits().has(Traits::FRAME_LOCAL_LOAD) {
        ENV_LOCAL_LOAD_OP
    } else {
        ENV_LOCAL_STORE_OP
    }
}

pub(super) fn rewrite_local_ownership(function: &mut Function, captured: &[u16]) {
    for instruction in &mut function.code {
        rewrite_if_captured(instruction, captured);
    }
    for instruction in &mut function.wide {
        if instruction.op().is_relocatable_local_access()
            && u16::try_from(instruction.local_slot())
                .is_ok_and(|slot| captured.binary_search(&slot).is_ok())
        {
            instruction.set_op(env_local_twin(instruction.op()));
        }
    }
}

/// A per-iteration environment copy is observable only through a closure holding one of its
/// fresh bindings. At a site that runs again in the same activation (`may_repeat`), a closure
/// made in one run must keep the bindings the next run replaces. At a site that runs at most
/// once, a closure made before it (a `for (let ...)` initializer's) keeps the bindings the copy
/// leaves behind, which later writes to the copy must not reach. When no fresh binding of a
/// clone site is captured, or the site runs once with no closure made before it, every closure
/// sees the same binding objects with or without the copy, so the site does nothing. A copy
/// that stays would also be the environment every later closure of the activation captures.
pub(super) fn remove_unobservable_clones(function: &mut Function, captured: &[u16]) {
    let observable = |plan: &crate::bytecode::EnvironmentClone| {
        plan.fresh
            .iter()
            .any(|slot| captured.binary_search(slot).is_ok())
    };
    let backward = function.backward_transfers();
    // A site that runs once runs after every instruction before it in code order: only
    // forward transfers reach it.
    let first_closure = first_closure_position(function);
    for (pc, instruction) in function.code.iter_mut().enumerate() {
        if instruction.op().traits().has(Traits::ENVIRONMENT_CLONE)
            && (!observable(&function.environment_clones[instruction.environment_clone_index()])
                || (!may_repeat(&backward, pc) && first_closure > pc))
        {
            *instruction = crate::bytecode::Instr::new(NOP_OP, 0, 0, 0, 0);
        }
    }
}

/// The position of the function's first closure-making instruction in code order (a wide one
/// comes first), or `usize::MAX` when it makes none.
fn first_closure_position(function: &Function) -> usize {
    function
        .code
        .iter()
        .position(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE))
        .unwrap_or(usize::MAX)
        .min(
            if function
                .wide
                .iter()
                .any(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE))
            {
                0
            } else {
                usize::MAX
            },
        )
}

fn rewrite_if_captured(instruction: &mut crate::bytecode::Instr, captured: &[u16]) {
    if !instruction.op().is_relocatable_local_access()
        || !u16::try_from(instruction.local_slot())
            .is_ok_and(|slot| captured.binary_search(&slot).is_ok())
    {
        return;
    }
    instruction.set_op(env_local_twin(instruction.op()));
}

pub(super) fn rewrite_all_locals_to_environment(function: &mut Function) {
    for instruction in &mut function.code {
        if instruction.op().is_relocatable_local_access() {
            instruction.set_op(env_local_twin(instruction.op()));
        }
    }
    for instruction in &mut function.wide {
        if instruction.op().is_relocatable_local_access() {
            instruction.set_op(env_local_twin(instruction.op()));
        }
    }
}
