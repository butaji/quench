//! Building an interface: `InterfaceConstructor` and the constructors that call it.

use super::code_units::utf8_decoder;
use super::keypress::install_keypress_decoder;
use super::slot::Slot;
use super::{
    call_slot, invalid_type, invalid_value, is_function, number_option, text, thrown,
    DEFAULT_PROMPT, ESCAPE_CODE_TIMEOUT, HISTORY_SIZE, MIN_CRLF_DELAY, NO_HISTORY_ENTRY, TAB_SIZE,
};
use crate::modules::js::{
    arg, call_method, captures, closure, first_args, get, is_nullish, is_undefined, put, put_slot,
    Context, Outcome,
};
use crate::modules::stream_shared_vm::{
    next_tick, number, on, once, put_bool, put_number, truthy_member, Class,
};
use quench_runtime::{RootId, RootedError};

/// The arguments of `InterfaceConstructor`: input, output, completer and terminal.
pub(super) const INTERFACE_ARGUMENTS: usize = 4;
/// The position of the completer among the interface arguments.
const COMPLETER_ARGUMENT: usize = 2;
/// The `length` of a completer that takes the callback form, `(line, callback)`.
const CALLBACK_COMPLETER_ARITY: f64 = 2.0;

/// The values an interface is built from: its arguments, or the options object that
/// replaces them, with the history, signal and prompt the options may give.
struct Settings {
    input: RootId,
    output: RootId,
    completer: RootId,
    terminal: RootId,
    history: RootId,
    history_size: RootId,
    remove_duplicates: RootId,
    crlf_delay: RootId,
    signal: RootId,
    prompt: RootId,
}

/// The settings the constructor's arguments give, before any options object is read.
fn argument_settings(
    c: &mut Context<'_>,
    input: RootId,
    output: RootId,
    completer: RootId,
    terminal: RootId,
) -> Settings {
    let undefined = c.undefined();
    let prompt = text(c, DEFAULT_PROMPT);
    Settings {
        input,
        output,
        completer,
        terminal,
        history: undefined,
        history_size: undefined,
        remove_duplicates: undefined,
        crlf_delay: undefined,
        signal: undefined,
        prompt,
    }
}

/// `InterfaceConstructor(input, output, completer, terminal)`.
fn initialize(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let [input, output, completer, terminal] = first_args::<4>(c, args);
    put_defaults(c, this)?;
    let mut settings = argument_settings(c, input, output, completer, terminal);
    if !is_nullish(c, input) && truthy_member(c, input, "input")? {
        read_options(c, this, input, &mut settings)?;
    }
    check_settings(c, &mut settings)?;
    let empty = text(c, "");
    let terminal = store_settings(c, this, &settings, empty)?;
    let on_error = closure(
        c,
        crate::host::shared_vm::operation!("readlineInputError"),
        "onerror",
        &[this],
    )?;
    let undefined = c.undefined();
    put_slot(c, this, Slot::LineObjectStream, undefined)?;
    on(c, settings.input, "error", on_error)?;
    if terminal {
        attach_terminal(c, this, &settings, on_error)?;
    } else {
        attach_plain(c, this, &settings, on_error)?;
    }
    attach_signal(c, this, settings.signal)?;
    put(c, this, "line", empty)?;
    call_method(c, settings.input, "resume", &[])?;
    Ok(())
}

/// The state every interface starts with, before its arguments are read.
fn put_defaults(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let zero = c.number(0.0);
    put_slot(c, this, Slot::SawReturnAt, zero)?;
    put_bool(c, this, "isCompletionEnabled", true)?;
    let no = c.boolean(false);
    put_slot(c, this, Slot::SawKeyPress, no)?;
    let null = c.null();
    put_slot(c, this, Slot::PreviousKey, null)?;
    put_number(c, this, "escapeCodeTimeout", ESCAPE_CODE_TIMEOUT)?;
    put_number(c, this, "tabSize", TAB_SIZE)?;
    crate::modules::stream_shared_vm::module(c)?;
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| i.class(Class::Emitter))?;
    c.call_rooted(emitter, this, &[])?;
    Ok(())
}

