//! Function construction: inline construct.

use super::*;
use crate::vm::dispatch::ApplyValues;

impl Vm {
    /// A function's own data `prototype`, read without the generic [[Get]]. Functions are
    /// ordinary objects for this key, so an own data slot is exactly the [[Get]] result; any
    /// other receiver or an accessor takes the generic path.
    /// `new callee(...)` that the general loop may run as an in-loop frame push: an ordinary
    /// (non-class, non-derived, field-free) user constructor of the executing program and realm,
    /// whose own data `prototype` is an object. Returns the callee's code and environment
    /// together with the freshly allocated receiver; any other case keeps `construct_value`.
    pub fn inline_construct_target(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value, Value)> {
        let (program_id, id, env) =
            self.in_loop_constructor(p, frame, callee, super::super::ConstructKind::Base)?;
        Some((program_id, id, env, self.inline_construct_receiver(callee)?))
    }

    /// `new callee(...)` of a derived class constructor that the loop may push in place, as
    /// `inline_construct_target` admits a base one: its code and environment. It allocates no
    /// receiver: the body binds `this` through `super(...)` (`InitializeThis`), and its pending
    /// call yields that binding or the object the body returns (`CallCompletion::DerivedConstructor`).
    pub fn inline_derived_construct_target(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value)> {
        self.in_loop_constructor(p, frame, callee, super::super::ConstructKind::Derived)
    }

    /// `super(...)` at frame `frame` of `parent`, a user constructor the loop may push in place
    /// with the running constructor's `new.target` (`construct_super_value`): a base parent
    /// (`inline_constructible`) over the receiver OrdinaryCreateFromConstructor makes from
    /// `new.target`'s own data `prototype` (`inline_construct_template_by`), completing as
    /// `CallCompletion::Constructor`; a derived parent (`inline_derived_constructible`), which
    /// binds its own, as `CallCompletion::DerivedConstructor`. Both the general loop
    /// (`Vm::try_inline_construct`) and a lane running the frame (`derived_frames`) push it. Any other parent
    /// (a native, a bound function, a proxy, a class with instance fields at its root, a
    /// `new.target` whose `prototype` is not an own data object) keeps `construct_super_value`.
    pub fn inline_super_construct_target(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        parent: Value,
    ) -> Option<SuperConstruction> {
        let new_target_atom = self.atom.runtime.new_target;
        let new_target = self
            .dynamic_binding(self.frame_caller(frame), new_target_atom)
            .filter(|value| !value.is_undefined() && self.is_constructable(*value))?;
        if let Some(target) =
            self.in_loop_constructor(p, frame, parent, super::super::ConstructKind::Derived)
        {
            return Some(SuperConstruction {
                target,
                new_target,
                this: Value::UNDEFINED,
                completion: CallCompletion::DerivedConstructor,
            });
        }
        let target =
            self.in_loop_constructor(p, frame, parent, super::super::ConstructKind::Base)?;
        let object = self.inline_construct_template_by(new_target, parent)?;
        let this = self.heap.alloc_object(object);
        Some(SuperConstruction {
            target,
            new_target,
            this,
            completion: CallCompletion::Constructor(this),
        })
    }

    /// The values `super(...)` applies from `array` (`ConstructArguments::Array`: an implicit
    /// derived constructor's rest list, or a spread) where reading them runs no guest code: a
    /// dense array's elements, as CreateListFromArrayLike reads them (`dense_apply_arguments`).
    /// `None` leaves the construction to `construct_super_value`, which reads them in full and
    /// rejects a non-array as the general step does.
    pub fn dense_super_arguments(&self, array: Value) -> Option<ApplyValues> {
        self.heap.array(array)?;
        self.dense_apply_arguments(array)
    }

