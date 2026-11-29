//! Unfolding a call of a small leaf closure into its caller (`emit`): the callee is a Static fact
//! of the closed program (`heap::Facts::methods`, a known closure), so its body is specialized
//! in place, its parameters and `this` the caller's values, its return a jump to the caller's
//! continuation. No call, no argument moves, no registers saved around it (Futamura: the call
//! of a known function folds). Bounded by `INLINE_BYTECODES` and to leaves, so it terminates.
use super::emit::{Emitter, Held};
use super::kinds::{self, FunctionKinds, Val};
use super::lower::Key;
use quench_runtime::bytecode::{Op, RegisterWindow};
use quench_runtime::cranelift_codegen::ir::{self, types};

/// The longest callee unfolded, in bytecodes: the accessors and predicates whose call costs more
/// than their work (`tier_policy::Stitch::max_instructions`' bound for the b-jit stitcher).
const INLINE_BYTECODES: usize = 24;

impl Emitter<'_, '_> {
    /// Whether a call of `function` unfolds here: a leaf (it calls, constructs and allocates
    /// nothing, so it owns no objects and unfolds into no further call) of at most
    /// `INLINE_BYTECODES`, other than the program's entry and this function itself.
    pub(super) fn unfolds(&self, function: u32) -> bool {
        let analysis = &self.module.analysis;
        let leaf = |op: Op| !matches!(op, Op::Call | Op::Construct | Op::MakeArray);
        let code = self.module.program.function(function as usize);
        analysis.functions.get(function as usize).and_then(Option::as_ref).is_some_and(|callee| !callee.region)
            && function != analysis.entry && function != self.index
            && code.instructions().count() <= INLINE_BYTECODES && code.instructions().all(|instruction| leaf(instruction.op()))
    }

    /// The call of `function` with the registers of `window` and `this`, unfolded: its value.
    pub(super) fn unfold(&mut self, state: &[Val], function: u32, this: Option<ir::Value>, window: RegisterWindow) -> Result<Held, String> {
        let module = self.module;
        let callee: &FunctionKinds = module.analysis.functions.get(function as usize).and_then(Option::as_ref).ok_or("an unfolding of an unreached function")?;
        let mut arguments = Vec::new();
        for (at, param) in callee.params.iter().enumerate().filter(|(at, _)| (*at as u16) < window.count) {
            let kind = kinds::register(state, window.base + at as u16)?;
            arguments.push((at, param.clone(), self.read(usize::from(window.base) + at, &kind)));
        }
        let exit = self.b.create_block();
        let returns = match &callee.returns {
            kind if kind.is_pointer() => Some(module.pointer),
            Val::Boolean => Some(types::I8),
            kind => kind.rank().map(super::lower::rank_type),
        };
        if let Some(ty) = returns { self.b.append_block_param(exit, ty); }
        {
            let mut inner = Emitter::new(module, &mut *self.data, &mut *self.b, function, callee)?;
            inner.exit = Some(exit);
            if let (Some(this), true) = (this, callee.this.is_pointer()) {
                let var = inner.vars.get(inner.b, Key::This);
                inner.b.def_var(var, this);
            }
            for (slot, kind, held) in arguments { inner.write(slot, &kind, held); }
            inner.body()?;
        }
        self.b.switch_to_block(exit);
        let value = self.b.block_params(exit).first().copied();
        Ok(match (&callee.returns, value) {
            (kind, Some(value)) if kind.is_pointer() => Held::Pointer(value),
            (Val::Boolean, Some(value)) => Held::Boolean(value),
            (kind, Some(value)) => kind.rank().map_or(Held::Known, |rank| Held::Number(value, rank)),
            (_, None) => Held::Known,
        })
    }
}
