use super::*;

impl<'a> Admit<'a, '_> {
    pub(super) fn parameter_types(&mut self, params: &FormalParameters<'a>) -> Runtime {
        let types = params
            .items
            .iter()
            .map(|item| {
                self.serialize(
                    item.type_annotation.as_deref().map(|t| &t.type_annotation),
                    false,
                )
            })
            .collect();
        Runtime::Array(types)
    }

    /// tsc's runtime serialization of a declared type: the constructor a value of it has,
    /// `Object` where none is known, `void 0` for no value (and an unannotated return).
    pub(super) fn serialize(&mut self, ty: Option<&TSType<'a>>, is_return: bool) -> Runtime {
        let Some(ty) = ty else {
            return if is_return {
                Runtime::Void
            } else {
                Runtime::Global("Object")
            };
        };
        if let Some(runtime) = keyword_runtime(ty) {
            return runtime;
        }
        match ty {
            TSType::TSLiteralType(literal) => literal_runtime(&literal.literal),
            TSType::TSParenthesizedType(inner) => {
                self.serialize(Some(&inner.type_annotation), is_return)
            }
            TSType::TSTypeOperatorType(operator)
                if operator.operator == TSTypeOperatorOperator::Readonly =>
            {
                self.serialize(Some(&operator.type_annotation), is_return)
            }
            TSType::TSUnionType(union) => self.union_runtime(&union.types, is_return),
            TSType::TSTypeReference(reference) => self.reference(&reference.type_name),
            _ => Runtime::Global("Object"),
        }
    }

    /// The runtime of a union: the one serialization its members share (null, undefined and never
    /// aside), `Object` when they disagree, `void 0` when none is left.
    pub(super) fn union_runtime(&mut self, members: &[TSType<'a>], is_return: bool) -> Runtime {
        let mut serialized: Option<Runtime> = None;
        for member in members {
            if matches!(
                member,
                TSType::TSNullKeyword(_)
                    | TSType::TSUndefinedKeyword(_)
                    | TSType::TSNeverKeyword(_)
            ) {
                continue;
            }
            let runtime = self.serialize(Some(member), is_return);
            match &serialized {
                None => serialized = Some(runtime),
                Some(previous) if *previous == runtime => {}
                Some(_) => return Runtime::Global("Object"),
            }
        }
        serialized.unwrap_or(Runtime::Void)
    }

    /// A named type at run time: the value of its name when that is a constructor (a class,
    /// an imported class), else `Object` (an interface, an alias, a missing binding).
    pub(super) fn reference(&mut self, name: &TSTypeName<'a>) -> Runtime {
        match name {
            TSTypeName::IdentifierReference(identifier) => match identifier.name.as_str() {
                name if self.type_names.contains(name) => Runtime::Global("Object"),
                name if self.imports.contains_key(name) => {
                    let binding = self.metadata_binding(name);
                    Runtime::Guarded(Reference {
                        binding,
                        members: Vec::new(),
                    })
                }
                "Array" | "ReadonlyArray" => Runtime::Global("Array"),
                "Promise" | "PromiseLike" => guarded("Promise"),
                name => guarded(name),
            },
            TSTypeName::QualifiedName(qualified) => Runtime::Qualified(self.qualified(qualified)),
            TSTypeName::ThisExpression(_) => Runtime::Global("Object"),
        }
    }

    /// `A.B.C` as its leftmost name (or `this`) and the members after it.
    pub(super) fn qualified(&mut self, name: &TSQualifiedName<'a>) -> Reference {
        let mut members = vec![name.right.name.to_string()];
        let mut left = &name.left;
        let binding = loop {
            match left {
                TSTypeName::QualifiedName(inner) => {
                    members.push(inner.right.name.to_string());
                    left = &inner.left;
                }
                TSTypeName::IdentifierReference(identifier) => {
                    break self.metadata_binding(identifier.name.as_str());
                }
                TSTypeName::ThisExpression(_) => break Binding::This,
            }
        };
        members.reverse();
        Reference { binding, members }
    }

    /// The run-time binding of `name` for metadata: an imported binding through a namespace
    /// import of its module (a missing export reads `undefined`), else the name.
    pub(super) fn metadata_binding(&mut self, name: &str) -> Binding {
        let Some((source, imported)) = self.imports.get(name).cloned() else {
            return Binding::Name(name.to_owned());
        };
        let Some(imported) = imported else {
            return Binding::Name(name.to_owned());
        };
        let namespace = match self
            .metadata_namespaces
            .iter()
            .find(|(known, _)| *known == source)
        {
            Some((_, namespace)) => namespace.clone(),
            None => {
                let namespace = format!("$$quench_metadata_{}", self.metadata_namespaces.len());
                self.metadata_namespaces.push((source, namespace.clone()));
                namespace
            }
        };
        Binding::Imported {
            namespace,
            name: imported,
        }
    }
}

/// The runtime constructor of a literal type.
pub(super) fn literal_runtime(literal: &TSLiteral<'_>) -> Runtime {
    match literal {
        TSLiteral::NumericLiteral(_) => Runtime::Global("Number"),
        TSLiteral::StringLiteral(_) | TSLiteral::TemplateLiteral(_) => Runtime::Global("String"),
        TSLiteral::BooleanLiteral(_) => Runtime::Global("Boolean"),
        TSLiteral::BigIntLiteral(_) => guarded("BigInt"),
        TSLiteral::UnaryExpression(_) => Runtime::Global("Number"),
    }
}

/// The runtime constructor of a keyword type, a function or an array type.
pub(super) fn keyword_runtime(ty: &TSType<'_>) -> Option<Runtime> {
    Some(match ty {
        TSType::TSNumberKeyword(_) => Runtime::Global("Number"),
        TSType::TSStringKeyword(_) | TSType::TSTemplateLiteralType(_) => Runtime::Global("String"),
        TSType::TSBooleanKeyword(_) => Runtime::Global("Boolean"),
        TSType::TSBigIntKeyword(_) => guarded("BigInt"),
        TSType::TSSymbolKeyword(_) => guarded("Symbol"),
        TSType::TSVoidKeyword(_)
        | TSType::TSUndefinedKeyword(_)
        | TSType::TSNullKeyword(_)
        | TSType::TSNeverKeyword(_) => Runtime::Void,
        TSType::TSArrayType(_) | TSType::TSTupleType(_) => Runtime::Global("Array"),
        TSType::TSFunctionType(_) | TSType::TSConstructorType(_) => Runtime::Global("Function"),
        _ => return None,
    })
}
