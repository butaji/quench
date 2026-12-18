//! Compiled scripts and functions: compiling guest source at a position, running it in a
//! context, the cache facts V8 reports for it and the decoration of errors it throws.
use super::*;
use crate::modules::node_errors_shared_vm::illegal_invocation;
use quench_runtime::fnv::{FNV_OFFSET_BASIS, fnv_bytes};

/// What precedes a source to start it at a positive line or column offset, which a
/// wrapper origin (a count of lines and columns discounted) cannot express.
const LINE_PADDING: &str = "\n";
const COLUMN_PADDING: &str = " ";
pub(super) const SOURCE_URL_DIRECTIVE: &str = "sourceURL";
pub(super) const SOURCE_MAP_URL_DIRECTIVE: &str = "sourceMappingURL";

/// The value of the last `//# name=value` directive in `source`, or undefined.
pub(super) fn magic_comment(c: &mut Context<'_>, source: &str, name: &str) -> RootId {
    match magic_comment::value(source, name) {
        Some(value) => c.string_rooted(value),
        None => c.undefined(),
    }
}

pub(super) fn source_hash(source: &str) -> u64 {
    fnv_bytes(FNV_OFFSET_BASIS, source.as_bytes())
}

/// The cached data for a source: the engine's cache tag, then the source's FNV-1a hash.
fn cached_data(c: &mut Context<'_>, source_hash: u64) -> Result<RootId, RootedError> {
    let bytes = [
        super::super::v8_shared_vm::cached_data_tag()
            .to_le_bytes()
            .as_slice(),
        &source_hash.to_le_bytes(),
    ]
    .concat();
    super::super::buffer_shared_vm::from_vec(c, bytes)
}

/// The cache facts V8 reports for a compilation. Quench compiles from source, so it
/// consumes supplied data as V8 consumes data it accepts: never rejected.
pub(super) fn report_cache(
    c: &mut Context<'_>,
    target: RootId,
    source: &str,
    cached: RootId,
    produce: RootId,
) -> Result<(), RootedError> {
    if defined(c, cached) {
        let rejected = c.boolean(false);
        c.assign_named_property_rooted(target, quench_runtime::static_name!("cachedDataRejected"), rejected)?;
    } else if c.truthy_rooted(produce)? {
        let data = cached_data(c, source_hash(source))?;
        c.assign_named_property_rooted(target, quench_runtime::static_name!("cachedData"), data)?;
        let yes = c.boolean(true);
        c.assign_named_property_rooted(target, quench_runtime::static_name!("cachedDataProduced"), yes)?;
    }
    Ok(())
}

/// Where a guest source starts: Node's line and column offsets. A negative offset is a
/// wrapper origin (lines and columns positions discount); a positive one, whitespace
/// before the source.
#[derive(Clone, Copy)]
pub(super) struct Offsets {
    line: i64,
    column: i64,
}

impl Offsets {
    pub(super) fn read(
        c: &mut Context<'_>,
        args: &[RootId],
        line: usize,
        column: usize,
    ) -> Result<Self, RootedError> {
        Ok(Self {
            line: integer_argument(c, args, line)?,
            column: integer_argument(c, args, column)?,
        })
    }

    pub(super) fn padding(self) -> String {
        let count = |offset: i64| usize::try_from(offset.max(0)).unwrap_or_default();
        LINE_PADDING.repeat(count(self.line)) + &COLUMN_PADDING.repeat(count(self.column))
    }

    pub(super) fn origin(self) -> (u32, u32) {
        let count = |offset: i64| u32::try_from(-offset.min(0)).unwrap_or(u32::MAX);
        (count(self.line), count(self.column))
    }
}

/// Compile `source` in `global`'s realm as a Script placed at `offsets`. Compile errors
/// carry no source position to decorate their stacks with.
pub(super) fn compile(
    c: &mut Context<'_>,
    global: RootId,
    source: &std::rc::Rc<String>,
    filename: &str,
    offsets: Offsets,
) -> Result<CompiledScript, RootedError> {
    let text = match offsets.padding() {
        padding if padding.is_empty() => std::rc::Rc::clone(source),
        padding => std::rc::Rc::new(padding + source.as_str()),
    };
    let (line, column) = offsets.origin();
    c.compile_script_in_realm_with_origin_owned(global, text, filename, line, column)
}

