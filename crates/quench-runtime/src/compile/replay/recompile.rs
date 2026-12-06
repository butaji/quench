use super::*;

/// The function `replay_wrapper` placed a plain function's source as.
pub(in crate::compile) fn wrapped_function<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Function<'a>> {
    match program.body.as_slice() {
        [oxc_ast::ast::Statement::FunctionDeclaration(function)] => Some(function),
        [oxc_ast::ast::Statement::ExportDefaultDeclaration(export)] => match &export.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                Some(function)
            }
            _ => None,
        },
        body => match single_expression(body)? {
            oxc_ast::ast::Expression::FunctionExpression(function) => Some(function),
            _ => None,
        },
    }
}
/// The arrow `replay_wrapper` placed in the body of a constructor or method.
pub(in crate::compile) fn wrapped_arrow<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::ArrowFunctionExpression<'a>> {
    let method = match single_expression(&program.body)? {
        oxc_ast::ast::Expression::ClassExpression(class) => match class.body.body.as_slice() {
            [oxc_ast::ast::ClassElement::MethodDefinition(method)] => &method.value,
            _ => return None,
        },
        oxc_ast::ast::Expression::ObjectExpression(object) => match object.properties.as_slice() {
            [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] => match &property.value {
                oxc_ast::ast::Expression::FunctionExpression(function) => function,
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    match single_expression(&method.body.as_ref()?.statements)? {
        oxc_ast::ast::Expression::ArrowFunctionExpression(arrow) => Some(arrow),
        _ => None,
    }
}
pub(crate) fn recompile_source(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
) -> Result<Recompiled, String> {
    let (replay, function_replay, text) = replayed_function(program, id)?;
    let header = program
        .functions
        .get(id as usize)
        .ok_or("no such function")?
        .header();
    let (start, end) = function_replay
        .call
        .source_span(header.source_span)
        .ok_or("the function has no source span")?;
    let snippet = replay_snippet(program, text, replay, &function_replay.call, start, end)?;
    // Sized as a program's parse is (`lazy_bodies::arena`, 32 bytes per source byte), so a large
    // function's tree fits its first chunk instead of adding chunks past the 6 bytes per byte here.
    let allocator = super::super::lazy_bodies::arena(&snippet.wrapped);
    let (parsed, lazy_bodies) = parse_recompiled(&allocator, &snippet, replay, start, end)?;
    let (mut function, entries) = compile_recompiled(
        program,
        replay,
        text,
        id,
        function_replay,
        &parsed.program,
        (snippet.delta, start, end),
        lazy_bodies,
    )?;
    // The function making this one named it after compiling it.
    function.inferred_name = header.inferred_name;
    Ok(Recompiled { function, entries })
}

/// The replay of function `id` of `program`, with the program's text, which the replay needs
/// whole: a program that keeps only part of its source has no replay to recompile from.
fn replayed_function(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
) -> Result<(&ProgramReplay, &FunctionReplay, &str), String> {
    let replay = program
        .replay
        .as_deref()
        .ok_or("the program keeps no replay")?;
    let function_replay = replay
        .functions
        .get(&id)
        .ok_or("the function is not replayable")?;
    let source = program
        .source
        .as_ref()
        .ok_or("the program keeps no source")?;
    if source.base != 0 {
        return Err("the program keeps part of its compiled source".into());
    }
    let text: &str = &source.text;
    Ok((replay, function_replay, text))
}

/// The snippet of a replayed function parsed again, with its spans moved into the program's text,
/// and the lazy bodies within it that the replay released.
fn parse_recompiled<'a>(
    allocator: &'a oxc_allocator::Allocator,
    snippet: &'a ReplaySnippet,
    replay: &ProgramReplay,
    start: u32,
    end: u32,
) -> Result<(oxc_parser::ParserReturn<'a>, rustc_hash::FxHashSet<u32>), String> {
    let mut parsed = parse_wrapped(allocator, &snippet.wrapped, replay.source_type)?;
    oxc_ast_visit::VisitMut::visit_program(&mut ShiftSpans(snippet.delta), &mut parsed.program);
    let lazy_bodies = lazy_bodies_within(&replay.lazy_bodies, start, end);
    super::super::lazy_bodies::stand_in(allocator, &mut parsed.program, &lazy_bodies);
    Ok((parsed, lazy_bodies))
}

/// The function `id` compiles to from its replayed call, parsed as `parsed` is with its spans
/// `delta` past the program's text, and the replay's entries for the compiled function.
fn compile_recompiled<'a>(
    program: &'a crate::bytecode::ResidualProgram,
    replay: &'a ProgramReplay,
    text: &'a str,
    id: u32,
    function_replay: &FunctionReplay,
    parsed: &oxc_ast::ast::Program<'_>,
    (delta, start, end): (u32, u32, u32),
    lazy_bodies: rustc_hash::FxHashSet<u32>,
) -> Result<
    (
        crate::bytecode::Function,
        Vec<(&'static str, usize, String, String)>,
    ),
    String,
> {
    let atoms = ReplayAtoms {
        table: &program.atoms,
        index: &replay.atoms,
        specialized: replay.specialized,
    };
    let mut compiler = replay_compiler(program, replay, text, &atoms);
    configure_replay(&mut compiler, program, replay, parsed, (delta, start, end));
    configure_sites(&mut compiler, program, id, replay);
    compiler.root_lexical_atoms = root_lexicals(program, replay, id);
    compiler.lazy.lazy_bodies = lazy_bodies;
    compiler.seek(function_replay.entry);
    compile_replayed_call(&mut compiler, &function_replay.call, parsed, id)?;
    let function = finish_replayed(&mut compiler, program, id, function_replay)?;
    let entries = replay_entries(&compiler, program);
    Ok((function, entries))
}
/// The script's own lexicals, which the load compiled every function knowing
/// (`Compiler::root_lexical_atoms`): a function compiled again reads them by declaration index
/// as the load's did. The root's are its own record's, which a replay of the root is building.
fn root_lexicals<'a>(
    program: &'a crate::bytecode::ResidualProgram,
    replay: &ProgramReplay,
    id: u32,
) -> std::borrow::Cow<'a, [crate::bytecode::Atom]> {
    let script = !replay.module_goal && program.kind == crate::bytecode::ProgramKind::Script;
    let root_index = crate::vm::ROOT_FUNCTION_ID as usize;
    let root = if id == crate::vm::ROOT_FUNCTION_ID {
        program.functions[root_index].record()
    } else {
        Some(program.function(root_index))
    };
    std::borrow::Cow::Borrowed(
        root.filter(|_| script)
            .map_or(&[], |root| root.global_lexical_atoms()),
    )
}

