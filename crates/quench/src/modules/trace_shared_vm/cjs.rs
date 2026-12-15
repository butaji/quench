//! The `cjs_lexer` binding: the export names of a CommonJS source, as `cjsLexerParse` reports them.

use super::*;
use crate::host::shared_vm::operation;

/// The `cjs_lexer` binding.
pub(crate) fn binding_cjs_lexer(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    let parse = context.host_function(operation!("cjsLexerParse"))?;
    put(context, binding, "parse", parse)?;
    Ok(binding)
}

/// The source a `cjsLexerParse` call analyses: absent or `null` is the empty source.
fn cjs_source_text(
    context: &mut NativeContext<'_>,
    args: &[RootId],
) -> Result<String, RootedError> {
    let absent = context.undefined();
    let source = args.first().copied().unwrap_or(absent);
    if is_undefined(context, source)
        || context
            .rooted_value(source)
            .is_some_and(|value| value.is_null())
    {
        return Ok(String::new());
    }
    match context.string_text(source)? {
        Some(source) => Ok(source),
        None => {
            let error = context.type_error_rooted("source must be a string")?;
            Err(context.throw(error))
        }
    }
}

pub(crate) fn cjs_lexer_parse(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source_text = cjs_source_text(context, args)?;
    if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
        return Err(context.native_execution_unavailable(
            "native source analysis required: CJS lexer is unavailable",
        ));
    }
    let (exports, reexports) = crate::host::shared_vm::commonjs_exports::parse(&source_text);
    let export_values = exports
        .iter()
        .map(|name| context.string_rooted(name))
        .collect::<Vec<_>>();
    let reexport_values = reexports
        .iter()
        .map(|name| context.string_rooted(name))
        .collect::<Vec<_>>();
    let export_values = context.array_rooted(&export_values)?;
    let reexport_values = context.array_rooted(&reexport_values)?;
    let global = context.global_root()?;
    let set_constructor = get(context, global, "Set")?;
    let export_set =
        context.construct_rooted(set_constructor, set_constructor, &[export_values])?;
    context.array_rooted(&[export_set, reexport_values])
}
