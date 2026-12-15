//! `node:repl`: `REPLServer`, a readline `Interface` that evaluates each line (or the
//! lines a recoverable syntax error buffers) in its context and writes the result with
//! its writer; `.`-commands; and the interactive REPL `-i` starts.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, call_method, get, node_state, set};
use quench_runtime::{RootId, RootedError};

use errors::recoverable_class;
use output::writer;

#[path = "repl/commands.rs"]
mod commands;
#[path = "repl/construct.rs"]
mod construct;
#[path = "repl/context.rs"]
mod context;
#[path = "repl/errors.rs"]
mod errors;
#[path = "repl/eval.rs"]
mod eval;
#[path = "repl/input.rs"]
mod input;
#[path = "repl/output.rs"]
mod output;
#[path = "repl/prompt.rs"]
mod prompt;

pub(crate) use commands::{
    command_break, command_clear, command_exit, command_help, command_load, command_save,
    define_command,
};
pub(crate) use construct::construct;
pub(crate) use context::{
    builtin_get, builtin_set, create_context, reset_context, underscore_get_error,
    underscore_get_last, underscore_set_error, underscore_set_last,
};
pub(crate) use errors::recoverable;
pub(crate) use eval::{default_eval, is_valid_syntax};
pub(crate) use input::{finish, on_line};
pub(crate) use output::{colored_writer, writer_call};
pub(crate) use prompt::{
    clear_buffered_command, close, complete, display_prompt, set_prompt, setup_history,
};

const RESOURCE_PREFIX: &str = "REPL";
/// The module name the REPL's `require` resolves from (Node's `<repl>`).
const REPL_MODULE: &str = "<repl>";
const BUFFERED: &str = "\0quench:repl:buffered";
const INITIAL_PROMPT: &str = "_initialPrompt";

const PROTOTYPE_METHODS: [(&str, MarkedOperation); 10] = [
    ("setupHistory", marked_operation!("replSetupHistory")),
    (
        "clearBufferedCommand",
        marked_operation!("replClearBufferedCommand"),
    ),
    ("close", marked_operation!("replClose")),
    ("createContext", marked_operation!("replCreateContext")),
    ("resetContext", marked_operation!("replResetContext")),
    ("displayPrompt", marked_operation!("replDisplayPrompt")),
    ("setPrompt", marked_operation!("replSetPrompt")),
    ("complete", marked_operation!("replComplete")),
    (
        "completeOnEditorMode",
        marked_operation!("replCompleteOnEditorMode"),
    ),
    ("defineCommand", marked_operation!("replDefineCommand")),
];

const MODULE_CACHE: &str = "\0quench:repl:module";
const SERVER_CACHE: &str = "\0quench:repl:server";
const RECOVERABLE_CACHE: &str = "\0quench:repl:recoverable";

fn function(
    c: &mut Context<'_>,
    operation: quench_runtime::HostFunctionId,
    name: &str,
    data: RootId,
) -> Result<RootId, RootedError> {
    c.host_function_named_with_data(operation, name, data)
}

fn write(c: &mut Context<'_>, server: RootId, text: &str) -> Result<(), RootedError> {
    let output = get(c, server, "output")?;
    let text = c.string_rooted(text);
    call_method(c, output, "write", &[text])?;
    Ok(())
}

fn interface_constructor(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let readline = crate::host::shared_vm::commonjs::readline_module(c)?;
    get(c, readline, "Interface")
}

fn cache(c: &mut Context<'_>, name: &str) -> Option<RootId> {
    node_state(c).borrow().apis.builtin_cache.get(name).copied()
}

fn remember(c: &mut Context<'_>, name: &str, value: RootId) -> Result<RootId, RootedError> {
    let value = c.retain(value)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(name.to_owned(), value);
    Ok(value)
}

pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = cache(c, MODULE_CACHE) {
        return Ok(module);
    }
    let module = c.object_rooted()?;
    let undefined = c.undefined();
    let start = function(
        c,
        crate::host::shared_vm::operation!("replStart"),
        "start",
        undefined,
    )?;
    set(c, module, "start", start)?;
    let writer = writer(c)?;
    set(c, module, "writer", writer)?;
    let server = server_class(c)?;
    set(c, module, "REPLServer", server)?;
    for (name, description) in [
        ("REPL_MODE_SLOPPY", "repl-sloppy"),
        ("REPL_MODE_STRICT", "repl-strict"),
    ] {
        let symbol = c.symbol_rooted(Some(description));
        set(c, module, name, symbol)?;
    }
    let recoverable = recoverable_class(c)?;
    set(c, module, "Recoverable", recoverable)?;
    let valid = function(
        c,
        crate::host::shared_vm::operation!("replIsValidSyntax"),
        "isValidSyntax",
        undefined,
    )?;
    set(c, module, "isValidSyntax", valid)?;
    remember(c, MODULE_CACHE, module)
}

fn server_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("replServer"),
        "REPLServer",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let interface = interface_constructor(c)?;
    let parent = get(c, interface, "prototype")?;
    c.set_prototype_rooted(prototype, parent)?;
    c.set_prototype_rooted(constructor, interface)?;
    let undefined = c.undefined();
    for (name, operation) in PROTOTYPE_METHODS {
        let method = function(c, operation.id(), name, undefined)?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(install_key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[method],
        )?;
    }
    remember(c, SERVER_CACHE, constructor)
}

/// `repl.start([options])`.
pub(crate) fn start(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let constructor = match cache(c, SERVER_CACHE) {
        Some(constructor) => constructor,
        None => {
            module(c)?;
            cache(c, SERVER_CACHE).ok_or_else(|| RootedError::host("REPLServer missing"))?
        }
    };
    c.construct_rooted(constructor, constructor, args)
}

fn assign(c: &mut Context<'_>, target: RootId, source: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    call_method(c, object, "assign", &[target, source])?;
    Ok(())
}

pub(crate) fn emit_exit(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let server = c.host_function_data()?;
    let event = c.string_rooted("exit");
    call_method(c, server, "emit", &[event])?;
    Ok(c.undefined())
}

/// `node -i`: Node's welcome, then a REPL on stdin/stdout over the global object that
/// ends the process when it exits.
pub(crate) fn start_interactive(c: &mut Context<'_>) -> Result<(), RootedError> {
    let welcome = format!(
        "Welcome to Node.js v{}.\nType \".help\" for more information.\n",
        crate::modules::process_state::NODE_VERSION
    );
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process missing"))?;
    let stdout = get(c, process, "stdout")?;
    let welcome = c.string_rooted(&welcome);
    call_method(c, stdout, "write", &[welcome])?;
    let options = c.object_rooted()?;
    let yes = c.boolean(true);
    set(c, options, "useGlobal", yes)?;
    let undefined = c.undefined();
    let server = start(c, undefined, &[options])?;
    let exit = get(c, process, "exit")?;
    let leave = call_method(c, exit, "bind", &[process])?;
    let event = c.string_rooted("exit");
    call_method(c, server, "on", &[event, leave])?;
    Ok(())
}
