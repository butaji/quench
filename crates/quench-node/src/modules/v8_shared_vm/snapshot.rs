//! `node:v8` heap snapshots: V8's format holding only its synthetic root.

use crate::host::shared_vm::operation;
use crate::modules::js::{arg, call_method, get, is_undefined, node_state, put, Context};
use crate::modules::node_errors_shared_vm::{throw_coded, ErrorClass};
use crate::modules::util_shared_vm::{validate_object, validate_optional_boolean};
use quench_runtime::{RootId, RootedError};

const NOT_BUILDING_SNAPSHOT: &str =
    "Operation cannot be invoked when not building startup snapshot";

/// An empty heap snapshot in V8's format: Quench's heap is not walked into one, so the
/// snapshot holds only V8's synthetic root.
const EMPTY_HEAP_SNAPSHOT: &str = concat!(
    r#"{"snapshot":{"meta":{"node_fields":["type","name","id","self_size","edge_count","detachedness"],"#,
    r#""node_types":[["hidden","array","string","object","code","closure","regexp","number","native","synthetic","#,
    r#""concatenated string","sliced string","symbol","bigint","object shape"],"string","number","number","number","number"],"#,
    r#""edge_fields":["type","name_or_index","to_node"],"edge_types":[["context","element","property","internal","hidden","#,
    r#""shortcut","weak"],"string_or_number","node"],"trace_function_info_fields":["function_id","name","script_name","#,
    r#""script_id","line","column"],"trace_node_fields":["id","function_info_index","count","size","children"],"#,
    r#""sample_fields":["timestamp_us","last_assigned_id"],"location_fields":["object_index","script_id","line","column"]},"#,
    r#""node_count":1,"edge_count":0,"trace_function_count":0},"nodes":[9,0,1,0,0,0],"edges":[],"#,
    r#""trace_function_infos":[],"trace_tree":[],"samples":[],"locations":[],"strings":[""]}"#,
);

const HEAP_SNAPSHOT_EXTENSION: &str = "heapsnapshot";

/// `DiagnosticFilename`'s date and time fields and sequence width.
const SNAPSHOT_DATE_FORMAT: &str = "%Y%m%d";

const SNAPSHOT_TIME_FORMAT: &str = "%H%M%S";

const SNAPSHOT_SEQUENCE_WIDTH: usize = 3;

/// `getHeapSnapshotOptions(options)`'s validation.
fn validate_snapshot_options(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    if is_undefined(c, options) {
        return Ok(());
    }
    validate_object(c, options, "options")?;
    let expose_internals = get(c, options, "exposeInternals")?;
    validate_optional_boolean(c, expose_internals, "options.exposeInternals")?;
    let expose_numeric = get(c, options, "exposeNumericValues")?;
    validate_optional_boolean(c, expose_numeric, "options.exposeNumericValues").map(|_| ())
}

/// `getHeapSnapshot(options)`: a Readable of the snapshot's JSON.
pub(crate) fn get_heap_snapshot(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = arg(c, args, 0);
    validate_snapshot_options(c, options)?;
    let stream = crate::host::shared_vm::commonjs::stream_module(c)?;
    let readable = get(c, stream, "Readable")?;
    let stream_options = c.object_rooted()?;
    let read = c.host_function_named(operation!("streamNop"), "read")?;
    put(c, stream_options, "read", read)?;
    let snapshot = c.construct_rooted(readable, readable, &[stream_options])?;
    let chunk = crate::modules::buffer_shared_vm::from_bytes(c, EMPTY_HEAP_SNAPSHOT.as_bytes())?;
    let end = c.null();
    for value in [chunk, end] {
        call_method(c, snapshot, "push", &[value])?;
    }
    Ok(snapshot)
}

/// Node's `DiagnosticFilename`: `Heap.<date>.<time>.<pid>.<thread>.<sequence>.heapsnapshot`.
/// The sequence is the process's, as Node's is.
fn snapshot_filename(c: &mut Context<'_>) -> String {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let thread = node_state(c)
        .borrow()
        .modules
        .messaging
        .context
        .as_ref()
        .map_or(0, |context| context.thread_id);
    let now = chrono::Local::now();
    format!(
        "Heap.{}.{}.{}.{thread}.{sequence:0width$}.{HEAP_SNAPSHOT_EXTENSION}",
        now.format(SNAPSHOT_DATE_FORMAT),
        now.format(SNAPSHOT_TIME_FORMAT),
        std::process::id(),
        width = SNAPSHOT_SEQUENCE_WIDTH,
    )
}

/// `getValidatedPath(path)` for a string, Buffer or file URL.
fn validated_path(c: &mut Context<'_>, path: RootId) -> Result<String, RootedError> {
    if let Some(text) = c.string_text(path)? {
        return Ok(text);
    }
    if let Some(bytes) = crate::modules::serdes_shared_vm::view_bytes(c, path)? {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    let url = crate::host::shared_vm::commonjs::url_module(c)?;
    let url_class = get(c, url, "URL")?;
    if c.is_object_rooted(path)? && c.instance_of_rooted(path, url_class)? {
        let to_path = get(c, url, "fileURLToPath")?;
        let path = c.call_rooted(to_path, url, &[path])?;
        return c.to_string(path);
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            path,
            "path",
            "of type string or an instance of Buffer or URL",
        )?,
    )
}

/// `writeHeapSnapshot(filename, options)`: write the snapshot and return its file name.
pub(crate) fn write_heap_snapshot(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let filename = arg(c, args, 0);
    let filename = if is_undefined(c, filename) {
        None
    } else {
        Some(validated_path(c, filename)?)
    };
    let options = arg(c, args, 1);
    validate_snapshot_options(c, options)?;
    let filename = match filename {
        Some(filename) => filename,
        None => snapshot_filename(c),
    };
    if let Err(error) = std::fs::write(&filename, EMPTY_HEAP_SNAPSHOT) {
        let message = format!("{error}, open '{filename}'");
        return Err(throw_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::HEAP_SNAPSHOT_FAILED,
            &message,
        ));
    }
    Ok(c.string_rooted(&filename))
}

/// `startupSnapshot.isBuildingSnapshot()`: Node reads its flag cell, whose 0 means no.
/// Quench's startup snapshots are its own, never built from a user program.
pub(crate) fn is_building_snapshot(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    const NOT_BUILDING: f64 = 0.0;
    Ok(c.number(NOT_BUILDING))
}

/// The other `startupSnapshot` methods, which only a snapshot build may call.
pub(crate) fn not_building_snapshot(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::NOT_BUILDING_SNAPSHOT,
        NOT_BUILDING_SNAPSHOT,
    ))
}
