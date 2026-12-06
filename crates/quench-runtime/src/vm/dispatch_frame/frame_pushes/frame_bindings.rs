//! Interpreter frames: the locals and invocation a pushed frame binds.

use super::*;

/// Binds a Wasm activation's locals: the parameters where the function keeps them, every other local
/// undefined. Each slot is written once.
#[inline]
pub(super) fn bind_wasm_locals(
    frame: &mut Frame,
    function: &crate::bytecode::Function,
    arguments: &[Value],
) {
    let local_arguments = &arguments[..arguments
        .len()
        .min(usize::from(function.local_parameter_count()))];
    frame.locals.clear();
    if function.locals != 0 {
        frame.locals.extend_from_slice(local_arguments);
        frame
            .locals
            .resize(usize::from(function.locals), Value::UNDEFINED);
    }
}

impl Vm {
    /// Binds the frame of a detached plain activation of `function` (`id`) as `activate_plain_frame` binds
    /// one: its locals and invocation, its placement at `(env, this)`, the `with` objects it inherits and
    /// its construction target.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bind_detached_frame(
        &mut self,
        p: &ResidualProgram,
        frame: &mut Frame,
        id: u32,
        function: &crate::bytecode::Function,
        (env, this): (Value, Value),
        context: CallContext,
        passed: &[Value],
    ) {
        let local_count = if function.call_plan(p).addresses_locals {
            usize::from(function.locals)
        } else {
            0
        };
        frame.reset_locals_undefined(local_count);
        self.initialize_frame_invocation(p, frame, function, context, passed);
        self.place_plain_frame(frame, id, (env, this));
        frame.with_objects = self
            .captured_with_objects_for_function(env, function.inherited_with_scope, p.kind)
            .unwrap_or_default();
        // A `new.target` set for this activation has no observable binding to land in.
        if self.take_construction_target(context).is_some() {
            frame.context = frame.context.constructed();
        }
    }
}
