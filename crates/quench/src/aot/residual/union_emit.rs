//! The code of unions and masked indexes in a residual function (`union`): a tagged class's
//! construction stores its class word; a method call on a union compares the receiver's class
//! word with each class but the last and calls that class's closure directly (the union is the
//! exact set of classes, so the last needs no test), and a call of a closure set does the same
//! by its word's tag; an element at a masked index is one load at the literal's address plus
//! the index's words.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use super::lower::rank_type;
use super::register_emit::UNDEFINED_WORD;
use super::union::Target;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{
    self as code,
    ir::{self, types},
};
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::sealed;
use quench_runtime::vm::tier_policy::ResidualDispatch;
mod absent;
mod arms;
mod closures;
mod dispatch;
mod table;

/// The widest span of class numbers one dispatch table covers (and, shifted, the bound of its lowest class, whose
/// bias is a load displacement).
const TABLE_SPAN: u32 = 64;
/// The shift of `TABLE_SPAN` that bounds a table's lowest class: the bias of its load displacement.
const TABLE_BIAS_BITS: u32 = 16;

impl Emitter<'_, '_> {
    /// The words `tag` writes of a new object of `class`: its class word where the class is tagged.
    pub(super) fn tagged_words(&self, class: u32) -> usize {
        usize::from(self.module.analysis.is_tagged(class))
    }

    /// Stores `class` in the class word of `object` where the class is tagged.
    pub(super) fn tag(&mut self, object: ir::Value, class: u32) {
        if self.module.analysis.is_tagged(class) {
            let word = code::constant(self.b, self.module.pointer, i64::from(class));
            closed::field_write(
                self.b,
                object,
                sealed::Place::word(0, sealed::Held::Word),
                word,
            );
        }
    }
}
