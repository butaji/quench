use super::*;

impl FunctionCompiler<'_, '_> {
    /// Defines one non-static element of the class on its prototype or the class itself.
    pub(super) fn define_element(
        &mut self,
        element: &ClassElement<'_>,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
        prototype: Register,
    ) {
        match element {
            ClassElement::AccessorProperty(accessor) => {
                self.define_accessor_property(accessor, ctx, class_value, prototype);
            }
            ClassElement::MethodDefinition(method) => {
                self.define_method_element(element, method, ctx, class_value, prototype);
            }
            _ => {
                if !matches!(
                    element,
                    ClassElement::PropertyDefinition(_) | ClassElement::StaticBlock(_)
                ) {
                    self.owner
                        .reject(element.span(), "class element is unsupported");
                }
            }
        }
    }

    pub(super) fn define_accessor_property(
        &mut self,
        accessor: &AccessorProperty<'_>,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
        prototype: Register,
    ) {
        let Some((computed_key, name_text)) = self.accessor_keys(accessor) else {
            return;
        };
        let Some((getter_id, setter_id)) = self.owner.compile_auto_accessor_methods(
            accessor,
            ctx.scopes,
            Some(self.function_id),
            ctx.homes.class,
            self.with_depth,
        ) else {
            return;
        };
        let target = if accessor.r#static {
            class_value
        } else {
            prototype
        };
        let halves = [
            (
                getter_id,
                "get",
                crate::bytecode::FUNCTION_NAME_PREFIX_GETTER,
            ),
            (
                setter_id,
                "set",
                crate::bytecode::FUNCTION_NAME_PREFIX_SETTER,
            ),
        ];
        for half in halves {
            self.define_accessor_half(accessor, (target, computed_key), name_text.as_deref(), half);
        }
    }

    /// Defines one half (getter or setter) of an auto accessor, named by its kind.
    fn define_accessor_half(
        &mut self,
        accessor: &AccessorProperty<'_>,
        (target, computed_key): (Register, Option<Register>),
        name_text: Option<&str>,
        (function_id, kind, prefix): (u32, &str, u32),
    ) {
        let function = self.reg();
        self.emit(
            CLOSURE_MAKER,
            function,
            Register::from_raw(0),
            Register::from_raw(0),
            function_id,
        );
        if let Some(key) = computed_key {
            self.emit(
                FUNCTION_NAME_KEY_SET,
                function,
                key,
                Register::from_raw(0),
                prefix,
            );
        } else if let Some(name) = name_text {
            let visible_name = accessor_visible_name(&accessor.key, name);
            let atom = self.owner.atom(&format!("{kind} {visible_name}"));
            self.emit_function_name(function, atom);
        }
        self.define_class_accessor(target, function, computed_key, name_text, kind);
    }

    /// An accessor's computed key register, or else its name text; `None` when its key is
    /// unsupported.
    fn accessor_keys(
        &mut self,
        accessor: &AccessorProperty<'_>,
    ) -> Option<(Option<Register>, Option<String>)> {
        let computed_key = if accessor.computed {
            Some(self.load_name(&computed_field_key_name(accessor.span.start)))
        } else {
            self.unit_key(&accessor.key)
        };
        let name_text = match computed_key {
            Some(_) => None,
            None => match class_field_storage_name(self.owner, &accessor.key) {
                Some(name) => Some(name),
                None => {
                    self.owner
                        .reject(accessor.span, "class accessor key is unsupported");
                    return None;
                }
            },
        };
        Some((computed_key, name_text))
    }

    pub(super) fn define_method_element(
        &mut self,
        element: &ClassElement<'_>,
        method: &MethodDefinition<'_>,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
        prototype: Register,
    ) {
        if method.kind == MethodDefinitionKind::Constructor {
            return;
        }
        let Some((computed_key, name_text)) = self.method_keys(method) else {
            return;
        };
        let target = if method.r#static {
            class_value
        } else {
            prototype
        };
        let home_atom = ctx.method_home_atoms[&method.span.start];
        self.store_atom(home_atom, target);
        let function = self.method_closure(element, method, ctx, home_atom);
        self.define_method_slot(
            method,
            (target, function),
            (computed_key, name_text.as_deref()),
        );
    }

    /// Defines a compiled method on its target, as a method or as a getter or setter.
    fn define_method_slot(
        &mut self,
        method: &MethodDefinition<'_>,
        (target, function): (Register, Register),
        (computed_key, name_text): (Option<Register>, Option<&str>),
    ) {
        let accessor = match method.kind {
            MethodDefinitionKind::Get => "get",
            MethodDefinitionKind::Set => "set",
            _ => {
                self.define_class_method(target, function, computed_key, name_text);
                return;
            }
        };
        if let Some(key) = computed_key {
            self.emit(
                FUNCTION_NAME_KEY_SET,
                function,
                key,
                Register::from_raw(0),
                accessor_name_prefix(accessor),
            );
        }
        self.define_class_accessor(target, function, computed_key, name_text, accessor);
    }

    /// The register holding the closure of a class method, compiled as a replayable function.
    fn method_closure(
        &mut self,
        element: &ClassElement<'_>,
        method: &MethodDefinition<'_>,
        ctx: &ClassCtx<'_, '_, '_>,
        home_atom: Atom,
    ) -> Register {
        let function_id = self.owner.compile_replayable_class_method(
            method,
            replay::ClassMethodContext {
                element_span: element.span(),
                home_atom,
                scopes: ctx.scopes.clone(),
                parent: Some(self.function_id),
                with_depth: self.with_depth,
            },
        );
        let function = self.reg();
        self.emit(
            CLOSURE_MAKER,
            function,
            Register::from_raw(0),
            Register::from_raw(0),
            function_id,
        );
        function
    }

    /// A method's computed key register, or else its name text; `None` when its key is
    /// unsupported.
    fn method_keys(
        &mut self,
        method: &MethodDefinition<'_>,
    ) -> Option<(Option<Register>, Option<String>)> {
        let computed_key = if method.computed {
            Some(self.load_name(&computed_field_key_name(method.span.start)))
        } else {
            self.unit_key(&method.key)
        };
        let name_text = match computed_key {
            Some(_) => None,
            None => Some(self.method_key_text(method)?),
        };
        Some((computed_key, name_text))
    }

    /// The name a statically keyed method is defined under, rejecting an unsupported key.
    pub(super) fn method_key_text(&mut self, method: &MethodDefinition<'_>) -> Option<String> {
        let Some(name) = class_method_name(&method.key) else {
            self.owner
                .reject(method.span, "class method key is unsupported");
            return None;
        };
        Some(
            if let PropertyKey::PrivateIdentifier(identifier) = &method.key {
                self.owner.private_name_text(identifier.span)
            } else {
                name
            },
        )
    }

    /// Defines the static fields and static blocks, in element order, on the class itself.
    pub(super) fn define_static_elements(
        &mut self,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
    ) {
        let temporaries = self.regs.next_reg; // An element's temporaries die once it is defined.
        for element in &ctx.class.body.body {
            self.regs.next_reg = temporaries;
            match element {
                ClassElement::PropertyDefinition(_) | ClassElement::AccessorProperty(_) => {
                    self.define_static_field(element, class_value);
                }
                ClassElement::StaticBlock(block) => {
                    self.define_static_block(block, ctx, class_value);
                }
                _ => {}
            }
        }
    }

    pub(super) fn define_static_field(
        &mut self,
        element: &ClassElement<'_>,
        class_value: Register,
    ) {
        let field = match element {
            ClassElement::PropertyDefinition(field) if field.r#static => {
                ClassField::Property(field)
            }
            ClassElement::AccessorProperty(accessor) if accessor.r#static => {
                let backing = self.owner.private_name_atom(accessor.span);
                ClassField::AutoAccessor { accessor, backing }
            }
            _ => return,
        };
        let span = class_field_span(field);
        let Some((computed_key, name)) = self.static_field_keys(field, span) else {
            return;
        };
        let value = self.static_field_value(field, class_value);
        self.set_class_field_function_name(field, value);
        // A static field is defined on the constructor, as instance fields are on the receiver.
        self.define_field_element(
            field,
            name,
            computed_key,
            value,
            class_value,
            class_value,
            None,
            &mut None,
        );
    }

    /// A static field's computed key register and name; `None` when its key is unsupported.
    fn static_field_keys(
        &mut self,
        field: ClassField<'_>,
        span: Span,
    ) -> Option<(Option<Register>, Option<Atom>)> {
        let key = class_field_key(field);
        let computed_key = if class_field_computed(field) {
            Some(self.load_name(&computed_field_key_name(span.start)))
        } else {
            self.unit_key(key)
        };
        if let ClassField::AutoAccessor { backing, .. } = field {
            return Some((computed_key, Some(backing)));
        }
        if computed_key.is_some() {
            return Some((computed_key, None));
        }
        let Some(name) = class_field_storage_name(self.owner, key) else {
            self.owner.reject(span, CLASS_FIELD_KEY_UNSUPPORTED);
            return None;
        };
        Some((None, Some(self.owner.atom(&name))))
    }

    /// A static field's value: its constant, the result of its initializer, or `undefined`.
    pub(super) fn static_field_value(
        &mut self,
        field: ClassField<'_>,
        class_value: Register,
    ) -> Register {
        if let Some(constant) = class_field_constant(field) {
            self.literal(constant)
        } else if class_field_value(field).is_some() {
            let atom = self
                .owner
                .atom(&class_field_initializer_name(class_field_span(field).start));
            let callee = self.load_atom(atom);
            let value = self.reg();
            self.emit(CALL_INVOKE, value, callee, class_value, 0);
            value
        } else {
            self.literal(Constant::Undefined)
        }
    }

    pub(super) fn define_static_block(
        &mut self,
        block: &StaticBlock<'_>,
        ctx: &ClassCtx<'_, '_, '_>,
        class_value: Register,
    ) {
        let function_id = self.owner.compile_class_static_block(
            block,
            ctx.scopes,
            Some(self.function_id),
            ctx.homes.class,
            self.with_depth,
        );
        let function = self.reg();
        self.emit(
            CLOSURE_MAKER,
            function,
            Register::from_raw(0),
            Register::from_raw(0),
            function_id,
        );
        let result = self.reg();
        self.emit(CALL_INVOKE, result, function, class_value, 0);
    }
}

/// The name a getter or setter is given: its own `get`/`set`, then its key's text.
fn accessor_visible_name(key: &PropertyKey<'_>, name: &str) -> String {
    match key {
        PropertyKey::PrivateIdentifier(identifier) => format!("#{}", identifier.name),
        _ => name.to_owned(),
    }
}

/// The function-name prefix of a getter or setter, none for a plain method.
fn accessor_name_prefix(accessor: &str) -> u32 {
    match accessor {
        "get" => crate::bytecode::FUNCTION_NAME_PREFIX_GETTER,
        "set" => crate::bytecode::FUNCTION_NAME_PREFIX_SETTER,
        _ => crate::bytecode::FUNCTION_NAME_PREFIX_NONE,
    }
}
