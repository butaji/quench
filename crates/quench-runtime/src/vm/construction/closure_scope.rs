//! Closure creation from a shared function layout and the prototype required by the declaration.

use super::*;
use quench_edge::ShapeId;

/// What a closure of function `id` in `realm` is made of apart from its environment.
struct ClosureParts {
    id: u32,
    realm: Value,
    /// The prototype object its instances' creation reads, where it has one.
    prototype: Option<Value>,
    function_object_prototype: Value,
    length_value: Value,
    name_value: Value,
    plan_name: Option<Atom>,
    /// Neither async, a generator nor a class constructor: its properties take the recorded shapes.
    ordinary: bool,
}

/// Shapes for the function and, when present, its prototype's constructor backlink.
#[derive(Clone, Copy)]
struct ClosureLayout {
    shape: ShapeId,
    backlink: Option<ShapeId>,
}

impl Vm {
    /// A closure of function `id` over `env` made by an activation whose scope chain is `chain`,
    /// outermost first: its VM frame's (`closure_in_realm`) or a window activation's
    /// (`LaneStack::with_chain`). The closure captures the objects the activation entered,
    /// those past the ones its own environment already carries.
    pub fn closure_over_scope(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        realm: Value,
        chain: &[Value],
    ) -> Result<Value, JsError> {
        let plan = &p.functions[id as usize].header();
        let with_objects = self.closure_with_objects(p, id, env, chain);
        let plain_scope = with_objects.is_empty();
        if plain_scope && let Some(template) = self.recorded_closure_template(id, realm) {
            return Ok(self.closure_of_template(template, env));
        }
        let env = self.with_scope_environment(env, with_objects);
        let parts = self.closure_parts(plan, id, realm);
        let layout = self.closure_layout(&parts);
        let (function, named_shape) = self.alloc_closure(&parts, env, layout);
        if plan.kind.is_class_constructor() {
            self.note_class_evaluation(id, function, parts.prototype);
        }
        self.record_top_level_closure(p, plan, id, function);
        if let Some(ClosureLayout { backlink, .. }) = layout {
            if let (Some(prototype), Some(shape)) = (parts.prototype, backlink) {
                self.heap.property_add(prototype, function, shape);
            }
            if plain_scope {
                self.store_closure_template(p, plan, &parts, backlink, named_shape);
            }
        } else {
            self.finish_closure_prototype(function, plan, &parts)?;
        }
        Ok(function)
    }

    /// The `with` objects of `chain` past those `env` already carries for function `id`.
    fn closure_with_objects(
        &self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        chain: &[Value],
    ) -> Vec<Value> {
        if env.is_null() {
            return Vec::new();
        }
        let plan = p.functions[id as usize].header();
        let inherited = self
            .captured_with_objects_for_function(env, plan.inherited_with_scope, p.kind)
            .unwrap_or_default();
        chain
            .strip_prefix(inherited.as_slice())
            .unwrap_or(chain)
            .to_vec()
    }

    /// `env` under a scope holding `with_objects`, or `env` itself where there are none.
    fn with_scope_environment(&mut self, env: Value, with_objects: Vec<Value>) -> Value {
        if with_objects.is_empty() {
            return env;
        }
        let scope = self.heap.intern_scope(crate::heap::EnvironmentScope {
            program: None,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: Vec::new().into(),
            with_objects: with_objects.into_boxed_slice(),
        });
        self.heap
            .alloc_environment_values(env, u32::MAX, std::iter::empty(), scope)
            .0
    }

