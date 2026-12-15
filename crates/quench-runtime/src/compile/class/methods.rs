use super::*;

/// The source capacity an auto accessor's generated class is allocated with, per source byte.
const AUTO_ACCESSOR_ARENA_BYTES_PER_SOURCE_BYTE: usize = 6;
/// An auto accessor lowers to exactly a getter and a setter.
const AUTO_ACCESSOR_METHOD_COUNT: usize = 2;

impl Compiler<'_> {
    /// The source of the generated class that holds an auto accessor's backing field, placed
    /// past the module text so its offsets never overlap it.
    fn auto_accessor_source(&self) -> String {
        let prefix = " ".repeat(self.text.len().saturating_add(1));
        format!(
            "{prefix}class __AutoAccessor {{ #backing; get __get() {{ return this.#backing; }} set __set(value) {{ this.#backing = value; }} }}"
        )
    }

    /// The getter and setter of an auto accessor, compiled from a generated class that holds
    /// its backing private field, or `None` after a rejection.
    pub(super) fn compile_auto_accessor_methods(
        &mut self,
        accessor: &AccessorProperty<'_>,
        scopes: &super::capture_scope::ScopeChain,
        parent: Option<u32>,
        home_atom: Atom,
        with_depth: u16,
    ) -> Option<(u32, u32)> {
        let backing_id = self.private_name_ids[&(accessor.span.start, accessor.span.end)];
        let source = self.auto_accessor_source();
        let allocator = Allocator::with_capacity(
            source
                .len()
                .saturating_mul(AUTO_ACCESSOR_ARENA_BYTES_PER_SOURCE_BYTE),
        );
        let parsed = self.parse_accessor_source(accessor, &allocator, &source)?;
        let semantic = oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program);
        self.register_accessor_private_names(&semantic.semantic, backing_id);
        let Some(class) = accessor_class(&parsed.program) else {
            self.reject(accessor.span, "auto-accessor lowering produced no class");
            return None;
        };
        let methods = get_and_set_methods(class);
        if methods.len() != AUTO_ACCESSOR_METHOD_COUNT || !semantic.diagnostics.is_empty() {
            self.reject(accessor.span, "auto-accessor method lowering is invalid");
            return None;
        }
        let getter = self.compile_class_method(
            methods[0], None, scopes, parent, None, None, false, home_atom, with_depth,
        );
        let setter = self.compile_class_method(
            methods[1], None, scopes, parent, None, None, false, home_atom, with_depth,
        );
        self.clear_generated_names([getter, setter]);
        Some((getter, setter))
    }

    /// Clears the names the parser gave the generated accessors: the actual property key owns
    /// the accessor's name, including computed and private keys.
    fn clear_generated_names(&mut self, accessors: [u32; 2]) {
        for accessor in accessors {
            if let Some(accessor) = self.functions.get_mut(accessor) {
                accessor.name = None;
            }
        }
    }

    /// Parses an auto accessor's generated class, or rejects when it does not parse.
    fn parse_accessor_source<'a>(
        &mut self,
        accessor: &AccessorProperty<'_>,
        allocator: &'a Allocator,
        source: &'a str,
    ) -> Option<oxc_parser::ParserReturn<'a>> {
        let parsed = Parser::new(allocator, source, SourceType::script()).parse();
        if parsed.stack_exhausted {
            self.errors.push(Diagnostic::stack_exhausted(self.source));
            return None;
        }
        if !parsed.diagnostics.is_empty() {
            self.reject(accessor.span, "could not lower class auto-accessor methods");
            return None;
        }
        Some(parsed)
    }

    /// Gives the generated class's private names the accessor's backing field.
    fn register_accessor_private_names(
        &mut self,
        semantic: &oxc_semantic::Semantic<'_>,
        backing_id: u32,
    ) {
        for span in private_name_ids(semantic).keys() {
            self.private_name_ids.insert(*span, backing_id);
            self.names.private_name_labels.insert(*span, String::new());
        }
    }

    pub(in crate::compile) fn compile_class_method(
        &mut self,
        method: &MethodDefinition<'_>,
        source_span: Option<Span>,
        scopes: &super::capture_scope::ScopeChain,
        parent: Option<u32>,
        instance_fields: Option<&[ClassField<'_>]>,
        instance_private_methods: Option<&[Atom]>,
        derived_constructor: bool,
        home_atom: Atom,
        with_depth: u16,
    ) -> u32 {
        if lazy_bodies::is_released_method(method) {
            return self.compile_released_class_method(
                method,
                (source_span, scopes, parent, home_atom, with_depth),
            );
        }
        let params = FunctionCompiler::params_from_formals(&method.value.params, self);
        let body = method_statements(method);
        let name = class_method_function_name(method);
        let fields = (instance_fields, instance_private_methods);
        let options = self.method_options(
            method,
            source_span,
            derived_constructor,
            fields,
            home_atom,
            with_depth,
        );
        self.compile_function(
            name.as_deref(),
            &params,
            FunctionBody::Statements(body),
            scopes,
            parent,
            options,
        )
    }

    /// Compiles a class method whose body was released, from its stand-in's place.
    fn compile_released_class_method(
        &mut self,
        method: &MethodDefinition<'_>,
        (source_span, scopes, parent, home_atom, with_depth): (
            Option<Span>,
            &super::capture_scope::ScopeChain,
            Option<u32>,
            Atom,
            u16,
        ),
    ) -> u32 {
        let place = lazy_bodies::MethodPlace {
            source_span,
            scopes,
            parent,
            home_atom,
            with_depth,
        };
        self.compile_released_method(method, place)
    }

    /// The options a class method's function compiles with.
    fn method_options<'a>(
        &self,
        method: &'a MethodDefinition<'a>,
        source_span: Option<Span>,
        derived_constructor: bool,
        (instance_fields, instance_private_methods): (
            Option<&'a [ClassField<'a>]>,
            Option<&'a [Atom]>,
        ),
        home_atom: Atom,
        with_depth: u16,
    ) -> FunctionOptions<'a> {
        let kind = if method.kind == MethodDefinitionKind::Constructor {
            FunctionKind::Constructor(if derived_constructor {
                Heritage::Derived
            } else {
                Heritage::Base
            })
        } else {
            FunctionKind::Method(Body::of(method.value.r#async, method.value.generator))
        };
        FunctionOptions {
            defaults: Some(&method.value.params),
            source_span: self.method_source_span(source_span, method),
            kind,
            instance_fields,
            instance_private_methods,
            super_static: method.r#static,
            super_home: true,
            super_home_atom: Some(home_atom),
            with_depth,
            strictness: Strictness::Strict,
            ..FunctionOptions::default()
        }
    }

    /// The source span of a method's function: its text from the element's span start to its key.
    fn method_source_span(
        &self,
        source_span: Option<Span>,
        method: &MethodDefinition<'_>,
    ) -> Option<crate::bytecode::SourceSpan> {
        source_span.and_then(|span| {
            class_method_source_span(self.text, span, method.key.span().start)
                .and_then(|span| self.source_span(span))
        })
    }

    pub(super) fn compile_class_static_block(
        &mut self,
        block: &StaticBlock<'_>,
        scopes: &super::capture_scope::ScopeChain,
        parent: Option<u32>,
        home_atom: Atom,
        with_depth: u16,
    ) -> u32 {
        self.compile_function(
            None,
            &[],
            FunctionBody::Statements(&block.body),
            scopes,
            parent,
            FunctionOptions {
                kind: FunctionKind::ClassInitializer,
                super_static: true,
                super_home: true,
                super_home_atom: Some(home_atom),
                with_depth,
                strictness: Strictness::Strict,
                ..FunctionOptions::default()
            },
        )
    }
}

/// The class a generated auto-accessor program declares.
fn accessor_class<'p, 'a>(program: &'p Program<'a>) -> Option<&'p Class<'a>> {
    match program.body.first()? {
        Statement::ClassDeclaration(class) => Some(class),
        _ => None,
    }
}

/// The getter and setter methods of a class, in element order.
fn get_and_set_methods<'p, 'a>(class: &'p Class<'a>) -> Vec<&'p MethodDefinition<'a>> {
    class
        .body
        .body
        .iter()
        .filter_map(|element| match element {
            ClassElement::MethodDefinition(method)
                if matches!(
                    method.kind,
                    MethodDefinitionKind::Get | MethodDefinitionKind::Set
                ) =>
            {
                Some(method.as_ref())
            }
            _ => None,
        })
        .collect()
}
