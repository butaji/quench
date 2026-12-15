use super::*;

impl FunctionCompiler<'_, '_> {
    /// Compiles the class's constructor and, for a derived class with instance members, the
    /// initializer installed on it, returning the constructor's function id.
    pub(super) fn compile_constructors(
        &mut self,
        members: &ClassMembers<'_, '_>,
        ctx: &ClassCtx<'_, '_, '_>,
    ) -> u32 {
        let constructor_id = self.compile_class_constructor(
            members.constructor,
            ctx,
            &members.instance_fields,
            &members.instance_private_methods,
        );
        self.compile_instance_initializer(
            ctx,
            &members.instance_fields,
            &members.instance_private_methods,
            constructor_id,
        );
        constructor_id
    }

    pub(super) fn compile_field_initializers(
        &mut self,
        fields: &[ClassField<'_>],
        ctx: &ClassCtx<'_, '_, '_>,
    ) {
        for field in fields {
            let Some(expression) = class_field_initializer(*field) else {
                continue;
            };
            let static_field = class_field_static(*field);
            let options = self.field_initializer_options(static_field, ctx);
            let id = self.owner.compile_function(
                None,
                &[],
                FunctionBody::Expression(expression),
                ctx.scopes,
                Some(self.function_id),
                options,
            );
            self.store_field_initializer(*field, id);
        }
    }

    /// The options of a field's initializer function: a class initializer whose `super` is the
    /// class (static) or its constructor's home, and which is strict.
    fn field_initializer_options(
        &self,
        static_field: bool,
        ctx: &ClassCtx<'_, '_, '_>,
    ) -> FunctionOptions<'static> {
        FunctionOptions {
            kind: FunctionKind::ClassInitializer,
            prototype_unobservable: false,
            super_home: true,
            super_home_atom: Some(if static_field {
                ctx.homes.class
            } else {
                ctx.homes.constructor
            }),
            super_static: static_field,
            strictness: Strictness::Strict,
            with_depth: self.with_depth,
            ..FunctionOptions::default()
        }
    }

    /// Makes the closure of the field's initializer function `id` and stores it under the field's
    /// hidden name.
    fn store_field_initializer(&mut self, field: ClassField<'_>, id: u32) {
        let initializer = self.reg();
        self.emit(
            CLOSURE_MAKER,
            initializer,
            Register::from_raw(0),
            Register::from_raw(0),
            id,
        );
        let atom = self.owner.atom(&class_field_initializer_name(
            class_field_span(field).start,
        ));
        self.store_atom(atom, initializer);
    }

    /// Compiles the class's constructor: its own method, or an implicit one.
    fn compile_class_constructor(
        &mut self,
        constructor: Option<(&MethodDefinition<'_>, Span)>,
        ctx: &ClassCtx<'_, '_, '_>,
        instance_fields: &[ClassField<'_>],
        instance_private_methods: &[Atom],
    ) -> u32 {
        match constructor {
            Some((method, source_span)) => self.owner.compile_class_method(
                method,
                Some(source_span),
                ctx.scopes,
                Some(self.function_id),
                (!ctx.derived).then_some(instance_fields),
                (!ctx.derived).then_some(instance_private_methods),
                ctx.derived,
                ctx.method_home_atoms[&method.span.start],
                self.with_depth,
            ),
            None => {
                self.compile_implicit_constructor(ctx, instance_fields, instance_private_methods)
            }
        }
    }

    fn compile_implicit_constructor(
        &mut self,
        ctx: &ClassCtx<'_, '_, '_>,
        instance_fields: &[ClassField<'_>],
        instance_private_methods: &[Atom],
    ) -> u32 {
        let params = if ctx.derived {
            vec!["\0quench:derived-args".to_owned()]
        } else {
            vec![]
        };
        let options = FunctionOptions {
            source_span: self.owner.source_span(ctx.class.span),
            kind: FunctionKind::Constructor(if ctx.derived {
                Heritage::Derived
            } else {
                Heritage::Base
            }),
            instance_fields: Some(instance_fields),
            instance_private_methods: Some(instance_private_methods),
            super_home: true,
            super_home_atom: Some(ctx.homes.constructor),
            rest_override: ctx.derived,
            implicit_body: ctx.derived.then_some(first_call::ImplicitBody::Super),
            with_depth: self.with_depth,
            strictness: Strictness::Strict,
            ..FunctionOptions::default()
        };
        self.owner.compile_function(
            None,
            &params,
            FunctionBody::Statements(&[]),
            ctx.scopes,
            Some(self.function_id),
            options,
        )
    }

    /// The initializer of a derived class's instance fields and private methods, installed on
    /// its constructor when it has any.
    pub(super) fn compile_instance_initializer(
        &mut self,
        ctx: &ClassCtx<'_, '_, '_>,
        instance_fields: &[ClassField<'_>],
        instance_private_methods: &[Atom],
        constructor_id: u32,
    ) {
        if !ctx.derived || (instance_fields.is_empty() && instance_private_methods.is_empty()) {
            return;
        }
        let initializer = self.owner.compile_function(
            None,
            &[],
            FunctionBody::Statements(&[]),
            ctx.scopes,
            Some(self.function_id),
            FunctionOptions {
                instance_fields: Some(instance_fields),
                instance_private_methods: Some(instance_private_methods),
                kind: FunctionKind::ClassInitializer,
                prototype_unobservable: false,
                super_home: true,
                super_home_atom: Some(ctx.homes.constructor),
                strictness: Strictness::Strict,
                with_depth: self.with_depth,
                ..FunctionOptions::default()
            },
        );
        // A replay of the function enclosing the class finds the constructor as the load
        // left it.
        if let Some(constructor) = self.owner.functions.get_mut(constructor_id) {
            constructor.set_instance_initializer(initializer);
        }
    }
}
