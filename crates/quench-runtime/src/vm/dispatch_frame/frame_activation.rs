//! Interpreter frames: frame activation.

use super::*;

impl Vm {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn initialize_activation_bindings(
        &mut self,
        frame: &mut Frame,
        arrow: bool,
        new_target: Value,
        observable: bool,
    ) {
        if !arrow && !new_target.is_undefined() {
            frame.context = frame.context.constructed();
        }
        if !observable {
            // Nothing reads the implicit bindings, and the frame's own `this` is authoritative.
            frame.fixed_this = this_is_fixed(arrow, frame.this);
            return;
        }
        if !arrow && frame.function != super::super::ROOT_FUNCTION_ID {
            let atom = self.atom.runtime.new_target;
            frame.dynamic_bindings.push((atom, new_target));
        }
        let inherits_this = arrow
            || (frame.function == super::super::ROOT_FUNCTION_ID
                && !frame.env.is_null()
                && self
                    .programs
                    .get(frame.program)
                    .is_some_and(|program| program.kind == crate::bytecode::ProgramKind::Eval));
        if !inherits_this {
            let atom = self.atom.runtime.lexical_this;
            frame.dynamic_bindings.push((atom, frame.this));
        }
        frame.fixed_this = this_is_fixed(inherits_this, frame.this);
    }

