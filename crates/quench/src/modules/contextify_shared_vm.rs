//! `internalBinding('contextify')` (src/node_contextify.cc): compiled scripts, contextified
//! sandboxes and compiled functions.
//!
//! A context is a realm whose global stands for a sandbox object. Node intercepts every
//! global access and forwards it to the sandbox; here the sandbox's own properties are
//! copied onto the realm global before each evaluation and the global's changes copied back
//! after it, while the global's prototype, a proxy, forwards other names to the sandbox live.
//! A context's bookkeeping is a record kept on its sandbox under a private symbol, so it
//! lives exactly as long as the sandbox.
use crate::host::NodeHost;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::{
    Context, FIFTH_ARGUMENT, FOURTH_ARGUMENT, THIRD_ARGUMENT, arg, functions, get, is_null,
    node_state,
};
use crate::handle_table::HandleTable;
use quench_runtime::{CompiledScript, DescriptorFields, HostWeakRoot, RootId, RootedError};

/// A live `ContextifyScript`: its object, compiled code and source hash.
struct Script {
    identity: HostWeakRoot,
    compiled: CompiledScript,
    source_hash: u64,
}

/// Each live script by the id its private slot holds.
#[derive(Default)]
pub(crate) struct State {
    scripts: HandleTable<Script>,
    /// The index the next unnamed context's default name takes.
    pub(crate) next_context_name: u64,
}

mod globals;
mod magic_comment;
mod realm;
mod scripts;

use globals::sandbox_scope;
pub(crate) use globals::{scope_get, scope_has, within};
pub(crate) use realm::{
    console_method, context_record, find_record, is_context, reject_code_generation,
};
use realm::{disallow_code_generation, install_console};
pub(crate) use scripts::create_cached_data;
use scripts::{
    Offsets, SOURCE_MAP_URL_DIRECTIVE, SOURCE_URL_DIRECTIVE, compile, context_extensions, decorate,
    function_result, magic_comment, parameter_names, parsing_global, parsing_record,
    register_script, registered_script, report_cache, source_hash, wrapped_function,
    wrapped_source,
};

/// The positional arguments of `ContextifyScript` and `compileFunction` past the fifth
/// (the third to fifth are `THIRD_ARGUMENT`, `FOURTH_ARGUMENT` and `FIFTH_ARGUMENT`).
const PRODUCE_CACHED_DATA_ARG: usize = 5;
const PARSING_CONTEXT_ARG: usize = 6;
/// `compileFunction`'s `contextExtensions` and `params`.
const CONTEXT_EXTENSIONS_ARG: usize = 7;
const PARAMS_ARG: usize = 8;

/// The private symbols the binding keeps its facts under, built once per VM.
mod slot {
    pub(super) const CONTEXT: &str = "context";
    pub(super) const SCRIPT: &str = "script";
    pub(super) const DECORATED: &str = "decorated";
    pub(super) const ALL: [&str; 3] = [CONTEXT, SCRIPT, DECORATED];
}

/// A context record's fields.
mod record {
    /// The realm global standing for the sandbox.
    pub(super) const GLOBAL: &str = "global";
    /// The sandbox; the global itself for a context made without contextifying.
    pub(super) const SANDBOX: &str = "sandbox";
    /// Keys the realm global owned when it was made, as a null-prototype set.
    pub(super) const INTRINSIC: &str = "intrinsic";
    /// Each key last shared between global and sandbox, with the descriptor it then had.
    pub(super) const FORWARDED: &str = "forwarded";
    /// Evaluations running in the context.
    pub(super) const DEPTH: &str = "depth";
}

fn slots(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::js::memo(c, "\0binding:contextify-slots", |c| {
        let slots = c.null_object_rooted()?;
        for name in slot::ALL {
            let symbol = c.private_symbol_rooted(Some(name));
            c.assign_named_property_rooted(slots, name, symbol)?;
        }
        Ok(slots)
    })
}

fn slot_key(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let slots = slots(c)?;
    get(c, slots, name)
}

fn defined(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .is_some_and(|value| !value.is_undefined())
}

fn integer_argument(
    c: &mut Context<'_>,
    args: &[RootId],
    index: usize,
) -> Result<i64, RootedError> {
    let value = arg(c, args, index);
    if !defined(c, value) {
        return Ok(0);
    }
    Ok(c.to_number(value)? as i64)
}

use crate::modules::js::type_error;

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::js::memo(c, "\0binding:contextify", |c| {
        let binding = c.object_rooted()?;
        define_script_class(c, binding)?;
        functions(
            c,
            binding,
            &[
                (
                    "compileFunction",
                    crate::host::shared_vm::operation!("contextifyCompileFunction"),
                ),
                (
                    "makeContext",
                    crate::host::shared_vm::operation!("contextifyMakeContext"),
                ),
                (
                    "isContext",
                    crate::host::shared_vm::operation!("contextifyIsContext"),
                ),
            ],
        )?;
        Ok(binding)
    })
}

