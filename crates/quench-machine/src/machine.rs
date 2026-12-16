//! The execution algebra. A Block folds into any `Machine`; the fold is the only lowering.

use crate::{Binary, Callee, Compare, Place, Raise, Signature, Slot, Unary};

/// A control transfer target: a label and the values bound to its parameters.
pub struct Target<'a, M: Machine + ?Sized> {
    pub label: M::Label,
    pub args: &'a [M::Value],
}

/// Tagless execution algebra. Instances: the Cranelift instance (u-jit, AOT), and in time
/// the stencil instance (b-jit) and the concrete instance (zero-facts depth).
pub trait Machine {
    /// A value in the instance (an SSA value, a stencil hole, a concrete word).
    type Value: Copy;
    /// A control point with typed parameters.
    type Label: Copy;

    /// A constant with the given bits in the given slot.
    fn constant(&mut self, slot: Slot, bits: u64) -> Self::Value;
    fn unary(&mut self, op: Unary, slot: Slot, a: Self::Value) -> Self::Value;
    fn binary(&mut self, op: Binary, slot: Slot, a: Self::Value, b: Self::Value) -> Self::Value;
    /// Compare two values of `slot`; the result is a [`Slot::Bit`].
    fn compare(&mut self, op: Compare, slot: Slot, a: Self::Value, b: Self::Value) -> Self::Value;
    /// Change representation; total because the fact proved the value fits `to`.
    fn convert(&mut self, from: Slot, to: Slot, a: Self::Value) -> Self::Value;
    /// `cond ? a : b` without control flow.
    fn select(
        &mut self,
        slot: Slot,
        cond: Self::Value,
        a: Self::Value,
        b: Self::Value,
    ) -> Self::Value;

    /// A fresh cell of `bytes` at the lifetime place the fact chose.
    fn allocate(&mut self, place: Place, bytes: u32) -> Self::Value;
    fn load(&mut self, place: Place, slot: Slot, base: Self::Value, offset: i32) -> Self::Value;
    fn store(
        &mut self,
        place: Place,
        slot: Slot,
        base: Self::Value,
        offset: i32,
        value: Self::Value,
    );

    /// A new control point taking values of `params`.
    fn label(&mut self, params: &[Slot]) -> Self::Label;
    /// Continue emitting at `label`; returns its parameter values.
    fn enter(&mut self, label: Self::Label) -> Vec<Self::Value>;
    fn jump(&mut self, to: Target<'_, Self>);
    fn branch(&mut self, cond: Self::Value, then: Target<'_, Self>, otherwise: Target<'_, Self>);
    /// Dense multiway branch on an I32 index; out-of-range goes to `otherwise`.
    fn switch(&mut self, index: Self::Value, cases: &[Self::Label], otherwise: Self::Label);
    fn ret(&mut self, values: &[Self::Value]);
    /// Tail-call the code at `code` with the current function's own signature; control does not
    /// continue (a terminator). The jump between Blocks at one depth: no frame growth.
    fn tail(&mut self, code: Self::Value, args: &[Self::Value]);

    fn call(
        &mut self,
        callee: Callee<Self::Value>,
        signature: &Signature,
        args: &[Self::Value],
    ) -> Vec<Self::Value>;
    /// Raise `payload` (a Tagged value); control does not continue.
    fn raise(&mut self, to: Raise<Self::Label>, payload: Self::Value);
}
