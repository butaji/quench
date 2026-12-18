//! WebAssembly JS API: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_webassembly(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let namespace = self.object();
        self.install_builtin_to_string_tag(namespace, "WebAssembly")?;
        for &(name, native) in NAMESPACE_FUNCTIONS {
            self.set_builtin_named(program, namespace, name, native)?;
            self.set_enumerable(namespace, name);
        }
        for interface in INTERFACES {
            self.install_wasm_interface(program, namespace, interface)?;
        }
        self.install_wasm_errors(program, namespace)?;
        self.install_wasm_js_tag(namespace)?;
        self.global(program, crate::vm::static_atoms::static_atom!("WebAssembly"), namespace)
    }

    /// One interface of the namespace: its constructor, with its statics, and its prototype, with
    /// its methods and accessors, bound under the namespace by the interface's name.
    fn install_wasm_interface(
        &mut self,
        program: &ResidualProgram,
        namespace: Value,
        interface: &Interface,
    ) -> Result<(), JsError> {
        let constructor = self.named_native_in(interface.constructor, Value::NULL, None, interface.name)?;
        let prototype = self.object();
        self.set_named_constant(program, constructor, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.install_builtin_to_string_tag(prototype, &format!("WebAssembly.{}", crate::vm::static_atoms::name_text(interface.name)))?;
        for &(name, native) in interface.statics {
            self.set_builtin_named(program, constructor, name, native)?;
            self.set_enumerable(constructor, name);
        }
        for &(name, native) in interface.methods {
            self.set_builtin_named(program, prototype, name, native)?;
            self.set_enumerable(prototype, name);
        }
        self.install_wasm_accessors(prototype, interface.getters)?;
        if let Some(slot) = self.module.wasm_js.prototype_slot(interface.constructor) {
            *slot = prototype;
        }
        self.set_builtin_value_named(namespace, interface.name, constructor)
    }

    /// The accessor properties of a prototype: each `(name, getter, setter)` of `accessors`, its
    /// getter and setter named `get name` and `set name`.
    fn install_wasm_accessors(
        &mut self,
        prototype: Value,
        accessors: &[(Atom, Native, Option<Native>)],
    ) -> Result<(), JsError> {
        for &(name, getter, setter) in accessors {
            let getter_name = crate::vm::static_atoms::getter_of(name).expect("a static accessor has a get-name");
            let getter = self.named_native_in(getter, Value::NULL, None, getter_name)?;
            let setter = setter.map(|setter| self.native_value(setter));
            if let Some(setter) = setter {
                let setter_name = crate::vm::static_atoms::setter_of(name).expect("a static accessor has a set-name");
                self.set_builtin_function_name(setter, setter_name)?;
            }
            let atom = name;
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: true,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter,
                },
            )?;
        }
        Ok(())
    }

    /// The namespace's `JSTag`: the tag of JavaScript exceptions, a non-writable, configurable value.
    fn install_wasm_js_tag(&mut self, namespace: Value) -> Result<(), JsError> {
        let js_tag = self.heap.alloc(js_tag_cell(Box::new(Self::empty_object(
            self.module.wasm_js.tag,
        ))));
        self.module.wasm_js.js_tag = js_tag;
        let atom = crate::vm::static_atoms::static_atom!("JSTag");
        self.set_property_with_attributes(
            namespace,
            atom,
            js_tag,
            PropertyAttributes::READ_ONLY,
        )
    }

    /// The namespace's error classes: NativeError-shaped constructors inheriting from
    /// `Error`.
    pub(super) fn install_wasm_errors(
        &mut self,
        program: &ResidualProgram,
        namespace: Value,
    ) -> Result<(), JsError> {
        let error_prototype =
            self.realm.intrinsics.builtin_prototypes[&(self.realm.globals, Native::Error)];
        self.install_error_subclasses(program, error_prototype, WASM_ERRORS, |vm, name, value| {
            vm.set_builtin_value_named(namespace, name, value)
        })
    }

    pub(super) fn set_enumerable(&mut self, object: Value, name: Atom) {
        self.set_property_attributes(
            object,
            PropertyKey::string(name),
            PropertyAttributes::data(true, true, true),
        );
    }

    /// A thrown `WebAssembly` error of class `native`.
    pub(in crate::vm) fn wasm_js_error(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        text: String,
    ) -> JsError {
        let message = self.heap.alloc_string(JsString::from_text(&text));
        let object = self
            .construct_error_native(program, native, &[message])
            .unwrap_or(Value::UNDEFINED);
        JsError::thrown(object, text)
    }
}
