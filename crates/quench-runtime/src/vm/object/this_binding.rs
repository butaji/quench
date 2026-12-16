//! The checked and lexical `this` binding of a frame, and the base a field access resolves against.

use super::*;

impl Vm {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn checked_this_binding(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
    ) -> Result<Value, JsError> {
        let activation = &self.frames[frame];
        if activation.fixed_this {
            return Ok(activation.this);
        }
        self.resolved_this_binding(p, frame)
    }

    /// Resolve `this` through the activation's lexical-this binding.
    #[inline(never)]
    fn resolved_this_binding(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
    ) -> Result<Value, JsError> {
        self.lexical_this(frame).ok_or_else(|| {
            self.reference_error(
                p,
                "Must call super constructor before accessing 'this'".into(),
            )
        })
    }

    /// The frame's `this`, refreshed from its lexical binding; `None` while
    /// a derived constructor has not yet initialized it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn current_this(&mut self, frame: usize) -> Option<Value> {
        if self.frames[frame].fixed_this {
            return Some(self.frames[frame].this);
        }
        self.lexical_this(frame)
    }

    /// Refresh the frame's `this` from its lexical-this binding; `None` while a derived
    /// constructor has not yet initialized it.
    #[inline(never)]
    fn lexical_this(&mut self, frame: usize) -> Option<Value> {
        let atom = self.atom.runtime.lexical_this;
        let value = self
            .dynamic_binding(self.frame_caller(frame), atom)
            .unwrap_or(self.frames[frame].this);
        // An initialized `this` binding never changes (a second `super()` throws), so the
        // frame keeps it as its fixed receiver; only a derived constructor's binding before
        // `super()` stays to be resolved again.
        let initialized = this_is_fixed(false, value);
        let activation = &mut self.frames[frame];
        activation.this = value;
        activation.fixed_this = initialized;
        initialized.then_some(value)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn resolve_field_base(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        base: FieldBase,
    ) -> Result<Value, JsError> {
        if let Some(local) = base.local_index() {
            return self.load_local_binding(p, VarOwner::Frame(frame), usize::from(local), None);
        }
        match base.register_index() {
            Some(register) => Ok(self.read(frame, register)),
            None => self.checked_this_binding(p, frame),
        }
    }
}
