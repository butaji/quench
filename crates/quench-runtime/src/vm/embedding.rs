use super::*;

mod error_stack;
mod iterators;
mod json_values;
mod lazy_properties;
mod module_replacement;
mod object_introspection;
mod operators;
mod promises;
mod property_inspection;
mod property_mutation;
mod realm_scripts;
mod strings;
mod type_checks;

const TYPED_BRANDS: &[(crate::BuiltinBrand, TypedArrayKind)] = &[
    (crate::BuiltinBrand::Uint8Array, TypedArrayKind::Uint8),
    (
        crate::BuiltinBrand::Uint8ClampedArray,
        TypedArrayKind::Uint8Clamped,
    ),
    (crate::BuiltinBrand::Uint16Array, TypedArrayKind::Uint16),
    (crate::BuiltinBrand::Uint32Array, TypedArrayKind::Uint32),
    (crate::BuiltinBrand::Int8Array, TypedArrayKind::Int8),
    (crate::BuiltinBrand::Int16Array, TypedArrayKind::Int16),
    (crate::BuiltinBrand::Int32Array, TypedArrayKind::Int32),
    (crate::BuiltinBrand::BigInt64Array, TypedArrayKind::BigInt64),
    (
        crate::BuiltinBrand::BigUint64Array,
        TypedArrayKind::BigUint64,
    ),
    (crate::BuiltinBrand::Float16Array, TypedArrayKind::Float16),
    (crate::BuiltinBrand::Float32Array, TypedArrayKind::Float32),
    (crate::BuiltinBrand::Float64Array, TypedArrayKind::Float64),
];
pub(super) fn typed_array_brand(kind: TypedArrayKind) -> crate::BuiltinBrand {
    TYPED_BRANDS
        .iter()
        .find(|(_, candidate)| *candidate == kind)
        .expect("typed kind")
        .0
}

impl Vm {
    pub(crate) fn create_embedding_array(&mut self, values: &[RootId]) -> Result<Value, JsError> {
        self.embedding_program()?;
        let elements = self.embedding_arguments(values)?;
        Ok(self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            elements,
        )))
    }

    pub(crate) fn create_embedding_exception(
        &mut self,
        kind: Native,
        message: &str,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let message = self.core.heap.alloc_string(message.into());
        self.construct_error_native(&program, kind, &[message])
    }

    pub(crate) fn bigint_rooted(&mut self, integer: i128) -> RootId {
        let value = self.core.heap.alloc(Cell::bigint(integer.into()));
        self.root(value)
    }

    pub(crate) fn create_embedding_external(&mut self, address: usize) -> Result<Value, JsError> {
        let value = self.create_embedding_null_object()?;
        self.core
            .heap
            .object_mut(value)
            .expect("new native object")
            .set_external_address(address);
        Ok(value)
    }

    pub(crate) fn embedding_external_address(&self, root: RootId) -> Option<usize> {
        let value = self.root_value(root)?;
        self.core.heap.object(value)?.external_address()
    }

    pub(crate) fn create_embedding_object(&mut self) -> Result<Value, JsError> {
        self.create_embedding_object_with_prototype(self.prototypes.object_proto)
    }

    pub(crate) fn create_embedding_null_object(&mut self) -> Result<Value, JsError> {
        self.create_embedding_object_with_prototype(Value::NULL)
    }

    pub(crate) fn embedding_symbol(&mut self, description: Option<String>) -> Value {
        self.core
            .heap
            .alloc_symbol(crate::heap::SymbolData::public(description))
    }

    pub(crate) fn embedding_private_symbol(&mut self, description: Option<String>) -> Value {
        self.core
            .heap
            .alloc_symbol(crate::heap::SymbolData::host_private(description))
    }

    /// The ordinary object `{ [names[0]]: values[0], ... }` of the realm's `Object.prototype`
    /// (or of none, under `null_prototype`), with writable, enumerable, configurable own data
    /// properties in `names` order, as a literal makes it: allocated at its final shape,
    /// which the VM derives once per `names` list (`embedding_record_shapes`). `names` hold
    /// neither an index name nor a duplicate.
    pub(crate) fn create_embedding_record(
        &mut self,
        null_prototype: bool,
        names: &'static [&'static str],
        values: &[RootId],
    ) -> Result<Value, JsError> {
        debug_assert_eq!(names.len(), values.len());
        let shape = self.embedding_record_shape(names);
        let values = values.iter().map(|root| self.embedding_value(*root))
            .collect::<Result<smallvec::SmallVec<[Value; crate::value_vec::INLINE_PROPERTY_COUNT]>, _>>()?;
        let (storage, inline) = self.core.heap.initial_object_storage(shape, &values, true);
        let prototype = if null_prototype {
            Value::NULL
        } else {
            self.prototypes.object_proto
        };
        Ok(self
            .heap
            .alloc_object(crate::heap::Object::with_property_storage(
                prototype, storage, inline,
            )))
    }

    /// The shape adding `names` in order to an empty ordinary object reaches, memoized by
    /// the list's address: a `'static` list is never freed, so its address names it.
    fn embedding_record_shape(&mut self, names: &'static [&'static str]) -> u32 {
        let key = names.as_ptr() as usize;
        if let Some(shape) = self.shape_state.embedding_record_shapes.get(&key) {
            return *shape;
        }
        let mut shape = Self::empty_object(self.prototypes.object_proto).shape();
        for name in names {
            debug_assert!(super::object_static::array_index(name).is_none());
            let atom = self.intern_atom(name);
            shape = self.transition_data_property_shape(
                shape,
                super::property_key::PropertyKey::string(atom),
                super::DEFAULT_DATA_ATTRIBUTES,
            );
        }
        self.shape_state.embedding_record_shapes.insert(key, shape);
        shape
    }

    pub(crate) fn embedding_value(&self, root: RootId) -> Result<Value, JsError> {
        self.root_value(root)
            .ok_or_else(|| JsError("released or foreign embedding root".into()))
    }

    pub(crate) fn embedding_program(&self) -> Result<Rc<ResidualProgram>, JsError> {
        self.program_state
            .programs
            .get(self.program_state.active_program)
            .ok_or_else(|| JsError("runtime is not initialized".into()))
    }

    pub(crate) fn call_rooted(
        &mut self,
        callee: RootId,
        receiver: RootId,
        args: &[RootId],
    ) -> Result<Value, JsError> {
        let callee = self.embedding_value(callee)?;
        let receiver = self.embedding_value(receiver)?;
        let args = self.embedding_arguments(args)?;
        let program = self.embedding_program()?;
        // A host-initiated call enters the callee's realm, as promise jobs do.
        let realm = self.function_realm(&program, callee)?;
        let previous_global = self.switch_realm_global(realm);
        let result = self.call_value(&program, callee, receiver, &args);
        self.switch_realm_global(previous_global);
        result
    }

    fn embedding_arguments(&self, args: &[RootId]) -> Result<Vec<Value>, JsError> {
        args.iter()
            .map(|root| self.embedding_value(*root))
            .collect()
    }

    pub(crate) fn construct_rooted(
        &mut self,
        callee: RootId,
        new_target: RootId,
        args: &[RootId],
    ) -> Result<Value, JsError> {
        let callee = self.embedding_value(callee)?;
        let new_target = self.embedding_value(new_target)?;
        let args = self.embedding_arguments(args)?;
        let program = self.embedding_program()?;
        self.construct_value_with_new_target(&program, callee, new_target, &args)
    }
}