/// The global a script compiles in: its parsing context's, or the main realm's.
pub(super) fn parsing_global(
    c: &mut Context<'_>,
    parsing_context: RootId,
) -> Result<RootId, RootedError> {
    if defined(c, parsing_context) {
        let record = context_record(c, parsing_context)?;
        get(c, record, record::GLOBAL)
    } else {
        c.global_root()
    }
}

fn bind_script_slot(
    c: &mut Context<'_>,
    receiver: RootId,
    id: u64,
) -> Result<HostWeakRoot, RootedError> {
    let key = slot_key(c, slot::SCRIPT)?;
    let id_value = c.number(id as f64);
    define_data(c, receiver, &[(Key::Rooted(key), id_value)], Attrs::of(&[]))?;
    c.host_weak_root(receiver)
}

/// Keeps `compiled` as a live script under a fresh id, which `receiver`'s private slot holds.
pub(super) fn register_script(
    c: &mut Context<'_>,
    receiver: RootId,
    compiled: CompiledScript,
    source_hash: u64,
) -> Result<(), RootedError> {
    let id = node_state(c)
        .borrow_mut()
        .modules
        .vm_scripts
        .scripts
        .reserve()
        .ok_or_else(|| RootedError::host("vm script handle table exhausted"))?;
    let identity = match bind_script_slot(c, receiver, id) {
        Ok(identity) => identity,
        Err(error) => {
            node_state(c)
                .borrow_mut()
                .modules
                .vm_scripts
                .scripts
                .cancel_reserved(id);
            return Err(error);
        }
    };
    let script = Script {
        identity,
        compiled,
        source_hash,
    };
    node_state(c)
        .borrow_mut()
        .modules
        .vm_scripts
        .scripts
        .insert_reserved(id, script);
    Ok(())
}

