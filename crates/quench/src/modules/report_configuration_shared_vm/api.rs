//! The report's public API: `process.report.getReport` and `writeReport` and the binding's
//! versions of them. A report describes the error it is given, and is written to stdout,
//! stderr or a file in the report directory.
use super::document::document;
use super::header::{thread_id, LocalTime, Trigger};
use super::*;
use crate::modules::js::{arg, node_state, Context};
use quench_runtime::{RootId, RootedError};

/// The event a script's report names (`header.event`).
const API_EVENT: &str = "JavaScript API";

/// `ERR_SYNTHETIC`, the error a report without one describes the stack of.
fn synthetic_error(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let error = context.error_rooted("JavaScript Callstack")?;
    crate::modules::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::SYNTHETIC,
    )?;
    Ok(error)
}

/// `validateObject(err, 'err')`, or `ERR_SYNTHETIC` when there is none.
fn report_error(context: &mut Context<'_>, error: RootId) -> Result<RootId, RootedError> {
    if context
        .rooted_value(error)
        .is_some_and(|value| value.is_undefined())
    {
        return synthetic_error(context);
    }
    if !context.is_object_rooted(error)?
        || context.is_callable_rooted(error)?
        || context.is_array_rooted(error)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, error, "err", "object",
        )?);
    }
    Ok(error)
}

/// `process.report.getReport([err])`.
pub(crate) fn get_report(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = arg(context, args, 0);
    let error = report_error(context, error)?;
    document(context, API_EVENT, Trigger::GetReport, None, Some(error))
}

/// The binding's `getReport(err)`: the report's JSON text.
pub(crate) fn binding_get_report(
    context: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let document = get_report(context, receiver, args)?;
    context.stringify_json_rooted(document)
}

/// `process.report.writeReport([file][, err])`: the name of the file written.
pub(crate) fn write_report(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (mut file, mut error) = (arg(context, args, 0), arg(context, args, 1));
    if context.is_object_rooted(file)? {
        error = file;
        file = context.undefined();
    }
    let file = if context
        .rooted_value(file)
        .is_some_and(|value| value.is_undefined())
    {
        None
    } else {
        let Some(name) = context.string_text(file)? else {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                context, file, "file", "string",
            )?);
        };
        if name.contains('\0') {
            return Err(crate::modules::util_shared_vm::argument_value_error(
                context,
                file,
                "path",
                "must be a string, Uint8Array, or URL without null bytes",
            )?);
        }
        Some(name)
    };
    let error = report_error(context, error)?;
    let name = write(context, API_EVENT, Trigger::Api, file, Some(error))?;
    Ok(context.string_rooted(&name))
}

/// Writes a report to `file`, the configured filename, or a generated name, in the report
/// directory or the working directory: returns the name.
pub(super) fn write(
    context: &mut Context<'_>,
    event: &str,
    trigger: Trigger,
    file: Option<String>,
    error: Option<RootId>,
) -> Result<String, RootedError> {
    let configured = text(context, Text::Filename);
    let name = match file {
        Some(file) => file,
        None if !configured.is_empty() => configured,
        None => generated_name(context),
    };
    let document = document(context, event, trigger, Some(&name), error)?;
    let json = report_json(context, document)?;
    emit(context, &name, &json);
    Ok(name)
}

/// The report's JSON text: compact when `compact` is set, else pretty-printed.
fn report_json(context: &mut Context<'_>, document: RootId) -> Result<String, RootedError> {
    let json = context.stringify_json_rooted(document)?;
    let json = context.to_string(json)?;
    if flag(context, Flag::Compact) {
        return Ok(json);
    }
    let parsed: serde_json::Value =
        serde_json::from_str(&json).map_err(|error| RootedError::host(error.to_string()))?;
    serde_json::to_string_pretty(&parsed).map_err(|error| RootedError::host(error.to_string()))
}

/// Prints the report on stdout or stderr, or writes it to the file `name`.
fn emit(context: &mut Context<'_>, name: &str, json: &str) {
    match name {
        STDOUT => println!("{json}"),
        STDERR => eprintln!("{json}"),
        _ => write_file(context, name, json),
    }
}

/// Writes the report to `name` in the report directory; a failure is reported on stderr.
fn write_file(context: &mut Context<'_>, name: &str, json: &str) {
    let directory = std::path::PathBuf::from(text(context, Text::Directory));
    let path = node_state(context)
        .borrow()
        .cwd
        .resolve_io_path(&directory.join(name));
    eprintln!("\nWriting Node.js report to file: {name}");
    if let Err(failure) = std::fs::write(&path, format!("{json}\n")) {
        eprintln!(
            "\nFailed to open Node.js report file: {name} directory: {} (errno: {})",
            directory.display(),
            failure.raw_os_error().unwrap_or_default()
        );
        return;
    }
    eprintln!("Node.js report completed");
}

/// `report.YYYYMMDD.HHMMSS.<pid>.<thread>.<sequence>.json`.
fn generated_name(context: &mut Context<'_>) -> String {
    let sequence = {
        let state = node_state(context);
        let mut state = state.borrow_mut();
        state.config.report.sequence += 1;
        state.config.report.sequence
    };
    let time = LocalTime::now();
    format!(
        "report.{:04}{:02}{:02}.{:02}{:02}{:02}.{}.{}.{sequence:03}.json",
        time.year,
        time.month,
        time.day,
        time.hour,
        time.minute,
        time.second,
        std::process::id(),
        thread_id(context),
    )
}