    /// The checks `inline_construct_target` makes of the running frame, and the program, function
    /// and environment of `callee` when its cached target (`in_loop_entry`) has the construct
    /// kind `kind`. The frame checks run per construction; the callee's classification is filled
    /// once per cache entry, with the same owner, root and wasm rules the call path applies.
    pub(super) fn in_loop_constructor(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        callee: Value,
        kind: super::super::ConstructKind,
    ) -> Option<(ProgramId, u32, Value)> {
        let caller = &self.frames[frame];
        if frame + 1 != self.frames.len()
            || caller.function == super::super::ROOT_FUNCTION_ID
            || p.kind == crate::bytecode::ProgramKind::Wasm
            || self.call.construct_target.is_some()
            || self.eval.direct
            || self.eval.parameter
            || p.function_get(caller.function as usize)?.dispatch != DispatchClass::General
        {
            return None;
        }
        // A constructor of another program is pushed in its own, which the pushing loop
        // makes active until the return restores the caller's (`StepResult::PushFrame`).
        let entry = self.in_loop_entry(p, callee)?;
        (entry.construct == kind).then_some((entry.program, entry.function, entry.env))
    }

    /// A body whose [[Construct]] the dispatch loop may push in place: a constructible
    /// function that binds its receiver itself. A base class constructor's [[Construct]] is
    /// an ordinary one (OrdinaryCreateFromConstructor, then the body, whose instance fields
    /// are its own code); a derived constructor binds `this` through `super()` and runs its
    /// instance initializer there, so it is pushed with its own completion
    /// (`inline_derived_constructible`).
    pub fn inline_constructible(function: &crate::bytecode::Function) -> bool {
        function.dispatch == DispatchClass::General
            && function.constructible
            && !function.is_async
            && !function.is_generator
            && !function.derived_constructor
            && !function.class_initializer
            && function.instance_initializer().is_none()
    }

    /// A derived class constructor whose [[Construct]] the dispatch loop may push in place: its
    /// frame starts with `this` uninitialized (`activate_general_frame`), its `super(...)`
    /// binds it and runs its instance initializer (`InitializeThis`), and its pending call
    /// applies the derived return rules (`CallCompletion::DerivedConstructor`).
    pub fn inline_derived_constructible(function: &crate::bytecode::Function) -> bool {
        function.dispatch == DispatchClass::General
            && function.constructible
            && !function.is_async
            && !function.is_generator
            && function.derived_constructor
            && !function.class_initializer
    }

    /// The receiver an in-place [[Construct]] of `callee` allocates: an ordinary object
    /// whose prototype is the callee's own data `prototype`, when that is an object, in the
    /// callee's constant layout (`preshaped_receiver`), as every caller runs its body next.
    /// A construct plan's own allocations take the empty template (`inline_construct_template`):
    /// a plan records the stores its body adds from it.
    pub fn inline_construct_receiver(&mut self, callee: Value) -> Option<Value> {
        if let Some(this) = self.edge_receiver(callee) {
            return Some(this);
        }
        let object = self.inline_construct_template(callee)?;
        Some(self.alloc_construct_receiver(object, callee))
    }

    /// The object `inline_construct_receiver` allocates, before it is allocated.
    pub fn inline_construct_template(&mut self, callee: Value) -> Option<Object> {
        self.inline_construct_template_by(callee, callee)
    }

    /// The receiver [[Construct]] of `constructor` makes with `new_target` before its body
    /// runs (OrdinaryCreateFromConstructor): of `new_target`'s own data `prototype`, named by
    /// `constructor` as the general path names it (`capture_constructed_name`).
    pub fn inline_construct_template_by(
        &mut self,
        new_target: Value,
        constructor: Value,
    ) -> Option<Object> {
        let prototype_atom = self.prototype_atom();
        let prototype = self.own_function_prototype_data(new_target, prototype_atom)?;
        self.object_data(prototype)?;
        let mut object = Self::empty_object(prototype);
        self.capture_constructed_name(&mut object, constructor, constructor == new_target);
        Some(object)
    }
}
