//! Constructing a child through its public projection: the constructor is run first, then the
//! prototype's `spawn` receives the options the call was made with.
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;

/// The argument position of the options the child was constructed with.
const ORIGINAL_OPTIONS_ARG: usize = 2;

/// Public projection constructs first, then observes the mutable prototype hook.
/// This keeps real SDK MockTracker interception on the actual child receiver.
pub(crate) fn construct_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let constructor = property(context, data, "constructor")?;
    let child = context.construct_rooted(constructor, constructor, &[])?;
    publish_child_construct(context, child)?;
    let file = args[0];
    let tail = args[1];
    let undefined = context.undefined();
    let original = args.get(ORIGINAL_OPTIONS_ARG).copied().unwrap_or(undefined);
    let options = construct_options(context, original, file, tail)?;
    let spawn = property(context, child, "spawn")?;
    context.call_rooted(spawn, child, &[options])?;
    Ok(child)
}

/// Reports the constructed child on the `child_process` diagnostics channel.
fn publish_child_construct(
    context: &mut NativeContext<'_>,
    child: RootId,
) -> Result<(), RootedError> {
    let diagnostic_message = context.object_rooted()?;
    let process_key = context.string_rooted("process");
    define_data(
        context,
        diagnostic_message,
        &[(Key::Rooted(process_key), child)],
        Attrs::ENUMERABLE,
    )?;
    crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        "child_process",
        diagnostic_message,
    )
}

/// The options the prototype's `spawn` receives: the original options' own fields, the argv with
/// its argv0 (the file when none was given), and the file.
fn construct_options(
    context: &mut NativeContext<'_>,
    original: RootId,
    file: RootId,
    tail: RootId,
) -> Result<RootId, RootedError> {
    let options = context.object_rooted()?;
    copy_construct_fields(context, original, options)?;
    let argv = construct_argv(context, original, file, tail)?;
    set_checked(context, options, "args", argv, CHILD_RESULT_OWNER)?;
    set_checked(context, options, "file", file, CHILD_RESULT_OWNER)?;
    Ok(options)
}

/// Copies the original options' own fields onto `options`, each undefined when the original is
/// not an object.
fn copy_construct_fields(
    context: &mut NativeContext<'_>,
    original: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    for name in [
        "cwd",
        "stdio",
        "uid",
        "gid",
        "detached",
        "serialization",
        "env",
        "windowsHide",
        "windowsVerbatimArguments",
        "signal",
        "timeout",
        "killSignal",
    ] {
        let value = if context.is_object_rooted(original)? {
            property(context, original, name)?
        } else {
            undefined
        };
        set_checked(context, options, name, value, CHILD_RESULT_OWNER)?;
    }
    Ok(())
}

/// The argv of the spawn: the original's argv0, or the file when it has none, then the tail.
fn construct_argv(
    context: &mut NativeContext<'_>,
    original: RootId,
    file: RootId,
    tail: RootId,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let argv0 = if context.is_object_rooted(original)? {
        property(context, original, "argv0")?
    } else {
        undefined
    };
    let argv0 = if is_undefined_root(context, argv0) {
        file
    } else {
        argv0
    };
    let mut argv = vec![argv0];
    for text in string_array(context, tail)? {
        argv.push(context.string_rooted(&text));
    }
    context.array_rooted(&argv)
}