pub(super) fn replay_snippet(
    program: &crate::bytecode::ResidualProgram,
    text: &str,
    replay: &ProgramReplay,
    call: &ReplayCall,
    start: u32,
    end: u32,
) -> Result<ReplaySnippet, String> {
    let snippet = text
        .get(start as usize..end as usize)
        .ok_or("the source span lies outside the source")?;
    let strict = replay.module_goal
        || match call {
            ReplayCall::Plain(context) => context.inherited_strict,
            ReplayCall::Arrow(context) => context.inherited_strict,
            ReplayCall::ObjectMethod(context) => context.inherited_strict,
            ReplayCall::ClassMethod(_) => true,
        };
    let (prefix, suffix) = replay_wrapper(call, strict);
    let prefix = documented_prefix(program, text, start, prefix);
    let delta = start.wrapping_sub(prefix.len() as u32);
    Ok(ReplaySnippet {
        wrapped: format!("{prefix}{snippet}{suffix}"),
        delta,
    })
}
/// Compiles the wrapped source's function as `call` says the load compiled it: it must be
/// function `id`, and compile without errors.
pub(super) fn compile_replayed_call(
    compiler: &mut super::super::Compiler<'_>,
    call: &ReplayCall,
    program: &oxc_ast::ast::Program<'_>,
    id: u32,
) -> Result<(), String> {
    let made = match call {
        ReplayCall::Plain(context) => {
            let function =
                wrapped_function(program).ok_or("the wrapped source holds no function")?;
            compiler.compile_plain_function(function, context.clone())
        }
        ReplayCall::Arrow(context) => {
            let arrow = wrapped_arrow(program).ok_or("the wrapped source holds no arrow")?;
            compiler.compile_replayable_arrow(arrow, context.clone())
        }
        ReplayCall::ObjectMethod(context) => {
            let function =
                wrapped_object_method(program).ok_or("the wrapped source holds no method")?;
            compiler.compile_replayable_object_method(function, context.clone())
        }
        ReplayCall::ClassMethod(context) => {
            let method =
                wrapped_class_method(program).ok_or("the wrapped source holds no method")?;
            compiler.compile_replayable_class_method(method, context.clone())
        }
    };
    if made != id {
        return Err(format!("the replay compiled function {made}, not {id}"));
    }
    if let Some(error) = compiler.errors.first() {
        return Err(format!("the replay failed to compile: {}", error.message));
    }
    Ok(())
}
