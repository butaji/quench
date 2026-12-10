//! Interpreter frames: frame arguments.

use super::*;

/// The attributes of an arguments object's own data property: writable and configurable, not enumerable.
fn hidden_data_attributes() -> PropertyAttributes {
    PropertyAttributes {
        writable: true,
        enumerable: false,
        configurable: true,
        accessor: false,
        getter: None,
        setter: None,
    }
}

/// Keeps every argument of a frame whose calls forward `arguments` (`CallPlan::keeps_arguments`) or whose rest parameter is a view, for the
/// object it may still materialize. Legacy reflection reads the same values, since such a frame reflects no
/// parameter.
#[cold]
#[inline(never)]
fn keep_original_arguments(frame: &mut Frame, args: &[Value]) {
    debug_assert_eq!(frame.reflected_parameters, 0);
    frame.original_arguments.clear();
    frame.original_arguments.extend_from_slice(args);
}

/// The attributes of an arguments object's `callee`: a data property of the callable for a mapped object,
/// else a strict accessor that throws.
fn set_callee_attributes(vm: &mut Vm, arguments: Value, callee: Atom, expose_callee: bool) {
    if expose_callee {
        vm.set_property_attributes(
            arguments,
            property_key::PropertyKey::string(callee),
            hidden_data_attributes(),
        );
    } else {
        let thrower = vm.throw_type_error_for_current_realm();
        vm.set_property_attributes(
            arguments,
            property_key::PropertyKey::string(callee),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: true,
                getter: Some(thrower),
                setter: Some(thrower),
            },
        );
    }
}

impl Vm {
    /// Binds an activation's locals to its call: fixed parameters, the rest array, the
    /// function's own name, the `arguments` object and the legacy invocation record.
    #[inline(always)]
    pub(super) fn bind_activation_arguments(
        &mut self,
        p: &ResidualProgram,
        frame: &mut Frame,
        function: &crate::bytecode::Function,
        context: CallContext,
        args: &[Value],
    ) -> Result<(), JsError> {
        self.bind_parameter_locals(frame, function, context, args);
        let plan = function.call_plan(p);
        if let Some(slot) = function.arguments_slot {
            self.bind_arguments_slot(
                frame,
                slot,
                function,
                context,
                args,
                plan.forwards_arguments,
            )?;
        }
        self.initialize_frame_invocation(p, frame, function, context, args);
        // A body keeping its values to a last read (`KeptArguments::Passes`) forwards too: its frameless
        // activation, materialized past a forwarding read, holds the marker that names these values.
        if plan.keeps_arguments || function.rest && function.rest_view() {
            keep_original_arguments(frame, args);
        }
        Ok(())
    }

    /// Binds an activation's parameter locals: its fixed parameters, its rest array and its own name.
    /// Promoted parameters live in registers; `place_parameters` clears their local slots once the frame
    /// is set up, so every fixed parameter is copied here. Every other local starts undefined.
    #[inline(always)]
    fn bind_parameter_locals(
        &mut self,
        frame: &mut Frame,
        function: &crate::bytecode::Function,
        context: CallContext,
        args: &[Value],
    ) {
        let fixed = usize::from(function.params) - usize::from(function.rest);
        let passed = fixed.min(args.len());
        frame.locals.clear();
        frame.locals.extend_from_slice(&args[..passed]);
        frame
            .locals
            .resize(usize::from(function.locals), Value::UNDEFINED);
        if function.rest {
            self.bind_rest_parameter(frame, function, args, fixed);
        }
        if let Some(slot) = function.self_binding_slot {
            frame.locals[usize::from(slot)] = context.callee().unwrap_or(Value::UNDEFINED);
        }
    }

    /// Binds the rest parameter's local of an activation: its array of the values past the `fixed`
    /// parameters, unless it is a rest view, whose local stays `undefined` (its reads take those values from
    /// the frame's kept arguments, `RestGet`).
    fn bind_rest_parameter(
        &mut self,
        frame: &mut Frame,
        function: &crate::bytecode::Function,
        args: &[Value],
        fixed: usize,
    ) {
        if !function.rest_view() {
            frame.locals[fixed] = self.rest_parameter_array(args.get(fixed..).unwrap_or_default());
        }
    }

