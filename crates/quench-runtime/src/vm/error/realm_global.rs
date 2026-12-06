//! error objects: realm global.

use super::*;

mod function_kinds;
mod iterators;

/// The attributes of a builtin data property that is neither writable nor enumerable.
pub(super) fn hidden_attributes(configurable: bool) -> PropertyAttributes {
    PropertyAttributes {
        writable: false,
        enumerable: false,
        configurable,
        accessor: false,
        getter: None,
        setter: None,
    }
}

impl Vm {
    #[quench_macros::test_visible]
    /// Creates a realm's global object with its intrinsics, without host APIs.
    pub(in crate::vm) fn create_realm_global(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let global = self.object();
        self.copy_creator_internal_names(global)?;
        self.set_builtin_value_named(global, "globalThis", global)?;
        self.install_throw_type_error_for_realm(global)?;
        self.define_global_constants(global)?;
        let (type_error, type_error_prototype) = self.install_global_type_error(program, global)?;
        let (function, object_prototype) =
            self.install_eval_function_and_object_prototype(program, global)?;
        self.install_fundamental_prototypes(program, global, object_prototype, function)?;
        let (set, set_prototype) = self.install_set_and_proxy(program, global, object_prototype)?;
        self.install_primitive_wrappers(program, global, object_prototype)?;
        self.install_dispose_and_finalization(program, global, object_prototype)?;
        let (realm_generator_proto, realm_async_generator_proto) =
            self.install_iterator_intrinsics(global, object_prototype)?;
        self.install_function_kind_constructors(
            global,
            function,
            realm_generator_proto,
            realm_async_generator_proto,
        )?;
        self.install_object_constructor(program, global, object_prototype)?;
        self.install_array_and_collections(program, global, object_prototype, set, set_prototype)?;
        self.install_regexp_and_array_buffer(program, global, object_prototype)?;
        self.link_realm_error_intrinsics(
            program,
            global,
            object_prototype,
            type_error,
            type_error_prototype,
        )?;
        self.install_realm_default_tail(program, global, object_prototype)?;
        Ok(global)
    }

    /// Copies the helper natives that compiled code reaches through internal global names from
    /// the creating realm's global object into the new one.
    fn copy_creator_internal_names(&mut self, global: Value) -> Result<(), JsError> {
        // Compiled code reaches its helper natives through internal global names.
        let creator = self.core.realm.globals;
        for atom in self.internal_named_keys(creator) {
            if let Some(value) = self.own_property(creator, atom) {
                let attributes = self.property_attributes(creator, PropertyKey::string(atom));
                self.set_property(global, atom, value)?;
                if let Some(attributes) = attributes {
                    self.set_property_attributes(global, PropertyKey::string(atom), attributes);
                }
            }
        }
        Ok(())
    }