/// Defines `ContextifyScript` on the binding, with its prototype's methods.
fn define_script_class(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("contextifyScript"),
        "ContextifyScript",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    functions(
        c,
        prototype,
        &[
            (
                "createCachedData",
                crate::host::shared_vm::operation!("contextifyCreateCachedData"),
            ),
            (
                "runInContext",
                crate::host::shared_vm::operation!("contextifyRunInContext"),
            ),
        ],
    )?;
    // V8's prototype template lists `constructor` after the methods.
    let key = c.string_rooted("constructor");
    c.delete_property_rooted(prototype, key)?;
    define_data(c, prototype, &[(Key::Rooted(key), constructor)], Attrs::HIDDEN)?;
    let key = c.string_rooted("ContextifyScript");
    define_data(c, binding, &[(Key::Rooted(key), constructor)], Attrs::ENUMERABLE)?;
    Ok(())
}

/// The binding's `ContextifyScript`, the base of `vm.Script`.
pub(crate) fn script_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let binding = binding(c)?;
    get(c, binding, "ContextifyScript")
}

pub(crate) fn prune(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let dead: Vec<u64> = shared
        .borrow()
        .modules
        .vm_scripts
        .scripts
        .iter()
        .filter(|(_, script)| !runtime.host_weak_root_is_live(script.identity))
        .map(|(id, _)| id)
        .collect();
    for id in dead {
        let removed = shared.borrow_mut().modules.vm_scripts.scripts.remove(id);
        if let Some(script) = removed {
            runtime.release_host_weak_root(script.identity);
        }
    }
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        _: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        crate::host::startup_snapshot::require_quiescent(self.scripts.is_empty(), "a vm.Script")
    }
    pub(crate) fn read_snapshot(
        &mut self,
        _: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        Ok(())
    }
}

/// `new ContextifyScript(code, filename, lineOffset, columnOffset, cachedData,
/// produceCachedData, parsingContext)`.
pub(crate) fn script(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.new_target_rooted().is_none() || !c.is_object_rooted(receiver)? {
        return Err(type_error(
            c,
            "Class constructor ContextifyScript cannot be invoked without 'new'",
        ));
    }
    let source = arg(c, args, 0);
    let source = std::rc::Rc::new(c.to_string(source)?);
    let filename = arg(c, args, 1);
    let filename = c.to_string(filename)?;
    let offsets = Offsets::read(c, args, THIRD_ARGUMENT, FOURTH_ARGUMENT)?;
    let parsing_context = arg(c, args, PARSING_CONTEXT_ARG);
    let global = parsing_global(c, parsing_context)?;
    let compiled = compile(c, global, &source, &filename, offsets)?;
    let cached = arg(c, args, FIFTH_ARGUMENT);
    let produce = arg(c, args, PRODUCE_CACHED_DATA_ARG);
    report_cache(c, receiver, &source, cached, produce)?;
    let source_url = magic_comment(c, &source, SOURCE_URL_DIRECTIVE);
    c.assign_named_property_rooted(receiver, "sourceURL", source_url)?;
    let source_map_url = magic_comment(c, &source, SOURCE_MAP_URL_DIRECTIVE);
    c.assign_named_property_rooted(receiver, "sourceMapURL", source_map_url)?;
    register_script(c, receiver, compiled, source_hash(&source))?;
    Ok(receiver)
}

/// `ContextifyScript.prototype.runInContext(contextifiedObject, timeout, displayErrors,
/// breakOnSigint, breakOnFirstLine)`: a null context is the main context. The timeout and
/// SIGINT break are accepted but not enforced: the runtime's only interrupt terminates its
/// owner for good, which a timed-out script must survive.
pub(crate) fn run_in_context(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (script, _) = registered_script(c, receiver)?;
    let sandbox = arg(c, args, 0);
    let display_errors = arg(c, args, THIRD_ARGUMENT);
    let display_errors = !defined(c, display_errors) || c.truthy_rooted(display_errors)?;
    let result = if is_null(c, sandbox) {
        let global = c.global_root()?;
        c.evaluate_compiled_script_in_realm_rooted(global, &script)
    } else {
        let record = context_record(c, sandbox)?;
        within(c, record, |c, global| {
            c.evaluate_compiled_script_in_realm_rooted(global, &script)
        })
    };
    result.map_err(|error| {
        if display_errors {
            decorate(c, error)
        } else {
            error
        }
    })
}

/// `compileFunction(code, filename, lineOffset, columnOffset, cachedData,
/// produceCachedData, parsingContext, contextExtensions, params)`: the function, compiled
/// with each context extension as a scope around it, and its cache facts.
pub(crate) fn compile_function(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let source = arg(c, args, 0);
    let source = c.to_string(source)?;
    let filename = arg(c, args, 1);
    let filename = c.to_string(filename)?;
    let offsets = Offsets::read(c, args, THIRD_ARGUMENT, FOURTH_ARGUMENT)?;
    let parsing_context = arg(c, args, PARSING_CONTEXT_ARG);
    let record = parsing_record(c, parsing_context)?;
    let extension_values = arg(c, args, CONTEXT_EXTENSIONS_ARG);
    let extensions = context_extensions(c, extension_values)?;
    let parameter_values = arg(c, args, PARAMS_ARG);
    let parameters = parameter_names(c, parameter_values)?;
    let (wrapped, origin) = wrapped_source(extensions.len(), &parameters, offsets, &source);
    let evaluate = |c: &mut Context<'_>, global: RootId| {
        wrapped_function(c, global, &wrapped, &filename, origin, &extensions)
    };
    let function = match record {
        Some(record) => within(c, record, evaluate)?,
        None => {
            let global = c.global_root()?;
            evaluate(c, global)?
        }
    };
    let cache = (
        arg(c, args, FIFTH_ARGUMENT),
        arg(c, args, PRODUCE_CACHED_DATA_ARG),
    );
    function_result(c, function, &source, cache)
}

