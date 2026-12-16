use crate::bytecode::{
    Atom, Body, Constant, DispatchClass, Enclosure, FieldBase, FieldSite, Function as BcFunction,
    FunctionKind, FunctionSlot, Heritage, Instr, LexicalBindingKind, MethodSite,
    ModuleImportBinding, ModuleImportName, ModuleLinkPlan, ModuleRequest, ModuleRequestPhase,
    ObjectSite, Op, Operand, REGISTER_MOVE, RETURN_OP, Register, ResidualProgram,
    SET_THIS_REGISTER, Strictness, Superinstruction, Traits, WideInstruction, the_op,
};
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use replay::SiteTable;
use rustc_hash::{FxHashMap, FxHashSet};
use std::rc::Rc;
use std::{fmt, ops::Range};
/// Source-shaping inputs shared by host Script preparation and native compilation.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostScriptOptions {
    pub origin: Option<(u32, u32)>,
    pub keep_records: bool,
    pub typescript: bool,
}

impl HostScriptOptions {
    /// Middle component of the host compile-cache/native-image key; source text
    /// and the specialization mode remain separate components.
    pub fn cache_goal(self) -> String {
        let (line, column) = self.origin.unwrap_or_default();
        format!(
            "specialized-script:{line}:{column}:{}{}",
            self.keep_records,
            if self.typescript { ":typescript" } else { "" }
        )
    }
}

/// The most registers a function's promoted locals may take: half of the register domain,
/// leaving the other half for the temporaries of any one statement.
const PROMOTED_LOCAL_REGISTER_BUDGET: u16 = crate::bytecode::SET_THIS_REGISTER / 2;
/// The frame-local binding ops and their environment and plain forms, by role.
const LOCAL_LOAD_OP: Op = the_op(Traits::LOCAL_BINDING_LOAD);
const LOCAL_STORE_OP: Op = the_op(Traits::LOCAL_BINDING_STORE);
const ENV_LOAD_OP: Op = the_op(Traits::ENV_LOCAL_LOAD);
const ENV_STORE_OP: Op = the_op(Traits::ENV_LOCAL_STORE);
const PLAIN_LOAD_OP: Op = the_op(Traits::PLAIN_LOCAL_LOAD);
const PLAIN_STORE_OP: Op = the_op(Traits::PLAIN_LOCAL_STORE);

/// The plain form of a frame local's binding load or store, which is the op a plain slot's accesses take.
fn plain_local_form(op: Op) -> Option<Op> {
    if op == LOCAL_LOAD_OP {
        Some(PLAIN_LOAD_OP)
    } else if op == LOCAL_STORE_OP {
        Some(PLAIN_STORE_OP)
    } else {
        None
    }
}

/// The three boundary overrides of a `Visit` that stops at nested functions, arrows and classes:
/// each sets `$field` to `$value` and does not walk the nested scope.
macro_rules! stop_at_nested_scopes {
    (functions) => {
        fn visit_function(&mut self, _: &oxc_ast::ast::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
    };
    (functions_and_arrows) => {
        stop_at_nested_scopes!(functions);
        fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'a>) {}
    };
    (arrows_and_classes) => {
        fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'a>) {}
        fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}
    };
    ($field:tt = $value:expr) => {
        fn visit_function(
            &mut self,
            _: &oxc_ast::ast::Function<'a>,
            _: oxc_syntax::scope::ScopeFlags,
        ) {
            self.$field = $value;
        }
        fn visit_arrow_function_expression(
            &mut self,
            _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
        ) {
            self.$field = $value;
        }
        fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {
            self.$field = $value;
        }
    };
}

/// A boolean `Visit` finder `$name(bool)`: each listed node visit ORs its condition into the flag
/// and walks its children only while the flag is still unset (the flag never clears, so the
/// result is the same as stopping early).
macro_rules! probe_visitor {
    ($name:ident<$lt:lifetime> { $($visit:ident($($arg:ident: $ty:ty),+) => $walk:expr, $cond:expr;)* }) => {
        struct $name(bool);
        impl<$lt> oxc_ast_visit::Visit<$lt> for $name {
            $(
                fn $visit(&mut self, $($arg: $ty),+) {
                    self.0 |= $cond;
                    if !self.0 {
                        $walk(self, $($arg),+);
                    }
                }
            )*
        }
    };
}

