//! `Machine` for `Clif`: pure delegation to the per-concern modules.

use cranelift_codegen::ir::{Block, Value};
use quench_machine::{
    Binary, Callee, Compare, Machine, Place, Raise, Signature, Slot, Target, Unary,
};

use crate::{Clif, Sink};

impl<S: Sink> Machine for Clif<'_, S> {
    type Value = Value;
    type Label = Block;

    fn constant(&mut self, slot: Slot, bits: u64) -> Value {
        self.emit_constant(slot, bits)
    }
    fn unary(&mut self, op: Unary, slot: Slot, a: Value) -> Value {
        self.emit_unary(op, slot, a)
    }
    fn binary(&mut self, op: Binary, slot: Slot, a: Value, b: Value) -> Value {
        self.emit_binary(op, slot, a, b)
    }
    fn compare(&mut self, op: Compare, slot: Slot, a: Value, b: Value) -> Value {
        self.emit_compare(op, slot, a, b)
    }
    fn convert(&mut self, from: Slot, to: Slot, a: Value) -> Value {
        self.emit_convert(from, to, a)
    }
    fn select(&mut self, slot: Slot, cond: Value, a: Value, b: Value) -> Value {
        self.emit_select(slot, cond, a, b)
    }
    fn allocate(&mut self, place: Place, bytes: u32) -> Value {
        self.emit_allocate(place, bytes)
    }
    fn load(&mut self, place: Place, slot: Slot, base: Value, offset: i32) -> Value {
        self.emit_load(place, slot, base, offset)
    }
    fn store(&mut self, place: Place, slot: Slot, base: Value, offset: i32, value: Value) {
        self.emit_store(place, slot, base, offset, value);
    }
    fn label(&mut self, params: &[Slot]) -> Block {
        self.emit_label(params)
    }
    fn enter(&mut self, label: Block) -> Vec<Value> {
        self.emit_enter(label)
    }
    fn jump(&mut self, to: Target<'_, Self>) {
        self.emit_jump(to.label, to.args);
    }
    fn branch(&mut self, cond: Value, then: Target<'_, Self>, otherwise: Target<'_, Self>) {
        self.emit_branch(
            cond,
            (then.label, then.args),
            (otherwise.label, otherwise.args),
        );
    }
    fn switch(&mut self, index: Value, cases: &[Block], otherwise: Block) {
        self.emit_switch(index, cases, otherwise);
    }
    fn ret(&mut self, values: &[Value]) {
        self.emit_return(values);
    }
    fn tail(&mut self, code: Value, args: &[Value]) {
        self.emit_tail(code, args);
    }
    fn call(&mut self, callee: Callee<Value>, signature: &Signature, args: &[Value]) -> Vec<Value> {
        self.emit_call(callee, signature, args)
    }
    fn raise(&mut self, to: Raise<Block>, payload: Value) {
        self.emit_raise(to, payload);
    }
}
