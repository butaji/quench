//! What every register holds at every instruction of a residual program (`aot::residual`): a
//! numeric kind, a value the build knows whole (a closure, a text, a host object), or a
//! dynamic edge value (an argument's bytes). Solved forward per function, then across
//! functions until call sites and returns agree. An instruction outside the forms below
//! makes the program not residual, and the compile keeps its engine image.
use super::trails::{self, LeTable};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{
    Constant, Operand, OperandKind, Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_call_opcode, is_construct_opcode,
    is_define_array_element_opcode, is_forwarding_call_opcode, is_jump_opcode,
    is_load_const_opcode, is_make_closure_opcode, is_return_opcode,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use std::rc::Rc;

#[path = "kinds/apply.rs"]
mod apply;
#[path = "kinds/calls.rs"]
mod calls;
#[path = "kinds/driver.rs"]
mod driver;
#[path = "kinds/flow.rs"]
mod flow;
#[path = "kinds/functions.rs"]
mod functions;
#[path = "kinds/join.rs"]
mod join;
#[path = "kinds/lattice.rs"]
mod lattice;
#[path = "kinds/raise.rs"]
mod raise;
#[path = "kinds/rounds.rs"]
mod rounds;

pub(super) use apply::*;
pub(super) use calls::*;
pub(super) use driver::*;
pub(super) use flow::*;
pub(super) use functions::*;
pub(super) use join::*;
pub(super) use lattice::*;
pub(super) use raise::*;
pub(super) use rounds::*;

/// The one array a `Length` and a `Below` hold to: its literal's site, and the frame slot (a register or a local) that
/// held it where its length was read (`ops::holder`). Two arrays of one site are told apart by the slot, which keeps
/// the array until a write of the slot ends the bound (`unbind`); a length read through no slot holds to `UNHELD`,
/// which no read's base matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bound {
    pub(super) site: (u32, u32),
    pub(super) holder: u16,
}

/// The holder of a length read through no frame slot (`Bound`).
pub(super) const UNHELD: u16 = u16::MAX;

/// Ends each bound of `state` that holds to frame slot `slot`, which an instruction rewrites: a `Below` index is then
/// the int32 it is, a `Length` the count it was.
pub(super) fn unbind(state: &mut [Val], slot: usize) {
    for kind in state.iter_mut() {
        *kind = match kind {
            Val::Below(bound, range) if usize::from(bound.holder) == slot => Val::Int(*range),
            Val::Length(bound) if usize::from(bound.holder) == slot => {
                Val::Int(IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL))
            }
            _ => continue,
        };
    }
}

/// An element key's kind as a read of an array the key may not bound reads it: a `Below` index proves its own array's
/// reads in bounds alone (`trails::in_bounds`), so of any other array it is the int32 it is.
pub(super) fn index_kind(kind: Val) -> Val {
    match kind {
        Val::Below(_, range) => Val::Int(range),
        kind => kind,
    }
}

/// The functions a solve has reached and the round that last reached a new one: the late rounds
/// (`LATE_WIDENING`) start `tier_policy::RESIDUAL_THRESHOLD_ROUNDS` past it.
#[derive(Default)]
struct Reach {
    functions: usize,
    since: usize,
}

impl Reach {
    /// Notes that round `round` starts with `functions` reached, and sets whether it is a late one.
    fn observe(&mut self, round: usize, functions: usize) {
        if functions != self.functions {
            (self.functions, self.since) = (functions, round);
        }
        let late = round - self.since >= quench_runtime::vm::tier_policy::RESIDUAL_THRESHOLD_ROUNDS;
        LATE_WIDENING.with(|cell| cell.set(late));
    }
}

/// `solved`, with its calls unfolded and the spliced bodies solved again, round by round. Each round unfolds the calls
/// the last solution names; a round runs only where the round before spliced a callee that makes a call, the only
/// way it names a call it did not name before (`tier_policy::RESIDUAL_UNFOLD_ROUNDS` bounds them).
fn unfold_rounds(program: &ResidualProgram, mut solved: Analysis) -> Analysis {
    let mut exposed = true;
    for _ in 0..quench_runtime::vm::tier_policy::RESIDUAL_UNFOLD_ROUNDS {
        if !exposed {
            break;
        }
        let Some(bodies) = super::bodies::Bodies::unfolded(program, &solved) else {
            break;
        };
        exposed = bodies.exposes_calls();
        match analyze_bodies(program, bodies, &mut Vec::new()) {
            Ok(next) => solved = next,
            Err(_) => break,
        }
    }
    solved
}
