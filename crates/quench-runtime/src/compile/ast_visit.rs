//! Single-monomorphization AST visitor over `oxc_ast_visit::Visit`.

pub(crate) mod mut_visit;

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentExpression, AwaitExpression,
    BindingIdentifier, CallExpression, Class, Decorator, Expression, ForOfStatement,
    ForStatementInit, FormalParameters, Function, FunctionBody, IdentifierReference, NewExpression,
    NewTarget, NumericLiteral, Program, Statement, Super, TSEnumDeclaration,
    TSImportEqualsDeclaration, TSInterfaceDeclaration, TSModuleBlock, TSType,
    TSTypeAliasDeclaration, TSTypeParameter, UnaryExpression, VariableDeclaration,
    VariableDeclarator, WithStatement,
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
}

/// AST node kinds that shared immutable compiler visitors hook.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum AstKind {
    Function,
    Class,
    ArrowFunctionExpression,
    Decorator,
    TSEnumDeclaration,
    TSModuleBlock,
    TSImportEqualsDeclaration,
    VariableDeclaration,
    VariableDeclarator,
    AssignmentExpression,
    ForOfStatement,
    FormalParameters,
    TSType,
    TSTypeParameter,
    TSTypeAliasDeclaration,
    TSInterfaceDeclaration,
    IdentifierReference,
    BindingIdentifier,
    CallExpression,
    NewExpression,
    NumericLiteral,
    WithStatement,
    UnaryExpression,
    AwaitExpression,
    Super,
    NewTarget,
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

macro_rules! trait_methods {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        pub(crate) trait AstVisitor<'a> {
            fn interests(&self) -> AstInterests;

            $(
                fn $method(&mut self, $($arg: $ty),*) -> WalkControl {
                    let _ = ($($arg,)*);
                    WalkControl::Continue
                }
            )*
        }
    };
}

