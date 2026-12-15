//! `new REPLServer(...)`: the options and positional arguments a server is built from,
//! its interface, flags, evaluator and writer, and the state it starts with.
use super::commands::define_default_commands;
use super::context::reset_context;
use super::prompt::display_prompt;
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{call_method, get, is_nullish, node_state, set, Context};
use crate::modules::keys::DEFAULT_PROMPT;
use quench_runtime::{RootId, RootedError};

/// The options a positional `new REPLServer(prompt, stream, eval, useGlobal,
/// ignoreUndefined, replMode)` sets, by the index of the argument that holds each.
const POSITIONAL_OPTIONS: [(usize, &str); 4] = [
    (2, "eval"),
    (3, "useGlobal"),
    (4, "ignoreUndefined"),
    (5, "replMode"),
];

/// `new REPLServer(prompt | options[, stream, eval, useGlobal, ignoreUndefined, replMode])`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = c.object_rooted()?;
    let (stream, prompt) = read_arguments(c, options, args)?;
    default_streams(c, options, stream)?;
    let output = get(c, options, "output")?;
    let terminal = terminal_enabled(c, options, output)?;
    let use_colors = get(c, options, "useColors")?;
    let use_colors = if is_nullish(c, use_colors) {
        terminal
    } else {
        c.truthy_rooted(use_colors)?
    };
    let prompt = if is_nullish(c, prompt) {
        c.string_rooted(DEFAULT_PROMPT)
    } else {
        prompt
    };
    let server = new_interface(c, options, terminal, prompt)?;
    let use_colors_value = c.boolean(use_colors);
    set(c, server, "useColors", use_colors_value)?;
    copy_server_flags(c, options, server)?;
    let evaluate = server_evaluator(c, options)?;
    set(c, server, "eval", evaluate)?;
    let writer = server_writer(c, options, use_colors)?;
    set(c, server, "writer", writer)?;
    attach_server_state(c, server, prompt)?;
    display_prompt(c, server, &[])?;
    Ok(server)
}

/// Reads the server's options from its arguments: an options object (its `stream` or
/// `socket` option is returned), or the positional form, whose options are stored on
/// `options`. Returns the stream and the prompt.
fn read_arguments(
    c: &mut Context<'_>,
    options: RootId,
    args: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    let undefined = c.undefined();
    let argument = |index: usize| args.get(index).copied().unwrap_or(undefined);
    let first = argument(0);
    if c.is_object_rooted(first)? {
        assign(c, options, first)?;
        let stream = get(c, options, "stream")?;
        let stream = if c.truthy_rooted(stream)? {
            stream
        } else {
            get(c, options, "socket")?
        };
        let prompt = get(c, options, "prompt")?;
        return Ok((stream, prompt));
    }
    for (index, name) in POSITIONAL_OPTIONS {
        let value = argument(index);
        set(c, options, name, value)?;
    }
    Ok((argument(1), first))
}

/// The `input` and `output` streams of the options: when neither is given, the stream's
/// `stdin` and `stdout` (or the stream itself for both when it has neither).
fn default_streams(
    c: &mut Context<'_>,
    options: RootId,
    stream: RootId,
) -> Result<(), RootedError> {
    let input = get(c, options, "input")?;
    let output = get(c, options, "output")?;
    if c.truthy_rooted(input)? || c.truthy_rooted(output)? {
        return Ok(());
    }
    let stream = if c.truthy_rooted(stream)? {
        stream
    } else {
        node_state(c)
            .borrow()
            .process
            .module
            .ok_or_else(|| RootedError::host("process missing"))?
    };
    let stdin = get(c, stream, "stdin")?;
    let stdout = get(c, stream, "stdout")?;
    if c.truthy_rooted(stdin)? && c.truthy_rooted(stdout)? {
        set(c, options, "input", stdin)?;
        set(c, options, "output", stdout)?;
    } else {
        set(c, options, "input", stream)?;
        set(c, options, "output", stream)?;
    }
    Ok(())
}

/// Whether the REPL is a terminal: the `terminal` option, else the output's `isTTY`.
fn terminal_enabled(
    c: &mut Context<'_>,
    options: RootId,
    output: RootId,
) -> Result<bool, RootedError> {
    let terminal = get(c, options, "terminal")?;
    let terminal = if is_nullish(c, terminal) {
        get(c, output, "isTTY")?
    } else {
        terminal
    };
    c.truthy_rooted(terminal)
}

