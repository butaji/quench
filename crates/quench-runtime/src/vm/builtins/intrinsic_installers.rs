//! Realm builtin installation: intrinsic installers.

use crate::heap::mutation::Integrity;
use super::*;
use crate::vm::native_rows::Holder;

impl Vm {
    pub(super) fn install_prototypes(&mut self) {
        self.proto.object = self.heap.alloc_object(Self::empty_object(Value::NULL));
        self.proto.function = self.alloc_function_in(
            FunctionRecord::new(
                Self::empty_object(self.proto.object),
                FunctionKind::Native(Native::FunctionPrototype),
                Value::NULL,
            ),
            self.realm.globals,
        );
        for (native, prototype) in [
            (Native::Object, self.proto.object),
            (Native::Function, self.proto.function),
        ] {
            self.realm
                .intrinsics
                .builtin_prototypes
                .insert((self.realm.globals, native), prototype);
        }
        let object_proto = self.proto.object;
        self.heap.object_mutation(self.realm.globals).unwrap().set_prototype(object_proto);
    }

    pub(super) fn install_console(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let console = self.object();
        let native_print = self.native_value(Native::Print);
        let native_error = self.native_value(Native::PrintError);
        for (name, value) in [
            (crate::vm::static_atoms::static_atom!("log"), native_print),
            (crate::vm::static_atoms::static_atom!("info"), native_print),
            (crate::vm::static_atoms::static_atom!("warn"), native_error),
            (crate::vm::static_atoms::static_atom!("error"), native_error),
        ] {
            self.set_named(program, console, name, value)?;
        }
        self.global(program, crate::vm::static_atoms::static_atom!("console"), console)
    }

