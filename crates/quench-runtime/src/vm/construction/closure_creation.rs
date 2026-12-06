//! Function construction: closure creation.

use super::*;

impl Vm {
    pub fn closure(&mut self, p: &ResidualProgram, id: u32, env: Value) -> Result<Value, JsError> {
        self.closure_in_realm(p, id, env, self.core.realm.globals)
    }

    /// The recorded template a lane closure of the active program's function `id` is made
    /// from in the running realm: none under a `with` scope, nor for a call-only closure
    /// (`Value::known_closure`), whose function has none.
    #[inline(always)]
    pub fn closure_template_in_lane(&self, id: u32) -> Option<ClosureTemplate> {
        if self.call_stack.with_scope_entered {
            return None;
        }
        self.recorded_closure_template(id, self.core.realm.globals)
            .filter(|template| !template.call_only)
    }

    /// The environment a closure of `template` made by an activation of the active program's
    /// function `maker` under `parent` takes when it reads nothing of the maker's own
    /// (`ClosureTemplate::maker_reads`): `parent` itself, or for one reading further out an
    /// environment of `maker` of no slots under it, shared by the maker's activations until a
    /// collection. `None` for a closure that reads the maker's environment.
    #[inline(always)]
    pub fn maker_free_environment(
        &mut self,
        template: &ClosureTemplate,
        parent: Value,
        maker: u32,
    ) -> Option<Value> {
        match template.maker_reads {
            crate::bytecode::MakerReads::Maker => None,
            crate::bytecode::MakerReads::Nothing => Some(parent),
            crate::bytecode::MakerReads::Outer => Some(match template.outer_environment {
                Some((held, env)) if held == parent => env,
                _ => {
                    let env = self.outer_environment(parent, maker);
                    let index = closure_template_index(template.program, template.function);
                    if let Some(slot) = self.shape_proofs.closure_templates[index].as_mut() {
                        slot.outer_environment = Some((parent, env));
                    }
                    env
                }
            }),
        }
    }

    /// An environment of the active program's function `maker` under `parent` holding none
    /// of its bindings: one slot, never read, so its storage links to its parent's as an
    /// activation's does (`EnvironmentSlots::link`).
    #[cold]
    pub(super) fn outer_environment(&mut self, parent: Value, maker: u32) -> Value {
        let slots = crate::heap::EnvironmentSlots::from_values(std::iter::once(Value::DELETED));
        let scope =
            crate::heap::EnvironmentScopeRef::of_program(self.program_state.active_program.raw());
        let (environment, storage) = self
            .core
            .heap
            .alloc_environment(parent, maker, slots, scope);
        if let Some(crate::heap::EnvironmentRecord { function: owner, slots: parent_slots, .. }) = self.core.heap.environment(parent)
            && *owner != u32::MAX
            && *owner != super::super::ROOT_FUNCTION_ID
            && let Some(parent_storage) = parent_slots.dense_storage()
            // SAFETY: the storage `alloc_environment` returned stays put while it lives.
            && let Some(own) = unsafe { &*storage }.dense_storage()
        {
            // SAFETY: both storages are live dense ones, the parent's outliving its child's
            // link until the next collection, whose epoch retires it.
            unsafe {
                crate::heap::EnvironmentSlots::link(
                    own,
                    parent_storage,
                    self.core.heap.collection_epoch(),
                )
            };
        }
        environment
    }

    /// Forgets the outer environments the templates hold (`ClosureTemplate::outer_environment`):
    /// at a collection, which they do not root.
    pub(in crate::vm) fn forget_outer_environments(&mut self) {
        if let Some(templates) = self.shape_proofs.closure_templates.filled_mut() {
            for template in templates.iter_mut().flatten() {
                template.outer_environment = None;
            }
        }
    }

    /// The template recorded for closures of the active program's function `id` in `realm`.
    #[inline(always)]
    pub(super) fn recorded_closure_template(
        &self,
        id: u32,
        realm: Value,
    ) -> Option<ClosureTemplate> {
        self.shape_proofs.closure_templates
            [closure_template_index(self.program_state.active_program, id)]
        .filter(|template| {
            template.function == id
                && template.program == self.program_state.active_program
                && template.realm == realm
        })
    }

    /// A closure's object allocated finished: its own `length`, `name` and `prototype` under
    /// `shape`, as the recorded adds would leave them, inline where they fit and have narrow
    /// forms, else in the property arena. Inline: a closure's making is mostly this, and its
    /// object returns through no temporary. A wide value takes the arena rather than boxing
    /// `ObjectExtras` (`with_property_storage` has no arena of its own to widen into).
    #[inline(always)]
    pub(in crate::vm) fn finished_closure_object(
        &mut self,
        function_prototype: Value,
        shape: u32,
        named: [Value; FINISHED_CLOSURE_NAMED_SLOTS],
        prototype: Option<Value>,
    ) -> crate::heap::Object {
        if finished_closure_fits(prototype) {
            let slots = finished_closure_slots(&named, prototype);
            if crate::heap::Object::inline_values_narrow(&slots) {
                return crate::heap::Object::with_property_storage(
                    function_prototype,
                    crate::value_vec::ValueVec::inline_property_storage(shape),
                    slots,
                );
            }
        }
        let [length, name] = named;
        let values: [Value; FINISHED_CLOSURE_SLOTS] =
            [length, name, prototype.unwrap_or(Value::UNDEFINED)];
        let count = FINISHED_CLOSURE_NAMED_SLOTS + usize::from(prototype.is_some());
        let (storage, inline) = self
            .heap
            .initial_object_storage(shape, &values[..count], false);
        crate::heap::Object::with_property_storage(function_prototype, storage, inline)
    }

