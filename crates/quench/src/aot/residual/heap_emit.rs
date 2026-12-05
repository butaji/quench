//! The heap's code in a residual function (`emit`, `heap`): an object is the address of its
//! fields, a word each at the offset of its place in the class; a construction bumps the
//! arena and calls the constructor with the object as its first parameter; a field is one load
//! or store; parameters and calls pass numbers in their kind's register and objects as addresses.
use super::emit::{Emitter, Held};
use super::kinds::{self, Intrinsic, Val};
use super::lower::{Edge, Key};
use quench_layers::engine::closed::{ClosedPlans, FieldAt, Rep, SlotAt, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, FieldBase, FieldLookup, ImmediateRole, Register, RegisterWindow,
    Traits, WideInstruction,
};
use quench_runtime::staged::sealed;

#[path = "heap_emit/construct.rs"]
mod construct;
#[path = "heap_emit/environment.rs"]
mod environment;
#[path = "heap_emit/errors.rs"]
mod errors;
#[path = "heap_emit/fields.rs"]
mod fields;
#[path = "heap_emit/params.rs"]
mod params;
#[path = "heap_emit/plans.rs"]
mod plans;
#[path = "heap_emit/stores.rs"]
mod stores;

impl Emitter<'_, '_> {
    /// `null`: the address 0.
    pub(super) fn null(&mut self) -> Held {
        Held::Pointer(code::constant(self.b, self.module.pointer, 0))
    }
}