    /// Binds the `arguments` local `slot` of an activation: the unmaterialized marker when its calls forward
    /// `arguments`, else the object made now.
    fn bind_arguments_slot(
        &mut self,
        frame: &mut Frame,
        slot: u16,
        function: &crate::bytecode::Function,
        context: CallContext,
        args: &[Value],
        forwards_arguments: bool,
    ) -> Result<(), JsError> {
        frame.locals[usize::from(slot)] = if forwards_arguments {
            Value::UNMATERIALIZED_ARGUMENTS
        } else {
            self.activation_arguments_object(function, context, args)?
        };
        Ok(())
    }

    /// The `arguments` object of activation `f`, whose binding holds
    /// `UNMATERIALIZED_ARGUMENTS`: made from the values the frame kept, as on entry, and
    /// bound so that every later read finds the same object.
    #[inline(never)]
    pub(in crate::vm) fn materialize_activation_arguments(
        &mut self,
        p: &ResidualProgram,
        f: usize,
    ) -> Result<Value, JsError> {
        let frame = &self.frames[f];
        let function = &p.function(frame.function as usize);
        let slot = usize::from(
            function
                .arguments_slot
                .expect("only an `arguments` binding is unmaterialized"),
        );
        let context = frame.context;
        let args: *const [Value] = self.frames[f].original_arguments.as_slice();
        // SAFETY: the frame stays on the stack while its `arguments` object is made, nothing in that
        // path writes its kept values, and the buffer does not move when `frames` grows.
        let arguments = self.activation_arguments_object(function, context, unsafe { &*args })?;
        self.frames[f].locals[slot] = arguments;
        Ok(arguments)
    }

    /// `ArgumentsLength` (no `key`) or `ArgumentGet` of `key` on `binding`, the value of
    /// frame `f`'s `arguments` binding. An unmaterialized binding answers its length and the
    /// indices it holds from the values the frame kept, as the object made on entry would;
    /// any other key materializes it (`materialize_activation_arguments`). Any other value is
    /// read as `GetField` of `length` and `GetIndex` read it.
    pub(in crate::vm) fn read_arguments_binding(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        mut binding: Value,
        key: Option<Value>,
    ) -> Result<Value, JsError> {
        if binding == Value::UNMATERIALIZED_ARGUMENTS {
            let kept = &self.frames[f].original_arguments;
            match key {
                None => return Ok(Value::number(kept.len() as f64)),
                Some(key) => {
                    if let Some(value) = self
                        .array_index_key(key)
                        .and_then(|index| kept.get(index as usize))
                    {
                        return Ok(*value);
                    }
                }
            }
            binding = self.materialize_activation_arguments(p, f)?;
        }
        self.arguments_object_read(p, binding, key)
    }

    /// The `length` (`key` `None`) or element `key` of the arguments object `binding`.
    pub(in crate::vm) fn arguments_object_read(
        &mut self,
        p: &ResidualProgram,
        binding: Value,
        key: Option<Value>,
    ) -> Result<Value, JsError> {
        match key {
            None => self.get_property(p, binding, self.atom.length),
            Some(key) => self.get_index(p, binding, key),
        }
    }

    /// The rest parameter's array of the arguments past the fixed parameters: a fresh array
    /// as an array literal of them makes (`literal_array`), in a young run where one is free.
    #[inline(never)]
    pub fn rest_parameter_array(&mut self, rest: &[Value]) -> Value {
        self.literal_array(rest.len(), |index| rest[index])
    }

