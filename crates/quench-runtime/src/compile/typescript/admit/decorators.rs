//! Decorators, with TypeScript's `experimentalDecorators` meaning (what Angular, NestJS,
//! TypeORM, inversify and MobX code is written against), and `emitDecoratorMetadata`: the
//! declared types of a decorated member become `design:type`, `design:paramtypes` and
//! `design:returntype` metadata, which dependency injection reads. The declarations stay
//! the program's: the metadata is computed from the annotations left on their nodes.
//!
//! A decorated class `C` becomes `let C = class C { … }` followed by the decorations in
//! tsc's order (instance members, static members, then the class), each applied in place
//! with no helper function: decorators evaluate in source order and apply in reverse, a
//! member's returned descriptor is defined, and a class decorator's result replaces `C`.
//! Generated code holds no functions, so a later parse (replay, reparse) admits it the same.
//! The statements are built as AST nodes in `decorators/ast.rs`.

use super::*;

mod ast;
mod metadata;
mod types;

/// One decorated element: where it lives, its decorators, and its metadata.
struct Decoration<'a> {
    is_static: bool,
    /// The member's key; `None` for the class itself.
    key: Option<MemberKey>,
    /// A method or accessor (its descriptor is decorated), not a field.
    has_descriptor: bool,
    decorators: Vec<Expression<'a>>,
    parameters: Vec<(usize, Expression<'a>)>,
    metadata: Vec<(&'static str, Runtime)>,
}

/// A decorated member's key as its decoration passes it: the member's name, or the binding its
/// computed key was evaluated into, once, where the class evaluates it (tsc's `[_a = k]`).
enum MemberKey {
    Name(String),
    Computed(String),
}

/// The bindings a class's decorated computed keys are evaluated into, named after the class,
/// whose name is unique in its scope.
struct ComputedKeys {
    class: String,
    bindings: Vec<String>,
}

/// A metadata value: what it is at run time.
#[derive(Clone, PartialEq)]
enum Runtime {
    /// A global read by its name: `Number`, `Object`, `Array`.
    Global(&'static str),
    /// `void 0`.
    Void,
    /// A name that is a constructor if it is a function, else `Object`.
    Guarded(Reference),
    /// A qualified type name, whose root may be missing, else `Object`.
    Qualified(Reference),
    /// The parameter types of a method or constructor.
    Array(Vec<Runtime>),
}

/// A name read at run time, then the static members of a qualified type name.
#[derive(Clone, PartialEq)]
struct Reference {
    binding: Binding,
    members: Vec<String>,
}

/// A name in scope, or an import read through its module's namespace object.
#[derive(Clone, PartialEq)]
enum Binding {
    Name(String),
    This,
    /// `ns["name"]`: the imported name, read through a namespace import of its module.
    Imported {
        namespace: String,
        name: String,
    },
}

impl<'a> Admit<'a, '_> {
    /// A class declaration with decorators anywhere (class, members, parameters) as `let C =
    /// class C {}` and its decorations; `None` (the class unchanged) when it has none or one
    /// this admission leaves to the decorator check (private keys, no name), which
    /// gets the class back.
    pub(super) fn decorated_class(
        &mut self,
        mut class: ArenaBox<'a, Class<'a>>,
        span: Span,
        how: Export<'_>,
    ) -> Result<(String, Vec<Produced<'a>>), ArenaBox<'a, Class<'a>>> {
        let Some(name) = class.id.as_ref().map(|id| id.name.to_string()) else {
            return Err(class);
        };
        if !class_has_decorators(&class)
            || !class.body.body.iter().all(element_decorators_are_static)
        {
            return Err(class);
        }
        let (decorations, bindings) = self.decorations(&mut class, &name);
        class.r#type = ClassType::ClassExpression;
        let emit = ast::Emit::new(self.allocator, span);
        let mut statements = Vec::from_iter(emit.computed_key_bindings(&bindings));
        statements.push(emit.class_binding(&name, class, how));
        statements.extend(
            decorations
                .into_iter()
                .map(|decoration| emit.decoration(&name, decoration)),
        );
        if let Export::Namespace(namespace) = how {
            statements.push(emit.publish(namespace, &name));
        }
        Ok((
            name,
            statements
                .into_iter()
                .map(|statement| (statement, false))
                .collect(),
        ))
    }

    /// The class `name`'s decorations in tsc's order (instance members, static members, then the
    /// class), taken out of its nodes, and the bindings its decorated computed keys evaluate into.
    fn decorations(
        &mut self,
        class: &mut Class<'a>,
        name: &str,
    ) -> (Vec<Decoration<'a>>, Vec<String>) {
        let mut computed = ComputedKeys {
            class: name.to_owned(),
            bindings: Vec::new(),
        };
        let mut decorations = Vec::new();
        let mut constructor_parameters = Vec::new();
        let mut constructor_types = None;
        for element in class.body.body.iter_mut() {
            match element {
                ClassElement::MethodDefinition(method) if method.kind.is_constructor() => {
                    constructor_parameters = take_parameter_decorators(&mut method.value.params);
                    constructor_types = Some(self.parameter_types(&method.value.params));
                }
                element => decorations.extend(self.member_decoration(element, &mut computed)),
            }
        }
        // Stable: each kind keeps its source order.
        decorations.sort_by_key(|decoration| decoration.is_static);
        decorations.extend(Self::class_decoration(
            class,
            constructor_parameters,
            constructor_types,
        ));
        (decorations, computed.bindings)
    }

    /// A member's decoration, `None` for an undecorated member.
    fn member_decoration(
        &mut self,
        element: &mut ClassElement<'a>,
        computed: &mut ComputedKeys,
    ) -> Option<Decoration<'a>> {
        match element {
            ClassElement::MethodDefinition(method) => self.method_decoration(method, computed),
            ClassElement::PropertyDefinition(property) if !property.decorators.is_empty() => {
                Some(self.property_decoration(property, computed))
            }
            ClassElement::AccessorProperty(accessor) if !accessor.decorators.is_empty() => {
                Some(self.accessor_decoration(accessor, computed))
            }
            _ => None,
        }
    }

    /// The class's own decoration, when it has class decorators or constructor parameter
    /// decorators: the class's decorators, and the constructor's parameter decorators with the
    /// constructor's parameter types.
    fn class_decoration(
        class: &mut Class<'a>,
        constructor_parameters: Vec<(usize, Expression<'a>)>,
        constructor_types: Option<Runtime>,
    ) -> Option<Decoration<'a>> {
        let class_decorators: Vec<_> = class
            .decorators
            .drain(..)
            .map(|decorator| decorator.expression)
            .collect();
        if class_decorators.is_empty() && constructor_parameters.is_empty() {
            return None;
        }
        let types = constructor_types.unwrap_or_else(|| Runtime::Array(Vec::new()));
        Some(Decoration {
            is_static: true,
            key: None,
            has_descriptor: false,
            decorators: class_decorators,
            parameters: constructor_parameters,
            metadata: vec![("design:paramtypes", types)],
        })
    }

    /// A method's decoration: its decorators and its parameters' (none for a method with neither).
    fn method_decoration(
        &mut self,
        method: &mut MethodDefinition<'a>,
        computed: &mut ComputedKeys,
    ) -> Option<Decoration<'a>> {
        let parameters = take_parameter_decorators(&mut method.value.params);
        if method.decorators.is_empty() && parameters.is_empty() {
            return None;
        }
        let decorators = method
            .decorators
            .drain(..)
            .map(|decorator| decorator.expression)
            .collect();
        let metadata = self.method_metadata(method);
        Some(Decoration {
            is_static: method.r#static,
            key: Some(self.member_key(&mut method.key, computed)),
            has_descriptor: true,
            decorators,
            parameters,
            metadata,
        })
    }

    /// A decorated property's decoration: a field, so no descriptor, with its declared type.
    fn property_decoration(
        &mut self,
        property: &mut PropertyDefinition<'a>,
        computed: &mut ComputedKeys,
    ) -> Decoration<'a> {
        let decorators = property
            .decorators
            .drain(..)
            .map(|decorator| decorator.expression)
            .collect();
        let metadata = vec![(
            "design:type",
            self.serialize(
                property
                    .type_annotation
                    .as_deref()
                    .map(|t| &t.type_annotation),
                false,
            ),
        )];
        Decoration {
            is_static: property.r#static,
            key: Some(self.member_key(&mut property.key, computed)),
            has_descriptor: false,
            decorators,
            parameters: Vec::new(),
            metadata,
        }
    }

    /// A decorated accessor's decoration: its descriptor is decorated, with its declared type.
    fn accessor_decoration(
        &mut self,
        accessor: &mut AccessorProperty<'a>,
        computed: &mut ComputedKeys,
    ) -> Decoration<'a> {
        let decorators = accessor
            .decorators
            .drain(..)
            .map(|decorator| decorator.expression)
            .collect();
        let metadata = vec![(
            "design:type",
            self.serialize(
                accessor
                    .type_annotation
                    .as_deref()
                    .map(|t| &t.type_annotation),
                false,
            ),
        )];
        Decoration {
            is_static: accessor.r#static,
            key: Some(self.member_key(&mut accessor.key, computed)),
            has_descriptor: true,
            decorators,
            parameters: Vec::new(),
            metadata,
        }
    }

    /// A decorated member's key. A computed key becomes `[binding = key]` in place, so the class
    /// evaluates it once in its own order and the decoration reads the binding.
    fn member_key(&self, key: &mut PropertyKey<'a>, computed: &mut ComputedKeys) -> MemberKey {
        if let Some(name) = key.static_name() {
            return MemberKey::Name(name.to_string());
        }
        let binding = format!("$$quench_{}_k{}", computed.class, computed.bindings.len());
        let expression = key
            .as_expression_mut()
            .expect("a decorated key is a name or computed (`element_decorators_are_static`)");
        let value = expression.take_in(&self.allocator);
        let emit = ast::Emit::new(self.allocator, value.span());
        *expression = emit.assign_named(&binding, value);
        computed.bindings.push(binding.clone());
        MemberKey::Computed(binding)
    }

    pub(super) fn import_metadata_namespaces(&mut self, body: &mut ArenaVec<'a, Statement<'a>>) {
        if self.metadata_namespaces.is_empty() {
            return;
        }
        let imports = ast::metadata_imports(self.allocator, &self.metadata_namespaces);
        let rest = std::mem::replace(body, ArenaVec::new_in(&self.allocator));
        body.extend(imports);
        body.extend(rest);
    }
}