/// The options object's settings, read in the order Node reads them.
fn read_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
    settings: &mut Settings,
) -> Result<(), RootedError> {
    settings.output = get(c, options, "output")?;
    settings.completer = get(c, options, "completer")?;
    settings.terminal = get(c, options, "terminal")?;
    settings.history = get(c, options, "history")?;
    settings.history_size = get(c, options, "historySize")?;
    settings.signal = get(c, options, "signal")?;
    read_tab_size(c, this, options)?;
    settings.remove_duplicates = get(c, options, "removeHistoryDuplicates")?;
    let given_prompt = get(c, options, "prompt")?;
    if !is_undefined(c, given_prompt) {
        settings.prompt = given_prompt;
    }
    read_escape_code_timeout(c, this, options)?;
    if c.truthy_rooted(settings.signal)? {
        crate::modules::util_shared_vm::validate_abort_signal(
            c,
            settings.signal,
            "options.signal",
        )?;
    }
    settings.crlf_delay = get(c, options, "crlfDelay")?;
    settings.input = get(c, options, "input")?;
    Ok(())
}

/// `options.tabSize`, when given, is a positive integer and becomes the interface's tab size.
fn read_tab_size(c: &mut Context<'_>, this: RootId, options: RootId) -> Result<(), RootedError> {
    let tab_size = get(c, options, "tabSize")?;
    if !is_undefined(c, tab_size) {
        let maximum = c.number(f64::from(u32::MAX));
        crate::modules::util_shared_vm::validate_integer(c, tab_size, "tabSize", 1.0, maximum)?;
        put(c, this, "tabSize", tab_size)?;
    }
    Ok(())
}

/// `options.escapeCodeTimeout`, when given, must be finite; it replaces the default.
fn read_escape_code_timeout(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let timeout = get(c, options, "escapeCodeTimeout")?;
    if is_undefined(c, timeout) {
        return Ok(());
    }
    if number_option(c, timeout).is_some_and(f64::is_finite) {
        put(c, this, "escapeCodeTimeout", timeout)
    } else {
        let current = get(c, this, "escapeCodeTimeout")?;
        Err(invalid_value(c, current, "input.escapeCodeTimeout"))
    }
}

/// Checks the completer, history and history size, and derives the defaults of the rest.
fn check_settings(c: &mut Context<'_>, settings: &mut Settings) -> Result<(), RootedError> {
    if !is_undefined(c, settings.completer) && !is_function(c, settings.completer) {
        return Err(invalid_value(c, settings.completer, "completer"));
    }
    if is_undefined(c, settings.history) {
        settings.history = c.array_rooted(&[])?;
    } else if !c.is_array_rooted(settings.history)? {
        return Err(invalid_type(
            c,
            settings.history,
            "history",
            "an instance of Array",
        ));
    }
    settings.history_size = if is_undefined(c, settings.history_size) {
        c.number(HISTORY_SIZE)
    } else {
        settings.history_size
    };
    check_history_size(c, settings.history_size)?;
    if is_undefined(c, settings.terminal) && !is_nullish(c, settings.output) {
        let tty = truthy_member(c, settings.output, "isTTY")?;
        settings.terminal = c.boolean(tty);
    }
    Ok(())
}

/// `historySize` is a number, and not negative.
fn check_history_size(c: &mut Context<'_>, history_size: RootId) -> Result<(), RootedError> {
    match number_option(c, history_size) {
        None => Err(invalid_type(
            c,
            history_size,
            "historySize",
            "of type number",
        )),
        Some(size) if size < 0.0 || size.is_nan() => {
            let received = crate::modules::util_shared_vm::range_error_received(c, history_size)?;
            let message = format!(
                "The value of \"historySize\" is out of range. It must be >= 0. Received {received}"
            );
            let built = c.range_error_rooted(&message).and_then(|error| {
                crate::modules::node_errors_shared_vm::decorate_range_error(
                    c,
                    error,
                    crate::modules::codes::OUT_OF_RANGE,
                )?;
                Ok(error)
            });
            Err(thrown(c, built))
        }
        Some(_) => Ok(()),
    }
}