mod dynamic_functions;
pub use dynamic_functions::*;
mod module_declarations;
pub(crate) use module_declarations::*;
mod private_names;
use private_names::*;
mod source_shapes;
use source_shapes::*;
mod annex_b_targets;
pub mod aot_facts;
mod arrow;
#[quench_macros::test_visible]
mod ast;
mod atoms;
mod native_sources;
pub use native_sources::{
    NativeJsCompiler, NativeSourceCompilation, NativeSourceKey, SourceDemands,
};
/// The parse goal shared by module compile-cache and linked native source keys.
pub const STATIC_MODULE_GOAL: &str = "static-module";
pub const STATIC_TYPESCRIPT_MODULE_GOAL: &str = "static-module:typescript";
/// Global Script identity is independent of its invocation's diagnostic name.
pub const GLOBAL_SCRIPT_GOAL: &str = "global-script";
pub const GLOBAL_SCRIPT_SOURCE_NAME: &str = "<global-script>";
mod binding_time;
mod call_only;
mod capture_layout;
mod capture_scope;
mod class;
mod class_private;
pub(crate) mod data_literal;
mod early;
mod frame_registers;
mod function_assembly;
use function_assembly::FunctionSource;
mod lowering_passes;
use lowering_passes::{
    final_rewrites_and_solve, lower_numeric, promote_plain_slots, promote_specialized,
};
pub(crate) mod lazy_bodies;
mod literal_singletons;
mod semantic_stats;
pub(crate) use lazy_bodies::{expire_warm_arena, release_warm_arena};
pub(crate) mod first_call;
pub mod liveness;
mod locals;
mod promotion;
use promotion::{parameters_only_promotion, promotable_local_slots};
mod finish;
mod numeric;
mod program_parts;
mod program_shape;
mod source_analysis;
mod source_emit;
mod source_parse;
pub(crate) mod source_syntax;
mod syntax_message;
pub(crate) use program_shape::EvalContext;
use program_shape::ParsedProgramShape;
mod deferred_rewrite;
mod function_table;
#[quench_macros::test_visible]
mod object_registers;
pub(crate) mod program_profile;
pub(crate) mod regexp;
mod regexp_memo;
pub(crate) mod replay;
mod rest_reads;
mod settled;
pub mod source_routes;
mod source_text;
pub(crate) use deferred_rewrite::{FIELD_SITE_WINDOW, settle_deferred_rewrite};
mod rest_alias;
#[quench_macros::test_visible]
mod rewrite;
mod scratch;
pub use scratch::estimated_instructions;
pub(crate) use scratch::{CompileScratch, code_capacity_hint, trim_slack};
mod checks;
mod diagnostics;
mod sequence;
pub(crate) mod stack;
pub(crate) mod statement_stream;
mod static_module_analysis;
mod string;
mod template;
mod typescript;
use ast::{FunctionCompiler, FunctionFrame, StatementCompletion};
use atoms::CompilerAtoms;
pub(crate) use atoms::{AtomPrefix, NoAtomPrefix};
pub use typescript::{CheckedParameters, ParameterSite};

/// The synthetic method supplies parsing context only; execution uses its body.
fn eval_method_body<'a, 'b>(
    program: &'b mut Program<'a>,
    ordinary_function: bool,
) -> Option<&'b mut oxc_ast::ast::FunctionBody<'a>> {
    let [Statement::ExpressionStatement(statement)] = program.body.as_mut_slice() else {
        return None;
    };
    let function = match statement.expression.without_parentheses_mut() {
        Expression::ClassExpression(class) => {
            let ClassElement::MethodDefinition(method) = class.body.body.last_mut()? else {
                return None;
            };
            &mut method.value
        }
        Expression::ObjectExpression(object) => {
            let [ObjectPropertyKind::ObjectProperty(property)] = object.properties.as_mut_slice()
            else {
                return None;
            };
            let Expression::FunctionExpression(function) = &mut property.value else {
                return None;
            };
            function
        }
        _ => return None,
    };
    let body = function.body.as_deref_mut()?;
    if !ordinary_function {
        return Some(body);
    }
    let [Statement::ExpressionStatement(statement)] = body.statements.as_mut_slice() else {
        return None;
    };
    let Expression::FunctionExpression(function) = statement.expression.without_parentheses_mut()
    else {
        return None;
    };
    function.body.as_deref_mut()
}

pub(crate) fn eval_context_source(
    source: &str,
    private_names: &[(String, String)],
    super_calls: bool,
) -> String {
    let normalized = early::normalize_hashbang(source);
    let source = normalized.as_ref();
    let declarations = private_names
        .iter()
        .map(|(label, _)| format!("#{label};"))
        .collect::<Vec<_>>()
        .join("\n");
    let heritage = if super_calls { " extends null" } else { "" };
    let method = if super_calls { "constructor" } else { "__eval" };
    format!("(class{heritage} {{\n{declarations}\n{method}() {{\n{source}\n}}\n}})")
}