/// The readline `Interface` of the server, built from the interface options of `options`.
fn new_interface(
    c: &mut Context<'_>,
    options: RootId,
    terminal: bool,
    prompt: RootId,
) -> Result<RootId, RootedError> {
    let interface_options = c.object_rooted()?;
    for name in ["input", "output", "completer", "historySize"] {
        let value = get(c, options, name)?;
        set(c, interface_options, name, value)?;
    }
    let terminal_value = c.boolean(terminal);
    set(c, interface_options, "terminal", terminal_value)?;
    set(c, interface_options, "prompt", prompt)?;
    let interface = interface_constructor(c)?;
    let target = c
        .new_target_rooted()
        .unwrap_or_else(|| match cache(c, SERVER_CACHE) {
            Some(constructor) => constructor,
            None => interface,
        });
    c.construct_rooted(interface, target, &[interface_options])
}

/// Copies the flags of `options` onto the server: `useGlobal`, `ignoreUndefined` and
/// `breakEvalOnSigint` as booleans, `replMode` as given or `REPL_MODE_SLOPPY`; and the
/// initial values of the `_` and `.last` state.
fn copy_server_flags(
    c: &mut Context<'_>,
    options: RootId,
    server: RootId,
) -> Result<(), RootedError> {
    for name in [
        "useGlobal",
        "ignoreUndefined",
        "replMode",
        "breakEvalOnSigint",
    ] {
        let value = get(c, options, name)?;
        let value = if name == "replMode" && is_nullish(c, value) {
            let module = module(c)?;
            get(c, module, "REPL_MODE_SLOPPY")?
        } else if name == "replMode" {
            value
        } else {
            let flag = c.truthy_rooted(value)?;
            c.boolean(flag)
        };
        set(c, server, name, value)?;
    }
    let no = c.boolean(false);
    for name in ["underscoreAssigned", "underscoreErrAssigned", "editorMode"] {
        set(c, server, name, no)?;
    }
    let undefined = c.undefined();
    for name in ["last", "lastError"] {
        set(c, server, name, undefined)?;
    }
    Ok(())
}

/// The server's `eval`: the `eval` option when callable, else Node's `defaultEval`.
fn server_evaluator(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let evaluate = get(c, options, "eval")?;
    if c.is_callable_rooted(evaluate)? {
        return Ok(evaluate);
    }
    let undefined = c.undefined();
    function(
        c,
        crate::host::shared_vm::operation!("replDefaultEval"),
        "defaultEval",
        undefined,
    )
}

/// The server's `writer`: the `writer` option when callable, else `repl.writer`. With colours
/// on the default writer, a coloured copy of its options is used.
fn server_writer(
    c: &mut Context<'_>,
    options: RootId,
    use_colors: bool,
) -> Result<RootId, RootedError> {
    let requested_writer = get(c, options, "writer")?;
    let module = module(c)?;
    let default_writer = get(c, module, "writer")?;
    let writer = if c.is_callable_rooted(requested_writer)? {
        requested_writer
    } else {
        default_writer
    };
    if !(c.strict_equal_rooted(writer, default_writer)? && use_colors) {
        return Ok(writer);
    }
    let defaults = get(c, default_writer, "options")?;
    let colored = c.object_rooted()?;
    assign(c, colored, defaults)?;
    let yes = c.boolean(true);
    set(c, colored, "colors", yes)?;
    let writer = function(
        c,
        crate::host::shared_vm::operation!("replColoredWriter"),
        "writer",
        colored,
    )?;
    set(c, writer, "options", colored)?;
    Ok(writer)
}

/// The server's own state: its prompt, no buffered input, no commands yet and a fresh
/// context with the default commands, then the `line` and `close` listeners.
fn attach_server_state(
    c: &mut Context<'_>,
    server: RootId,
    prompt: RootId,
) -> Result<(), RootedError> {
    let commands = c.null_object_rooted()?;
    set(c, server, "commands", commands)?;
    install_members(
        c,
        server,
        &[Member::Data(
            Key::Name(INITIAL_PROMPT),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[prompt],
    )?;
    let lines = c.array_rooted(&[])?;
    set(c, server, "lines", lines)?;
    let empty = c.string_rooted("");
    crate::modules::private_slots::write(c, server, BUFFERED, empty)?;
    reset_context(c, server, &[])?;
    define_default_commands(c, server)?;
    attach_listeners(c, server)
}

fn attach_listeners(c: &mut Context<'_>, server: RootId) -> Result<(), RootedError> {
    for (event, operation) in [
        ("line", marked_operation!("replLine")),
        ("close", marked_operation!("replEmitExit")),
    ] {
        let listener = function(c, operation.id(), "", server)?;
        let event = c.string_rooted(event);
        call_method(c, server, "on", &[event, listener])?;
    }
    Ok(())
}
