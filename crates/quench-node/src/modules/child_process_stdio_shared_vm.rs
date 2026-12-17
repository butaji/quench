//! One normalized stdio specification for OS descriptors and guest projections.
use crate::{
    modules::js::{is_nullish, node_state},
    modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass},
};
use quench_runtime::{NativeContext, RootId, RootedError};
use std::process::Stdio;

pub(crate) const STANDARD_CHANNELS: usize = 3;

#[derive(Clone, Copy)]
pub(crate) enum Specification {
    Pipe,
    Ignore,
    Inherit,
    Descriptor(i32),
    #[cfg(unix)]
    Stream {
        fd: i32,
        owner: u64,
        channel: Channel,
    },
    Ipc,
}

#[cfg(unix)]
#[derive(Clone, Copy)]
pub(crate) enum Channel {
    Stdin,
    Stdout,
    Stderr,
}

impl Specification {
    pub(crate) fn piped(self) -> bool {
        matches!(self, Self::Pipe)
    }

    pub(crate) fn os(self) -> std::io::Result<Stdio> {
        match self {
            Self::Pipe => Ok(Stdio::piped()),
            Self::Ignore => Ok(Stdio::null()),
            Self::Inherit => Ok(Stdio::inherit()),
            Self::Descriptor(fd) => descriptor(fd),
            #[cfg(unix)]
            Self::Stream { fd, .. } => descriptor(fd),
            Self::Ipc => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "IPC requires a duplex channel",
            )),
        }
    }
}

#[cfg(unix)]
fn descriptor(fd: i32) -> std::io::Result<Stdio> {
    use std::os::fd::{FromRawFd, OwnedFd};
    // Command owns the duplicate; the guest's original descriptor stays open.
    let duplicate = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if duplicate < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(Stdio::from(unsafe { OwnedFd::from_raw_fd(duplicate) }))
}

#[cfg(not(unix))]
fn descriptor(_: i32) -> std::io::Result<Stdio> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "numeric child descriptors are unavailable on this platform",
    ))
}

pub(crate) fn normalize(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<Vec<Specification>, RootedError> {
    normalize_for(context, options, false)
}

pub(crate) fn normalize_sync(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
) -> Result<Vec<Specification>, RootedError> {
    normalize_for(context, options, true)
}

fn normalize_for(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
    synchronous: bool,
) -> Result<Vec<Specification>, RootedError> {
    let Some(options) = options else {
        return Ok(default_channels());
    };
    let key = context.string_rooted("stdio");
    let value = context.get_property_rooted(options, key)?;
    if !context.truthy_rooted(value)? {
        return Ok(default_channels());
    }
    if let Some(name) = context.string_text(value)? {
        let Some(specification) = standard_named(&name) else {
            return Err(invalid(context, value, Rejection::StdioArgument)?);
        };
        return Ok(vec![specification; STANDARD_CHANNELS]);
    }
    ensure_built(context.is_array_rooted(value)?, || {
        invalid(context, value, Rejection::StdioArgument)
    })?;
    array_specifications(context, value, synchronous)
}

fn default_channels() -> Vec<Specification> {
    vec![Specification::Pipe; STANDARD_CHANNELS]
}

/// Specifications of an array-valued `stdio`, padded to the standard channel count.
fn array_specifications(
    context: &mut NativeContext<'_>,
    value: RootId,
    synchronous: bool,
) -> Result<Vec<Specification>, RootedError> {
    let key = context.string_rooted("length");
    let length = context.get_property_rooted(value, key)?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as usize;
    let mut result = default_channels();
    result.resize(length.max(STANDARD_CHANNELS), Specification::Ignore);
    let mut ipc = false;
    for (index, specification) in result.iter_mut().enumerate() {
        let item = array_item(context, value, index, length)?;
        *specification = if index >= STANDARD_CHANNELS && is_nullish(context, item) {
            Specification::Ignore
        } else {
            channel(context, item)?
        };
        check_ipc(context, specification, synchronous, &mut ipc)?;
    }
    Ok(result)
}

/// Reads element `index` of a `stdio` array; slots past `length` are materialized as undefined.
fn array_item(
    context: &mut NativeContext<'_>,
    value: RootId,
    index: usize,
    length: usize,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(&index.to_string());
    if index < length {
        return context.get_property_rooted(value, key);
    }
    let undefined = context.undefined();
    context.set_property_rooted(value, key, undefined, value)?;
    Ok(undefined)
}

/// Node's IPC rules: never for synchronous forks, and at most one channel per fork.
fn check_ipc(
    context: &mut NativeContext<'_>,
    specification: &Specification,
    synchronous: bool,
    ipc: &mut bool,
) -> Result<(), RootedError> {
    if !matches!(specification, Specification::Ipc) {
        return Ok(());
    }
    if synchronous {
        return Err(throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::IPC_SYNC_FORK,
            "IPC cannot be used with synchronous forks",
        ));
    }
    if *ipc {
        return Err(throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::IPC_ONE_PIPE,
            "Child process can have only one IPC pipe",
        ));
    }
    *ipc = true;
    Ok(())
}