    /// The parts of a closure of `plan`, allocating its prototype object where it has one.
    fn closure_parts(
        &mut self,
        plan: &crate::bytecode::FunctionHeader,
        id: u32,
        realm: Value,
    ) -> ClosureParts {
        let has_instance_prototype =
            (plan.kind.constructible() || plan.kind.is_generator()) && !plan.prototype_unobservable;
        let prototype = has_instance_prototype.then(|| self.alloc_instance_prototype(plan, realm));
        let intrinsic =
            Native::function_constructor(plan.kind.is_async(), plan.kind.is_generator());
        let plan_name = plan.name.or(plan.inferred_name);
        // Names are the compiled functions' own, so keeping each one's string is bounded by
        // the code loaded, while every closure of a module function would otherwise make one.
        let name_value = self.atom_string_kept(plan_name.unwrap_or(self.atom.runtime.empty), true);
        ClosureParts {
            id,
            realm,
            prototype,
            function_object_prototype: self
                .realm
                .intrinsics
                .builtin_prototypes
                .get(&(realm, intrinsic))
                .copied()
                .unwrap_or(self.proto.function),
            length_value: Value::number(plan.length as f64),
            name_value,
            plan_name,
            ordinary: !plan.kind.is_async()
                && !plan.kind.is_generator()
                && !plan.kind.is_class_constructor(),
        }
    }

    /// The object a closure of `plan` makes the prototype of its instances: under the generator
    /// prototype of its kind for a generator, else under `Object.prototype`.
    fn alloc_instance_prototype(
        &mut self,
        plan: &crate::bytecode::FunctionHeader,
        realm: Value,
    ) -> Value {
        let parent = if plan.kind.is_generator() {
            self.realm
                .intrinsics
                .iterator_prototypes
                .get(&realm)
                .map_or(Value::NULL, |prototypes| {
                    if plan.kind.is_async() {
                        prototypes.async_generator
                    } else {
                        prototypes.generator
                    }
                })
        } else {
            self.realm_object_prototype(realm)
        };
        self.heap.alloc_object(Self::empty_object(parent))
    }

    fn closure_layout(&self, parts: &ClosureParts) -> Option<ClosureLayout> {
        if !parts.ordinary {
            return None;
        }
        let shapes = &self.shape.closure;
        if parts.prototype.is_some() {
            let (shape, backlink) = shapes.constructor?;
            Some(ClosureLayout {
                shape,
                backlink: Some(backlink),
            })
        } else {
            Some(ClosureLayout {
                shape: shapes.info?,
                backlink: None,
            })
        }
    }

    fn alloc_closure(
        &mut self,
        parts: &ClosureParts,
        env: Value,
        layout: Option<ClosureLayout>,
    ) -> (Value, ShapeId) {
        let (shape, prototype) = match layout {
            Some(ClosureLayout { shape, .. }) => {
                let name = parts.plan_name.unwrap_or(self.atom.runtime.empty);
                (self.function_name_shape(shape, name), parts.prototype)
            }
            None => (self.function_info_shape(), None),
        };
        let object = self.finished_closure_object(
            parts.function_object_prototype,
            shape,
            [parts.length_value, parts.name_value],
            prototype,
        );
        let kind = FunctionKind::User(self.active.program, parts.id);
        let function = self.alloc_function_in(FunctionRecord::new(object, kind, env), parts.realm);
        (function, shape)
    }

    /// Records `function`, a closure of a non-module program's top level, as found again by plan
    /// (`cached_functions`): Wasm functions, which have no parent, and a script's top-level
    /// functions. A module's closures are not recorded: its hoisted declarations are its instance's
    /// (`ModuleFunctions`), and any other closure is made fresh each evaluation. A function the top
    /// level declares inside a function of its own (a CommonJS module's wrapper, an outer IIFE) is
    /// recorded too: an ahead image finds its one closure there (`aot_image::symbols::closure_of`).
    /// A closure nested deeper is never looked up, so it is not recorded.
    fn record_top_level_closure(
        &mut self,
        p: &ResidualProgram,
        plan: &crate::bytecode::FunctionHeader,
        id: u32,
        function: Value,
    ) {
        if self.records_closure(p, plan, id) {
            let handle = self
                .heap
                .weak_handle(function)
                .expect("new closure is live");
            self.call
                .function_values
                .record((self.active.program, id), [handle]);
        }
    }

