use super::*;

pub(super) const LENGTH_NAME: &str = "length";

pub(in crate::compile) struct FixedRegisterLocalFacts<'a> {
    /// Promotion is sound but for the body's `arguments` use, which `arguments` states.
    pub(in crate::compile) safe: bool,
    /// `safe` but for the functions and classes the body makes (`closures`).
    pub(super) body_safe: bool,
    pub(in crate::compile) arguments: ArgumentsUse,
    /// Where the body first passes `arguments` as a value (`ArgumentsUse::Passes`), when no
    /// loop repeats it and no destructuring evaluates a default or key after its source, so
    /// that source order is evaluation order around it.
    pub(super) first_pass: Option<u32>,
    /// Each name's last reference in source order.
    pub(super) last_references: rustc_hash::FxHashMap<&'a str, u32>,
    /// Every name the body declares or assigns, at any depth: a parameter among them may be
    /// rebound.
    pub(in crate::compile) bound_names: FxHashSet<&'a str>,
    /// Names written somewhere other than at statement level (see `statement_level_write`).
    /// A register-resident local loads as its register itself, so it stays sound only while
    /// no write can land between a read and that read's consumer within one statement.
    pub(in crate::compile) nested_written_names: FxHashSet<&'a str>,
    /// What the functions and classes the body makes may do to its bindings
    /// (`ClosureReach`); `None` when it makes none.
    pub(super) closures: Option<ClosureReach<'a>>,
    /// Whether the walk gathered what `closures` reach, rather than only that there are some.
    pub(super) reached: bool,
}

/// What functions and classes nested in a body may reach of its bindings, read without
/// resolving their own scopes: every name any of them assigns, and whether one may observe
/// the body's `arguments` binding itself (an arrow naming `arguments`, which is the
/// body's own) or bind dynamically (a direct eval).
#[derive(Default)]
pub(super) struct ClosureReach<'a> {
    pub(super) assigned: FxHashSet<&'a str>,
    /// Every name any of them references, its own bindings' included (an over-approximation of
    /// what it reads of the body's).
    pub(super) referenced: FxHashSet<&'a str>,
    pub(super) observes_arguments: bool,
    /// How many ordinary (non-arrow) functions enclose the visit: inside one, `arguments`
    /// is that function's own.
    pub(super) ordinary_depth: u32,
}

impl<'a> Visit<'a> for ClosureReach<'a> {
    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        self.observes_arguments |= self.ordinary_depth == 0 && identifier.name == ARGUMENTS;
        self.referenced.insert(identifier.name.as_str());
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target {
            self.assigned.insert(identifier.name.as_str());
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.assigned.insert(property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.observes_arguments |= is_direct_eval_call(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.ordinary_depth += 1;
        walk::walk_function(self, function, flags);
        self.ordinary_depth -= 1;
    }
}

pub(super) struct Facts<'a> {
    pub(super) safe: bool,
    pub(super) arguments: ArgumentsUse,
    pub(super) bound_names: FxHashSet<&'a str>,
    pub(super) nested_written_names: FxHashSet<&'a str>,
    pub(super) first_pass: Option<u32>,
    /// A pass inside a loop, or a destructuring pattern, leaves `first_pass` unordered.
    pub(super) unordered: bool,
    pub(super) loops: u32,
    pub(super) last_references: rustc_hash::FxHashMap<&'a str, u32>,
    pub(super) closures: Option<ClosureReach<'a>>,
    /// Whether `closures` gathers what the functions and classes reach, or only that the
    /// body makes one.
    pub(super) reaches: bool,
    /// The body itself has a loop.
    pub(super) loops_seen: bool,
}

impl<'a> Facts<'a> {
    pub(super) fn new(reaches: bool) -> Self {
        Self {
            safe: true,
            arguments: ArgumentsUse::None,
            bound_names: FxHashSet::default(),
            nested_written_names: FxHashSet::default(),
            first_pass: None,
            unordered: false,
            loops: 0,
            last_references: rustc_hash::FxHashMap::default(),
            closures: None,
            reaches,
            loops_seen: false,
        }
    }

