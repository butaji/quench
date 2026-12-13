//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::fixed_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::Edge;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, WideInstruction};
use quench_runtime::staged::machine::{Binary, MachineScalar as _};
use quench_runtime::staged::sealed;

#[path = "object_emit/alloc.rs"]
mod alloc;
#[path = "object_emit/constants.rs"]
mod constants;
#[path = "object_emit/literal.rs"]
mod literal;
#[path = "object_emit/reads.rs"]
mod reads;
#[path = "object_emit/stores.rs"]
mod stores;
#[path = "object_emit/tested.rs"]
mod tested;

impl Emitter<'_, '_> {
    /// `process.argv[index]`, or Lua's `arg[index]` (`Realm::argument_offset`): the edge row's bytes and length.
    fn argument(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (Held::Number(index, rank), _) = self.operand(state, instruction.operand_c())? else {
            return Err("an argument index that is no number".into());
        };
        let index = self.widen(index, rank, RANK_NUMBER);
        let offset = super::ops::Realm::of(self.module.program).argument_offset();
        let index = if offset == 0.0 {
            index
        } else {
            let offset = code::number(self.b, offset);
            code::scalar_machine(self.b).raw_binary(Binary::FloatAdd, index, offset)
        };
        let pointer = self.module.pointer;
        let length_at = self.length_slot();
        let entry = self.module.entry_path.clone();
        let entry_length = code::constant(self.b, pointer, entry.len() as i64);
        let entry = self.data.address(self.b, entry, pointer);
        let bytes = self.edge_call(Edge::Argument, &[index, length_at, entry, entry_length])[0];
        let length = code::slot_word(self.b, pointer, length_at);
        Ok(Held::Bytes(bytes, length))
    }
}

/// The frame slot an operand names; `what` is the error where it names none.
fn register_of(operand: Operand, what: &'static str) -> Result<usize, String> {
    operand
        .register_index()
        .map(usize::from)
        .ok_or_else(|| what.to_string())
}

/// The word a hole of an array of numeric `element` holds, which a read past it takes: an int32-or-absent's absent word
/// (`closed_code::ABSENT_INT32`), a binary64's NaN.
fn absent_word(element: &Val) -> Result<closed::Absent, String> {
    match element.held_rank() {
        Some(RANK_OPTIONAL) => Ok(closed::Absent::Word(ir::types::I64, code::ABSENT_INT32)),
        Some(RANK_NUMBER) => Ok(closed::Absent::Nan),
        _ => Err(format!("a hole of an array of {element:?}")),
    }
}

/// The place of a word of `kind` at byte `offset`: the representation its kind names.
pub(super) fn place(offset: usize, kind: &Val) -> Result<sealed::Place, String> {
    let held = match kind.held_rank() {
        Some(kinds::RANK_INT32) => sealed::Held::Int32,
        // An int32-or-absent value is a word: its int32 sign-extended, or `closed_code::ABSENT_INT32`.
        Some(kinds::RANK_OPTIONAL) => sealed::Held::Word,
        Some(_) => sealed::Held::Float64,
        None if kind.is_pointer() => sealed::Held::Word,
        None if *kind == Val::Boolean => sealed::Held::Byte,
        None => return Err(format!("a word of {kind:?}")),
    };
    Ok(sealed::Place {
        offset: offset as i32,
        held,
        property: None,
    })
}

/// The place of an object's field `atom` of `kind` at byte `offset`: `place`, in the alias region of its property.
pub(super) fn property_place(
    offset: usize,
    kind: &Val,
    atom: u32,
) -> Result<sealed::Place, String> {
    Ok(sealed::Place {
        property: Some(atom),
        ..place(offset, kind)?
    })
}
