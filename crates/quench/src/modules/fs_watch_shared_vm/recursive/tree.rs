//! Tree maintenance: arming per-path watchers and walking directory entries.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

/// The tracked record of a path: its stats and whether it is a symbolic link.
fn new_record(
    context: &mut NativeContext<'_>,
    stat: RootId,
    symbolic: bool,
) -> Result<RootId, RootedError> {
    let record = context.object_rooted()?;
    install_members(
        context,
        record,
        &[
            Member::Data(Key::Name("stats"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[stat],
    )?;
    let symbolic = context.boolean(symbolic);
    install_members(
        context,
        record,
        &[
            Member::Data(Key::Name("symbolic"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[symbolic],
    )?;
    Ok(record)
}

pub(super) fn watch_file(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    file: RootId,
    symbolic: bool,
) -> Result<(), RootedError> {
    if closed(context, data)? {
        return Ok(());
    }
    let existing = map_get(context, data, file)?;
    if !is_nullish(context, existing) {
        return Ok(());
    }
    let stat = fs_call(context, "statSync", &[file])?;
    let record = new_record(context, stat, symbolic)?;
    map_set(context, data, file, record)?;
    arm_path(context, watcher, data, file, record, stat, symbolic)
}

/// Arms a watcher on the path when it is a directory, a link, or the file root.
fn arm_path(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    file: RootId,
    record: RootId,
    stat: RootId,
    symbolic: bool,
) -> Result<(), RootedError> {
    // Linux directory watches report events for their entries. Keep regular
    // files in the same tree, but only arm directories, links and a file root.
    let directory = method(context, stat, "isDirectory")?;
    let root = get(context, data, "rootPath")?;
    if !context.truthy_rooted(directory)?
        && !symbolic
        && !context.strict_equal_rooted(file, root)?
    {
        return Ok(());
    }
    let undefined = context.undefined();
    let callback = operation(
        context,
        "makeCallback",
        undefined,
        &[watcher, data, file, record],
    )?;
    let options = get(context, data, "options")?;
    let persistent = get(context, options, "persistent")?;
    let child_options = context.object_rooted()?;
    install_members(
        context,
        child_options,
        &[
            Member::Data(Key::Name("persistent"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[persistent],
    )?;
    let child = fs_call(context, "watch", &[file, child_options, callback])?;
    install_members(
        context,
        record,
        &[
            Member::Data(Key::Name("watcher"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[child],
    )?;
    Ok(())
}
pub(super) fn relative(
    context: &mut NativeContext<'_>,
    data: RootId,
    file: RootId,
) -> Result<RootId, RootedError> {
    let root = get(context, data, "rootPath")?;
    let undefined = context.undefined();
    operation(context, "relative", undefined, &[root, file])
}
pub(super) fn emit(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    kind: &str,
    filename: RootId,
) -> Result<(), RootedError> {
    let emit = get(context, watcher, "emit")?;
    let change = context.string_rooted("change");
    let kind = context.string_rooted(kind);
    context.call_rooted(emit, watcher, &[change, kind, filename])?;
    Ok(())
}
pub(super) fn watch_folder(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    folder: RootId,
    initial: bool,
) -> Result<(), RootedError> {
    let result = scan_folder_entries(context, watcher, data, folder, initial);
    if let Err(error) = result {
        if !is_enoent(context, &error)? {
            let emit = get(context, watcher, "emit")?;
            let event = context.string_rooted("error");
            let exception = error
                .exception
                .ok_or_else(|| RootedError::host("recursive watch error lost exception"))?;
            context.call_rooted(emit, watcher, &[event, exception])?;
        }
    }
    Ok(())
}

fn scan_folder_entries(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    folder: RootId,
    initial: bool,
) -> Result<(), RootedError> {
    let options = context.object_rooted()?;
    let yes = context.boolean(true);
    install_members(
        context,
        options,
        &[
            Member::Data(Key::Name("withFileTypes"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let entries = fs_call(context, "readdirSync", &[folder, options])?;
    let iterator = context.iterator_rooted(entries)?;
    while let Some(entry) = context.iterator_step_rooted(&iterator)? {
        if closed(context, data)? {
            context.iterator_close_rooted(&iterator)?;
            break;
        }
        watch_entry(context, watcher, data, folder, entry, initial)?;
    }
    Ok(())
}

/// Watches one directory entry; a vanished entry is skipped, any other failure propagates.
fn watch_entry(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    folder: RootId,
    entry: RootId,
    initial: bool,
) -> Result<(), RootedError> {
    let name = get(context, entry, "name")?;
    let undefined = context.undefined();
    let file = operation(context, "join", undefined, &[folder, name])?;
    let relative = relative(context, data, file)?;
    let matcher = get(context, data, "matcher")?;
    if !is_nullish(context, matcher) {
        let ignored = context.call_rooted(matcher, undefined, &[relative])?;
        if context.truthy_rooted(ignored)? {
            return Ok(());
        }
    }
    let existing = map_get(context, data, file)?;
    if !is_nullish(context, existing) {
        return Ok(());
    }
    if !initial {
        emit(context, watcher, "rename", relative)?;
    }
    let symbolic = method(context, entry, "isSymbolicLink")?;
    let symbolic = context.truthy_rooted(symbolic)?;
    if let Err(error) = watch_entry_target(context, watcher, data, file, entry, symbolic, initial) {
        if !is_enoent(context, &error)? {
            return Err(error);
        }
    }
    Ok(())
}

fn watch_entry_target(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    data: RootId,
    file: RootId,
    entry: RootId,
    symbolic: bool,
    initial: bool,
) -> Result<(), RootedError> {
    watch_file(context, watcher, data, file, symbolic)?;
    let directory = method(context, entry, "isDirectory")?;
    if context.truthy_rooted(directory)? {
        let symbolic = method(context, entry, "isSymbolicLink")?;
        if !context.truthy_rooted(symbolic)? {
            watch_folder(context, watcher, data, file, initial)?;
        }
    }
    Ok(())
}

pub(super) fn close_child(
    context: &mut NativeContext<'_>,
    record: RootId,
) -> Result<(), RootedError> {
    let child = get(context, record, "watcher")?;
    if !is_nullish(context, child) {
        method(context, child, "close")?;
    }
    Ok(())
}
pub(super) fn unwatch_tree(
    context: &mut NativeContext<'_>,
    data: RootId,
    file: RootId,
) -> Result<(), RootedError> {
    let path = context.to_string(file)?;
    let prefix = format!("{path}{}", std::path::MAIN_SEPARATOR);
    for (key, record) in files(context, data)? {
        let name = context.to_string(key)?;
        if name == path || name.starts_with(&prefix) {
            map_delete(context, data, key)?;
            close_child(context, record)?;
        }
    }
    Ok(())
}