/// Stores the settings as the interface's properties and private state; returns whether the
/// interface is a terminal.
fn store_settings(
    c: &mut Context<'_>,
    this: RootId,
    settings: &Settings,
    empty: RootId,
) -> Result<bool, RootedError> {
    put(c, this, "line", empty)?;
    let null = c.null();
    put_slot(c, this, Slot::SubstringSearch, null)?;
    put(c, this, "output", settings.output)?;
    put(c, this, "input", settings.input)?;
    for which in [Slot::UndoStack, Slot::RedoStack] {
        let stack = c.array_rooted(&[])?;
        put_slot(c, this, which, stack)?;
    }
    put(c, this, "history", settings.history)?;
    put(c, this, "historySize", settings.history_size)?;
    let ring = c.array_rooted(&[])?;
    put_slot(c, this, Slot::KillRing, ring)?;
    let zero = c.number(0.0);
    put_slot(c, this, Slot::KillRingCursor, zero)?;
    let remove = c.truthy_rooted(settings.remove_duplicates)?;
    put_bool(c, this, "removeHistoryDuplicates", remove)?;
    let delay = if c.truthy_rooted(settings.crlf_delay)? {
        c.to_number(settings.crlf_delay)?.max(MIN_CRLF_DELAY)
    } else {
        MIN_CRLF_DELAY
    };
    put_number(c, this, "crlfDelay", delay)?;
    put(c, this, "completer", settings.completer)?;
    call_method(c, this, "setPrompt", &[settings.prompt])?;
    let terminal = c.truthy_rooted(settings.terminal)?;
    put_bool(c, this, "terminal", terminal)?;
    Ok(terminal)
}

/// The listeners a terminal interface adds: its keypress and end, and the resize of its output.
fn terminal_closures(c: &mut Context<'_>, this: RootId) -> Result<[RootId; 3], RootedError> {
    let on_keypress = closure(
        c,
        crate::host::shared_vm::operation!("readlineInputKeypress"),
        "onkeypress",
        &[this],
    )?;
    let on_end = closure(
        c,
        crate::host::shared_vm::operation!("readlineInputTermEnd"),
        "ontermend",
        &[this],
    )?;
    let on_resize = closure(
        c,
        crate::host::shared_vm::operation!("readlineOutputResize"),
        "onresize",
        &[this],
    )?;
    Ok([on_keypress, on_end, on_resize])
}

/// A terminal interface reads keys raw, with the cursor at the start of the line.
fn enter_terminal_mode(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let yes = c.boolean(true);
    call_slot(c, this, Slot::SetRawMode, &[yes])?;
    put_bool(c, this, "terminal", true)?;
    put_number(c, this, "cursor", 0.0)?;
    put_number(c, this, "historyIndex", NO_HISTORY_ENTRY)?;
    Ok(())
}

/// A terminal interface: decoded keys, the resize of its output, and raw mode on its input.
fn attach_terminal(
    c: &mut Context<'_>,
    this: RootId,
    settings: &Settings,
    on_error: RootId,
) -> Result<(), RootedError> {
    let [on_keypress, on_end, on_resize] = terminal_closures(c, this)?;
    install_keypress_decoder(c, settings.input, this)?;
    on(c, settings.input, "keypress", on_keypress)?;
    on(c, settings.input, "end", on_end)?;
    enter_terminal_mode(c, this)?;
    if !is_nullish(c, settings.output) {
        on(c, settings.output, "resize", on_resize)?;
    }
    let detach = closure(
        c,
        crate::host::shared_vm::operation!("readlineDetach"),
        "onSelfCloseWithTerminal",
        &[
            settings.input,
            settings.output,
            on_keypress,
            on_error,
            on_end,
            on_resize,
        ],
    )?;
    once(c, this, "close", detach)
}

/// A plain interface: the lines and end of its input, decoded as UTF-8.
fn attach_plain(
    c: &mut Context<'_>,
    this: RootId,
    settings: &Settings,
    on_error: RootId,
) -> Result<(), RootedError> {
    let on_data = closure(
        c,
        crate::host::shared_vm::operation!("readlineInputData"),
        "ondata",
        &[this],
    )?;
    let on_end = closure(
        c,
        crate::host::shared_vm::operation!("readlineInputEnd"),
        "onend",
        &[this],
    )?;
    on(c, settings.input, "data", on_data)?;
    on(c, settings.input, "end", on_end)?;
    let undefined = c.undefined();
    let detach = closure(
        c,
        crate::host::shared_vm::operation!("readlineDetach"),
        "onSelfCloseWithoutTerminal",
        &[settings.input, undefined, on_data, on_error, on_end],
    )?;
    once(c, this, "close", detach)?;
    let decoder = utf8_decoder(c)?;
    put_slot(c, this, Slot::Decoder, decoder)
}

