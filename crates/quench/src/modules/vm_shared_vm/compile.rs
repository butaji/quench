//! `vm.compileFunction`: its arguments and options validated, then the binding compiles the
//! function and its cache fields are copied onto it.
use super::args::{
    OPTIONS_INDEX, is_undefined, kind, option, option_or, options_object, validate_buffer_source,
    validate_import_callback, validate_int32,
};
use super::*;
use crate::modules::contextify_shared_vm as contextify;
use crate::modules::js::{Context, arg, get};
use crate::modules::util_shared_vm::{argument_type_error, validate_boolean, validate_string};
use quench_runtime::{RootId, RootedError, ValueType};

const DEFAULT_FUNCTION_FILENAME: &str = "";

/// `vm.compileFunction`'s options, read but not yet validated.
struct FunctionOptions {
    filename: RootId,
    column: RootId,
    line: RootId,
    /// The `cachedData` option: code data a previous compilation produced.
    code_data: RootId,
    produce: RootId,
    parsing_context: RootId,
    extensions: RootId,
    import: RootId,
}

/// `vm.compileFunction(code, params, options)`.
pub(crate) fn compile_function(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = arg(c, args, 0);
    validate_string(c, code, "code")?;
    let params = arg(c, args, 1);
    let params = function_params(c, params)?;
    let options = arg(c, args, OPTIONS_INDEX);
    let options = options_object(c, options)?;
    let options = function_options(c, options)?;
    validate_function_options(c, &options)?;
    let result = contextify::compile_function(
        c,
        receiver,
        &[
            code,
            options.filename,
            options.line,
            options.column,
            options.code_data,
            options.produce,
            options.parsing_context,
            options.extensions,
            params,
        ],
    )?;
    let function = get(c, result, "function")?;
    copy_compile_fields(c, result, function)?;
    Ok(function)
}

/// The `params` of `compileFunction`: an array of strings, empty when undefined.
fn function_params(c: &mut Context<'_>, params: RootId) -> Result<RootId, RootedError> {
    let params = if is_undefined(c, params) {
        c.array_rooted(&[])?
    } else {
        params
    };
    if !c.is_array_rooted(params)? {
        return Err(argument_type_error(c, params, "params", "Array")?);
    }
    for (index, param) in c.array_like_values_rooted(params)?.into_iter().enumerate() {
        validate_string(c, param, &format!("params[{index}]"))?;
    }
    Ok(params)
}

/// Every `compileFunction` option read, defaults applied, before any is validated.
fn function_options(
    c: &mut Context<'_>,
    options: Option<RootId>,
) -> Result<FunctionOptions, RootedError> {
    let default_filename = c.string_rooted(DEFAULT_FUNCTION_FILENAME);
    let filename = option_or(c, options, "filename", default_filename)?;
    let zero = c.number(0.0);
    let column = option_or(c, options, "columnOffset", zero)?;
    let line = option_or(c, options, "lineOffset", zero)?;
    let code_data = option(c, options, "cachedData")?;
    let no = c.boolean(false);
    let produce = option_or(c, options, "produceCachedData", no)?;
    let parsing_context = option(c, options, "parsingContext")?;
    let no_extensions = c.array_rooted(&[])?;
    let extensions = option_or(c, options, "contextExtensions", no_extensions)?;
    let import = option(c, options, "importModuleDynamically")?;
    Ok(FunctionOptions {
        filename,
        column,
        line,
        code_data,
        produce,
        parsing_context,
        extensions,
        import,
    })
}

fn validate_function_options(
    c: &mut Context<'_>,
    options: &FunctionOptions,
) -> Result<(), RootedError> {
    validate_string(c, options.filename, "options.filename")?;
    validate_int32(c, options.column, "options.columnOffset")?;
    validate_int32(c, options.line, "options.lineOffset")?;
    if !is_undefined(c, options.code_data) {
        validate_buffer_source(c, options.code_data, "options.cachedData")?;
    }
    validate_boolean(c, options.produce, "options.produceCachedData")?;
    validate_parsing_context(c, options.parsing_context)?;
    validate_context_extensions(c, options.extensions)?;
    validate_import_callback(c, options.import, "options.importModuleDynamically")
}

/// `parsingContext`: undefined, or a context.
fn validate_parsing_context(c: &mut Context<'_>, context: RootId) -> Result<(), RootedError> {
    if !is_undefined(c, context) && contextify::find_record(c, context)?.is_none() {
        return Err(argument_type_error(
            c,
            context,
            "options.parsingContext",
            "Context",
        )?);
    }
    Ok(())
}

/// `contextExtensions`: an array of objects or nulls.
fn validate_context_extensions(c: &mut Context<'_>, extensions: RootId) -> Result<(), RootedError> {
    if !c.is_array_rooted(extensions)? {
        return Err(argument_type_error(
            c,
            extensions,
            "options.contextExtensions",
            "Array",
        )?);
    }
    for (index, extension) in c
        .array_like_values_rooted(extensions)?
        .into_iter()
        .enumerate()
    {
        if kind(c, extension) != ValueType::Object && kind(c, extension) != ValueType::Null {
            return Err(argument_type_error(
                c,
                extension,
                &format!("options.contextExtensions[{index}]"),
                "Object",
            )?);
        }
    }
    Ok(())
}

/// The compile fields of the binding's result, copied onto the compiled function.
fn copy_compile_fields(
    c: &mut Context<'_>,
    result: RootId,
    function: RootId,
) -> Result<(), RootedError> {
    for name in ["cachedDataProduced", "cachedData", "cachedDataRejected"] {
        let value = get(c, result, name)?;
        if !is_undefined(c, value) {
            c.assign_named_property_rooted(function, name, value)?;
        }
    }
    Ok(())
}
