//! Constructed names: what a construction by a constructor names the object it makes.
use super::*;

impl Vm {
    fn constructed_shape(
        &mut self,
        shape: u32,
        constructor: Value,
        new_target_is_base: bool,
    ) -> u32 {
        let entry = ConstructedShape {
            shape,
            constructor,
            new_target_is_base,
            constructed: shape,
        };
        let index = entry.cache_index();
        let cached = self.shape_state.constructed_shapes[index];
        if cached.same_construction(&entry) {
            return cached.constructed;
        }
        let constructed = self.derive_constructed_shape(shape, constructor, new_target_is_base);
        self.shape_state.constructed_shapes[index] = ConstructedShape {
            constructed,
            ..entry
        };
        constructed
    }

    fn derive_constructed_shape(
        &mut self,
        shape: u32,
        constructor: Value,
        new_target_is_base: bool,
    ) -> u32 {
        if self.original_function_name(constructor).is_none()
            || shape_names(&self.shape_state.shapes, shape).1
                == Some((constructor, new_target_is_base))
        {
            return shape;
        }
        self.append_cached_shape_transition(
            shape,
            ShapeTransition::Constructed {
                constructor,
                new_target_is_base,
            },
        )
    }

    /// The shape a construction by `constructor` gives an empty object of `shape` before its body
    /// runs (`capture_constructed_name`, `new.target` the constructor itself): an ahead image's
    /// shape recipe of a constructed object starts there (`aot_image::symbols::shape`).
    pub fn constructed_root_shape(&mut self, shape: u32, constructor: Value) -> u32 {
        self.constructed_shape(shape, constructor, true)
    }

    pub(in crate::vm) fn capture_constructed_name(
        &mut self,
        object: &mut Object,
        constructor: Value,
        new_target_is_base: bool,
    ) {
        let shape = self.constructed_shape(object.shape(), constructor, new_target_is_base);
        self.core.heap.set_detached_object_shape(object, shape);
    }

    pub fn capture_constructed_value(
        &mut self,
        value: Value,
        constructor: Value,
        new_target_is_base: bool,
    ) {
        let Some(shape) = self.object_data(value).map(Object::shape) else {
            return;
        };
        let shape = self.constructed_shape(shape, constructor, new_target_is_base);
        self.core.heap.set_object_shape(value, shape);
    }

    /// A function's existing code kind and creation realm own its factory origin.
    /// Bound functions have no such ordinary-function constructor projection.
    fn function_factory_constructor(&self, value: Value) -> Option<Value> {
        let record = self.core.heap.function(value)?;
        let realm = self.record_realm(record);
        let intrinsic = match record.kind {
            FunctionKind::User(program, id) => {
                let program = self.program_state.programs.get(program)?;
                let function = program.functions.get(id as usize)?.header();
                Native::function_constructor(function.is_async, function.is_generator)
            }
            FunctionKind::Native(Native::FunctionBoundCall) => return None,
            FunctionKind::Native(_) => Native::Function,
        };
        self.core
            .realm
            .intrinsics
            .function_constructors
            .get(&(realm, intrinsic))
            .copied()
    }

    pub(crate) fn embedding_constructed_name(
        &self,
        root: RootId,
    ) -> Result<Option<JsString>, JsError> {
        Ok(self.constructed_name(self.embedding_value(root)?))
    }

    pub(in crate::vm) fn constructed_name(&self, value: Value) -> Option<JsString> {
        let object = self.object_data(value)?;
        if object.was_used_as_prototype() {
            return None;
        }
        if let Some((constructor, new_target_is_base)) =
            shape_names(&self.shape_state.shapes, object.shape()).1
        {
            return new_target_is_base
                .then(|| self.debug_function_name(constructor))
                .flatten();
        }
        if let Some(constructor) = self.function_factory_constructor(value) {
            return self.debug_function_name(constructor);
        }
        // These iterator maps have inaccessible intrinsic constructors. Their
        // immutable names derive from the existing iterator kind.
        let name = match self.core.heap.iterator(value) {
            Some(IteratorRecord {
                kind: IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::MapEntries,
                ..
            }) => "MapIterator",
            Some(IteratorRecord {
                kind: IteratorKind::SetValues | IteratorKind::SetEntries,
                ..
            }) => "SetIterator",
            Some(IteratorRecord {
                kind: IteratorKind::String,
                ..
            }) => "StringIterator",
            _ => return None,
        };
        Some(JsString::from_str(name))
    }
}
