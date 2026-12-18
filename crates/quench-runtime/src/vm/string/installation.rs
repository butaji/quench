//! String builtins: installation.

use super::*;
use crate::vm::native_rows::Holder;
use crate::vm::meta_hooks::PrimitiveCell;

impl Vm {
    pub(in crate::vm) fn install_string(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
    ) -> Result<(), JsError> {
        let prototype = self.install_string_prototype(
            program,
            constructor,
            self.proto.object,
            self.realm.globals,
        )?;
        self.set_primitive_prototype(PrimitiveCell::String, prototype);
        self.named_native_in(Native::StringValues, Value::NULL, None, crate::vm::static_atoms::static_atom!("[Symbol.iterator]"))?;
        Ok(())
    }

    pub(in crate::vm) fn install_string_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_proto: Value,
    ) -> Result<(), JsError> {
        let string = self.native_in(Native::String, global, Some(global));
        self.install_string_prototype(program, string, object_proto, global)?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("String"), string)?;
        self.install_method_rows(string, Holder::StringConstructor, Some((global, global)))
    }

    pub(super) fn install_string_prototype(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        object_proto: Value,
        realm: Value,
    ) -> Result<Value, JsError> {
        self.set_builtin_function_name(constructor, crate::vm::static_atoms::static_atom!("String"))?;
        let empty = self.heap.alloc_string(JsString::from_text(""));
        let prototype = self.heap.alloc_object(Self::empty_object(object_proto));
        self.heap
            .set_fresh_boxed_primitive(prototype, empty)
            .expect("primitive prototype");
        self.set_named_constant(program, prototype, crate::vm::static_atoms::static_atom!("length"), Value::number(0.0))?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.set_frozen_prototype(constructor, prototype)?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((realm, Native::String), prototype);
        self.install_string_methods(program, prototype, realm)?;
        self.install_string_iterator(prototype, realm)?;
        Ok(prototype)
    }

    /// The `String.prototype` method table in installation order: the named methods, the HTML
    /// methods, then the aliases of installed targets.
    fn install_string_methods(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        self.install_method_rows(prototype, Holder::StringPrototype, Some((realm, realm)))?;
        for method in STRING_HTML_METHODS {
            self.set_builtin_named_for_realm(
                program,
                prototype,
                method.name,
                method.native,
                realm,
            )?;
        }
        for &(alias, original) in STRING_METHOD_ALIASES {
            let function = self
                .own_property(prototype, original)
                .expect("String method aliases have installed targets");
            self.set_builtin_value_named(prototype, alias, function)?;
        }
        Ok(())
    }

    /// `String.prototype[@@iterator]`: the `StringValues` iterator under its well-known symbol.
    fn install_string_iterator(&mut self, prototype: Value, realm: Value) -> Result<(), JsError> {
        let iterator = self.named_native_in(Native::StringValues, realm, Some(realm), crate::vm::static_atoms::static_atom!("[Symbol.iterator]"))?;
        let symbol = self.well_known_symbols[WellKnownSymbol::Iterator];
        self.set_key_with_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            iterator,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }

    pub(super) fn set_builtin_named_for_realm(
        &mut self,
        _program: &ResidualProgram,
        object: Value,
        name: Atom,
        native: Native,
        realm: Value,
    ) -> Result<(), JsError> {
        self.install_native_method(object, name, native, Some((realm, realm)))
    }
}
