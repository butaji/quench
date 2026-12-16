//! Single-monomorphization AST visitor over `oxc_ast_visit::Visit`.

pub(crate) mod mut_visit;

use oxc_ast::ast::{
    AccessorProperty, ArrayAssignmentTarget, ArrayPattern, ArrowFunctionBody,
    ArrowFunctionExpression, AssignmentExpression, AssignmentTarget, AssignmentTargetMaybeDefault,
    AssignmentTargetPropertyIdentifier, AssignmentTargetPropertyProperty, AssignmentTargetRest,
    AwaitExpression, BinaryExpression, BindingIdentifier, BindingPattern, BindingProperty,
    CallExpression, CatchParameter, Class, ComputedMemberExpression, Decorator, DoWhileStatement,
    Expression, ExpressionStatement, ForInStatement, ForOfStatement, ForStatement,
    ForStatementInit, ForStatementLeft, FormalParameter, FormalParameters, Function, FunctionBody,
    IdentifierReference, ImportExpression, ImportMeta, MethodDefinition, NewExpression, NewTarget,
    NumericLiteral, ObjectAssignmentTarget, ObjectPattern, PrivateFieldExpression,
    PrivateInExpression, Program, PropertyDefinition, RegExpLiteral, ReturnStatement,
    SequenceExpression, SimpleAssignmentTarget, Statement, StaticMemberExpression, Super,
    TSEnumDeclaration, TSImportEqualsDeclaration, TSInterfaceDeclaration, TSModuleBlock, TSType,
    TSTypeAliasDeclaration, TSTypeParameter, TaggedTemplateExpression, ThisExpression,
    TryStatement, UnaryExpression, UpdateExpression, VariableDeclaration, VariableDeclarator,
    WhileStatement, WithStatement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;

/// Flow control returned by AST visitor hooks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalkControl {
    Continue,
    Skip,
    Stop,
}

impl WalkControl {
    pub(crate) const fn stop_if(stop: bool) -> Self {
        if stop { Self::Stop } else { Self::Continue }
    }

    pub(crate) const fn stop_or_skip(stop: bool) -> Self {
        if stop { Self::Stop } else { Self::Skip }
    }
}

/// Bitset of [`AstKind`] values a visitor inspects, skips, or stops on.
#[derive(Clone, Copy)]
pub(crate) struct AstMask(u128);

impl AstMask {
    pub(crate) const EMPTY: Self = Self(0);
    pub(crate) const FUNCTIONS: Self = Self::of(&[AstKind::Function]);
    pub(crate) const FUNCTIONS_AND_ARROWS: Self =
        Self::of(&[AstKind::Function, AstKind::ArrowFunctionExpression]);
    pub(crate) const ARROWS_AND_CLASSES: Self =
        Self::of(&[AstKind::ArrowFunctionExpression, AstKind::Class]);
    pub(crate) const NESTED_SCOPES: Self =
        Self::of(&[AstKind::Function, AstKind::ArrowFunctionExpression, AstKind::Class]);

    pub(crate) const fn of(kinds: &[AstKind]) -> Self {
        let mut bits = 0u128;
        let mut i = 0;
        while i < kinds.len() {
            bits |= 1u128 << (kinds[i] as u8);
            i += 1;
        }
        Self(bits)
    }

    pub(crate) const fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    const fn has(self, kind: AstKind) -> bool {
        (self.0 & (1u128 << (kind as u8))) != 0
    }
}

/// Declarative AST traversal routing for an [`AstVisitor`].
#[derive(Clone, Copy)]
pub(crate) struct AstInterests {
    pub(crate) visit: AstMask,
    pub(crate) skip: AstMask,
    pub(crate) stop: AstMask,
}

impl AstInterests {
    pub(crate) const fn visit(kinds: &[AstKind]) -> Self {
        Self {
            visit: AstMask::of(kinds),
            skip: AstMask::EMPTY,
            stop: AstMask::EMPTY,
        }
    }

    pub(crate) const fn with_skip(mut self, skip: AstMask) -> Self {
        self.skip = skip;
        self
    }

    pub(crate) const fn with_stop(mut self, stop: AstMask) -> Self {
        self.stop = stop;
        self
    }
}

struct AstWalk<'v, 'a> {
    visitor: &'v mut dyn AstVisitor<'a>,
    interests: AstInterests,
    stopped: bool,
}