    /// Defines `undefined`, `NaN` and `Infinity` as non-writable, non-enumerable, non-configurable
    /// global properties.
    fn define_global_constants(&mut self, global: Value) -> Result<(), JsError> {
        for (name, value) in [
            ("undefined", Value::UNDEFINED),
            ("NaN", Value::number(f64::NAN)),
            ("Infinity", Value::number(f64::INFINITY)),
        ] {
            self.set_builtin_value_named(global, name, value)?;
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                global,
                PropertyKey::string(atom),
                hidden_attributes(false),
            );
        }
        Ok(())
    }

    /// Installs the realm's `TypeError` constructor and its prototype, returning both.
    fn install_global_type_error(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(Value, Value), JsError> {
        let type_error = self.native_with_realm(Native::RealmTypeError, global, global);
        let type_error_prototype = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::TypeError), type_error_prototype);
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::RealmTypeError), type_error_prototype);
        self.set_named_constant(program, type_error, "prototype", type_error_prototype)?;
        self.set_builtin_value_named(type_error_prototype, "constructor", type_error)?;
        let type_error_name = self.core.heap.alloc_string("TypeError".into());
        self.set_builtin_value_named(type_error_prototype, "name", type_error_name)?;
        let empty_message = self.core.heap.alloc_string("".into());
        self.set_builtin_value_named(type_error_prototype, "message", empty_message)?;
        self.set_builtin_function_length(type_error, 1.0)?;
        self.set_builtin_value_named(global, "TypeError", type_error)?;
        Ok((type_error, type_error_prototype))
    }

    /// Installs the realm's `eval` and `Function`, then creates `%Object.prototype%`, which ends
    /// every prototype chain of the realm, and installs its methods and `SharedArrayBuffer`.
    /// Returns the `Function` constructor and `%Object.prototype%`.
    fn install_eval_function_and_object_prototype(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(Value, Value), JsError> {
        let eval = self.native_with_realm(Native::Eval, global, global);
        self.set_builtin_function_value_named(global, "eval", eval)?;
        let function = self.native_with_realm(Native::Function, global, global);
        self.set_named(program, global, "Function", function)?;
        // %Object.prototype% ends every prototype chain of the realm.
        let object_prototype = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Object), object_prototype);
        self.install_object_prototype_methods(program, object_prototype, Some(global))?;
        let (shared_array_buffer, _) =
            self.install_shared_array_buffer_for_realm(program, global, object_prototype)?;
        self.set_builtin_value_named(global, "SharedArrayBuffer", shared_array_buffer)?;
        self.object_data_mut(global)
            .expect("realm global is an object")
            .set_proto(object_prototype);
        Ok((function, object_prototype))
    }

    /// Installs the String, Number and Function prototypes, the typed arrays and the weak
    /// collections, which all inherit from `%Object.prototype%`.
    fn install_fundamental_prototypes(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        function: Value,
    ) -> Result<(), JsError> {
        self.install_string_for_realm(program, global, object_prototype)?;
        self.install_number_for_realm(program, global, object_prototype)?;
        self.install_function_prototype_for_realm(global, object_prototype, function)?;
        self.install_typed_array_constructors_for_realm(program, global)?;
        self.install_weak_collections_for_realm(program, global, object_prototype)
    }

    /// Installs `Set`, `ShadowRealm` and `Proxy`, returning `Set` and its prototype.
    fn install_set_and_proxy(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let set = self.native_with_realm(Native::Set, global, global);
        let set_prototype = self.install_set_prototype(program, set, object_prototype)?;
        self.set_builtin_value_named(global, "Set", set)?;
        let shadow_realm = self.native_with_realm(Native::ShadowRealm, global, global);
        self.install_shadow_realm_for_realm(program, global, shadow_realm, object_prototype)?;
        let proxy = self.native_with_realm(Native::Proxy, global, global);
        self.set_builtin_function_name(proxy, "Proxy")?;
        let revocable = self.native_with_realm(Native::ProxyRevocable, global, global);
        self.set_builtin_function_name(revocable, "revocable")?;
        self.set_builtin_value_named(proxy, "revocable", revocable)?;
        self.set_builtin_value_named(global, "Proxy", proxy)?;
        Ok((set, set_prototype))
    }

    /// Installs the Boolean, BigInt, DataView, Date and Promise globals.
    fn install_primitive_wrappers(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let boolean = self.native_with_realm(Native::Boolean, global, global);
        self.install_boolean_for_realm(program, global, object_prototype, boolean)?;
        let bigint = self.native_with_realm(Native::BigInt, global, global);
        self.install_bigint_for_realm(program, global, object_prototype, bigint)?;
        let data_view = self.native_with_realm(Native::DataView, global, global);
        let data_view_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_data_view_for_realm(program, global, data_view, data_view_prototype)?;
        let date = self.native_with_realm(Native::Date, global, global);
        let date_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_date_for_realm(program, global, date, date_prototype)?;
        let promise = self.native_with_realm(Native::Promise, global, global);
        let promise_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_promise_for_realm(program, promise, promise_prototype, Some(global))
    }

    /// Installs the disposable stacks and `FinalizationRegistry`.
    fn install_dispose_and_finalization(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let disposable_stack = self.native_with_realm(Native::DisposableStack, global, global);
        let async_disposable_stack =
            self.native_with_realm(Native::AsyncDisposableStack, global, global);
        self.install_disposable_stacks(
            program,
            global,
            object_prototype,
            disposable_stack,
            async_disposable_stack,
        )?;
        self.install_finalization_registry_for_realm(global, object_prototype)
    }

    /// Installs the `Object` constructor on the global object and on `%Object.prototype%`.
    fn install_object_constructor(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let object = self.native_with_realm(Native::Object, global, global);
        self.set_builtin_function_name(object, "Object")?;
        self.set_named(program, object, "prototype", object_prototype)?;
        self.set_builtin_value_named(object_prototype, "constructor", object)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            object,
            PropertyKey::string(prototype_atom),
            hidden_attributes(false),
        );
        self.install_realm_native_rows(
            object,
            super::super::native_rows::Holder::ObjectConstructor,
            global,
        )?;
        self.set_builtin_value_named(global, "Object", object)?;
        let object_name = self.intern_atom("Object");
        self.set_property_attributes(
            global,
            PropertyKey::string(object_name),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    /// Installs `Array` and `Map`, then the weak collections' shared symbol properties, which tie
    /// the `Map`, `Set`, `WeakMap` and `WeakSet` prototypes together.
    fn install_array_and_collections(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        set: Value,
        set_prototype: Value,
    ) -> Result<(), JsError> {
        let array_prototype = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(object_prototype),
            Vec::new(),
        ));
        self.install_array_for_realm(program, global, array_prototype)?;
        let map = self.native_with_realm(Native::Map, global, global);
        let map_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_map(program, global, map, map_prototype)?;
        self.set_builtin_value_named(global, "Map", map)?;
        let prototype_atom = self.prototype_atom();
        let [weak_map_prototype, weak_set_prototype] = ["WeakMap", "WeakSet"].map(|name| {
            let atom = self.intern_atom(name);
            self.own_property(global, atom)
                .and_then(|constructor| self.own_property(constructor, prototype_atom))
                .expect("realm weak collections are installed")
        });
        self.install_collection_symbols(
            map,
            map_prototype,
            set,
            set_prototype,
            weak_map_prototype,
            weak_set_prototype,
        )
    }

    /// Installs `RegExp` and `ArrayBuffer` on the global object.
    fn install_regexp_and_array_buffer(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let regexp = self.native_with_realm(Native::RegExp, global, global);
        let regexp_escape = self.native_with_realm(Native::RegExpEscape, global, global);
        self.set_builtin_function_name(regexp_escape, "escape")?;
        self.set_builtin_value_named(regexp, "escape", regexp_escape)?;
        let regexp_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_regexp_intrinsics(global, regexp, regexp_prototype)?;
        self.install_regexp_accessors(program, regexp_prototype, global)?;
        self.install_regexp_legacy_accessors(program, regexp, global)?;
        self.install_regexp_symbol_properties(regexp, regexp_prototype, global)?;
        self.set_builtin_value_named(global, "RegExp", regexp)?;
        let (array_buffer, _) =
            self.install_array_buffer_for_realm(program, global, object_prototype)?;
        self.set_builtin_value_named(global, "ArrayBuffer", array_buffer)
    }

    /// Installs `Error`, links the realm's `TypeError` to it, and installs the other error
    /// constructors.
    fn link_realm_error_intrinsics(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        type_error: Value,
        type_error_prototype: Value,
    ) -> Result<(), JsError> {
        let (realm_error_prototype, realm_error_constructor) =
            self.install_realm_error(program, global, object_prototype)?;
        self.object_data_mut(type_error_prototype)
            .expect("realm TypeError prototype")
            .set_proto(realm_error_prototype);
        self.object_data_mut(type_error)
            .expect("realm TypeError constructor")
            .set_proto(realm_error_constructor);
        self.set_builtin_function_name(type_error, "TypeError")?;
        self.install_error_constructor_rows(
            program,
            global,
            realm_error_prototype,
            realm_error_constructor,
        )
    }

    /// Installs the realm's `Error` constructor and prototype, returning both.
    fn install_realm_error(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let realm_error_prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Error), realm_error_prototype);
        let realm_error_constructor = self.native_with_realm(Native::Error, global, global);
        self.install_error_stack_api(program, realm_error_constructor)?;
        self.set_named_constant(
            program,
            realm_error_constructor,
            "prototype",
            realm_error_prototype,
        )?;
        self.set_builtin_value_named(
            realm_error_prototype,
            "constructor",
            realm_error_constructor,
        )?;
        self.install_realm_error_members(
            program,
            global,
            realm_error_prototype,
            realm_error_constructor,
        )?;
        Ok((realm_error_prototype, realm_error_constructor))
    }

    /// Installs the realm `Error` prototype's `name`, `message` and `toString`, and the
    /// constructor's `isError`, then binds `Error` on the global object.
    fn install_realm_error_members(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        realm_error_prototype: Value,
        realm_error_constructor: Value,
    ) -> Result<(), JsError> {
        let realm_error_name = self.core.heap.alloc_string("Error".into());
        self.set_builtin_value_named(realm_error_prototype, "name", realm_error_name)?;
        let realm_empty_message = self.core.heap.alloc_string("".into());
        self.set_builtin_value_named(realm_error_prototype, "message", realm_empty_message)?;
        let realm_is_error = self.native_with_realm(Native::ErrorIsError, global, global);
        self.set_builtin_function_name(realm_is_error, "isError")?;
        self.set_builtin_value_named(realm_error_constructor, "isError", realm_is_error)?;
        self.set_builtin_function_name(realm_error_constructor, "Error")?;
        self.set_builtin_value_named(global, "Error", realm_error_constructor)?;
        self.set_realm_builtin_named(
            program,
            realm_error_prototype,
            "toString",
            Native::ErrorToString,
            Some(global),
        )
    }

    /// Installs each error constructor of `ERROR_CONSTRUCTORS` other than `Error` and `TypeError`,
    /// each inheriting from `Error`.
    fn install_error_constructor_rows(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        realm_error_prototype: Value,
        realm_error_constructor: Value,
    ) -> Result<(), JsError> {
        for &(name, native) in ERROR_CONSTRUCTORS {
            if matches!(native, Native::Error | Native::TypeError) {
                continue;
            }
            let constructor = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(constructor, name)?;
            let prototype = self
                .heap
                .alloc_object(Self::empty_object(realm_error_prototype));
            self.core
                .realm
                .intrinsics
                .builtin_prototypes
                .insert((global, native), prototype);
            self.set_named_constant(program, constructor, "prototype", prototype)?;
            self.set_builtin_value_named(prototype, "constructor", constructor)?;
            let name_value = self.core.heap.alloc_string(name.into());
            self.set_builtin_value_named(prototype, "name", name_value)?;
            let empty_message = self.core.heap.alloc_string("".into());
            self.set_builtin_value_named(prototype, "message", empty_message)?;
            self.set_builtin_value_named(global, name, constructor)?;
            self.object_data_mut(constructor)
                .unwrap()
                .set_proto(realm_error_constructor);
        }
        Ok(())
    }

    /// Installs the global bindings that come last: `parseFloat` and `parseInt` (shared with
    /// `Number`), the default bindings, `JSON`, `Symbol` and `Intl`.
    fn install_realm_default_tail(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        // The realm's Number constructor installs parseFloat/parseInt once (install_number_for_realm);
        // the global bindings reuse those function objects, since Number.parseInt === parseInt.
        let number_atom = self.intern_atom("Number");
        let number = self
            .own_property(global, number_atom)
            .expect("realm Number constructor");
        for name in ["parseFloat", "parseInt"] {
            let atom = self.intern_atom(name);
            let intrinsic = self
                .own_property(number, atom)
                .expect("realm Number parse function");
            self.set_builtin_value_named(global, name, intrinsic)?;
        }
        self.install_realm_default_bindings(program, global)?;
        self.install_json_for_realm(program, global)?;
        self.install_symbol_for_realm(program, global, object_prototype)?;
        let intl = self.native_with_realm(Native::IntlInitialize, Value::NULL, global);
        self.define_lazy_builtin_namespace(program, global, "Intl", intl)
    }
}