fn channel(context: &mut NativeContext<'_>, value: RootId) -> Result<Specification, RootedError> {
    if is_nullish(context, value) {
        return Ok(Specification::Pipe);
    }
    if let Some(name) = context.string_text(value)? {
        return named_channel(context, value, &name);
    }
    if let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    {
        return if number < 0.0 {
            Ok(Specification::Pipe)
        } else {
            numeric_descriptor(context, value)
        };
    }
    if let Some(specification) = object_fd_channel(context, value)? {
        return Ok(specification);
    }
    #[cfg(unix)]
    if let Some(specification) = inherited_stream_descriptor(context, value)? {
        return Ok(specification);
    }
    if let Some(fd) = super::net_shared_vm::child_stdio_socket_descriptor(context, value)? {
        return Ok(Specification::Descriptor(fd));
    }
    let bytes =
        context.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::ArrayBufferView)?;
    let rejection = if bytes {
        Rejection::ForkInput
    } else {
        Rejection::StdioArgument
    };
    Err(invalid(context, value, rejection)?)
}

/// The channel a standard stdio name selects. Only array elements may also name `ipc`.
fn standard_named(name: &str) -> Option<Specification> {
    match name {
        "pipe" | "overlapped" => Some(Specification::Pipe),
        "ignore" => Some(Specification::Ignore),
        "inherit" => Some(Specification::Inherit),
        _ => None,
    }
}