/// A constructor-or-`Object` metadata value of a global name.
fn guarded(name: &str) -> Runtime {
    Runtime::Guarded(Reference {
        binding: Binding::Name(name.to_owned()),
        members: Vec::new(),
    })
}

fn class_has_decorators(class: &Class<'_>) -> bool {
    !class.decorators.is_empty()
        || class.body.body.iter().any(|element| match element {
            ClassElement::MethodDefinition(method) => {
                !method.decorators.is_empty()
                    || method
                        .value
                        .params
                        .items
                        .iter()
                        .any(|item| !item.decorators.is_empty())
            }
            ClassElement::PropertyDefinition(property) => !property.decorators.is_empty(),
            ClassElement::AccessorProperty(accessor) => !accessor.decorators.is_empty(),
            _ => false,
        })
}

/// A decorated element's key is a name, literal or computed key (a private one stays for the
/// decorator check).
fn element_decorators_are_static(element: &ClassElement<'_>) -> bool {
    let (decorated, key) = match element {
        ClassElement::MethodDefinition(method) => (
            !method.kind.is_constructor()
                && (!method.decorators.is_empty()
                    || method
                        .value
                        .params
                        .items
                        .iter()
                        .any(|item| !item.decorators.is_empty())),
            &method.key,
        ),
        ClassElement::PropertyDefinition(property) => {
            (!property.decorators.is_empty(), &property.key)
        }
        ClassElement::AccessorProperty(accessor) => {
            (!accessor.decorators.is_empty(), &accessor.key)
        }
        _ => return true,
    };
    !decorated || !key.is_private_identifier()
}

fn take_parameter_decorators<'a>(
    params: &mut FormalParameters<'a>,
) -> Vec<(usize, Expression<'a>)> {
    let mut decorators = Vec::new();
    for (index, parameter) in params.items.iter_mut().enumerate() {
        decorators.extend(
            parameter
                .decorators
                .drain(..)
                .map(|decorator| (index, decorator.expression)),
        );
    }
    decorators
}

/// The value import bindings of `program` by local name: source, and imported name (`None`
/// for a namespace import).
pub(super) fn import_bindings(
    program: &Program<'_>,
) -> FxHashMap<String, (String, Option<String>)> {
    let mut bindings = FxHashMap::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            let imported = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier)
                    if specifier.import_kind.is_type() =>
                {
                    continue;
                }
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    Some(specifier.imported.name().to_string())
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => Some("default".to_owned()),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => None,
            };
            bindings.insert(
                specifier.local().name.to_string(),
                (import.source.value.to_string(), imported),
            );
        }
    }
    bindings
}