trait_methods! {
    visit_function(function: &Function<'a>, flags: ScopeFlags);
    visit_class(class: &Class<'a>);
    visit_arrow_function_expression(arrow: &ArrowFunctionExpression<'a>);
    visit_decorator(decorator: &Decorator<'a>);
    visit_ts_enum_declaration(declaration: &TSEnumDeclaration<'a>);
    visit_ts_module_block(block: &TSModuleBlock<'a>);
    visit_ts_import_equals_declaration(declaration: &TSImportEqualsDeclaration<'a>);
    visit_variable_declaration(declaration: &VariableDeclaration<'a>);
    visit_variable_declarator(declarator: &VariableDeclarator<'a>);
    visit_assignment_expression(assignment: &AssignmentExpression<'a>);
    visit_for_of_statement(statement: &ForOfStatement<'a>);
    visit_formal_parameters(formals: &FormalParameters<'a>);
    visit_ts_type(ty: &TSType<'a>);
    visit_ts_type_parameter(parameter: &TSTypeParameter<'a>);
    visit_ts_type_alias_declaration(declaration: &TSTypeAliasDeclaration<'a>);
    visit_ts_interface_declaration(declaration: &TSInterfaceDeclaration<'a>);
    visit_identifier_reference(identifier: &IdentifierReference<'a>);
    visit_binding_identifier(identifier: &BindingIdentifier<'a>);
    visit_call_expression(call: &CallExpression<'a>);
    visit_new_expression(new: &NewExpression<'a>);
    visit_numeric_literal(literal: &NumericLiteral<'a>);
    visit_with_statement(statement: &WithStatement<'a>);
    visit_unary_expression(expression: &UnaryExpression<'a>);
    visit_await_expression(expression: &AwaitExpression<'a>);
    visit_super(it: &Super);
    visit_new_target(it: &NewTarget);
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

macro_rules! delegate_visit {
    ($($method:ident($($arg:ident: $ty:ty),+) => $kind:ident, $walk:path;)*) => {
        impl<'a> Visit<'a> for AstWalk<'_, 'a> {
            fn visit_statements(&mut self, it: &oxc_allocator::Vec<'a, Statement<'a>>) {
                for statement in it {
                    if self.stopped {
                        break;
                    }
                    self.visit_statement(statement);
                }
            }

            fn visit_statement(&mut self, it: &Statement<'a>) {
                if !self.stopped {
                    walk::walk_statement(self, it);
                }
            }

            fn visit_expression(&mut self, it: &Expression<'a>) {
                if !self.stopped {
                    walk::walk_expression(self, it);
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

delegate_visit! {
    visit_function(function: &Function<'a>, flags: ScopeFlags) => Function, walk::walk_function;
    visit_class(class: &Class<'a>) => Class, walk::walk_class;
    visit_arrow_function_expression(arrow: &ArrowFunctionExpression<'a>) => ArrowFunctionExpression, walk::walk_arrow_function_expression;
    visit_decorator(decorator: &Decorator<'a>) => Decorator, walk::walk_decorator;
    visit_ts_enum_declaration(declaration: &TSEnumDeclaration<'a>) => TSEnumDeclaration, walk::walk_ts_enum_declaration;
    visit_ts_module_block(block: &TSModuleBlock<'a>) => TSModuleBlock, walk::walk_ts_module_block;
    visit_ts_import_equals_declaration(declaration: &TSImportEqualsDeclaration<'a>) => TSImportEqualsDeclaration, walk::walk_ts_import_equals_declaration;
    visit_variable_declaration(declaration: &VariableDeclaration<'a>) => VariableDeclaration, walk::walk_variable_declaration;
    visit_variable_declarator(declarator: &VariableDeclarator<'a>) => VariableDeclarator, walk::walk_variable_declarator;
    visit_assignment_expression(assignment: &AssignmentExpression<'a>) => AssignmentExpression, walk::walk_assignment_expression;
    visit_for_of_statement(statement: &ForOfStatement<'a>) => ForOfStatement, walk::walk_for_of_statement;
    visit_formal_parameters(formals: &FormalParameters<'a>) => FormalParameters, walk::walk_formal_parameters;
    visit_ts_type(ty: &TSType<'a>) => TSType, walk::walk_ts_type;
    visit_ts_type_parameter(parameter: &TSTypeParameter<'a>) => TSTypeParameter, walk::walk_ts_type_parameter;
    visit_ts_type_alias_declaration(declaration: &TSTypeAliasDeclaration<'a>) => TSTypeAliasDeclaration, walk::walk_ts_type_alias_declaration;
    visit_ts_interface_declaration(declaration: &TSInterfaceDeclaration<'a>) => TSInterfaceDeclaration, walk::walk_ts_interface_declaration;
    visit_identifier_reference(identifier: &IdentifierReference<'a>) => IdentifierReference, walk::walk_identifier_reference;
    visit_binding_identifier(identifier: &BindingIdentifier<'a>) => BindingIdentifier, walk::walk_binding_identifier;
    visit_call_expression(call: &CallExpression<'a>) => CallExpression, walk::walk_call_expression;
    visit_new_expression(new: &NewExpression<'a>) => NewExpression, walk::walk_new_expression;
    visit_numeric_literal(literal: &NumericLiteral<'a>) => NumericLiteral, walk::walk_numeric_literal;
    visit_with_statement(statement: &WithStatement<'a>) => WithStatement, walk::walk_with_statement;
    visit_unary_expression(expression: &UnaryExpression<'a>) => UnaryExpression, walk::walk_unary_expression;
    visit_await_expression(expression: &AwaitExpression<'a>) => AwaitExpression, walk::walk_await_expression;
    visit_super(it: &Super) => Super, walk::walk_super;
    visit_new_target(it: &NewTarget) => NewTarget, walk::walk_new_target;
}

macro_rules! entry_fns {
    ($($name:ident($($arg:ident: $ty:ty),+) => $visit:ident;)*) => {
        $(
            pub(crate) fn $name<'a>(visitor: &mut dyn AstVisitor<'a>, $($arg: $ty),+) -> bool {
                let mut walk = AstWalk::new(visitor);
                Visit::$visit(&mut walk, $($arg),+);
                walk.stopped
            }
        )*
    };
}

entry_fns! {
    visit_program(program: &Program<'a>) => visit_program;
    visit_statement(statement: &Statement<'a>) => visit_statement;
    visit_expression(expression: &Expression<'a>) => visit_expression;
    visit_formal_parameters(params: &FormalParameters<'a>) => visit_formal_parameters;
    visit_function_body(body: &FunctionBody<'a>) => visit_function_body;
    visit_arrow_function_body(body: &ArrowFunctionBody<'a>) => visit_arrow_function_body;
    visit_variable_declaration(declaration: &VariableDeclaration<'a>) => visit_variable_declaration;
    visit_variable_declarator(declarator: &VariableDeclarator<'a>) => visit_variable_declarator;
    visit_for_statement_init(init: &ForStatementInit<'a>) => visit_for_statement_init;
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

pub(crate) fn walk_function<'a>(
    visitor: &mut dyn AstVisitor<'a>,
    function: &Function<'a>,
    flags: ScopeFlags,
) {
    walk::walk_function(&mut AstWalk::new(visitor), function, flags);
}

pub(crate) fn walk_class<'a>(visitor: &mut dyn AstVisitor<'a>, class: &Class<'a>) {
    walk::walk_class(&mut AstWalk::new(visitor), class);
}