/// `(compiled code, source hash)` of the script `receiver`.
pub(super) fn registered_script(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<(CompiledScript, u64), RootedError> {
    let key = slot_key(c, slot::SCRIPT)?;
    let id = if c.is_object_rooted(receiver)? {
        c.get_property_rooted(receiver, key)?
    } else {
        c.undefined()
    };
    let id = c.rooted_value(id).and_then(|value| value.as_number());
    let shared = node_state(c);
    let script = id.and_then(|id| {
        let state = shared.borrow();
        state
            .modules
            .vm_scripts
            .scripts
            .get(id as u64)
            .map(|script| (script.compiled.clone(), script.source_hash))
    });
    script.ok_or_else(|| illegal_invocation(c))
}

/// `ContextifyScript.prototype.createCachedData()`.
pub(crate) fn create_cached_data(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (_, source_hash) = registered_script(c, receiver)?;
    cached_data(c, source_hash)
}

/// Node's `DecorateErrorStack`: prefix an error's stack once with the source line it was
/// thrown at and a caret under its column.
pub(super) fn decorate(c: &mut Context<'_>, error: RootedError) -> RootedError {
    let Some(exception) = error.exception else {
        return error;
    };
    match decorate_stack(c, exception) {
        Ok(()) => error,
        Err(failure) => failure,
    }
}

fn decorate_stack(c: &mut Context<'_>, exception: RootId) -> Result<(), RootedError> {
    if !c.is_object_rooted(exception)? {
        return Ok(());
    }
    let decorated = slot_key(c, slot::DECORATED)?;
    let already = c.get_property_rooted(exception, decorated)?;
    if c.truthy_rooted(already)? {
        return Ok(());
    }
    let position = c.error_source_position_rooted(exception)?;
    let stack = get(c, exception, "stack")?;
    let (Some(stack), Some(position)) = (c.string_text(stack)?, position) else {
        return Ok(());
    };
    let source_line = position.source_line.unwrap_or_default();
    let underline: String = source_line
        .chars()
        .take(position.column_number.saturating_sub(1) as usize)
        .map(|character| if character == '\t' { '\t' } else { ' ' })
        .collect();
    let resource = position.script_name.unwrap_or_default();
    let arrow = format!(
        "{resource}:{}\n{source_line}\n{underline}^\n",
        position.line_number
    );
    let decorated_stack = c.string_rooted(&format!("{arrow}\n{stack}"));
    c.assign_named_property_rooted(exception, quench_runtime::static_name!("stack"), decorated_stack)?;
    let yes = c.boolean(true);
    define_data(c, exception, &[(Key::Rooted(decorated), yes)], Attrs::HIDDEN)?;
    Ok(())
}

/// The context `parsing_context` names, when it is one: the realm the function compiles in.
pub(super) fn parsing_record(
    c: &mut Context<'_>,
    parsing_context: RootId,
) -> Result<Option<RootId>, RootedError> {
    if defined(c, parsing_context) {
        Ok(Some(context_record(c, parsing_context)?))
    } else {
        Ok(None)
    }
}

/// The context extensions: values each scoping the function's body, none when absent.
pub(super) fn context_extensions(
    c: &mut Context<'_>,
    extensions: RootId,
) -> Result<Vec<RootId>, RootedError> {
    if !defined(c, extensions) {
        return Ok(Vec::new());
    }
    c.array_like_values_rooted(extensions)
}

/// The parameter names of a compiled function, none when absent.
pub(super) fn parameter_names(
    c: &mut Context<'_>,
    params: RootId,
) -> Result<Vec<String>, RootedError> {
    let mut parameters = Vec::new();
    if defined(c, params) {
        for parameter in c.array_like_values_rooted(params)? {
            parameters.push(c.to_string(parameter)?);
        }
    }
    Ok(parameters)
}

/// The wrapper's opening: a `with` scope per context extension, around a function taking
/// `parameters`.
pub(super) fn wrapper_prefix(extensions: usize, parameters: &[String]) -> String {
    let scopes: String = (0..extensions)
        .map(|index| format!("with (arguments[{index}]) "))
        .collect();
    format!(
        "(function () {{ {scopes}return function ({}) {{\n",
        parameters.join(", ")
    )
}

/// `compileFunction`'s source as the engine compiles it, `source` inside the wrapper and padded to
/// its offsets, and the origin the wrapped source's first line of `source` reports.
pub(super) fn wrapped_source(
    extensions: usize,
    parameters: &[String],
    offsets: Offsets,
    source: &impl std::fmt::Display,
) -> (String, (u32, u32)) {
    let prefix = wrapper_prefix(extensions, parameters);
    let (wrapper_lines, _) = quench_runtime::wrapper_origin(&prefix).unwrap_or_default();
    let suffix = "\n}; })";
    let (line, column) = offsets.origin();
    let wrapped = format!("{prefix}{}{source}{suffix}", offsets.padding());
    (wrapped, (wrapper_lines + line, column))
}

/// Evaluates the wrapper in `global`, then calls the function it returns with the context
/// extensions: the compiled function's closure.
pub(super) fn wrapped_function(
    c: &mut Context<'_>,
    global: RootId,
    wrapped: &str,
    filename: &str,
    origin: (u32, u32),
    extensions: &[RootId],
) -> Result<RootId, RootedError> {
    let outer = c.evaluate_specialized_script_in_realm_with_origin_rooted(
        global, wrapped, filename, origin.0, origin.1,
    )?;
    let undefined = c.undefined();
    c.call_rooted(outer, undefined, extensions)
}

/// The object `compileFunction` returns: the function, its source map URL and its cache
/// facts.
pub(super) fn function_result(
    c: &mut Context<'_>,
    function: RootId,
    source: &str,
    (cached, produce): (RootId, RootId),
) -> Result<RootId, RootedError> {
    let result = c.object_rooted()?;
    c.assign_named_property_rooted(result, quench_runtime::static_name!("function"), function)?;
    let source_map_url = magic_comment(c, source, SOURCE_MAP_URL_DIRECTIVE);
    c.assign_named_property_rooted(result, quench_runtime::static_name!("sourceMapURL"), source_map_url)?;
    report_cache(c, result, source, cached, produce)?;
    Ok(result)
}