    /// `prototype[@@toPrimitive]`: the built-in `native`, of the realm of `global` when given.
    /// Nothing while the realm lacks the symbol.
    pub(in crate::vm) fn install_to_primitive(
        &mut self,
        prototype: Value,
        native: Native,
        global: Option<Value>,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToPrimitive)
            .is_none()
        {
            return Ok(());
        }
        let method = match global {
            Some(global) => self.native_in(native, global, Some(global)),
            None => self.native_value(native),
        };
        self.set_builtin_function_name(method, crate::vm::static_atoms::static_atom!("[Symbol.toPrimitive]"))?;
        self.define_builtin_symbol_value(prototype, WellKnownSymbol::ToPrimitive, method)?;
        Ok(())
    }

    /// `object[@@symbol] = value` as built-ins define their symbol-keyed values: read-only,
    /// not enumerable, configurable. `false`, defining nothing, while the realm lacks `symbol`.
    pub(in crate::vm) fn define_builtin_symbol_value(
        &mut self,
        object: Value,
        symbol: WellKnownSymbol,
        value: Value,
    ) -> Result<bool, JsError> {
        let Some(key) = self.well_known_symbols.get(symbol) else {
            return Ok(false);
        };
        self.set_key_with_attributes(
            object,
            PropertyKey::symbol(key),
            value,
            PropertyAttributes::READ_ONLY,
        )?;
        Ok(true)
    }

    /// `object[@@toStringTag] = tag`, where the realm has the symbol.
    pub(in crate::vm) fn install_to_string_tag_if_present(
        &mut self,
        object: Value,
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            let value = self.heap.alloc_string(JsString::from_text(tag));
            self.define_builtin_symbol_value(object, WellKnownSymbol::ToStringTag, value)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_json_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let prototype = self.realm_object_prototype(global);
        let json = self.heap.alloc_object(Self::empty_object(prototype));
        self.install_builtin_to_string_tag(json, "JSON")?;
        let realm = (global != self.realm.globals).then_some(global);
        self.install_rows_in_realm(
            program,
            json,
            super::super::native_rows::Holder::Json,
            realm,
        )?;
        self.set_builtin_value_named(global, crate::vm::native_rows::Holder::Json.global_name(), json)
    }

    pub(in crate::vm) fn install_reflect(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let parent = self.realm_object_prototype(self.realm.globals);
        let reflect = self.new_method_object(parent, Holder::Reflect, None)?;
        self.install_builtin_to_string_tag(reflect, "Reflect")?;
        self.seal_initialized_intrinsic(reflect);
        self.global(program, crate::vm::native_rows::Holder::Reflect.global_name(), reflect)
    }

    pub(in crate::vm) fn install_math(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let math = self.object();
        self.install_builtin_to_string_tag(math, "Math")?;
        // Functions, then value properties: the order Node's `Math` lists them in.
        self.install_native_rows(program, math, Holder::Math)?;
        for (name, value) in crate::vm::native_rows::MATH_CONSTANTS {
            self.set_named_constant(program, math, name, Value::number(value))?;
        }
        self.seal_initialized_intrinsic(math);
        self.global(program, crate::vm::native_rows::Holder::Math.global_name(), math)
    }

    /// Installs `constructor[@@species]`, the accessor every species-reading constructor
    /// carries (configurable, not enumerable, no setter), whose getter `getter` makes; nothing
    /// where the realm has no @@species.
    pub(in crate::vm) fn install_species(
        &mut self,
        constructor: Value,
        getter: impl FnOnce(&mut Self) -> Value,
    ) -> Result<(), JsError> {
        let Some(species) = self.well_known_symbols.get(WellKnownSymbol::Species) else {
            return Ok(());
        };
        let getter = getter(self);
        self.set_builtin_function_name(getter, crate::vm::static_atoms::static_atom!("get [Symbol.species]"))?;
        self.set_symbol_property(constructor, species, Value::UNDEFINED)?;
        let attributes = PropertyAttributes::builtin_accessor(Some(getter), None);
        self.set_property_attributes(constructor, PropertyKey::symbol(species), attributes);
        Ok(())
    }

    pub(in crate::vm) fn set_frozen_prototype(
        &mut self,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let atom = self.prototype_atom();
        self.set_property_with_attributes(constructor, atom, prototype, PropertyAttributes::FROZEN)
    }

    /// Links a builtin constructor to its prototype: the constructor's `prototype` slot becomes
    /// the frozen `prototype`, and the prototype's `constructor` is the constructor.
    pub fn link_frozen_constructor(
        &mut self,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_frozen_prototype(constructor, prototype)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)
    }

    pub fn install_builtin_to_string_tag(
        &mut self,
        object: Value,
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_none()
        {
            return Err(JsError("Symbol.toStringTag is not initialized".into()));
        }
        let value = self.heap.alloc_string(tag.into());
        self.define_builtin_symbol_value(object, WellKnownSymbol::ToStringTag, value)?;
        Ok(())
    }

    pub(in crate::vm) fn install_throw_type_error_for_realm(
        &mut self,
        global: Value,
    ) -> Result<Value, JsError> {
        const INTRINSIC_KEY: &str = "\0quench:throw-type-error";
        let thrower = self.named_native_in(Native::ThrowTypeError, global, Some(global), crate::vm::static_atoms::static_atom!(""))?;
        for name in ["length", "name"] {
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                thrower,
                PropertyKey::string(atom),
                PropertyAttributes::FROZEN,
            );
        }
        self.heap.object_mutation(thrower).expect("ThrowTypeError is a function object").set_integrity(Integrity::Extensible(false));
        self.set_builtin_value_named(global, const { crate::vm::static_atoms::atom(INTRINSIC_KEY) }, thrower)?;
        Ok(thrower)
    }

    /// A new ordinary object has no previous values or observers. The
    /// catalog proves disjoint, non-index names at compile time. Shared
    /// functions remain rooted by the native table throughout construction.
    pub(in crate::vm) fn new_method_object(
        &mut self,
        parent: Value,
        holder: Holder,
        leading_constructor: Option<Value>,
    ) -> Result<Value, JsError> {
        let rows = holder.rows();
        let mut shape = Self::empty_object(parent).shape();
        let mut values = Vec::with_capacity(rows.len() + usize::from(leading_constructor.is_some()));
        let attributes = DataAttributes::of(PropertyAttributes::BUILTIN)
            .expect("builtin methods are data properties");
        let mut append = |vm: &mut Self, atom, value| {
            shape = vm.transition_data_property_shape(shape, PropertyKey::string(atom), attributes);
            values.push(value);
        };
        if let Some(constructor) = leading_constructor {
            append(self, self.atom.runtime.constructor, constructor);
        }
        for row in rows {
            let value = self.prepare_native_method(row.name, row.native, None)?;
            append(self, row.name, value);
        }
        Ok(self.heap.alloc_object_with_properties(parent, shape, &values))
    }

    /// Shared methods, private methods and methods capturing their realm
    /// use the same ordered rows. Only their binding differs.
    pub(in crate::vm) fn install_method_rows(
        &mut self,
        target: Value,
        holder: Holder,
        binding: Option<(Value, Value)>,
    ) -> Result<(), JsError> {
        let mut methods = Vec::with_capacity(holder.rows().len());
        for row in holder.rows() {
            let function = self.prepare_native_method(row.name, row.native, binding)?;
            methods.push((PropertyKey::string(row.name), function));
        }
        self.define_data_rows(target, &methods, PropertyAttributes::BUILTIN)
    }

    pub(in crate::vm) fn install_native_rows(
        &mut self,
        _program: &ResidualProgram,
        target: Value,
        holder: Holder,
    ) -> Result<(), JsError> {
        self.install_method_rows(target, holder, None)
    }

    pub(in crate::vm) fn install_realm_native_rows(
        &mut self,
        target: Value,
        holder: Holder,
        global: Value,
    ) -> Result<(), JsError> {
        self.install_method_rows(target, holder, Some((Value::NULL, global)))
    }

    pub(in crate::vm) fn install_rows_in_realm(
        &mut self,
        _program: &ResidualProgram,
        target: Value,
        holder: Holder,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.install_method_rows(target, holder, realm.map(|global| (Value::NULL, global)))
    }
}
