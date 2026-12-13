//! The `SetFunctionName` rows of a function body: where the instruction's site recorded the naming
//! (`Vm::native_function_name`, the edge from the function's shape with the name slot) the row runs
//! `staged::naming`'s row (`Heap::Name`) as the fast arm, and the helper step behind it (which names
//! any other function, allocating nothing but the name's string, and records the edge) is the slow
//! arm. Nothing here is a Stable fact: the edge is an append-only shape transition and the name's
//! string a kept program atom, so the row tests the function's shape, empty name, storage and gate.

use super::*;
use crate::compiled::Refusal;
use quench_bjit::{HOLES, padded_holes};
use quench_runtime::staged::add_plan::Transition;
use quench_runtime::staged::naming::name_form;

/// What one `SetFunctionName` instruction runs: the site's edge, whose slot is the function's `name`
/// slot, and the word of the name's string.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Name {
    pub transition: Transition,
    pub word: u64,
}

/// A function register's frame offset travels above `NAME_FUNCTION_AT` in hole 2.
const _: () = assert!(
    (Register::MAX as u64) * SLOT < 1 << (u64::BITS - numeric::site_bits::NAME_FUNCTION_AT)
);

impl Name {
    /// The heap row that runs it.
    pub fn heap(self) -> Heap {
        Heap::Name {
            form: name_form(self.transition.slot),
        }
    }

    /// The row's holes: the before and after layouts (as an add's), the name's word, and the name slot
    /// with the function register's frame offset above it (`numeric::site_bits::NAME_FUNCTION_AT`).
    pub fn holes(self, function: u64) -> [u64; HOLES] {
        use numeric::site_bits::{ADD_AFTER_AT, NAME_FUNCTION_AT};
        let [before, after] = self.transition.layouts.map(u64::from);
        padded_holes([
            before | after << ADD_AFTER_AT,
            self.word,
            u64::from(self.transition.slot) | function << NAME_FUNCTION_AT,
        ])
    }
}

/// The naming `instruction` runs where its site recorded one that a row may hold.
pub fn of(known: Known, instruction: WideInstruction) -> Option<Name> {
    let names = known.names?;
    if !quench_runtime::staged::meaning_facts::is_set_function_name_operation(
        crate::compiled::decoded(instruction).as_ref(),
    ) || instruction.result_flags() != 0
    {
        return None;
    }
    let (transition, word) = names(instruction.cache_site_index(), instruction.atom_index())?;
    Some(Name { transition, word })
}

/// The run of a naming at `pc`: the row over the function's frame slot, whose hit hops to the next
/// instruction and whose miss enters `slow`, laid out behind it, or with none leaves at `pc`
/// (`Step::Guard`). A function held outside its frame slot (a pinned register holds a Number, which is
/// no function) has the slow arm alone, or the leave.
pub fn plan(
    decoded: &Decoded,
    layout: &Layout,
    pc: u32,
    slow: Option<Planned>,
) -> Result<Planned, Refusal> {
    let name = decoded.name.ok_or(Refusal::NoPlan(None))?;
    let (function, function_hole) = operand(&layout.homes, decoded.a);
    super::adds::memory_row_run(pc, slow, function == Place::Mem, || {
        let row = HeapRow {
            heap: name.heap(),
            dst: Place::Mem,
            a: Place::Mem,
            b: Place::Mem,
            entry: false,
        };
        let stencil = base_rows::stencil(row).map_err(|_| Refusal::Unlowered(None))?;
        Ok((stencil, name.holes(function_hole)))
    })
}