    pub(super) fn walk(
        mut self,
        body: &[Statement<'a>],
        expression: Option<&Expression<'a>>,
    ) -> Self {
        for statement in body {
            self.visit_statement(statement);
        }
        if let Some(expression) = expression {
            self.visit_expression(expression);
        }
        self
    }

    /// A function or class the body makes: its name, when it declares one, binds in the
    /// body, and what it reaches of the body's bindings joins `closures`.
    pub(super) fn make_closure(
        &mut self,
        name: Option<&oxc_ast::ast::BindingIdentifier<'a>>,
        visit: impl FnOnce(&mut ClosureReach<'a>),
    ) {
        if let Some(name) = name {
            self.bound_names.insert(name.name.as_str());
        }
        let reach = self.closures.get_or_insert_with(ClosureReach::default);
        if self.reaches {
            visit(reach);
        }
    }

    /// Visits `x = e`, `x op= e` or `x++` standing as a whole statement or for-update:
    /// the write to `x` follows every read in it, so only the operands are visited. A
    /// chain `x = y = e` of plain assignments is the same: each link writes after `e`.
    /// So is each part of a statement-level comma sequence, conditional or logical
    /// expression whose value nothing reads: every earlier part's reads are consumed
    /// before the next part runs (minifiers fold statements into these forms).
    pub(super) fn statement_level_write(&mut self, expression: &Expression<'a>) -> bool {
        if self.statement_level_container(expression) {
            return true;
        }
        let Some(target) = self.written_identifier(expression) else {
            return false;
        };
        self.safe &= target.name != ARGUMENTS;
        self.bound_names.insert(target.name.as_str());
        true
    }

    pub(super) fn statement_level_container(&mut self, expression: &Expression<'a>) -> bool {
        let statement_level = |facts: &mut Self, part: &Expression<'a>| {
            if !facts.statement_level_write(part) {
                facts.visit_expression(part);
            }
        };
        match expression {
            Expression::ParenthesizedExpression(parenthesized) => {
                statement_level(self, &parenthesized.expression)
            }
            Expression::SequenceExpression(sequence) => {
                for part in &sequence.expressions {
                    statement_level(self, part);
                }
            }
            Expression::ConditionalExpression(conditional) => {
                self.visit_expression(&conditional.test);
                statement_level(self, &conditional.consequent);
                statement_level(self, &conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                self.visit_expression(&logical.left);
                statement_level(self, &logical.right);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn written_identifier<'e>(
        &mut self,
        expression: &'e Expression<'a>,
    ) -> Option<&'e oxc_ast::ast::IdentifierReference<'a>> {
        match expression {
            Expression::AssignmentExpression(assignment) => match &assignment.left {
                oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) => {
                    let chained = assignment.operator
                        == oxc_syntax::operator::AssignmentOperator::Assign
                        && matches!(
                            &assignment.right,
                            Expression::AssignmentExpression(link)
                                if link.operator
                                    == oxc_syntax::operator::AssignmentOperator::Assign
                        )
                        && self.statement_level_write(&assignment.right);
                    if !chained {
                        self.visit_expression(&assignment.right);
                    }
                    Some(target)
                }
                _ => None,
            },
            Expression::UpdateExpression(update) => match &update.argument {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(target) => Some(target),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn use_arguments(&mut self, kind: ArgumentsUse) {
        self.arguments = self.arguments.max(kind);
    }
}

impl<'a> Visit<'a> for Facts<'a> {
    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        if identifier.name == ARGUMENTS {
            self.use_arguments(ArgumentsUse::Passes);
            self.unordered |= self.loops != 0;
            self.first_pass.get_or_insert(identifier.span.start);
        } else {
            self.last_references
                .insert(identifier.name.as_str(), identifier.span.start);
        }
    }

    fn visit_binding_identifier(&mut self, identifier: &oxc_ast::ast::BindingIdentifier<'a>) {
        self.bound_names.insert(identifier.name.as_str());
    }

    fn visit_static_member_expression(
        &mut self,
        member: &oxc_ast::ast::StaticMemberExpression<'a>,
    ) {
        if names_arguments(&member.object) && member.property.name == LENGTH_NAME {
            self.use_arguments(ArgumentsUse::Reads);
        } else {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_computed_member_expression(
        &mut self,
        member: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        if names_arguments(&member.object) {
            self.use_arguments(ArgumentsUse::Reads);
            self.visit_expression(&member.expression);
        } else {
            walk::walk_computed_member_expression(self, member);
        }
    }

    // A member of `arguments` as a callee or tag passes the object as the receiver.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if call
            .callee
            .without_parentheses()
            .as_member_expression()
            .is_some_and(|member| names_arguments(member.object()))
        {
            self.use_arguments(ArgumentsUse::Escapes);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_tagged_template_expression(
        &mut self,
        tagged: &oxc_ast::ast::TaggedTemplateExpression<'a>,
    ) {
        if tagged
            .tag
            .without_parentheses()
            .as_member_expression()
            .is_some_and(|member| names_arguments(member.object()))
        {
            self.use_arguments(ArgumentsUse::Escapes);
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) = target {
            self.nested_written_names.insert(identifier.name.as_str());
            self.bound_names.insert(identifier.name.as_str());
        }
        if target
            .as_member_expression()
            .is_some_and(|member| names_arguments(member.object()))
        {
            self.use_arguments(ArgumentsUse::Escapes);
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.nested_written_names
            .insert(property.binding.name.as_str());
        self.bound_names.insert(property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_expression_statement(&mut self, statement: &oxc_ast::ast::ExpressionStatement<'a>) {
        if !self.statement_level_write(&statement.expression) {
            walk::walk_expression_statement(self, statement);
        }
    }

    fn visit_for_statement(&mut self, statement: &oxc_ast::ast::ForStatement<'a>) {
        if let Some(init) = &statement.init {
            self.visit_for_statement_init(init);
        }
        self.loops += 1;
        self.loops_seen = true;
        if let Some(test) = &statement.test {
            self.visit_expression(test);
        }
        if let Some(update) = &statement.update
            && !self.statement_level_write(update)
        {
            self.visit_expression(update);
        }
        self.visit_statement(&statement.body);
        self.loops -= 1;
    }

    fn visit_with_statement(&mut self, _: &oxc_ast::ast::WithStatement<'a>) {
        self.safe = false;
    }

    fn visit_while_statement(&mut self, statement: &oxc_ast::ast::WhileStatement<'a>) {
        self.loops += 1;
        self.loops_seen = true;
        walk::walk_while_statement(self, statement);
        self.loops -= 1;
    }

    fn visit_do_while_statement(&mut self, statement: &oxc_ast::ast::DoWhileStatement<'a>) {
        self.loops += 1;
        self.loops_seen = true;
        walk::walk_do_while_statement(self, statement);
        self.loops -= 1;
    }

    fn visit_for_in_statement(&mut self, statement: &oxc_ast::ast::ForInStatement<'a>) {
        self.loops += 1;
        self.loops_seen = true;
        walk::walk_for_in_statement(self, statement);
        self.loops -= 1;
    }

    fn visit_for_of_statement(&mut self, statement: &oxc_ast::ast::ForOfStatement<'a>) {
        self.loops += 1;
        self.loops_seen = true;
        walk::walk_for_of_statement(self, statement);
        self.loops -= 1;
    }

    // A destructuring target or binding evaluates its defaults and computed keys after
    // the value it takes apart.
    fn visit_array_assignment_target(&mut self, target: &oxc_ast::ast::ArrayAssignmentTarget<'a>) {
        self.unordered = true;
        walk::walk_array_assignment_target(self, target);
    }

    fn visit_object_assignment_target(
        &mut self,
        target: &oxc_ast::ast::ObjectAssignmentTarget<'a>,
    ) {
        self.unordered = true;
        walk::walk_object_assignment_target(self, target);
    }

    fn visit_array_pattern(&mut self, pattern: &oxc_ast::ast::ArrayPattern<'a>) {
        self.unordered = true;
        walk::walk_array_pattern(self, pattern);
    }

    fn visit_object_pattern(&mut self, pattern: &oxc_ast::ast::ObjectPattern<'a>) {
        self.unordered = true;
        walk::walk_object_pattern(self, pattern);
    }

    fn visit_unary_expression(&mut self, expression: &UnaryExpression<'a>) {
        // Only `delete name` reaches a binding, and `delete arguments[k]` unmaps a
        // parameter from a mapped `arguments`; deleting any other member (`delete o[k]`)
        // leaves every local where it was.
        if expression.operator == oxc_syntax::operator::UnaryOperator::Delete {
            let reaches_binding = match expression.argument.without_parentheses() {
                Expression::Identifier(_) => true,
                expression => expression.as_member_expression().is_none_or(|member| {
                    matches!(member.object().without_parentheses(), Expression::Identifier(object) if object.name == "arguments")
                }),
            };
            if reaches_binding {
                self.safe = false;
            }
        }
        walk::walk_unary_expression(self, expression);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.make_closure(function.id.as_ref(), |reach| {
            reach.visit_function(function, flags)
        });
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.make_closure(None, |reach| reach.visit_arrow_function_expression(arrow));
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        self.make_closure(class.id.as_ref(), |reach| reach.visit_class(class));
    }
}