/// The record a context keeps: its realm's `global`, its `sandbox`, the intrinsics the realm
/// starts with, and the empty forwarded and depth state.
fn new_context_record(c: &mut Context<'_>, global: RootId, sandbox: RootId) -> Result<RootId, RootedError> {
    let record = c.null_object_rooted()?;
    c.assign_named_property_rooted(record, record::GLOBAL, global)?;
    c.assign_named_property_rooted(record, record::SANDBOX, sandbox)?;
    let intrinsic = c.null_object_rooted()?;
    let yes = c.boolean(true);
    let entries: Vec<(Key, RootId)> = c
        .own_keys_rooted(global)?
        .into_iter()
        .map(|key| (Key::Rooted(key), yes))
        .collect();
    define_data(c, intrinsic, &entries, Attrs::ENUMERABLE)?;
    c.assign_named_property_rooted(record, record::INTRINSIC, intrinsic)?;
    let forwarded = c.null_object_rooted()?;
    c.assign_named_property_rooted(record, record::FORWARDED, forwarded)?;
    let depth = c.number(0.0);
    c.assign_named_property_rooted(record, record::DEPTH, depth)?;
    Ok(record)
}

/// `makeContext(sandbox, name, origin, allowStrings, allowWasm, ownMicrotaskQueue,
/// importModuleDynamically)`: a new realm standing for `sandbox`, or for itself when
/// `sandbox` is a symbol (`vm.constants.DONT_CONTEXTIFY`). Returns the context object.
pub(crate) fn make_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let sandbox = arg(c, args, 0);
    let global = c.create_realm_rooted()?;
    install_console(c, global)?;
    let allow_strings = arg(c, args, FOURTH_ARGUMENT);
    if !c.truthy_rooted(allow_strings)? {
        disallow_code_generation(c, global)?;
    }
    let contextified = c.is_object_rooted(sandbox)?;
    let sandbox = if contextified { sandbox } else { global };
    let record = new_context_record(c, global, sandbox)?;
    if contextified {
        let scope = sandbox_scope(c, record, global)?;
        c.set_prototype_rooted(global, scope)?;
    }
    let key = slot_key(c, slot::CONTEXT)?;
    define_data(c, sandbox, &[(Key::Rooted(key), record)], Attrs::of(&[]))?;
    Ok(sandbox)
}

struct Scope {
    record: RootId,
    global: RootId,
    sandbox: RootId,
}

fn scope(c: &mut Context<'_>) -> Result<Scope, RootedError> {
    let record = c.host_function_data()?;
    let global = get(c, record, record::GLOBAL)?;
    let sandbox = get(c, record, record::SANDBOX)?;
    Ok(Scope {
        record,
        global,
        sandbox,
    })
}

/// Record `descriptor` as the last state `key` shared.
fn remember(
    c: &mut Context<'_>,
    record: RootId,
    key: RootId,
    descriptor: RootId,
) -> Result<(), RootedError> {
    let forwarded = get(c, record, record::FORWARDED)?;
    define_data(c, forwarded, &[(Key::Rooted(key), descriptor)], Attrs::ENUMERABLE)?;
    Ok(())
}

/// `set(target, key, value, receiver)`: a global write. It defines the global's own
/// property; outside an evaluation it also reaches the sandbox at once.
pub(crate) fn scope_set(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Scope {
        record,
        global,
        sandbox,
    } = scope(c)?;
    let [target, key, value, receiver] =
        [0, 1, THIRD_ARGUMENT, FOURTH_ARGUMENT].map(|index| arg(c, args, index));
    if !c.strict_equal_rooted(receiver, global)? {
        let stored = c.set_property_rooted(target, key, value, receiver)?;
        return Ok(c.boolean(stored));
    }
    if let Some(fields) = c.own_property_fields_rooted(sandbox, key)? {
        if fields.get.is_some() || fields.set.is_some() {
            let stored = c.set_property_rooted(sandbox, key, value, sandbox)?;
            return Ok(c.boolean(stored));
        }
    }
    if !c.define_data_property_rooted(global, key, value, true, true, true)? {
        return Ok(c.boolean(false));
    }
    let depth = get(c, record, record::DEPTH)?;
    if c.to_number(depth)? == 0.0 {
        c.set_property_rooted(sandbox, key, value, sandbox)?;
        let descriptor = c.own_property_descriptor_rooted(global, key)?;
        remember(c, record, key, descriptor)?;
    }
    Ok(c.boolean(true))
}