impl<'v, 'a> AstWalk<'v, 'a> {
    fn new(visitor: &'v mut dyn AstVisitor<'a>) -> Self {
        let interests = visitor.interests();
        Self {
            visitor,
            interests,
            stopped: false,
        }
    }
}

macro_rules! define_ast_nodes {
    ($($kind:ident => $method:ident($($arg:ident: $ty:ty),+), $walk:path;)*) => {
        /// AST node kinds that shared immutable compiler visitors hook.
        #[repr(u8)]
        #[derive(Clone, Copy)]
        pub(crate) enum AstKind {
            $($kind,)*
        }

        pub(crate) trait AstVisitor<'a> {
            fn interests(&self) -> AstInterests;

            $(
                fn $method(&mut self, $($arg: $ty),+) -> WalkControl {
                    let _ = ($($arg,)*);
                    WalkControl::Continue
                }
            )*
        }

        impl<'a> Visit<'a> for AstWalk<'_, 'a> {
            fn visit_statements(&mut self, it: &oxc_allocator::Vec<'a, Statement<'a>>) {
                for statement in it {
                    if self.stopped {
                        break;
                    }
                    self.visit_statement(statement);
                }
            }

            $(
                fn $method(&mut self, $($arg: $ty),+) {
                    if self.stopped || self.interests.skip.has(AstKind::$kind) {
                        return;
                    }
                    if self.interests.stop.has(AstKind::$kind) {
                        self.stopped = true;
                        return;
                    }
                    if self.interests.visit.has(AstKind::$kind) {
                        match self.visitor.$method($($arg),+) {
                            WalkControl::Continue => {}
                            WalkControl::Skip => return,
                            WalkControl::Stop => {
                                self.stopped = true;
                                return;
                            }
                        }
                    }
                    $walk(self, $($arg),+);
                }
            )*
        }
    };
}

