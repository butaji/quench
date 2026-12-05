//! `defaultEval`, the evaluator a REPL server uses: a line that looks like an object
//! literal is tried as an expression first, a syntax error more input can complete is a
//! `Recoverable`, and `isValidSyntax`.
use super::errors::report_error;
use super::*;
use crate::modules::js::{Context, call_method, get, set};
use quench_runtime::{RootId, RootedError};

/// The positions of `defaultEval(code, context, file, callback)`'s arguments after `code`.
const CONTEXT_ARGUMENT: usize = 1;
const FILE_ARGUMENT: usize = 2;
const CALLBACK_ARGUMENT: usize = 3;
/// Backticks open and close a template literal in pairs.
const TEMPLATE_DELIMITERS_PER_LITERAL: usize = 2;
/// SyntaxError messages of input that more lines can complete (Node's `isRecoverableError`).
const RECOVERABLE_MESSAGES: [&str; 3] = [
    "Unexpected end of input",
    "Unterminated template literal",
    "missing ) after argument list",
];

/// Node's `defaultEval`: an object-literal-looking line is tried as an expression first;
/// a syntax error more input can complete is a `Recoverable`.
pub(crate) fn default_eval(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let code = args.first().copied().unwrap_or(undefined);
    let code = c.to_string(code)?;
    let context = args.get(CONTEXT_ARGUMENT).copied().unwrap_or(undefined);
    let file = args.get(FILE_ARGUMENT).copied().unwrap_or(undefined);
    let callback = args.get(CALLBACK_ARGUMENT).copied().unwrap_or(undefined);
    let null = c.null();
    if code == "\n" {
        c.call_rooted(callback, undefined, &[null])?;
        return Ok(undefined);
    }
    let trimmed = code.trim();
    let strict = strict_mode(c, this)?;
    let sources = candidate_sources(&code, trimmed, strict);
    let vm = crate::host::shared_vm::commonjs::vm_module(c)?;
    let script_class = get(c, vm, "Script")?;
    let options = script_options(c, file)?;
    let (compiled, failure) = compile_candidates(c, script_class, &sources, options)?;
    let completion = match (compiled, failure) {
        (Some(script), _) => match run_script(c, this, script, options, context)? {
            Some(value) => (null, value),
            None => return Ok(undefined),
        },
        (None, Some(error)) => syntax_completion(c, error, &code)?,
        (None, None) => (null, undefined),
    };
    c.call_rooted(callback, undefined, &[completion.0, completion.1])?;
    Ok(undefined)
}

/// Whether `this` REPL evaluates in strict mode (`replMode` is `REPL_MODE_STRICT`).
fn strict_mode(c: &mut Context<'_>, this: RootId) -> Result<bool, RootedError> {
    let mode = get(c, this, "replMode")?;
    let module = module(c)?;
    let strict = get(c, module, "REPL_MODE_STRICT")?;
    c.strict_equal_rooted(mode, strict)
}

/// The sources a line is compiled as, in order: the line as an object-literal expression
/// when it looks like one, then as written; in strict mode each is prefixed with
/// `'use strict'`.
fn candidate_sources(code: &str, trimmed: &str, strict: bool) -> Vec<String> {
    let wrapped = trimmed.starts_with('{') && !trimmed.ends_with(';');
    let mut candidates = Vec::new();
    if wrapped {
        candidates.push(format!("({trimmed})\n"));
    }
    candidates.push(code.to_owned());
    if strict {
        candidates
            .iter()
            .map(|candidate| format!("'use strict'; void 0;\n{candidate}"))
            .collect()
    } else {
        candidates
    }
}

/// The options a REPL's `Script`s compile and run with: `filename` and `displayErrors`.
fn script_options(c: &mut Context<'_>, file: RootId) -> Result<RootId, RootedError> {
    let options = c.object_rooted()?;
    set(c, options, "filename", file)?;
    let yes = c.boolean(true);
    set(c, options, "displayErrors", yes)?;
    Ok(options)
}

/// The first source that compiles, as a `Script`; else the exception of the last one.
fn compile_candidates(
    c: &mut Context<'_>,
    script_class: RootId,
    sources: &[String],
    options: RootId,
) -> Result<(Option<RootId>, Option<RootId>), RootedError> {
    let mut failure = None;
    for (index, source) in sources.iter().enumerate() {
        let source = c.string_rooted(source);
        match c.construct_rooted(script_class, script_class, &[source, options]) {
            Ok(script) => return Ok((Some(script), None)),
            Err(RootedError {
                exception: Some(error),
                ..
            }) if index + 1 == sources.len() => failure = Some(error),
            Err(RootedError {
                exception: Some(_), ..
            }) => {}
            Err(error) => return Err(error),
        }
    }
    Ok((None, failure))
}

/// Runs a compiled script in the REPL's context. A thrown error is reported here and
/// yields `None`: Node's domain reports a thrown evaluation without its callback.
fn run_script(
    c: &mut Context<'_>,
    this: RootId,
    script: RootId,
    options: RootId,
    context: RootId,
) -> Result<Option<RootId>, RootedError> {
    let use_global = get(c, this, "useGlobal")?;
    let result = if c.truthy_rooted(use_global)? {
        call_method(c, script, "runInThisContext", &[options])
    } else {
        call_method(c, script, "runInContext", &[context, options])
    };
    match result {
        Ok(value) => Ok(Some(value)),
        Err(RootedError {
            exception: Some(error),
            ..
        }) => {
            report_error(c, this, error, None)?;
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The callback arguments of a line that failed to compile: a `Recoverable` when more input
/// can complete it, else the syntax error itself.
fn syntax_completion(
    c: &mut Context<'_>,
    error: RootId,
    code: &str,
) -> Result<(RootId, RootId), RootedError> {
    if !recoverable_syntax(c, error, code)? {
        let undefined = c.undefined();
        return Ok((error, undefined));
    }
    let constructor =
        cache(c, RECOVERABLE_CACHE).ok_or_else(|| RootedError::host("Recoverable missing"))?;
    let recoverable = c.construct_rooted(constructor, constructor, &[error])?;
    let undefined = c.undefined();
    Ok((recoverable, undefined))
}

fn recoverable_syntax(c: &mut Context<'_>, error: RootId, code: &str) -> Result<bool, RootedError> {
    let message = get(c, error, "message")?;
    let message = c.string_text(message)?.unwrap_or_default();
    let unclosed_template = code.matches('`').count() % TEMPLATE_DELIMITERS_PER_LITERAL == 1;
    Ok(RECOVERABLE_MESSAGES.contains(&message.as_str()) || unclosed_template)
}

pub(crate) fn is_valid_syntax(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let code = args.first().copied().unwrap_or(undefined);
    let vm = crate::host::shared_vm::commonjs::vm_module(c)?;
    let script_class = get(c, vm, "Script")?;
    let valid = match c.construct_rooted(script_class, script_class, &[code]) {
        Ok(_) => true,
        Err(RootedError {
            exception: Some(_), ..
        }) => false,
        Err(error) => return Err(error),
    };
    Ok(c.boolean(valid))
}
