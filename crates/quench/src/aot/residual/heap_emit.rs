//! The heap's code in a residual function (`emit`, `heap`): an object is the address of its
//! fields, a word each at the offset of its place in the class; a construction bumps the
//! arena and calls the constructor with the object as its first parameter; a field is one load
//! or store; parameters and calls pass numbers in their kind's register and objects as addresses.
use super::emit::{Emitter, Held};
use super::kinds::{self, Intrinsic, Val};
use super::lower::{Edge, Key};
use super::{emit, heap, host, object_emit, ops, print, register_emit, stdin_lines};
use quench_layers::engine::closed::{ClosedPlans, FieldAt, Rep, SlotAt, StoreAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, FieldBase, FieldLookup, ImmediateRole, Register, RegisterWindow,
    Traits, WideInstruction,
};
use quench_runtime::staged::{Domain, NumberOperation, sealed};

#[path = "heap_emit/construction.rs"]
mod construction;
#[path = "heap_emit/field_access.rs"]
mod field_access;
#[path = "heap_emit/layout.rs"]
mod layout;
#[path = "heap_emit/plans.rs"]
mod plans;

impl Emitter<'_, '_> {
    /// `null`: the address 0.
    pub(super) fn null(&mut self) -> Held {
        Held::Pointer(code::constant(self.b, self.module.pointer, 0))
    }

    /// Binds the function's parameters: its `this` first where it is an object, then each
    /// parameter of a number or object kind.
    pub(super) fn parameters(&mut self, entry: ir::Block) -> Result<(), String> {
        let mut next = self.b.block_params(entry).to_vec().into_iter();
        if self.module.analysis.facts.bound(self.index) {
            let environment = next.next().ok_or("a bound closure without its record")?;
            let var = self.vars.get(self.b, Key::Environment);
            self.b.def_var(var, environment);
        }
        if self.kinds.this.is_pointer() {
            let this = next.next().ok_or("a constructor without its object")?;
            let var = self.vars.get(self.b, Key::This);
            self.b.def_var(var, this);
        }
        for (slot, kind) in self.kinds.params.clone().iter().enumerate() {
            let held = match (kind.held_rank(), kind.is_pointer()) {
                (Some(rank), _) => {
                    Held::Number(next.next().ok_or("a parameter without its value")?, rank)
                }
                (None, true) => Held::Pointer(next.next().ok_or("a parameter without its value")?),
                (None, false) if *kind == Val::Boolean => {
                    Held::Boolean(next.next().ok_or("a parameter without its value")?)
                }
                (None, false) if kind.held_pair() => Held::Bytes(
                    next.next().ok_or("a parameter without its bytes")?,
                    next.next().ok_or("a parameter without its length")?,
                ),
                _ => continue,
            };
            self.save_argument(slot, held);
            self.write(slot, kind, held);
        }
        self.copy_unhomed();
        Ok(())
    }

    /// Saves the parameter at positional argument `slot` in its own variable, which an `arguments` read reaches after
    /// the register that held it is reused (`Key::Argument`).
    fn save_argument(&mut self, slot: usize, held: Held) {
        let (key, value) = match held {
            Held::Number(value, rank) => (Key::Argument(slot, rank), value),
            Held::Pointer(value) => (Key::Argument(slot, super::lower::POINTER_ELEMENT), value),
            Held::Bytes(bytes, length) => {
                self.save_var(Key::ArgumentBytes(slot), bytes);
                return self.save_var(Key::ArgumentLength(slot), length);
            }
            _ => return,
        };
        self.save_var(key, value);
    }

    fn save_var(&mut self, key: Key, value: ir::Value) {
        let var = self.vars.get(self.b, key);
        self.b.def_var(var, value);
    }

    /// Copies each parameter no register homes into its local slot (`kinds::unhomed`). Every value is read before
    /// any local is written: a local slot can be another parameter's entry key (`registers` may be below the
    /// parameter count).
    fn copy_unhomed(&mut self) {
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        let copies: Vec<(usize, Val, Held)> = kinds::unhomed(function)
            .into_iter()
            .filter_map(|argument| {
                let argument = usize::from(argument);
                let kind = self.kinds.params.get(argument).cloned()?;
                let held = self.read(argument, &kind);
                Some((argument, kind, held))
            })
            .collect();
        for (argument, kind, held) in copies {
            self.write(self.registers + argument, &kind, held);
        }
    }
}