    /// Binds a user function's activation and pushes it on the frame stack, returning its index.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn activate_user_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<FrameHandle<Live>, JsError> {
        self.begin_activation(p, id);
        let function = &p.function(id as usize);
        if id != super::super::ROOT_FUNCTION_ID && function.plain_activation(p) {
            self.activate_plain_frame(p, id, function, parent, this, args, context)
        } else {
            self.activate_general_frame(p, id, parent, this, args, context)
        }
    }

    /// `activate_user_frame` for a function whose static layout describes its whole
    /// activation (`Function::plain_activation`): every local starts undefined because every
    /// parameter lives in a register, `this` is the coerced receiver or an arrow's lexical
    /// one, and no implicit binding, rest array or `arguments` object exists.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    #[allow(clippy::too_many_arguments)]
    /// The `this` a plain activation of `function` binds: an arrow's from its environment
    /// `parent` (the receiver where none is bound), uncoerced as every arrow frame's is, else
    /// the coerced receiver.
    pub(in crate::vm) fn lexical_activation_this(
        &mut self,
        function: &crate::bytecode::Function,
        parent: Value,
        this: Value,
    ) -> Result<Value, JsError> {
        Ok(self.general_receiver(function, parent, this)?.0)
    }

    /// The receiver an activation of `function` binds: uninitialized for a derived constructor,
    /// an arrow's captured `this` (uncoerced, the receiver where none is captured), else the
    /// receiver as a call coerces it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn activation_receiver(
        &mut self,
        function: &crate::bytecode::Function,
        captured_this: Option<Value>,
        this: Value,
    ) -> Result<Value, JsError> {
        if function.kind.derived() {
            Ok(Value::DELETED)
        } else if function.kind.is_arrow() {
            Ok(captured_this.unwrap_or(this))
        } else {
            self.call_this_value(this, function.strict)
        }
    }

    pub(super) fn activate_plain_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        function: &crate::bytecode::Function,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<FrameHandle<Live>, JsError> {
        let this = self.lexical_activation_this(function, parent, this)?;
        let mut frame = self.pooled_frame();
        let local_count = if function.call_plan(p).addresses_locals {
            usize::from(function.locals)
        } else {
            0
        };
        frame.reset_locals_undefined(local_count);
        self.initialize_frame_invocation(p, &mut frame, function, context, args);
        self.place_plain_frame(&mut frame, id, (parent, this));
        self.push_inherited_with_scopes(parent, function, p.kind);
        // A `new.target` set for this activation has no observable binding to land in.
        if self.take_construction_target(context).is_some() {
            frame.context = frame.context.constructed();
        }
        frame.prepare_registers_for(function);
        frame.place_plain_parameters(function, args);
        Ok(self.push_frame(frame))
    }

    /// Places `frame` as the general activation of function `id` under `parent`, with the receiver `this`.
    fn place_general_frame(&mut self, frame: &mut Frame, id: u32, parent: Value, this: Value) {
        frame.place(
            id,
            self.active.program,
            parent,
            this,
            self.with_stack.len(),
            self.enter_region(),
        );
    }

    #[inline(never)]
    pub(super) fn activate_general_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<FrameHandle<Live>, JsError> {
        let function = &p.function(id as usize);
        let mut frame = self.pooled_frame();
        self.bind_activation_arguments(p, &mut frame, function, context, args)?;
        let (this, captured_this) = self.general_receiver(function, parent, this)?;
        self.place_general_frame(&mut frame, id, parent, this);
        self.bind_module_environment(id, &mut frame);
        self.push_inherited_with_scopes(parent, function, p.kind);
        if id == super::super::ROOT_FUNCTION_ID {
            self.bind_module_imports(&mut frame)?;
        }
        let observable = Self::bindings_observed(p, id, function);
        self.bind_activation_registers(
            &mut frame,
            function,
            context,
            args,
            captured_this,
            observable,
        );
        let live = self.push_frame(frame);
        if id == super::super::ROOT_FUNCTION_ID {
            self.promote_module_frame(live.index());
        }
        Ok(live)
    }

    /// The receiver a general activation of `function` binds, with the `this` an arrow captures from its
    /// environment `parent` (`None` for every other function).
    fn general_receiver(
        &mut self,
        function: &crate::bytecode::Function,
        parent: Value,
        this: Value,
    ) -> Result<(Value, Option<Value>), JsError> {
        let captured_this = if function.kind.is_arrow() {
            self.captured_lexical_this(parent)
        } else {
            None
        };
        let this = self.activation_receiver(function, captured_this, this)?;
        Ok((this, captured_this))
    }

    /// Gives the module root activation `frame` the module environment of its program, when it is one.
    fn bind_module_environment(&self, id: u32, frame: &mut Frame) {
        if id == super::super::ROOT_FUNCTION_ID
            && self.programs.is_module(frame.program)
            && let Some(environment) = self.programs.module_environment(frame.program)
        {
            frame.env = environment;
            frame.captured = true;
        }
    }

    /// Whether the activation of function `id` observes its implicit bindings: the root activation always does.
    fn bindings_observed(
        p: &ResidualProgram,
        id: u32,
        function: &crate::bytecode::Function,
    ) -> bool {
        id == super::super::ROOT_FUNCTION_ID || function.activation_bindings_observable(p)
    }

    /// Promotes the environment of the module root activation `frame_index` to its program's module
    /// environment, when its program is a module.
    fn promote_module_frame(&mut self, frame_index: usize) {
        if self.programs.is_module(self.frames[frame_index].program) {
            let environment = self.promote_frame_environment(frame_index);
            self.programs
                .set_module_environment(self.frames[frame_index].program, environment);
        }
    }

    /// Binds an activation's implicit bindings, then its registers and parameters, once its
    /// receiver and `with` scopes are placed. `observable` is whether its bindings are observed.
    pub(super) fn bind_activation_registers(
        &mut self,
        frame: &mut Frame,
        function: &crate::bytecode::Function,
        context: CallOrigin,
        args: &[Value],
        captured_this: Option<Value>,
        observable: bool,
    ) {
        let new_target = self
            .take_construction_target(context)
            .unwrap_or(Value::UNDEFINED);
        self.initialize_activation_bindings(
            frame,
            function.kind.is_arrow(),
            new_target,
            observable,
        );
        // An arrow whose creator's `this` binding is initialized keeps that receiver: the
        // binding never changes once initialized (`Vm::lexical_this`).
        frame.fixed_this |= captured_this.is_some_and(|this| this_is_fixed(false, this));
        frame.prepare_registers_for(function);
        frame.place_parameters(function, args);
    }

    /// Replace the active frame for a terminal user call.  This is the
    /// interpreter's proper-tail-call boundary: the callee reuses the
    /// caller's frame storage, so recursive tail calls do not grow the Rust
    /// stack or the VM frame vector.
    pub(in crate::vm) fn prepare_user_tail(
        &mut self,
        p: &ResidualProgram,
        frame_index: usize,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<(), JsError> {
        self.begin_activation(p, id);
        let function = &p.function(id as usize);
        let placeholder = self.pooled_frame();
        let old = std::mem::replace(&mut self.frames[frame_index], placeholder);
        self.with_stack.truncate(old.with_base);
        let mut frame = old;
        Self::recycle_frame(&mut frame);
        self.bind_activation_arguments(p, &mut frame, function, context, args)?;
        let (this, captured_this) = self.general_receiver(function, parent, this)?;
        self.place_general_frame(&mut frame, id, parent, this);
        self.push_inherited_with_scopes(parent, function, p.kind);
        let observable = Self::bindings_observed(p, id, function);
        self.bind_activation_registers(
            &mut frame,
            function,
            context,
            args,
            captured_this,
            observable,
        );
        let placeholder = std::mem::replace(&mut self.frames[frame_index], frame);
        self.reuse.frames.push(placeholder);
        Ok(())
    }

    /// Copies a program root activation's module import bindings into its locals or, for a
    /// module environment, its environment slots.
    #[inline(never)]
    pub(super) fn bind_module_imports(&mut self, frame: &mut Frame) -> Result<(), JsError> {
        for &(slot, import) in self.programs.module_imports(frame.program) {
            let value = match import {
                super::super::program_store::ModuleImport::Value(value)
                | super::super::program_store::ModuleImport::Binding(_, _, value) => value,
            };
            let index = usize::from(slot);
            if frame.locals.get(index).is_none() {
                return Err(JsError("module import slot is out of bounds".into()));
            }
            if frame.captured {
                *self
                    .heap
                    .environment_slot_mut(frame.env, index)
                    .ok_or_else(|| JsError("module import slot is out of bounds".into()))? = value;
            } else {
                frame.locals[index] = value;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn initialize_frame_invocation(
        &self,
        p: &ResidualProgram,
        frame: &mut Frame,
        function: &crate::bytecode::Function,
        context: CallOrigin,
        args: &[Value],
    ) {
        frame.context = context;
        frame.original_arguments.clear();
        frame.reflected_parameters = 0;
        let plan = function.call_plan(p);
        if context.callable().is_none() || !plan.legacy_reflection {
            return;
        }
        let reflected = if plan.live_parameters {
            args.len().min(usize::from(function.params))
        } else {
            0
        };
        frame.reflected_parameters = reflected as u16;
        if reflected < args.len() {
            frame
                .original_arguments
                .extend_from_slice(&args[reflected..]);
        }
    }

    pub(in crate::vm) fn activate_frame(&mut self, frame: &mut Frame) {
        frame.with_base = self.with_stack.len();
        self.with_stack.append(&mut frame.with_objects);
        frame.region_base = self.enter_region();
    }
}
