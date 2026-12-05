//! The `.`-commands of a REPL (`.break`, `.clear`, `.exit`, `.help`, `.save`, `.load`), their
//! default table, and `defineCommand`.
use super::context::reset_context;
use super::input::{evaluate_input, set_buffered};
use super::prompt::display_prompt;
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, call_method, get, set};
use quench_runtime::{RootId, RootedError};

const CLEAR_ALIAS_HELP: &str = "Alias for .break";
const HELP_FOOTER: &str = "\nPress Ctrl+C to abort current expression, Ctrl+D to exit the REPL\n";
/// The gap between a command's name and its help in `.help`.
const HELP_GAP: usize = 3;

/// The commands every REPL has: (name, help, operation).
const DEFAULT_COMMANDS: [(&str, &str, MarkedOperation); 6] = [
    (
        "break",
        "Sometimes you get stuck, this gets you out",
        marked_operation!("replCommandBreak"),
    ),
    (
        "clear",
        "Break, and also clear the local context",
        marked_operation!("replCommandClear"),
    ),
    (
        "exit",
        "Exit the REPL",
        marked_operation!("replCommandExit"),
    ),
    (
        "help",
        "Print this help message",
        marked_operation!("replCommandHelp"),
    ),
    (
        "save",
        "Save all evaluated commands in this REPL session to a file",
        marked_operation!("replCommandSave"),
    ),
    (
        "load",
        "Load JS from a file into the REPL session",
        marked_operation!("replCommandLoad"),
    ),
];

pub(super) fn define_default_commands(
    c: &mut Context<'_>,
    server: RootId,
) -> Result<(), RootedError> {
    let use_global = get(c, server, "useGlobal")?;
    let use_global = c.truthy_rooted(use_global)?;
    let commands = get(c, server, "commands")?;
    for (name, help, operation) in DEFAULT_COMMANDS {
        let help = if name == "clear" && use_global {
            CLEAR_ALIAS_HELP
        } else {
            help
        };
        let command = c.object_rooted()?;
        let help = c.string_rooted(help);
        set(c, command, "help", help)?;
        let undefined = c.undefined();
        let action = function(c, operation.id(), "action", undefined)?;
        set(c, command, "action", action)?;
        set(c, commands, name, command)?;
    }
    Ok(())
}

/// `defineCommand(keyword, cmd)`: a function is the command's action.
pub(crate) fn define_command(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let keyword = args.first().copied().unwrap_or(undefined);
    let keyword = c.to_string(keyword)?;
    let command = args.get(1).copied().unwrap_or(undefined);
    let command = if c.is_callable_rooted(command)? {
        let object = c.object_rooted()?;
        set(c, object, "action", command)?;
        object
    } else {
        let action = if c.is_object_rooted(command)? {
            get(c, command, "action")?
        } else {
            undefined
        };
        if !c.is_callable_rooted(action)? {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c,
                action,
                "cmd.action",
                "function",
            )?);
        }
        command
    };
    let commands = get(c, this, "commands")?;
    set(c, commands, &keyword, command)?;
    Ok(undefined)
}

pub(crate) fn command_break(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_buffered(c, this, "")?;
    display_prompt(c, this, &[])
}

pub(crate) fn command_clear(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_buffered(c, this, "")?;
    let use_global = get(c, this, "useGlobal")?;
    if !c.truthy_rooted(use_global)? {
        write(c, this, "Clearing context...\n")?;
        reset_context(c, this, &[])?;
    }
    display_prompt(c, this, &[])
}

pub(crate) fn command_exit(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    call_method(c, this, "close", &[])
}

pub(crate) fn command_help(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let commands = get(c, this, "commands")?;
    let mut names = Vec::new();
    for key in c.own_keys_rooted(commands)? {
        if let Some(name) = c.string_text(key)? {
            names.push(name);
        }
    }
    names.sort();
    let longest = names
        .iter()
        .map(|name| name.encode_utf16().count())
        .max()
        .unwrap_or_default();
    let mut text = String::new();
    for name in &names {
        let command = get(c, commands, name)?;
        let help = get(c, command, "help")?;
        let help = if c.truthy_rooted(help)? {
            Some(c.to_string(help)?)
        } else {
            None
        };
        let spaces = " ".repeat(longest - name.encode_utf16().count() + HELP_GAP);
        text.push_str(&format!(
            ".{name}{}\n",
            help.map(|help| format!("{spaces}{help}"))
                .unwrap_or_default()
        ));
    }
    text.push_str(HELP_FOOTER);
    write(c, this, &text)?;
    display_prompt(c, this, &[])
}

pub(crate) fn command_save(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let file = match args.first().copied() {
        Some(file) => c.to_string(file)?,
        None => String::new(),
    };
    let lines = get(c, this, "lines")?;
    let separator = c.string_rooted("\n");
    let text = call_method(c, lines, "join", &[separator])?;
    let text = c.to_string(text)?;
    let message = match std::fs::write(&file, text) {
        Ok(()) => format!("Session saved to: {file}\n"),
        Err(_) => format!("Failed to save: {file}\n"),
    };
    write(c, this, &message)?;
    display_prompt(c, this, &[])
}

/// `.load file`: the file evaluated as one input, as Node's editor mode does.
pub(crate) fn command_load(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let file = match args.first().copied() {
        Some(file) => c.to_string(file)?,
        None => String::new(),
    };
    match std::fs::metadata(&file) {
        Ok(metadata) if metadata.is_file() => match std::fs::read_to_string(&file) {
            Ok(source) => {
                let code = format!("{source}\n");
                evaluate_input(c, this, &code, source.trim_end())?;
            }
            Err(_) => write(c, this, &format!("Failed to load: {file}\n"))?,
        },
        Ok(_) => write(
            c,
            this,
            &format!("Failed to load: {file} is not a valid file\n"),
        )?,
        Err(_) => write(c, this, &format!("Failed to load: {file}\n"))?,
    }
    display_prompt(c, this, &[])
}