    /// A new activation's `arguments` object, mapped onto the parameters when the function's
    /// parameter list allows it; the rest array a rest alias names (`Function::rest_alias`).
    #[inline(never)]
    pub fn activation_arguments_object(
        &mut self,
        function: &crate::bytecode::Function,
        context: CallContext,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if function.rest_alias {
            return Ok(self.rest_parameter_array(args));
        }
        let mapped = function.arguments_are_mapped();
        let mut array = crate::heap::ArrayObject::new(
            Self::empty_object(self.proto.object),
            crate::heap::ArrayElements::from_slice(args),
        );
        array.set_arguments_object();
        if function.arguments_alias_parameters() {
            array.set_arguments_map(crate::vm::arguments::mapped_argument_count(
                function,
                args.len(),
            ));
        }
        // The realm's template gives the whole object at once; the first one of a realm
        // defines its properties one by one, which records the template.
        if let Some((shape, properties)) =
            self.arguments_template_properties(context.callee(), args, mapped)?
        {
            return Ok(self
                .heap
                .alloc_array_with_properties(array, shape, &properties));
        }
        let arguments = self.heap.alloc_array(array);
        self.initialize_arguments_object(arguments, context.callee(), args, mapped)?;
        Ok(arguments)
    }

    /// The shape and property values of an arguments object of `args` from the realm's
    /// template (`cache_arguments_object_template`): `length`, `callee` (the callable when
    /// `expose_callee`, else the template's %ThrowTypeError% accessor slot) and the iterator.
    /// `None` before the realm made one.
    pub(super) fn arguments_template_properties(
        &self,
        callable: Option<Value>,
        args: &[Value],
        expose_callee: bool,
    ) -> Result<Option<(u32, [Value; ARGUMENTS_OBJECT_PROPERTY_COUNT])>, JsError> {
        let Some(template) = self
            .realm
            .intrinsics
            .arguments_objects
            .get(&(self.realm.globals, expose_callee))
            .copied()
        else {
            return Ok(None);
        };
        let anchor = self
            .object_data(template.anchor)
            .expect("arguments template anchor is an object");
        let iterator = self
            .heap
            .property_get(anchor, template.iterator_slot)
            .expect("arguments template has an iterator method");
        let mut properties = [Value::UNDEFINED; ARGUMENTS_OBJECT_PROPERTY_COUNT];
        properties[template.length_slot] = Value::number(args.len() as f64);
        properties[template.callee_slot] = if expose_callee {
            callable.ok_or_else(|| {
                JsError::validation("arguments object requires callable identity".into())
            })?
        } else {
            self.heap
                .property_get(anchor, template.callee_slot)
                .expect("arguments template has a callee accessor")
        };
        properties[template.iterator_slot] = iterator;
        Ok(Some((anchor.shape(), properties)))
    }

    pub(in crate::vm) fn initialize_arguments_object(
        &mut self,
        arguments: Value,
        callable: Option<Value>,
        args: &[Value],
        expose_callee: bool,
    ) -> Result<(), JsError> {
        if let Some((shape, properties)) =
            self.arguments_template_properties(callable, args, expose_callee)?
        {
            self.object_data_mut(arguments)
                .expect("arguments object is an array")
                .set_arguments_object();
            self.heap
                .initialize_object_properties(arguments, shape, &properties);
            return Ok(());
        }
        if let Some(object) = self.object_data_mut(arguments) {
            object.set_arguments_object();
        }
        self.define_length_property(arguments, self.atom.length, args.len())?;
        let callee = self.intern_atom("callee");
        self.initialize_callee_property(arguments, callee, callable, expose_callee)?;
        if let Some(iterator) = self.well_known_symbols.get(WellKnownSymbol::Iterator) {
            self.define_iterator_property(arguments, iterator)?;
            self.cache_arguments_object_template(
                arguments,
                (self.realm.globals, expose_callee),
                self.atom.length,
                callee,
                iterator,
            );
        }
        Ok(())
    }

