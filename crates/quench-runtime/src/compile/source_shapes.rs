//! Cold compile-time items of `compile`, kept in this module to keep `compile` within its size.
use super::*;

/// `Compiler::promoted_local_plan`: the local slots a body keeps in registers, those a nested
/// function may write, and whether its mapped `arguments` is unaliased
/// (`Function::unaliased_arguments`).
#[derive(Default)]
pub(super) struct PromotedLocalPlan {
    pub(super) promoted_local_slots: Vec<u16>,
    pub(super) clobbered_local_slots: Vec<u16>,
    pub(super) unaliased_arguments: bool,
}

/// The closure reads of a program's functions (`bytecode::ClosureReads`), where every function
/// has its facts. A released class constructor's instance initializer is not at hand, so its
/// reads are unknown; `dynamic` marks every scope when the program names a private member.
pub(super) fn closure_reads_of(
    facts: &[capture_layout::FunctionFacts],
    functions: &[Option<BcFunction>],
    released: &FxHashMap<usize, Box<function_table::ReleasedFunction>>,
    reachable: &[bool],
    names_private_members: bool,
) -> Option<std::rc::Rc<crate::bytecode::ClosureReads>> {
    (facts.len() == functions.len()).then(|| {
        // A function without an entry reads as dynamic (`closure_reads`): an empty table marks
        // every scope.
        let dynamic_scopes: &[bool] = if names_private_members {
            &[]
        } else {
            reachable
        };
        std::rc::Rc::new(capture_layout::closure_reads(
            facts,
            dynamic_scopes,
            &instance_initializers(functions, |id| {
                released
                    .get(&id)
                    .is_some_and(|released| released.header.is_class_constructor)
            }),
        ))
    })
}

/// Each function's instance initializer; a released class constructor's is unknown, its record
/// not being at hand (`is_released_class_constructor`).
fn instance_initializers(
    functions: &[Option<BcFunction>],
    is_released_class_constructor: impl Fn(usize) -> bool,
) -> Vec<capture_layout::InstanceInitializer> {
    functions
        .iter()
        .enumerate()
        .map(|(id, function)| match function {
            Some(function) => {
                capture_layout::InstanceInitializer::Known(function.instance_initializer())
            }
            None if is_released_class_constructor(id) => {
                capture_layout::InstanceInitializer::Unknown
            }
            None => capture_layout::InstanceInitializer::Known(None),
        })
        .collect()
}

/// Whether a dynamic function's or an eval's parsed tree has the shape its `expected_shape` requires.
pub(super) fn dynamic_function_source_shape(
    program: &mut Program<'_>,
    expected_shape: ParsedProgramShape<'_>,
    wrapped_eval: bool,
    ordinary_private_context: bool,
) -> bool {
    match expected_shape {
        ParsedProgramShape::Any
        | ParsedProgramShape::FirstCallScript
        | ParsedProgramShape::KeptRecords
        | ParsedProgramShape::FirstCallChunk(_) => true,
        ParsedProgramShape::Eval(_, expected_span) => {
            !wrapped_eval
                || eval_method_body(program, ordinary_private_context)
                    .is_some_and(|body| Some(body.span) == expected_span)
        }
        ParsedProgramShape::DynamicFunction {
            parameter_list_end, ..
        } => dynamic_function_shape(program, parameter_list_end),
    }
}

/// Whether `program` is the generated `Function` wrapper of a dynamic function whose parameter
/// list ends at `parameter_list_end`, its self binding removed.
fn dynamic_function_shape(program: &mut Program<'_>, parameter_list_end: usize) -> bool {
    match program.body.as_mut_slice() {
        [Statement::ExpressionStatement(statement)] => match &mut statement.expression {
            Expression::ParenthesizedExpression(expression) => {
                match &mut expression.expression {
                    Expression::FunctionExpression(function) => {
                        let valid = function.id.as_ref().is_some_and(|identifier| {
                            identifier.name == DYNAMIC_FUNCTION_PUBLIC_NAME
                        }) && function.body.is_some()
                            && function.params.span.end as usize == parameter_list_end;
                        // The generated public source name is not a dynamic
                        // Function self binding. OXC still owns the grammar.
                        if valid {
                            function.id = None;
                        }
                        valid
                    }
                    _ => false,
                }
            }
            _ => false,
        },
        _ => false,
    }
}

/// The eval context of an eval's tree, whose wrapper (if any) is removed from `program`.
pub(super) fn eval_context_of<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    name: &str,
    expected_shape: ParsedProgramShape<'_>,
    wrapped_eval: bool,
    ordinary_private_context: bool,
) -> Result<Option<EvalContext>, Vec<Diagnostic>> {
    let eval_context = if let ParsedProgramShape::Eval(context, _) = expected_shape {
        if wrapped_eval {
            unwrap_wrapped_eval(program, allocator, name, ordinary_private_context)?;
        }
        Some(context)
    } else {
        None
    };
    Ok(eval_context)
}

/// Removes the wrapper of a wrapped eval's `program`, leaving its body as the program, and fails
/// with the eval's `return` outside a function, if the body has one.
fn unwrap_wrapped_eval<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    name: &str,
    ordinary_private_context: bool,
) -> Result<(), Vec<Diagnostic>> {
    let body =
        eval_method_body(program, ordinary_private_context).expect("validated eval context shape");
    let statements = std::mem::replace(
        &mut body.statements,
        oxc_allocator::Vec::new_in(&&*allocator),
    );
    let directives = std::mem::replace(
        &mut body.directives,
        oxc_allocator::Vec::new_in(&&*allocator),
    );
    program.body = statements;
    program.directives = directives;
    if let Some(span) = checks::walk(
        &program,
        checks::Passes {
            eval_return: true,
            ..Default::default()
        },
    )
    .eval_return
    {
        return Err(vec![Diagnostic {
            kind: DiagnosticKind::Syntax,
            source: name.into(),
            message: RETURN_OUTSIDE_FUNCTION_IN_EVAL.into(),
            span,
        }]);
    }
    Ok(())
}

/// The source of an eval whose body is wrapped in a method or function for its context.
pub(super) fn eval_method_source(
    source: &str,
    inherited_strict: bool,
    private_names: &[(String, String)],
    super_calls: bool,
    ordinary_private_context: bool,
) -> String {
    if private_names.is_empty() && !super_calls {
        let directive = if inherited_strict {
            "'use strict';\n"
        } else {
            ""
        };
        format!("{directive}({{__eval() {{\n{source}\n}}}})")
    } else {
        let ordinary_source;
        let source = if ordinary_private_context {
            ordinary_source = format!("(function() {{\n{source}\n}});");
            ordinary_source.as_str()
        } else {
            source
        };
        eval_context_source(source, private_names, super_calls)
    }
}