fn named_channel(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<Specification, RootedError> {
    if name == "ipc" {
        return Ok(Specification::Ipc);
    }
    match standard_named(name) {
        Some(specification) => Ok(specification),
        None => Err(invalid(context, value, Rejection::ForkInput)?),
    }
}

/// An object whose `fd` property is a number selects that descriptor.
fn object_fd_channel(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<Specification>, RootedError> {
    if !context.is_object_rooted(value)? {
        return Ok(None);
    }
    let key = context.string_rooted("fd");
    let fd = context.get_property_rooted(value, key)?;
    if !context
        .rooted_value(fd)
        .is_some_and(|value| value.as_number().is_some())
    {
        return Ok(None);
    }
    // Node's type test and descriptor projection are separate observable gets.
    let key = context.string_rooted("fd");
    let fd = context.get_property_rooted(value, key)?;
    numeric_descriptor(context, fd).map(Some)
}

/// Registered guest streams identify their owned native pipe by identity.
/// Public `fd` projection is handled first, matching Node's stdio validation.
#[cfg(unix)]
fn inherited_stream_descriptor(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<Specification>, RootedError> {
    let state = node_state(context);
    let streams = registered_streams(&state.borrow());
    for (stream, fd, owner, channel) in streams {
        if context.strict_equal_rooted(value, stream)? {
            return Ok(fd.map(|fd| Specification::Stream { fd, owner, channel }));
        }
    }
    Ok(None)
}

/// Every guest stream of a child process: (stream, native descriptor, owner, channel).
#[cfg(unix)]
fn registered_streams(
    state: &crate::host::SharedNodeState,
) -> Vec<(RootId, Option<i32>, u64, Channel)> {
    state
        .child_processes
        .iter()
        .flat_map(|(owner, process)| {
            [
                (
                    process.stdin_stream,
                    process.stdin.descriptor(),
                    owner,
                    Channel::Stdin,
                ),
                (
                    process.stdout,
                    process.stdout_pipe.descriptor(),
                    owner,
                    Channel::Stdout,
                ),
                (
                    process.stderr,
                    process.stderr_pipe.descriptor(),
                    owner,
                    Channel::Stderr,
                ),
            ]
        })
        .filter_map(|(stream, fd, owner, channel)| {
            stream.map(|stream| (stream, fd, owner, channel))
        })
        .collect()
}

/// Stops the pipe feeding an inherited stdout or stderr, returning the guest stream.
#[cfg(unix)]
fn stop_inherited_pipe(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    owner: &u64,
    channel: &Channel,
) -> Option<RootId> {
    let mut state = state.borrow_mut();
    state
        .child_processes
        .get_mut(*owner)
        .and_then(|process| match channel {
            Channel::Stdin => None,
            Channel::Stdout => {
                process.stdout_pipe.stop();
                process.stdout
            }
            Channel::Stderr => {
                process.stderr_pipe.stop();
                process.stderr
            }
        })
}

#[cfg(unix)]
fn inherit_pipe(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    owner: &u64,
    channel: &Channel,
) {
    if let Some(process) = state.borrow_mut().child_processes.get_mut(*owner) {
        match channel {
            Channel::Stdin => {}
            Channel::Stdout => process.stdout_pipe.inherit(),
            Channel::Stderr => process.stderr_pipe.inherit(),
        }
    }
}

pub(crate) fn activate_inherited_streams(
    context: &mut NativeContext<'_>,
    specifications: &[Specification],
) -> Result<(), RootedError> {
    #[cfg(unix)]
    for specification in specifications {
        let Specification::Stream { owner, channel, .. } = specification else {
            continue;
        };
        let state = node_state(context);
        let Some(stream) = stop_inherited_pipe(&state, owner, channel) else {
            continue;
        };
        let key = context.string_rooted("pause");
        let pause = context.get_property_rooted(stream, key)?;
        context.call_rooted(pause, stream, &[])?;
        inherit_pipe(&state, owner, channel);
    }
    #[cfg(not(unix))]
    let _ = (context, specifications);
    Ok(())
}

fn numeric_descriptor(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Specification, RootedError> {
    let zero = context.number(0.0);
    let integer = context.bitwise_or_rooted(value, zero)?;
    let fd = context
        .rooted_value(integer)
        .and_then(|value| value.as_number())
        .expect("numeric descriptor coercion") as i32;
    Ok(Specification::Descriptor(fd))
}

/// Which rejection an invalid `stdio` value gets: a buffer or string given to a fork, or any
/// other bad `stdio` argument.
#[derive(Clone, Copy)]
enum Rejection {
    ForkInput,
    StdioArgument,
}

fn invalid(
    context: &mut NativeContext<'_>,
    value: RootId,
    rejection: Rejection,
) -> Result<RootedError, RootedError> {
    let util = crate::host::shared_vm::commonjs::util_module(context)?;
    let key = context.string_rooted("inspect");
    let inspect = context.get_property_rooted(util, key)?;
    let undefined = context.undefined();
    let text = context.call_rooted(inspect, undefined, &[value])?;
    let text = context.to_string(text)?;
    let (code, message) = match rejection {
        Rejection::ForkInput => (
            crate::modules::codes::INVALID_SYNC_FORK_INPUT,
            format!(
                "Asynchronous forks do not support Buffer, TypedArray, DataView or string input: {text}"
            ),
        ),
        Rejection::StdioArgument => (
            crate::modules::codes::INVALID_ARG_VALUE,
            format!("The argument 'stdio' is invalid. Received {text}"),
        ),
    };
    Ok(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        code,
        &message,
    ))
}

#[path = "child_process_stdio_shared_vm/descriptors.rs"]
mod descriptors;

use crate::modules::node_errors_shared_vm::ensure_built;
pub(crate) use descriptors::{configure, Configured};