    /// Defines the own `@@iterator` of an arguments object `arguments`: the realm's `Array.prototype.values`.
    fn define_iterator_property(
        &mut self,
        arguments: Value,
        iterator: Value,
    ) -> Result<(), JsError> {
        let iterator_method = self.native_value(Native::ArrayValues);
        self.set_symbol_property(arguments, iterator, iterator_method)?;
        self.set_property_attributes(
            arguments,
            property_key::PropertyKey::symbol(iterator),
            hidden_data_attributes(),
        );
        Ok(())
    }

    /// Defines the own `length` of an arguments object `arguments` holding `count` arguments.
    fn define_length_property(
        &mut self,
        arguments: Value,
        length: Atom,
        count: usize,
    ) -> Result<(), JsError> {
        self.set_property_with_attributes(
            arguments,
            length,
            Value::number(count as f64),
            hidden_data_attributes(),
        )?;
        Ok(())
    }

    /// Defines the own `callee` of an arguments object `arguments`: the callee for a mapped object, else an
    /// accessor that throws (the strict `callee`).
    fn initialize_callee_property(
        &mut self,
        arguments: Value,
        callee: Atom,
        callable: Option<Value>,
        expose_callee: bool,
    ) -> Result<(), JsError> {
        let value = if expose_callee {
            callable.ok_or_else(|| {
                JsError::validation("mapped arguments require callable identity".into())
            })?
        } else {
            Value::UNDEFINED
        };
        self.set_property(arguments, callee, value)?;
        set_callee_attributes(self, arguments, callee, expose_callee);
        Ok(())
    }

    /// The shape of `arguments` and the slots of its `length`, `callee` and `iterator` properties, when the
    /// object holds the standard arguments properties in a shape of their count.
    fn arguments_template_layout(
        &self,
        arguments: Value,
        length: Atom,
        callee: Atom,
        iterator: Value,
    ) -> Option<(u32, usize, usize, usize)> {
        let (shape, length_slot) =
            self.object_property_slot(arguments, property_key::PropertyKey::string(length))?;
        let (_, callee_slot) =
            self.object_property_slot(arguments, property_key::PropertyKey::string(callee))?;
        let (_, iterator_slot) =
            self.object_property_slot(arguments, property_key::PropertyKey::symbol(iterator))?;
        if self.shapes[shape as usize].storage_len() != ARGUMENTS_OBJECT_PROPERTY_COUNT {
            return None;
        }
        Some((shape, length_slot, callee_slot, iterator_slot))
    }

    /// The values an arguments template keeps for its `callee` and `iterator` slots, read from the
    /// object `arguments` was made as: the thrower of a strict `callee` unless `expose_callee`, and
    /// the iterator method. `None` where a slot is absent.
    fn arguments_template_values(
        &self,
        object: &crate::heap::Object,
        (callee_slot, iterator_slot): (usize, usize),
        expose_callee: bool,
    ) -> Option<[Value; ARGUMENTS_OBJECT_PROPERTY_COUNT]> {
        let mut properties = [Value::UNDEFINED; ARGUMENTS_OBJECT_PROPERTY_COUNT];
        properties[iterator_slot] = self.heap.property_get(object, iterator_slot)?;
        if !expose_callee {
            properties[callee_slot] = self.heap.property_get(object, callee_slot)?;
        }
        Some(properties)
    }

    pub(super) fn cache_arguments_object_template(
        &mut self,
        arguments: Value,
        key: (Value, bool),
        length: Atom,
        callee: Atom,
        iterator: Value,
    ) {
        let Some((shape, length_slot, callee_slot, iterator_slot)) =
            self.arguments_template_layout(arguments, length, callee, iterator)
        else {
            return;
        };
        let Some(object) = self.object_data(arguments) else {
            return;
        };
        let proto = object.proto();
        let Some(properties) =
            self.arguments_template_values(object, (callee_slot, iterator_slot), key.1)
        else {
            return;
        };
        let anchor = self
            .heap
            .alloc_object_with_properties(proto, shape, &properties);
        self.realm.intrinsics.arguments_objects.insert(
            key,
            ArgumentsObjectTemplate {
                anchor,
                length_slot,
                callee_slot,
                iterator_slot,
            },
        );
    }
}