/// An `AbortSignal` given as an option: the interface closes when it aborts, or now if it
/// already has.
fn attach_signal(c: &mut Context<'_>, this: RootId, signal: RootId) -> Result<(), RootedError> {
    if !c.truthy_rooted(signal)? {
        return Ok(());
    }
    let aborted = closure(
        c,
        crate::host::shared_vm::operation!("readlineAborted"),
        "onAborted",
        &[this],
    )?;
    if truthy_member(c, signal, "aborted")? {
        next_tick(c, aborted, &[])?;
    } else {
        let options = c.object_rooted()?;
        put_bool(c, options, "once", true)?;
        let abort = text(c, "abort");
        call_method(c, signal, "addEventListener", &[abort, aborted, options])?;
        let unlisten = closure(
            c,
            crate::host::shared_vm::operation!("readlineUnlistenAbort"),
            "",
            &[signal, aborted],
        )?;
        once(c, this, "close", unlisten)?;
    }
    Ok(())
}

/// `InterfaceConstructor`, called by the classes that extend it.
pub(crate) fn interface_constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    initialize(c, this, args)?;
    Ok(c.undefined())
}

/// `new readline.Interface(input, output, completer, terminal)`: a legacy completer
/// (one argument) is adapted to the callback form.
pub(crate) fn legacy_constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let [class] = captures(c)?;
    let mut args: [RootId; INTERFACE_ARGUMENTS] = first_args(c, args);
    if c.new_target_rooted().is_none()
        && !(c.is_object_rooted(this)? && c.instance_of_rooted(this, class)?)
    {
        return c.construct_rooted(class, class, &args);
    }
    adapt_legacy_completer(c, &mut args)?;
    initialize(c, this, &args)?;
    Ok(c.undefined())
}

/// Adapts the completer the options object gives, or else the completer argument, when it
/// takes one argument.
fn adapt_legacy_completer(
    c: &mut Context<'_>,
    args: &mut [RootId; INTERFACE_ARGUMENTS],
) -> Result<(), RootedError> {
    let options = args[0];
    if !is_nullish(c, options) && truthy_member(c, options, "input")? {
        let completer = get(c, options, "completer")?;
        if is_legacy_completer(c, completer)? {
            let adapted = adapter_closure(c, completer)?;
            put(c, options, "completer", adapted)?;
        }
    } else if is_legacy_completer(c, args[COMPLETER_ARGUMENT])? {
        args[COMPLETER_ARGUMENT] = adapter_closure(c, args[COMPLETER_ARGUMENT])?;
    }
    Ok(())
}

fn is_legacy_completer(c: &mut Context<'_>, completer: RootId) -> Result<bool, RootedError> {
    Ok(is_function(c, completer) && number(c, completer, "length")? != CALLBACK_COMPLETER_ARITY)
}

fn adapter_closure(c: &mut Context<'_>, completer: RootId) -> Outcome {
    closure(
        c,
        crate::host::shared_vm::operation!("readlineCompleterAdapter"),
        "",
        &[completer],
    )
}

/// `(v, cb) => cb(null, completer(v))`.
pub(crate) fn completer_adapter(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [completer] = captures(c)?;
    let (value, callback) = (arg(c, args, 0), arg(c, args, 1));
    let undefined = c.undefined();
    let result = c.call_rooted(completer, undefined, &[value])?;
    let null = c.null();
    c.call_rooted(callback, undefined, &[null, result])
}

/// `new readlinePromises.Interface(...)`.
pub(crate) fn promises_constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if c.new_target_rooted().is_none() {
        let built =
            c.type_error_rooted("Class constructor Interface cannot be invoked without 'new'");
        return Err(thrown(c, built));
    }
    initialize(c, this, args)?;
    Ok(c.undefined())
}