    /// A closure of `template`'s function over `env`. The template's prototypes were flagged
    /// as prototypes by the closure it was recorded from, which needs no marking again.
    pub fn closure_of_template(&mut self, template: ClosureTemplate, env: Value) -> Value {
        // Both objects are allocated finished from headers derived once: the prototype under
        // the shape its `constructor` add would reach, its slot filled once the closure exists.
        // A closure whose record is claimed first is its prototype's `constructor` from the
        // start; any other fills that slot once it exists.
        let claimed = template
            .prototype
            .and_then(|_| self.core.heap.claim_function_record());
        let (prototype, unfilled) = self.alloc_closure_prototype(template.prototype, claimed);
        let named = [template.length, template.name];
        let object = self.closure_header_object(&template, named, prototype);
        let record = self.in_realm_record(
            FunctionRecord {
                object,
                kind: template.kind,
                env,
            },
            template.realm,
        );
        let function = match claimed {
            Some(function) => {
                self.core
                    .heap
                    .fill_claimed_function_record(function, record);
                function
            }
            None => self
                .core
                .heap
                .alloc_function_under_flagged_prototype(record),
        };
        if unfilled && let Some(prototype) = prototype {
            self.core.heap.fill_new_object_slot(prototype, 0, function);
        }
        function
    }

    /// A closure's prototype object under its flagged header, and whether its `constructor` slot
    /// is left unfilled: `claimed`, the closure's record, fills it from the start when given.
    fn alloc_closure_prototype(
        &mut self,
        header: Option<crate::heap::InlineObjectHeader>,
        claimed: Option<Value>,
    ) -> (Option<Value>, bool) {
        let Some(header) = header else {
            return (None, false);
        };
        match claimed.and_then(|function| {
            self.core
                .heap
                .alloc_object_under_flagged_prototype_with_first(header, function)
        }) {
            Some(prototype) => (Some(prototype), false),
            None => (
                Some(
                    self.core
                        .heap
                        .alloc_unfilled_object_under_flagged_prototype(header),
                ),
                true,
            ),
        }
    }

    /// The closure object of `template` with its `named` slots and `prototype`: inline under the
    /// template's header where they fit, else as a run, else allocated finished.
    fn closure_header_object(
        &mut self,
        template: &ClosureTemplate,
        named: [Value; FINISHED_CLOSURE_NAMED_SLOTS],
        prototype: Option<Value>,
    ) -> crate::heap::Object {
        let object = if finished_closure_fits(prototype) {
            crate::heap::Object::from_inline_header(
                template.header,
                finished_closure_slots(&named, prototype),
            )
        } else {
            let [length, name] = named;
            let values = [
                length,
                name,
                prototype.unwrap_or(Value::UNDEFINED),
                Value::UNDEFINED,
            ];
            let len = FINISHED_CLOSURE_NAMED_SLOTS + usize::from(prototype.is_some());
            self.core
                .heap
                .finished_run_object(template.run_header, &values, len)
        };
        object.unwrap_or_else(|| {
            self.finished_closure_object(
                template.function_prototype,
                template.header.shape(),
                named,
                prototype,
            )
        })
    }

    /// A closure of function `id` over `env`, in the scope chain of the innermost VM frame.
    /// A closure that takes no environment (`ResidualProgram::closure_takes_no_environment`)
    /// is made over `Value::NULL`.
    pub(in crate::vm) fn closure_in_realm(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        realm: Value,
    ) -> Result<Value, JsError> {
        // A root closure starts a run of its program's root (`Vm::note_root_run`).
        if id == super::super::ROOT_FUNCTION_ID {
            self.note_root_run();
        }
        // No `with` was ever entered, so no closure captures a `with` object
        // (`Vm::with_scope_entered`): a recorded closure needs none of the scope work below.
        if !self.call_stack.with_scope_entered
            && let Some(template) = self.recorded_closure_template(id, realm)
        {
            let function = self.closure_of_template(template, env);
            if let Some(slot) = p.functions.get(id as usize)
                && self.records_closure(p, &slot.header(), id)
            {
                self.record_closure(self.program_state.active_program, id, function);
            }
            return Ok(function);
        }
        let chain = self
            .call_stack
            .frames
            .last()
            .map_or_else(Vec::new, |frame| {
                self.call_stack.with_stack[frame.with_base.min(self.call_stack.with_stack.len())..]
                    .to_vec()
            });
        self.closure_over_scope(p, id, env, realm, &chain)
    }

    /// `function`'s own `prototype` property holding `prototype`, as a function's creation
    /// defines it: read-only for a class constructor. A non-generator's `prototype` gets
    /// `constructor` naming `function` back.
    pub(in crate::vm) fn define_instance_prototype(
        &mut self,
        function: Value,
        atom: Atom,
        prototype: Value,
        class_constructor: bool,
        generator: bool,
    ) -> Result<(), JsError> {
        self.set_property_with_attributes(
            function,
            atom,
            prototype,
            PropertyAttributes {
                writable: !class_constructor,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        if !generator {
            self.set_builtin_value_named(prototype, "constructor", function)?;
        }
        Ok(())
    }

    /// The shape of an object `closure_in_realm` just made.
    pub(super) fn closure_shape(&self, object: Value) -> u32 {
        self.object_data(object)
            .expect("a new closure or prototype is an object")
            .shape()
    }
}
