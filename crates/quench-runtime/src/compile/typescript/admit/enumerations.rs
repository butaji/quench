//! Enum declarations of the admitted program: each member's value, folded where it is constant.

use super::*;

impl<'a> Admit<'a, '_> {
    /// An enum: one object literal with fixed keys when every member folds (a stable
    /// shape, member reads are field reads), else tsc's member-by-member emit.
    pub(super) fn enumeration(
        &mut self,
        mut enumeration: ArenaBox<'a, TSEnumDeclaration<'a>>,
        how: Export<'_>,
        seen: &mut FxHashSet<String>,
    ) -> Vec<Produced<'a>> {
        let name = enumeration.id.name.to_string();
        let first = seen.insert(name.clone());
        let (members, values) = self.enum_members(&mut enumeration, &name);
        let constants = constant_members(&members);
        self.declarations.enum_constants.extend(
            constants
                .into_iter()
                .map(|(member, value)| (Box::from(name.as_str()), Box::from(member), value)),
        );
        self.declare(DeclaredKind::Enum, Some(&name), enumeration.span);
        if self.inlined(enumeration.r#const, &name, &members) {
            self.record_const_enum(&name, &members);
        }
        let statements = enum_ast::statements(
            self.allocator,
            &name,
            &members,
            values,
            first,
            how,
            self.lexical,
            enumeration.span,
        );
        statements
            .into_iter()
            .map(|statement| (statement, false))
            .collect()
    }

    /// Each member's value: folded, or a placeholder for its initializer with earlier
    /// members qualified (`A` → `E["A"]`).
    fn enum_members(
        &self,
        enumeration: &mut TSEnumDeclaration<'a>,
        enum_name: &str,
    ) -> (Vec<(String, Member)>, Vec<Expression<'a>>) {
        let mut known: FxHashMap<String, Value> = FxHashMap::default();
        let mut names: Vec<String> = Vec::new();
        let mut members = Vec::new();
        let mut values = Vec::new();
        let mut previous: Option<(String, Option<f64>)> = None;
        for member in enumeration.body.members.iter_mut() {
            let Some(name) = enums::member_name(&member.id) else {
                continue;
            };
            let value = self.member_value(
                &mut member.initializer,
                &previous,
                enum_name,
                &known,
                &names,
                &mut values,
            );
            let number = match &value {
                Member::Constant(Value::Number(number)) => Some(*number),
                _ => None,
            };
            if let Member::Constant(constant) = &value {
                known.insert(name.clone(), constant.clone());
            }
            previous = Some((name.clone(), number));
            names.push(name.clone());
            members.push((name, value));
        }
        (members, values)
    }

    /// One member's value: folded when its initializer is constant, else a placeholder for the
    /// initializer (pushed to `values`) with earlier members qualified; an implicit member counts
    /// on from the one before it.
    fn member_value(
        &self,
        initializer: &mut Option<Expression<'a>>,
        previous: &Option<(String, Option<f64>)>,
        enum_name: &str,
        known: &FxHashMap<String, Value>,
        names: &[String],
        values: &mut Vec<Expression<'a>>,
    ) -> Member {
        match (initializer, previous) {
            (Some(initializer), _) => match enums::fold(initializer, enum_name, known) {
                Some(value) => Member::Constant(value),
                None => {
                    let mut expression = initializer.take_in(&self.allocator);
                    let mut qualify = Qualify {
                        allocator: self.allocator,
                        enum_name,
                        names,
                    };
                    crate::compile::ast_visit::mut_visit::visit_expression(
                        &mut qualify,
                        &mut expression,
                    );
                    values.push(expression);
                    Member::Computed(Computed::Initializer(values.len() - 1))
                }
            },
            (None, None) => Member::Constant(Value::Number(0.0)),
            (None, Some((_, Some(number)))) => Member::Constant(Value::Number(number + 1.0)),
            (None, Some((previous_name, None))) => {
                Member::Computed(Computed::Successor(previous_name.clone()))
            }
        }
    }

    /// Whether the reads of an enum inline its folded members: a `const` enum declared once, or a
    /// folded one whose members all fold to constants.
    fn inlined(&self, is_const: bool, name: &str, members: &[(String, Member)]) -> bool {
        if is_const {
            self.bindings.get(name) == Some(&1)
        } else {
            self.folded.contains(name)
                && members
                    .iter()
                    .all(|(_, value)| matches!(value, Member::Constant(_)))
        }
    }

    /// Records the folded members of a const enum, for the reads that inline them.
    fn record_const_enum(&mut self, name: &str, members: &[(String, Member)]) {
        let literals = members.iter().filter_map(|(member, value)| match value {
            Member::Constant(value) => {
                enums::display(value).map(|_| (member.clone(), value.clone()))
            }
            Member::Computed(_) => None,
        });
        self.const_enums
            .entry(name.to_owned())
            .or_default()
            .extend(literals);
    }
}

/// The members that folded to a constant, with their values.
fn constant_members(members: &[(String, Member)]) -> Vec<(String, EnumConstant)> {
    members
        .iter()
        .filter_map(|(member, value)| match value {
            Member::Constant(Value::Number(number)) => {
                Some((member.clone(), EnumConstant::Number(*number)))
            }
            Member::Constant(Value::String(text)) => {
                Some((member.clone(), EnumConstant::String(text.as_str().into())))
            }
            Member::Computed(_) => None,
        })
        .collect()
}

/// Earlier members named bare inside an initializer read the enum object.
struct Qualify<'s, 'a> {
    allocator: &'a Allocator,
    enum_name: &'s str,
    names: &'s [String],
}

impl<'a> mut_visit::AstMutVisitor<'a> for Qualify<'_, 'a> {
    fn mask(&self) -> mut_visit::MutMask {
        mut_visit::MutMask::of(&[mut_visit::MutKind::Expression])
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) -> WalkControl {
        if let Expression::Identifier(identifier) = expression
            && self
                .names
                .iter()
                .any(|name| name == identifier.name.as_str())
        {
            *expression = enum_ast::read(
                self.allocator,
                identifier.span,
                self.enum_name,
                identifier.name.as_str(),
            );
            return WalkControl::Skip;
        }
        WalkControl::Continue
    }
}