define_ast_nodes! {
    Program => visit_program(program: &Program<'a>), walk::walk_program;
    Statement => visit_statement(statement: &Statement<'a>), walk::walk_statement;
    Expression => visit_expression(expression: &Expression<'a>), walk::walk_expression;
    Function => visit_function(function: &Function<'a>, flags: ScopeFlags), walk::walk_function;
    FunctionBody => visit_function_body(body: &FunctionBody<'a>), walk::walk_function_body;
    Class => visit_class(class: &Class<'a>), walk::walk_class;
    ArrowFunctionExpression => visit_arrow_function_expression(arrow: &ArrowFunctionExpression<'a>), walk::walk_arrow_function_expression;
    Decorator => visit_decorator(decorator: &Decorator<'a>), walk::walk_decorator;
    PropertyDefinition => visit_property_definition(property: &PropertyDefinition<'a>), walk::walk_property_definition;
    AccessorProperty => visit_accessor_property(accessor: &AccessorProperty<'a>), walk::walk_accessor_property;
    MethodDefinition => visit_method_definition(method: &MethodDefinition<'a>), walk::walk_method_definition;
    TSEnumDeclaration => visit_ts_enum_declaration(declaration: &TSEnumDeclaration<'a>), walk::walk_ts_enum_declaration;
    TSModuleBlock => visit_ts_module_block(block: &TSModuleBlock<'a>), walk::walk_ts_module_block;
    TSImportEqualsDeclaration => visit_ts_import_equals_declaration(declaration: &TSImportEqualsDeclaration<'a>), walk::walk_ts_import_equals_declaration;
    VariableDeclaration => visit_variable_declaration(declaration: &VariableDeclaration<'a>), walk::walk_variable_declaration;
    VariableDeclarator => visit_variable_declarator(declarator: &VariableDeclarator<'a>), walk::walk_variable_declarator;
    AssignmentExpression => visit_assignment_expression(assignment: &AssignmentExpression<'a>), walk::walk_assignment_expression;
    UpdateExpression => visit_update_expression(expression: &UpdateExpression<'a>), walk::walk_update_expression;
    SequenceExpression => visit_sequence_expression(expression: &SequenceExpression<'a>), walk::walk_sequence_expression;
    StaticMemberExpression => visit_static_member_expression(member: &StaticMemberExpression<'a>), walk::walk_static_member_expression;
    ExpressionStatement => visit_expression_statement(statement: &ExpressionStatement<'a>), walk::walk_expression_statement;
    ReturnStatement => visit_return_statement(statement: &ReturnStatement<'a>), walk::walk_return_statement;
    TryStatement => visit_try_statement(statement: &TryStatement<'a>), walk::walk_try_statement;
    ForStatement => visit_for_statement(statement: &ForStatement<'a>), walk::walk_for_statement;
    ForOfStatement => visit_for_of_statement(statement: &ForOfStatement<'a>), walk::walk_for_of_statement;
    ForInStatement => visit_for_in_statement(statement: &ForInStatement<'a>), walk::walk_for_in_statement;
    WhileStatement => visit_while_statement(statement: &WhileStatement<'a>), walk::walk_while_statement;
    DoWhileStatement => visit_do_while_statement(statement: &DoWhileStatement<'a>), walk::walk_do_while_statement;
    ComputedMemberExpression => visit_computed_member_expression(member: &ComputedMemberExpression<'a>), walk::walk_computed_member_expression;
    BinaryExpression => visit_binary_expression(expression: &BinaryExpression<'a>), walk::walk_binary_expression;
    BindingProperty => visit_binding_property(property: &BindingProperty<'a>), walk::walk_binding_property;
    AssignmentTargetPropertyProperty => visit_assignment_target_property_property(property: &AssignmentTargetPropertyProperty<'a>), walk::walk_assignment_target_property_property;
    ArrayAssignmentTarget => visit_array_assignment_target(target: &ArrayAssignmentTarget<'a>), walk::walk_array_assignment_target;
    ObjectAssignmentTarget => visit_object_assignment_target(target: &ObjectAssignmentTarget<'a>), walk::walk_object_assignment_target;
    ArrayPattern => visit_array_pattern(pattern: &ArrayPattern<'a>), walk::walk_array_pattern;
    ObjectPattern => visit_object_pattern(pattern: &ObjectPattern<'a>), walk::walk_object_pattern;
    FormalParameters => visit_formal_parameters(formals: &FormalParameters<'a>), walk::walk_formal_parameters;
    FormalParameter => visit_formal_parameter(parameter: &FormalParameter<'a>), walk::walk_formal_parameter;
    CatchParameter => visit_catch_parameter(parameter: &CatchParameter<'a>), walk::walk_catch_parameter;
    TSType => visit_ts_type(ty: &TSType<'a>), walk::walk_ts_type;
    TSTypeParameter => visit_ts_type_parameter(parameter: &TSTypeParameter<'a>), walk::walk_ts_type_parameter;
    TSTypeAliasDeclaration => visit_ts_type_alias_declaration(declaration: &TSTypeAliasDeclaration<'a>), walk::walk_ts_type_alias_declaration;
    TSInterfaceDeclaration => visit_ts_interface_declaration(declaration: &TSInterfaceDeclaration<'a>), walk::walk_ts_interface_declaration;
    IdentifierReference => visit_identifier_reference(identifier: &IdentifierReference<'a>), walk::walk_identifier_reference;
    BindingIdentifier => visit_binding_identifier(identifier: &BindingIdentifier<'a>), walk::walk_binding_identifier;
    BindingPattern => visit_binding_pattern(pattern: &BindingPattern<'a>), walk::walk_binding_pattern;
    SimpleAssignmentTarget => visit_simple_assignment_target(target: &SimpleAssignmentTarget<'a>), walk::walk_simple_assignment_target;
    AssignmentTarget => visit_assignment_target(target: &AssignmentTarget<'a>), walk::walk_assignment_target;
    AssignmentTargetMaybeDefault => visit_assignment_target_maybe_default(target: &AssignmentTargetMaybeDefault<'a>), walk::walk_assignment_target_maybe_default;
    AssignmentTargetRest => visit_assignment_target_rest(rest: &AssignmentTargetRest<'a>), walk::walk_assignment_target_rest;
    AssignmentTargetPropertyIdentifier => visit_assignment_target_property_identifier(property: &AssignmentTargetPropertyIdentifier<'a>), walk::walk_assignment_target_property_identifier;
    CallExpression => visit_call_expression(call: &CallExpression<'a>), walk::walk_call_expression;
    NewExpression => visit_new_expression(new: &NewExpression<'a>), walk::walk_new_expression;
    NumericLiteral => visit_numeric_literal(literal: &NumericLiteral<'a>), walk::walk_numeric_literal;
    WithStatement => visit_with_statement(statement: &WithStatement<'a>), walk::walk_with_statement;
    UnaryExpression => visit_unary_expression(expression: &UnaryExpression<'a>), walk::walk_unary_expression;
    AwaitExpression => visit_await_expression(expression: &AwaitExpression<'a>), walk::walk_await_expression;
    ThisExpression => visit_this_expression(it: &ThisExpression), walk::walk_this_expression;
    Super => visit_super(it: &Super), walk::walk_super;
    NewTarget => visit_new_target(it: &NewTarget), walk::walk_new_target;
    ImportMeta => visit_import_meta(it: &ImportMeta), walk::walk_import_meta;
    ImportExpression => visit_import_expression(it: &ImportExpression<'a>), walk::walk_import_expression;
    TaggedTemplateExpression => visit_tagged_template_expression(it: &TaggedTemplateExpression<'a>), walk::walk_tagged_template_expression;
    RegExpLiteral => visit_reg_exp_literal(it: &RegExpLiteral<'a>), walk::walk_reg_exp_literal;
    PrivateFieldExpression => visit_private_field_expression(it: &PrivateFieldExpression<'a>), walk::walk_private_field_expression;
    PrivateInExpression => visit_private_in_expression(it: &PrivateInExpression<'a>), walk::walk_private_in_expression;
}

macro_rules! forward_fns {
    ($($name:ident($($arg:ident: $ty:ty),+) => $forward:path;)*) => {
        $(
            pub(crate) fn $name<'a>(visitor: &mut dyn AstVisitor<'a>, $($arg: $ty),+) -> bool {
                let mut walk = AstWalk::new(visitor);
                $forward(&mut walk, $($arg),+);
                walk.stopped
            }
        )*
    };
}

forward_fns! {
    visit_program(program: &Program<'a>) => Visit::visit_program;
    visit_statement(statement: &Statement<'a>) => Visit::visit_statement;
    visit_expression(expression: &Expression<'a>) => Visit::visit_expression;
    visit_function(function: &Function<'a>, flags: ScopeFlags) => Visit::visit_function;
    visit_arrow_function_expression(arrow: &ArrowFunctionExpression<'a>) => Visit::visit_arrow_function_expression;
    visit_class(class: &Class<'a>) => Visit::visit_class;
    visit_formal_parameters(params: &FormalParameters<'a>) => Visit::visit_formal_parameters;
    visit_function_body(body: &FunctionBody<'a>) => Visit::visit_function_body;
    visit_arrow_function_body(body: &ArrowFunctionBody<'a>) => Visit::visit_arrow_function_body;
    visit_variable_declaration(declaration: &VariableDeclaration<'a>) => Visit::visit_variable_declaration;
    visit_variable_declarator(declarator: &VariableDeclarator<'a>) => Visit::visit_variable_declarator;
    visit_for_statement_init(init: &ForStatementInit<'a>) => Visit::visit_for_statement_init;
    visit_for_statement_left(left: &ForStatementLeft<'a>) => Visit::visit_for_statement_left;
    walk_statement(statement: &Statement<'a>) => walk::walk_statement;
    walk_expression(expression: &Expression<'a>) => walk::walk_expression;
    walk_function(function: &Function<'a>, flags: ScopeFlags) => walk::walk_function;
    walk_class(class: &Class<'a>) => walk::walk_class;
    walk_arrow_function_expression(arrow: &ArrowFunctionExpression<'a>) => walk::walk_arrow_function_expression;
    walk_method_definition(method: &MethodDefinition<'a>) => walk::walk_method_definition;
    walk_formal_parameters(params: &FormalParameters<'a>) => walk::walk_formal_parameters;
    walk_for_statement(statement: &ForStatement<'a>) => walk::walk_for_statement;
    walk_for_in_statement(statement: &ForInStatement<'a>) => walk::walk_for_in_statement;
    walk_for_of_statement(statement: &ForOfStatement<'a>) => walk::walk_for_of_statement;
    walk_while_statement(statement: &WhileStatement<'a>) => walk::walk_while_statement;
    walk_do_while_statement(statement: &DoWhileStatement<'a>) => walk::walk_do_while_statement;
    walk_binding_pattern(pattern: &BindingPattern<'a>) => walk::walk_binding_pattern;
    walk_assignment_target(target: &AssignmentTarget<'a>) => walk::walk_assignment_target;
}

pub(crate) fn any_kind_in_expression<'a>(expression: &Expression<'a>, stop: AstMask) -> bool {
    struct StopOnly(AstMask);
    impl<'a> AstVisitor<'a> for StopOnly {
        fn interests(&self) -> AstInterests {
            AstInterests::visit(&[]).with_stop(self.0)
        }
    }
    visit_expression(&mut StopOnly(stop), expression)
}
