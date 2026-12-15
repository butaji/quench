//! Event handling for one recursive watch: rescans, stat refresh and change reporting.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

const WATCH_FILE_ARGUMENT: usize = 2;
const CAPTURED_ARGUMENT: usize = 3;
const FILENAME_ARGUMENT: usize = 5;

/// Argument `index` of the call, or `undefined` where the call passed fewer.
fn arg_or_undefined(context: &mut NativeContext<'_>, args: &[RootId], index: usize) -> RootId {
    args.get(index)
        .copied()
        .unwrap_or_else(|| context.undefined())
}

pub(crate) fn notify(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let watcher = args.first().copied().unwrap_or_else(|| context.undefined());
    let data = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let mut file = arg_or_undefined(context, args, WATCH_FILE_ARGUMENT);
    let mut captured = arg_or_undefined(context, args, CAPTURED_ARGUMENT);
    if closed(context, data)? {
        return Ok(context.undefined());
    }
    let filename = arg_or_undefined(context, args, FILENAME_ARGUMENT);
    if is_directory_child_event(context, captured, filename)? {
        let undefined = context.undefined();
        let child = operation(context, "join", undefined, &[file, filename])?;
        let record = map_get(context, data, child)?;
        if is_nullish(context, record) {
            rescan_missing_directory(context, watcher, data, file)?;
            return Ok(context.undefined());
        }
        file = child;
        captured = record;
    }
    let existing = map_get(context, data, file)?;
    let previous = previous_stats(context, existing)?;
    let current = refresh_stats(context, data, file, existing)?;
    let deleted = is_deleted(context, previous, current)?;
    let name = relative(context, data, file)?;
    if deleted {
        map_delete(context, data, file)?;
        close_child(context, captured)?;
        emit(context, watcher, "rename", name)?;
        unwatch_tree(context, data, file)?;
    } else {
        let current = current.expect("successful current stat");
        report_change(context, watcher, data, file, existing, current, name)?;
    }
    Ok(context.undefined())
}

/// Whether an event names an entry inside a watched directory (a real one, not a link).
fn is_directory_child_event(
    context: &mut NativeContext<'_>,
    captured: RootId,
    filename: RootId,
) -> Result<bool, RootedError> {
    let stats = get(context, captured, "stats")?;
    let directory = method(context, stats, "isDirectory")?;
    let symbolic = get(context, captured, "symbolic")?;
    Ok(context.truthy_rooted(directory)?
        && !context.truthy_rooted(symbolic)?
        && !is_nullish(context, filename))
}

/// A directory appeared or vanished under an unknown path: rescan it, or drop it.
fn rescan_missing_directory(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    file: RootId,
) -> Result<(), RootedError> {
    // Rescanning registers newly discovered paths and their descendants
    // through the same entry policy used during initial discovery.
    let options = context.object_rooted()?;
    let no = context.boolean(false);
    install_members(
        context,
        options,
        &[
            Member::Data(Key::Name("throwIfNoEntry"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[no],
    )?;
    let current = fs_call(context, "statSync", &[file, options])?;
    if is_nullish(context, current) {
        let name = relative(context, data, file)?;
        emit(context, watcher, "rename", name)?;
        unwatch_tree(context, data, file)?;
    } else {
        watch_folder(context, watcher, data, file, false)?;
    }
    Ok(())
}

/// The stats the path had at its last notification, or `undefined` for a new path.
fn previous_stats(
    context: &mut NativeContext<'_>,
    existing: RootId,
) -> Result<RootId, RootedError> {
    if is_nullish(context, existing) {
        return Ok(context.undefined());
    }
    get(context, existing, "stats")
}

/// Restats the path, records the new stats, and returns them (`None` when it is gone).
fn refresh_stats(
    context: &mut NativeContext<'_>,
    data: RootId,
    file: RootId,
    existing: RootId,
) -> Result<Option<RootId>, RootedError> {
    let Ok(current) = fs_call(context, "statSync", &[file]) else {
        return Ok(None);
    };
    let record = if is_nullish(context, existing) {
        context.object_rooted()?
    } else {
        existing
    };
    install_members(
        context,
        record,
        &[
            Member::Data(Key::Name("stats"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[current],
    )?;
    map_set(context, data, file, record)?;
    Ok(Some(current))
}

/// A path is deleted when it no longer stats, or when it was reborn since its last stat.
fn is_deleted(
    context: &mut NativeContext<'_>,
    previous: RootId,
    current: Option<RootId>,
) -> Result<bool, RootedError> {
    let Some(current) = current else {
        return Ok(true);
    };
    let zero = context.number(0.0);
    let birth = get(context, current, "birthtimeMs")?;
    if !context.strict_equal_rooted(birth, zero)? {
        return Ok(false);
    }
    let previous = get(context, previous, "birthtimeMs")?;
    Ok(!context.strict_equal_rooted(previous, zero)?)
}

fn report_change(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    file: RootId,
    existing: RootId,
    current: RootId,
    name: RootId,
) -> Result<(), RootedError> {
    let root = get(context, data, "rootPath")?;
    let watching_file = get(context, data, "watchingFile")?;
    if context.strict_equal_rooted(file, root)? && context.truthy_rooted(watching_file)? {
        let undefined = context.undefined();
        let name = operation(context, "basename", undefined, &[file])?;
        return emit(context, watcher, "change", name);
    }
    let symbolic = if is_nullish(context, existing) {
        context.boolean(false)
    } else {
        get(context, existing, "symbolic")?
    };
    if context.truthy_rooted(symbolic)? {
        return emit(context, watcher, "rename", name);
    }
    let directory = method(context, current, "isDirectory")?;
    if context.truthy_rooted(directory)? {
        watch_folder(context, watcher, data, file, false)
    } else {
        emit(context, watcher, "change", name)
    }
}
