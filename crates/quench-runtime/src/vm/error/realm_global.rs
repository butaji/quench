//! error objects: realm global.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    /// Creates a realm's global object with its intrinsics, without host APIs.
    pub(in crate::vm) fn create_realm_global(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let global = self.object();
        // Compiled code reaches its helper natives through internal global names.
        let creator = self.realm.globals;
        for atom in self.internal_named_keys(creator) {
            if let Some(value) = self.own_property(creator, atom) {
                let attributes = self.property_attributes(creator, PropertyKey::string(atom));
                self.set_property(global, atom, value)?;
                if let Some(attributes) = attributes {
                    self.set_property_attributes(global, PropertyKey::string(atom), attributes);
                }
            }
        }
        self.set_builtin_value_named(global, "globalThis", global)?;
        self.install_throw_type_error_for_realm(global)?;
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
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        let type_error = self.native_with_realm(Native::RealmTypeError, global, global);
        let type_error_prototype = self
            .heap
            .alloc_object(Self::empty_object(Value::NULL));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::TypeError), type_error_prototype);
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::RealmTypeError), type_error_prototype);
        self.set_named_constant(program, type_error, "prototype", type_error_prototype)?;
        self.set_builtin_value_named(type_error_prototype, "constructor", type_error)?;
        let type_error_name = self.heap.alloc_string("TypeError".into());
        self.set_builtin_value_named(type_error_prototype, "name", type_error_name)?;
        let empty_message = self.heap.alloc_string("".into());
        self.set_builtin_value_named(type_error_prototype, "message", empty_message)?;
        self.set_builtin_function_length(type_error, 1.0)?;
        self.set_builtin_value_named(global, "TypeError", type_error)?;
        let eval = self.native_with_realm(Native::Eval, global, global);
        self.set_builtin_function_value_named(global, "eval", eval)?;
        let function = self.native_with_realm(Native::Function, global, global);
        self.set_named(program, global, "Function", function)?;
        // %Object.prototype% ends every prototype chain of the realm.
        let object_prototype = self
            .heap
            .alloc_object(Self::empty_object(Value::NULL));
        self.realm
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
        self.install_string_for_realm(program, global, object_prototype)?;
        self.install_number_for_realm(program, global, object_prototype)?;
        self.install_function_prototype_for_realm(global, object_prototype, function)?;
        self.install_typed_array_constructors_for_realm(program, global)?;
        self.install_weak_collections_for_realm(program, global, object_prototype)?;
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
        let boolean = self.native_with_realm(Native::Boolean, global, global);
        self.install_boolean_for_realm(program, global, object_prototype, boolean)?;
        let bigint = self.native_with_realm(Native::BigInt, global, global);
        self.install_bigint_for_realm(program, global, object_prototype, bigint)?;
        let data_view = self.native_with_realm(Native::DataView, global, global);
        let data_view_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_data_view_for_realm(program, global, data_view, data_view_prototype)?;
        let date = self.native_with_realm(Native::Date, global, global);
        let date_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_date_for_realm(program, global, date, date_prototype)?;
        let promise = self.native_with_realm(Native::Promise, global, global);
        let promise_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_promise_for_realm(program, promise, promise_prototype, Some(global))?;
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
        self.install_finalization_registry_for_realm(global, object_prototype)?;
        let realm_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_iterator_constructor(global, realm_iterator_proto, Some(global))?;
        self.install_iterator_prototype(realm_iterator_proto, Some(global))?;
        let realm_iterator_helper_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        let realm_wrap_for_valid_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        self.install_iterator_helper_prototype(realm_iterator_helper_proto, Some(global))?;
        self.install_wrap_for_valid_iterator_prototype(
            realm_wrap_for_valid_iterator_proto,
            Some(global),
        )?;
        let realm_generator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        let realm_async_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_async_iterator_prototype(
            realm_async_iterator_proto,
            object_prototype,
            Some(global),
        )?;
        let realm_async_generator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_async_iterator_proto));
        let native_iterator_next = self.native_value(Native::IteratorNext);
        self.set_builtin_value_named(
            realm_async_generator_proto,
            "next",
            native_iterator_next,
        )?;
        self.realm.intrinsics.iterator_prototypes.insert(
            global,
            IteratorRealmPrototypes {
                helper: realm_iterator_helper_proto,
                wrapper: realm_wrap_for_valid_iterator_proto,
                generator: realm_generator_proto,
                async_generator: realm_async_generator_proto,
            },
        );
        for (name, native, prototype) in [
            (
                "AsyncFunction",
                Native::AsyncFunction,
                self.heap
                    .alloc_object(Self::empty_object(self.function_proto)),
            ),
            (
                "GeneratorFunction",
                Native::GeneratorFunction,
                self.heap
                    .alloc_object(Self::empty_object(self.function_proto)),
            ),
            (
                "AsyncGeneratorFunction",
                Native::AsyncGeneratorFunction,
                self.heap
                    .alloc_object(Self::empty_object(self.function_proto)),
            ),
        ] {
            self.realm
                .intrinsics
                .builtin_prototypes
                .insert((global, native), prototype);
            let constructor = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(constructor, name)?;
            self.realm
                .intrinsics
                .function_constructors
                .insert((global, native), constructor);
            self.object_data_mut(constructor)
                .expect("realm dynamic function")
                .set_proto(function);
            self.set_builtin_value_named(constructor, "prototype", prototype)?;
            let prototype_atom = self.prototype_atom();
            self.set_property_attributes(
                constructor,
                PropertyKey::string(prototype_atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
            self.set_builtin_value_named(prototype, "constructor", constructor)?;
            if native == Native::GeneratorFunction {
                self.install_generator_prototype(realm_generator_proto, prototype, Some(global))?;
                self.set_builtin_value_named(prototype, "prototype", realm_generator_proto)?;
                let prototype_atom = self.prototype_atom();
                self.set_property_attributes(
                    prototype,
                    PropertyKey::string(prototype_atom),
                    PropertyAttributes {
                        writable: false,
                        enumerable: false,
                        configurable: true,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
            }
            if matches!(
                native,
                Native::GeneratorFunction | Native::AsyncGeneratorFunction
            ) {
                let constructor_atom = self.runtime_atoms.constructor;
                self.set_property_attributes(
                    prototype,
                    PropertyKey::string(constructor_atom),
                    PropertyAttributes {
                        writable: false,
                        enumerable: false,
                        configurable: true,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
            }
            if native == Native::AsyncGeneratorFunction {
                self.set_builtin_value_named(prototype, "prototype", realm_async_generator_proto)?;
                let prototype_atom = self.prototype_atom();
                self.set_property_attributes(
                    prototype,
                    PropertyKey::string(prototype_atom),
                    PropertyAttributes {
                        writable: false,
                        enumerable: false,
                        configurable: true,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
                let constructor_atom = self.runtime_atoms.constructor;
                self.set_property_attributes(
                    prototype,
                    PropertyKey::string(constructor_atom),
                    PropertyAttributes {
                        writable: false,
                        enumerable: false,
                        configurable: true,
                        accessor: false,
                        getter: None,
                        setter: None,
                    },
                );
            }
            self.install_builtin_to_string_tag(prototype, name)?;
        }
        let prototype_atom = self.prototype_atom();
        let async_generator_function_prototype = self.realm.intrinsics.builtin_prototypes[&(global, Native::AsyncGeneratorFunction)];
        self.install_async_generator_prototype(
            realm_async_generator_proto,
            async_generator_function_prototype,
            Some(global),
        )?;
        let object = self.native_with_realm(Native::Object, global, global);
        self.set_builtin_function_name(object, "Object")?;
        self.set_named(program, object, "prototype", object_prototype)?;
        self.set_builtin_value_named(object_prototype, "constructor", object)?;
        self.set_property_attributes(
            object,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.install_realm_native_rows(object, super::super::native_rows::Holder::ObjectConstructor, global)?;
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
        let array_prototype = self.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(object_prototype),
                Vec::new(),
            ));
        self.install_array_for_realm(program, global, array_prototype)?;
        let map = self.native_with_realm(Native::Map, global, global);
        let map_prototype = self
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
        )?;
        let regexp = self.native_with_realm(Native::RegExp, global, global);
        let regexp_escape = self.native_with_realm(Native::RegExpEscape, global, global);
        self.set_builtin_function_name(regexp_escape, "escape")?;
        self.set_builtin_value_named(regexp, "escape", regexp_escape)?;
        let regexp_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_regexp_intrinsics(global, regexp, regexp_prototype)?;
        self.install_regexp_accessors(program, regexp_prototype, global)?;
        self.install_regexp_legacy_accessors(program, regexp, global)?;
        self.install_regexp_symbol_properties(regexp, regexp_prototype, global)?;
        self.set_builtin_value_named(global, "RegExp", regexp)?;
        let (array_buffer, _) =
            self.install_array_buffer_for_realm(program, global, object_prototype)?;
        self.set_builtin_value_named(global, "ArrayBuffer", array_buffer)?;
        let realm_error_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.realm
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
        let realm_error_name = self.heap.alloc_string("Error".into());
        self.set_builtin_value_named(realm_error_prototype, "name", realm_error_name)?;
        let realm_empty_message = self.heap.alloc_string("".into());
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
        )?;
        self.object_data_mut(type_error_prototype)
            .expect("realm TypeError prototype")
            .set_proto(realm_error_prototype);
        self.object_data_mut(type_error)
            .expect("realm TypeError constructor")
            .set_proto(realm_error_constructor);
        self.set_builtin_function_name(type_error, "TypeError")?;
        for &(name, native) in ERROR_CONSTRUCTORS {
            if matches!(native, Native::Error | Native::TypeError) {
                continue;
            }
            let constructor = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(constructor, name)?;
            let prototype = self
                .heap
                .alloc_object(Self::empty_object(realm_error_prototype));
            self.realm
                .intrinsics
                .builtin_prototypes
                .insert((global, native), prototype);
            self.set_named_constant(program, constructor, "prototype", prototype)?;
            self.set_builtin_value_named(prototype, "constructor", constructor)?;
            let name_value = self.heap.alloc_string(name.into());
            self.set_builtin_value_named(prototype, "name", name_value)?;
            let empty_message = self.heap.alloc_string("".into());
            self.set_builtin_value_named(prototype, "message", empty_message)?;
            self.set_builtin_value_named(global, name, constructor)?;
            self.object_data_mut(constructor)
                .unwrap()
                .set_proto(realm_error_constructor);
        }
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
        self.define_lazy_builtin_namespace(program, global, "Intl", intl)?;
        Ok(global)
    }
}