    /// Whether a closure of `id` must be findable by `cached_functions`: a top-level closure (one the
    /// top level declares, or declares inside a function of its own), or one the loaded image's
    /// value table names (`ClosureOf`). The image's table is read at a body's link, so a closure it
    /// names must be found whether or not a body has been installed yet.
    pub(super) fn records_closure(
        &self,
        p: &ResidualProgram,
        plan: &crate::bytecode::FunctionHeader,
        id: u32,
    ) -> bool {
        self.records_closure_of(p, self.active.program, plan, id)
    }

    /// `records_closure` for a closure of `program`, which need not be the active one (a lane's).
    pub(in crate::vm) fn records_closure_of(
        &self,
        p: &ResidualProgram,
        program: ProgramId,
        plan: &crate::bytecode::FunctionHeader,
        id: u32,
    ) -> bool {
        let root = |parent: u32| parent == crate::vm::ROOT_FUNCTION_ID;
        let top_level = || {
            plan.parent.is_none_or(|parent| {
                root(parent)
                    || p.functions
                        .get(parent as usize)
                        .is_some_and(|outer| outer.header().parent.is_none_or(root))
            })
        };
        let named = || {
            self.programs
                .ahead_images(program, p)
                .is_some_and(|images| images.names_closure(id))
        };
        !p.is_module() && (top_level() || named())
    }

    /// Stores the template the closures of a nested function's plain-scope closure are made from,
    /// under the headers `shape` and the prototype's `constructor` give.
    fn store_closure_template(
        &mut self,
        p: &ResidualProgram,
        plan: &crate::bytecode::FunctionHeader,
        parts: &ClosureParts,
        constructor: Option<ShapeId>,
        shape: ShapeId,
    ) {
        if plan
            .parent
            .is_none_or(|parent| parent == crate::vm::ROOT_FUNCTION_ID)
        {
            return;
        }
        let prototype = parts.function_object_prototype;
        let (extras, elements) = self.heap.arenas_mut();
        let run_header =
            crate::heap::InlineObjectHeader::of_run(prototype, shape, extras, elements);
        self.call.closure_templates[closure_template_index(self.active.program, parts.id)] =
            Some(ClosureTemplate {
                program: self.active.program,
                function: parts.id,
                realm: parts.realm,
                function_prototype: prototype,
                header: crate::heap::InlineObjectHeader::of(prototype, shape),
                run_header,
                length: parts.length_value,
                name: parts.name_value,
                kind: FunctionKind::User(self.active.program, parts.id),
                prototype: self.closure_prototype_header(parts, constructor),
                maker_reads: Self::closure_maker_reads(p, plan, parts.id),
                call_only: plan.prototype_unobservable,
                outer_environment: None,
            });
    }

    /// The header of the prototype object the closures of `parts` get, under the `constructor`
    /// shape their prototype's `constructor` gives; `None` when there is no constructor.
    fn closure_prototype_header(
        &self,
        parts: &ClosureParts,
        constructor: Option<ShapeId>,
    ) -> Option<crate::heap::InlineObjectHeader> {
        constructor.map(|constructor| {
            crate::heap::InlineObjectHeader::of(
                self.realm_object_prototype(parts.realm),
                constructor,
            )
        })
    }

    /// What the closures of function `id` read of the activation making them (`MakerReads`). A
    /// call-only closure (`Value::known_closure`) names its maker's activation.
    fn closure_maker_reads(
        p: &ResidualProgram,
        plan: &crate::bytecode::FunctionHeader,
        id: u32,
    ) -> crate::bytecode::MakerReads {
        if plan.prototype_unobservable {
            return crate::bytecode::MakerReads::Maker;
        }
        p.closure_reads
            .as_deref()
            .map_or(crate::bytecode::MakerReads::Maker, |reads| {
                reads.maker_reads(id, || {
                    crate::bytecode::arrow_chain_reads_implicit_bindings(p, id)
                })
            })
    }