/// The text an eval compiles and its source type: wrapped in its method (`eval_method_source`)
/// where its context needs one, else as it is.
fn eval_text_and_type<'s>(
    source: &'s str,
    inherited_strict: bool,
    private_names: &[(String, String)],
    context: &EvalContext,
    ordinary_private_context: bool,
) -> (std::borrow::Cow<'s, str>, SourceType) {
    if context.home_atom.is_some() || ordinary_private_context {
        let method = eval_method_source(
            source,
            inherited_strict,
            private_names,
            context.super_calls,
            ordinary_private_context,
        );
        (std::borrow::Cow::Owned(method), SourceType::script())
    } else {
        let source_type = if context.in_function {
            SourceType::cjs()
        } else {
            SourceType::script()
        };
        (std::borrow::Cow::Borrowed(source), source_type)
    }
}

/// The span of an eval's body inside the method wrapper `wrapped` (`eval_text_and_type`).
fn eval_body_span(
    wrapped: &str,
    raw_source_len: usize,
    private_names: &[(String, String)],
    super_calls: bool,
    ordinary_private_context: bool,
) -> Span {
    let suffix = if ordinary_private_context {
        "\n});\n}\n})"
    } else if private_names.is_empty() && !super_calls {
        "\n}})"
    } else {
        "\n}\n})"
    };
    let body_start = wrapped.len() - suffix.len() - raw_source_len - "{\n".len();
    Span::new(
        body_start as u32,
        (body_start + "{\n".len() + raw_source_len + "\n}".len()) as u32,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagnosticKind {
    Syntax,
    Compilation,
    StackExhausted,
}
#[derive(Clone)]
pub struct Diagnostic {
    kind: DiagnosticKind,
    source: String,
    message: String,
    span: Span,
}
pub struct Engine;

/// The class name some compiler messages lead with.
const SYNTAX_ERROR_PREFIX: &str = "SyntaxError: ";

/// V8's report for a `return` at the top level of an eval.
const RETURN_OUTSIDE_FUNCTION_IN_EVAL: &str = "SyntaxError: return outside function in eval";

#[cfg(test)]
thread_local! {
    /// The lazily parsed bodies compiled from their text parsed again (`compile_parsed_again`), counted
    /// by the tests that check a program was compiled lazily.
    pub(crate) static REPARSED_BODIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// The rejection for a lazily parsed function body that fails when compiled alone.
const LAZY_FUNCTION_BODY_NOT_ALONE: &str =
    "SyntaxError: a lazily parsed function body does not compile alone";

pub(crate) enum StaticModuleThrow {
    Value(Constant),
    Error {
        name: String,
        message: Option<Constant>,
    },
}

/// What a static module's text evaluates to without running it (`Engine::static_module_outcome`).
pub(crate) enum StaticModuleOutcome {
    Exports(Vec<(String, Constant)>),
    Throw(StaticModuleThrow),
}
#[derive(Clone, Debug, Default)]
pub(crate) struct StaticModulePlan {
    pub(crate) link_plan: Option<ModuleLinkPlan>,
    pub(crate) requests: Vec<ModuleRequest>,
    pub(crate) has_top_level_await: bool,
}
pub(crate) use crate::bytecode::ModuleReexport as StaticModuleReexport;

/// `Engine::static_module_analysis`: a static module text's early error, or else its plan
/// (none when the stack does not bound its syntax).
pub(crate) struct StaticModuleAnalysis {
    pub(crate) early_error: Option<String>,
    pub(crate) plan: Option<StaticModulePlan>,
}

/// The key `static_module_analysis` memoizes a text under: the module's name, the text's
/// length and its hash. Texts are the process's own module files, not adversarial input, and
/// a module is looked up about fifteen times, so one fast hash of its text serves.
#[derive(PartialEq, Eq, Hash)]
struct StaticModuleTextKey {
    length: usize,
    hash: u64,
    name: Box<str>,
    typescript: bool,
}

impl StaticModuleTextKey {
    fn of(source: &str, module_name: &str, typescript: bool) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        source.hash(&mut hasher);
        Self {
            length: source.len(),
            hash: hasher.finish(),
            name: module_name.into(),
            typescript,
        }
    }
}
mod engine;
pub use engine::*;
mod state;
use state::FunctionBody;
pub(crate) use state::*;
mod lower_helpers;
pub(crate) use lower_helpers::*;
mod body_lexical;
mod compiler_functions;
mod compiler_lowering;
mod compiler_names;
mod compiler_program;
mod compiler_replay;

#[cfg(test)]
mod tests;
