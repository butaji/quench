use super::*;
use rustc_hash::FxHashSet;
use smallvec::SmallVec;

/// The most data properties one `MakeObjectLiteral` window of registers holds; a longer
/// literal defines its fields one by one, so its registers stay within the encoded domain.
const OBJECT_LITERAL_WINDOW_MAX: usize = SET_THIS_REGISTER as usize / 4;

/// The constant of a string-literal key, when it is UTF-16 units (`Constant::StringUnits`).
fn wide_string_constant(key: &PropertyKey<'_>) -> Option<Constant> {
    let PropertyKey::StringLiteral(value) = key else {
        return None;
    };
    let constant = super::super::string::constant(value);
    matches!(&constant, Constant::StringUnits(_)).then_some(constant)
}

impl FunctionCompiler<'_, '_> {
    pub(super) fn object_expression(&mut self, value: &ObjectExpression<'_>) -> Register {
        let dst = self.reg();
        if self.two_field_literal(dst, value) || self.data_field_literal(dst, value) {
            return dst;
        }
        // A literal led by `__proto__: value` starts as an object of that prototype
        // (`object_literal_create`): its new object is unobservable before the value is.
        let leading_prototype = self.start_literal(dst, value);
        let super_atom = value
            .properties
            .iter()
            .any(|property| {
                matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if property.method || property.kind != PropertyKind::Init)
            })
            .then(|| self.hidden_local(&format!("\0quench:object-home:{}", value.span.start)));
        if let Some(super_atom) = super_atom {
            // Each evaluation's methods find their own home only through `super`: a literal
            // whose methods cannot reference it shares the binding, rather than cloning the
            // environment, which every later closure of the scope would then capture.
            if Self::object_methods_may_reference_super(value) {
                self.clone_environment_slots(vec![self.local_slots[&super_atom]]);
            }
            self.store_atom(super_atom, dst);
        }
        // Each property's temporaries are dead once it is defined on `dst`.
        let temporaries = self.next_reg;
        for property in &value.properties[usize::from(leading_prototype)..] {
            self.next_reg = temporaries;
            match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    self.define_literal_property(dst, property, super_atom);
                }
                ObjectPropertyKind::SpreadProperty(spread) => {
                    self.object_spread(dst, &spread.argument);
                }
            }
        }
        self.next_reg = temporaries;
        dst
    }

    /// A literal of two plain data fields with distinct static keys: `MakeObject2` defines both at once.
    fn two_field_literal(&mut self, dst: Register, value: &ObjectExpression<'_>) -> bool {
        let [
            ObjectPropertyKind::ObjectProperty(first),
            ObjectPropertyKind::ObjectProperty(second),
        ] = value.properties.as_slice()
        else {
            return false;
        };
        let (Some(first_key), Some(second_key)) =
            (Self::static_key(&first.key), Self::static_key(&second.key))
        else {
            return false;
        };
        // A shape gains only keys it lacks; `{ a, a }` defines one property.
        if first_key == second_key || !Self::is_plain_field(first) || !Self::is_plain_field(second)
        {
            return false;
        }
        let first_value = self.expression(&first.value);
        let second_value = self.expression(&second.value);
        let site = self.owner.sites.object_sites.len() as u32;
        let atoms = smallvec::smallvec![self.owner.atom(first_key), self.owner.atom(second_key)];
        self.owner.sites.object_sites.push(ObjectSite { atoms });
        self.emit(Op::MakeObject2, dst, first_value, second_value, site);
        true
    }

    /// A field whose value a literal defines by a plain store: an initializer that is not computed, not
    /// `__proto__`, and not an anonymous function that takes its name from the key.
    fn is_plain_field(property: &ObjectProperty<'_>) -> bool {
        property.kind == PropertyKind::Init
            && !property.computed
            && !Self::is_object_literal_prototype(property)
            && !Self::anonymous_function_definition(&property.value)
    }

    /// A literal of static data fields, one or more than `MakeObject2`'s two: its values are computed into
    /// registers and defined by one `MakeObjectLiteral`.
    fn data_field_literal(&mut self, dst: Register, value: &ObjectExpression<'_>) -> bool {
        if let Some(properties) = Self::static_object_data_properties(value)
            // One field or more than `MakeObject2`'s two: a one-field literal is the same
            // allocation of its site's shape, never an empty object and a field definition.
            && (properties.len() == 1 || properties.len() > crate::bytecode::INLINE_OBJECT_SITE_ATOMS)
            && properties.len() <= OBJECT_LITERAL_WINDOW_MAX
            && {
                let mut keys = FxHashSet::default();
                properties.iter().all(|(_, key)| keys.insert(*key))
            }
        {
            let atoms = properties
                .iter()
                .map(|(_, key)| self.owner.atom(key))
                .collect::<SmallVec<[_; crate::bytecode::INLINE_OBJECT_SITE_ATOMS]>>();
            let site = self.owner.sites.object_sites.len() as u32;
            self.owner.sites.object_sites.push(ObjectSite { atoms });
            let count = properties.len() as u16;
            let value_registers = (0..count).map(|_| self.reg()).collect::<Vec<_>>();
            // Each value's temporaries are dead once it moves into its register.
            let temporaries = self.next_reg;
            for ((property, _), destination) in properties.into_iter().zip(value_registers.iter()) {
                self.next_reg = temporaries;
                self.expression_into(&property.value, *destination);
            }
            self.next_reg = temporaries;
            self.emit(Op::MakeObjectLiteral, dst, value_registers[0], count, site);
            return true;
        }
        false
    }

    /// Starts `dst` as the literal's object: of the prototype its leading `__proto__` names, else a plain
    /// object. Whether the leading property was that prototype is returned.
    fn start_literal(&mut self, dst: Register, value: &ObjectExpression<'_>) -> bool {
        match value.properties.first() {
            Some(ObjectPropertyKind::ObjectProperty(first))
                if Self::is_object_literal_prototype(first) =>
            {
                let prototype = self.expression(&first.value);
                self.object_literal_create(dst, prototype);
                true
            }
            _ => {
                self.emit(Op::MakeObject, dst, 0, 0, 0);
                false
            }
        }
    }

    /// Defines one property of a literal on `dst`, in the order the literal names it.
    fn define_literal_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        super_atom: Option<Atom>,
    ) {
        if Self::is_object_literal_prototype(property) {
            let prototype = self.expression(&property.value);
            self.object_literal_prototype(dst, prototype);
            return;
        }
        if let Some(accessor) = match property.kind {
            PropertyKind::Get => Some("get"),
            PropertyKind::Set => Some("set"),
            PropertyKind::Init => None,
        } {
            self.object_accessor_property(dst, property, accessor, super_atom);
        } else if property.computed {
            self.define_computed_property(dst, property, super_atom);
        } else if let Some(key) = wide_string_constant(&property.key) {
            self.define_wide_string_property(dst, property, key, super_atom);
        } else {
            self.define_named_property(dst, property, super_atom);
        }
    }

    /// A property whose key is an expression, computed before its value.
    fn define_computed_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        super_atom: Option<Atom>,
    ) {
        let Some(key) = self.computed_object_key(&property.key) else {
            self.owner
                .reject(property.span, "computed object key expression unsupported");
            return;
        };
        let property_key = self.reg();
        self.emit(Op::ToPropertyKey, property_key, key, 0, 0);
        let item =
            self.object_property_value(&property.value, property.method, super_atom, property.span);
        if Self::anonymous_function_definition(&property.value) {
            self.emit(Op::SetFunctionNameKey, item, property_key, 0, 0);
        }
        self.emit(Op::DefineComputedField, item, dst, property_key, 0);
    }

    /// A string-literal key whose constant is UTF-16 units, defined through the constant as a computed key.
    fn define_wide_string_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        key: Constant,
        super_atom: Option<Atom>,
    ) {
        let key = self.literal(key);
        let item =
            self.object_property_value(&property.value, property.method, super_atom, property.span);
        if Self::anonymous_function_definition(&property.value) {
            self.emit(Op::SetFunctionNameKey, item, key, 0, 0);
        }
        self.emit(Op::DefineComputedField, item, dst, key, 0);
    }

    /// A property whose key is a name, or a string the name is read from; any other key is an expression.
    fn define_named_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        super_atom: Option<Atom>,
    ) {
        let key = match &property.key {
            PropertyKey::StaticIdentifier(id) => id.name.as_str(),
            PropertyKey::StringLiteral(value) => value.value.as_str(),
            _ => {
                self.define_expression_keyed_property(dst, property, super_atom);
                return;
            }
        };
        let item =
            self.object_property_value(&property.value, property.method, super_atom, property.span);
        let atom = self.owner.atom(key);
        if Self::anonymous_function_definition(&property.value) {
            self.emit_function_name(item, atom);
        }
        let cache = self.owner.cache_site();
        self.emit(Op::DefineField, item, dst, cache, atom);
    }

    /// A property keyed by an expression that is not a computed key (`property.key` is not an identifier or
    /// a string): the key is evaluated, then the value.
    fn define_expression_keyed_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        super_atom: Option<Atom>,
    ) {
        let Some(expression) = property.key.as_expression() else {
            self.owner
                .reject(property.span, "computed object keys are unsupported");
            return;
        };
        let key = self.expression(expression);
        let item =
            self.object_property_value(&property.value, property.method, super_atom, property.span);
        if Self::anonymous_function_definition(&property.value) {
            let property_key = self.reg();
            self.emit(Op::ToPropertyKey, property_key, key, 0, 0);
            self.emit(Op::SetFunctionNameKey, item, property_key, 0, 0);
            self.emit(Op::DefineComputedField, item, dst, property_key, 0);
            return;
        }
        self.emit(Op::DefineComputedField, item, dst, key, 0);
    }

    /// Defines a `get` or `set` accessor of an object literal on `dst`.
    fn object_accessor_property(
        &mut self,
        dst: Register,
        property: &ObjectProperty<'_>,
        accessor: &str,
        super_atom: Option<Atom>,
    ) {
        let computed = property.computed;
        let key = if computed {
            self.computed_object_key(&property.key).map(|raw_key| {
                let key = self.reg();
                self.emit(Op::ToPropertyKey, key, raw_key, 0, 0);
                key
            })
        } else {
            Self::static_key(&property.key)
                .map(|name| self.literal(Constant::String(name.into())))
                .or_else(|| {
                    property.key.as_expression().map(|expression| {
                        let raw_key = self.expression(expression);
                        let key = self.reg();
                        self.emit(Op::ToPropertyKey, key, raw_key, 0, 0);
                        key
                    })
                })
        };
        let Some(key) = key else {
            self.owner
                .reject(property.span, "object accessor key unsupported");
            return;
        };
        let item = self.object_method(
            &property.value,
            super_atom.expect("object accessor has a home binding"),
            property.span,
        );
        self.name_accessor_function(property, computed, accessor, item, key);
        self.define_accessor(dst, key, item, accessor);
    }

    /// Names the function of an accessor: its key, or its static name with the accessor's kind.
    fn name_accessor_function(
        &mut self,
        property: &ObjectProperty<'_>,
        computed: bool,
        accessor: &str,
        item: Register,
        key: Register,
    ) {
        if computed {
            self.emit(
                Op::SetFunctionNameKey,
                item,
                key,
                0,
                if accessor == "get" {
                    crate::bytecode::FUNCTION_NAME_PREFIX_GETTER
                } else {
                    crate::bytecode::FUNCTION_NAME_PREFIX_SETTER
                },
            );
        } else if let Some(name) = Self::static_key(&property.key) {
            let name = self.owner.atom(&format!("{accessor} {name}"));
            self.emit_function_name(item, name);
        } else {
            self.emit(
                Op::SetFunctionNameKey,
                item,
                key,
                0,
                if accessor == "get" {
                    crate::bytecode::FUNCTION_NAME_PREFIX_GETTER
                } else {
                    crate::bytecode::FUNCTION_NAME_PREFIX_SETTER
                },
            );
        }
    }

    pub(super) fn static_object_data_properties<'property, 'ast>(
        value: &'property ObjectExpression<'ast>,
    ) -> Option<Vec<(&'property ObjectProperty<'ast>, &'property str)>> {
        value
            .properties
            .iter()
            .map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property)
                    if property.kind == PropertyKind::Init
                        && !property.method
                        && !property.computed
                        && !Self::is_object_literal_prototype(property)
                        && !Self::anonymous_function_definition(&property.value) =>
                {
                    Some((&**property, Self::static_key(&property.key)?))
                }
                _ => None,
            })
            .collect()
    }

    fn is_object_literal_prototype(property: &ObjectProperty<'_>) -> bool {
        property.kind == PropertyKind::Init
            && !property.method
            && !property.computed
            && !property.shorthand
            && Self::static_key(&property.key) == Some("__proto__")
    }

    fn object_literal_create(&mut self, object: Register, prototype: Register) {
        let callee = self.load_name("\0quench:object-literal-create");
        let this = self.literal(Constant::Undefined);
        let start = self.next_reg;
        let slot = self.reg();
        self.emit(Op::Move, slot, prototype, 0, 0);
        self.emit(
            Op::Call,
            object,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(start, 1, false, false),
        );
    }

    fn object_literal_prototype(&mut self, object: Register, prototype: Register) {
        let callee = self.load_name("\0quench:object-literal-prototype");
        let this = self.literal(Constant::Undefined);
        let start = self.next_reg;
        for argument in [object, prototype] {
            let slot = self.reg();
            self.emit(Op::Move, slot, argument, 0, 0);
        }
        let result = self.reg();
        self.emit(
            Op::Call,
            result,
            callee,
            this,
            crate::bytecode::ImmediateLayout::call_immediate(start, 2, false, false),
        );
    }

    /// Whether a method or accessor of `value` may read its home object: some `super`
    /// within it, nested functions and classes included, or a direct `eval`, whose code
    /// may name `super`.
    fn object_methods_may_reference_super(value: &ObjectExpression<'_>) -> bool {
        use oxc_ast_visit::{Visit, walk};
        struct SuperFinder(bool);
        impl<'a> Visit<'a> for SuperFinder {
            fn visit_super(&mut self, _: &oxc_ast::ast::Super) {
                self.0 = true;
            }
            fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
                if super::super::early::is_direct_eval_call(call) {
                    self.0 = true;
                } else {
                    walk::walk_call_expression(self, call);
                }
            }
        }
        let mut finder = SuperFinder(false);
        for property in &value.properties {
            if let ObjectPropertyKind::ObjectProperty(property) = property
                && (property.method || property.kind != PropertyKind::Init)
            {
                finder.visit_expression(&property.value);
            }
        }
        finder.0
    }

    fn object_method(
        &mut self,
        value: &Expression<'_>,
        super_atom: Atom,
        source_span: Span,
    ) -> Register {
        let Expression::FunctionExpression(function) = value else {
            return self.expression(value);
        };
        let context = super::super::replay::ObjectMethodContext {
            property_span: source_span,
            home_atom: super_atom,
            scopes: self.capture_scopes(),
            parent: self.function_id,
            with_depth: self.with_depth,
            inherited_strict: self.strict,
        };
        let id = self
            .owner
            .compile_replayable_object_method(function, context);
        let dst = self.reg();
        self.emit(Op::MakeClosure, dst, 0, 0, id);
        dst
    }

    fn object_property_value(
        &mut self,
        value: &Expression<'_>,
        is_method: bool,
        super_atom: Option<Atom>,
        source_span: Span,
    ) -> Register {
        if is_method {
            self.object_method(
                value,
                super_atom.expect("object method has a home binding"),
                source_span,
            )
        } else {
            self.expression(value)
        }
    }

    fn define_accessor(&mut self, target: Register, key: Register, function: Register, kind: &str) {
        let mode = match kind {
            "get" => crate::bytecode::PropertyDefinitionMode::EnumerableGetter,
            "set" => crate::bytecode::PropertyDefinitionMode::EnumerableSetter,
            _ => unreachable!("object accessor kind"),
        };
        self.emit(Op::DefinePropertyRecord, function, target, key, mode.word());
    }

    fn object_spread(&mut self, target: Register, source: &Expression<'_>) {
        let source = self.expression(source);
        let exclusions = self.literal(Constant::Undefined);
        self.emit(Op::CopyDataProperties, target, source, exclusions, 0);
    }

    pub(super) fn computed_object_key(&mut self, key: &PropertyKey<'_>) -> Option<Register> {
        key.as_expression()
            .map(|expression| self.expression(expression))
    }
}