    /// Only the prototype additions depend on the declaration. Reuse their layouts
    /// for ordinary constructors once the two objects have shared shapes.
    fn finish_closure_prototype(
        &mut self,
        function: Value,
        plan: &crate::bytecode::FunctionHeader,
        parts: &ClosureParts,
    ) -> Result<(), JsError> {
        let atom = self.known_prototype_atom();
        let shapes = self.define_closure_prototype(function, plan, parts.prototype, atom)?;
        if parts.ordinary
            && self.shape.closure.info.is_some()
            && atom.is_some()
            && let Some((shape, backlink)) = shapes
            && !self.shape_is_dictionary(shape)
            && !self.shape_is_dictionary(backlink)
        {
            self.shape.closure.constructor = shapes;
        }
        self.capture_fresh_closure_name(function, parts.plan_name);
        Ok(())
    }

    /// Defines `function`'s own `prototype` as `prototype`, and for a non-generator its
    /// `constructor`; the shapes of the function and of the prototype object after, for a
    /// non-generator that has one.
    fn define_closure_prototype(
        &mut self,
        function: Value,
        plan: &crate::bytecode::FunctionHeader,
        prototype: Option<Value>,
        prototype_atom: Option<Atom>,
    ) -> Result<Option<(ShapeId, ShapeId)>, JsError> {
        if let Some(prototype) = prototype
            && let Some(atom) = prototype_atom
        {
            self.define_instance_prototype(
                function,
                atom,
                prototype,
                plan.kind.is_class_constructor(),
                plan.kind.is_generator(),
            )?;
        }
        let Some(prototype) = prototype.filter(|_| !plan.kind.is_generator()) else {
            return Ok(None);
        };
        if prototype_atom.is_none() {
            self.set_builtin_value_named(prototype, "constructor", function)?;
        }
        Ok(Some((
            self.closure_shape(function),
            self.closure_shape(prototype),
        )))
    }

    pub(in crate::vm) fn named_native_function(
        &mut self,
        kind: Native,
        env: Value,
        name: &str,
        length: f64,
    ) -> Value {
        let atom = self.intern_atom(name);
        self.native_with_info(kind, env, self.realm.globals, length, Some(atom))
    }

    /// A fresh callback has the same own properties as an ordinary closure without
    /// a prototype. Inline so anonymous callbacks omit the original-name transition.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn native_with_info(
        &mut self,
        kind: Native,
        env: Value,
        realm: Value,
        length: f64,
        original: Option<Atom>,
    ) -> Value {
        let prototype = self.realm_function_prototype(realm);
        let mut shape = self.function_info_shape();
        if let Some(name) = original {
            shape = self.function_name_shape(shape, name);
        }
        let name = self.atom_string(original.unwrap_or(self.atom.runtime.empty));
        let object =
            self.finished_closure_object(prototype, shape, [Value::number(length), name], None);
        self.alloc_function_in(
            FunctionRecord::new(object, FunctionKind::Native(kind), env),
            realm,
        )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn function_info_shape(&mut self) -> ShapeId {
        self.shape
            .closure
            .info
            .unwrap_or_else(|| self.derive_function_info_shape())
    }

    /// The length-only prefix is also a complete layout for a native
    /// that has no own name yet. Only shared shapes survive for reuse.
    pub(in crate::vm) fn function_length_shape(&mut self) -> ShapeId {
        if let Some(shape) = self.shape.closure.length {
            return shape;
        }
        let empty = Self::empty_object(Value::NULL).shape();
        let length = self.transition_data_property_shape(
            empty,
            PropertyKey::string(self.atom.length),
            FUNCTION_INFO_ATTRIBUTES,
        );
        if !self.shape_is_dictionary(length) {
            self.shape.closure.length = Some(length);
        }
        length
    }

    #[cold]
    fn derive_function_info_shape(&mut self) -> ShapeId {
        let length = self.function_length_shape();
        let name = self.transition_data_property_shape(
            length,
            PropertyKey::string(self.atom.runtime.name),
            FUNCTION_INFO_ATTRIBUTES,
        );
        if !self.shape_is_dictionary(length) && !self.shape_is_dictionary(name) {
            self.shape.closure.info = Some(name);
        }
        name
    }
}
