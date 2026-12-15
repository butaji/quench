//! The terminal's I/O: raw mode, blocking writes and polled reads over the descriptor,
//! the window size it reports, and the cursor helpers that forward to `readline`.

use super::*;

/// The argument position of `_write`'s callback.
const WRITE_CALLBACK_INDEX: usize = 2;

/// The terminal settings a stream had before it entered raw mode.
#[cfg(unix)]
fn saved_terminals() -> &'static std::sync::Mutex<std::collections::HashMap<i32, libc::termios>> {
    static SAVED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<i32, libc::termios>>,
    > = std::sync::OnceLock::new();
    SAVED.get_or_init(Default::default)
}

/// Enter or leave raw mode on `fd`, as `uv_tty_set_mode` does; the OS error on failure.
fn set_raw(fd: i32, raw: bool) -> Result<(), std::io::Error> {
    let mut saved = saved_terminals()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if raw {
        // SAFETY: tcgetattr writes one termios for an open descriptor.
        let mut current: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut current) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let original = *saved.entry(fd).or_insert(current);
        let mut settings = original;
        settings.c_iflag &= !(libc::BRKINT | libc::ICRNL | libc::INPCK | libc::ISTRIP | libc::IXON);
        settings.c_oflag |= libc::ONLCR;
        settings.c_cflag |= libc::CS8;
        settings.c_lflag &= !(libc::ECHO | libc::ICANON | libc::IEXTEN | libc::ISIG);
        settings.c_cc[libc::VMIN] = 1;
        settings.c_cc[libc::VTIME] = 0;
        // SAFETY: tcsetattr reads the termios it is given.
        if unsafe { libc::tcsetattr(fd, libc::TCSADRAIN, &settings) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    } else if let Some(original) = saved.remove(&fd) {
        // SAFETY: as above.
        if unsafe { libc::tcsetattr(fd, libc::TCSADRAIN, &original) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// `ReadStream.prototype.setRawMode(flag)`.
pub(crate) fn set_raw_mode(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let flag = arg(c, args, 0);
    let flag = c.truthy_rooted(flag)?;
    let fd = descriptor(c, this)?;
    match set_raw(fd, flag) {
        Ok(()) => put_bool(c, this, "isRaw", flag)?,
        Err(error) => {
            let error = error
                .raw_os_error()
                .and_then(|raw| {
                    crate::modules::util_system_error_shared_vm::system_error_entry(f64::from(-raw))
                })
                .map(|(code, description)| format!("setRawMode {code} ({description})"))
                .unwrap_or_else(|| format!("setRawMode {error}"));
            let error = c.error_rooted(&error)?;
            crate::modules::stream_shared_vm::emit(c, this, "error", &[error])?;
        }
    }
    Ok(this)
}

/// The bytes a terminal read takes at most.
pub(crate) const READ_CHUNK_BYTES: usize = 64 * 1024;
/// How long a terminal read waits before polling again, in milliseconds.
const READ_POLL_INTERVAL_MS: f64 = 10.0;

/// `ReadStream.prototype._read()`: push what the terminal has; poll again until it has some.
pub(crate) fn read(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let fd = descriptor(c, this)?;
    let mut ready = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: poll reads and writes the one pollfd it is given.
    let count = unsafe { libc::poll(&mut ready, 1, 0) };
    if count <= 0 {
        let retry = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("ttyReadRetry"),
            "",
            this,
        )?;
        let global = c.global_root()?;
        let delay = c.number(READ_POLL_INTERVAL_MS);
        call_method(c, global, "setTimeout", &[retry, delay])?;
        return Ok(c.undefined());
    }
    let mut bytes = vec![0; READ_CHUNK_BYTES];
    // SAFETY: read writes at most `bytes.len()` bytes into the buffer.
    let length = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
    if length < 0 {
        let error = std::io::Error::last_os_error();
        let error = c.error_rooted(&error.to_string())?;
        call_method(c, this, "destroy", &[error])?;
        return Ok(c.undefined());
    }
    bytes.truncate(length as usize);
    let chunk = if bytes.is_empty() {
        c.null()
    } else {
        crate::modules::buffer_shared_vm::from_vec(c, bytes)?
    };
    call_method(c, this, "push", &[chunk])?;
    Ok(c.undefined())
}

pub(crate) fn read_retry(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let stream = c.host_function_data()?;
    if crate::modules::stream_shared_vm::truthy_member(c, stream, "destroyed")? {
        return Ok(c.undefined());
    }
    let size = c.number(READ_CHUNK_BYTES as f64);
    call_method(c, stream, "_read", &[size])
}

/// `WriteStream.prototype._write(chunk, encoding, callback)`: write it all, blocking, as a
/// terminal handle in blocking mode does.
pub(crate) fn write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, callback) = (arg(c, args, 0), arg(c, args, WRITE_CALLBACK_INDEX));
    let fd = descriptor(c, this)?;
    let bytes = c.view_bytes_rooted(chunk).unwrap_or_default();
    let mut written = 0;
    let mut failure = None;
    while written < bytes.len() {
        // SAFETY: write reads the remaining bytes of the buffer.
        let count =
            unsafe { libc::write(fd, bytes[written..].as_ptr().cast(), bytes.len() - written) };
        if count < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            failure = Some(error);
            break;
        }
        written += count as usize;
    }
    let undefined = c.undefined();
    match failure {
        Some(error) => {
            let error = c.error_rooted(&error.to_string())?;
            c.call_rooted(callback, undefined, &[error])?;
        }
        None => {
            c.call_rooted(callback, undefined, &[])?;
        }
    }
    Ok(undefined)
}

/// `WriteStream.prototype._refreshSize()`: emit `resize` when the window changed.
pub(crate) fn refresh_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let fd = descriptor(c, this)?;
    let Some((columns, rows)) = window_size(fd) else {
        let error = std::io::Error::last_os_error();
        let error = c.error_rooted(&format!("getWindowSize {error}"))?;
        crate::modules::stream_shared_vm::emit(c, this, "error", &[error])?;
        return Ok(c.undefined());
    };
    let (columns, rows) = (f64::from(columns), f64::from(rows));
    let old_columns = get(c, this, "columns")?;
    let old_rows = get(c, this, "rows")?;
    let same = |c: &Context<'_>, value: RootId, now: f64| {
        c.rooted_value(value).and_then(|value| value.as_number()) == Some(now)
    };
    if !same(c, old_columns, columns) || !same(c, old_rows, rows) {
        crate::modules::stream_shared_vm::put_number(c, this, "columns", columns)?;
        crate::modules::stream_shared_vm::put_number(c, this, "rows", rows)?;
        crate::modules::stream_shared_vm::emit(c, this, "resize", &[])?;
    }
    Ok(c.undefined())
}

/// `getWindowSize()`: `[columns, rows]`.
pub(crate) fn get_window_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let columns = get(c, this, "columns")?;
    let rows = get(c, this, "rows")?;
    c.array_rooted(&[columns, rows])
}

/// The cursor helpers: `readline.<name>(this, ...args)`; the helper closes over its name.
pub(crate) fn cursor_helper(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let name = c.host_function_data()?;
    let name = c.to_string(name)?;
    let readline = crate::modules::readline_shared_vm::module(c)?;
    let function = get(c, readline, &name)?;
    let mut values = vec![this];
    values.extend_from_slice(args);
    let undefined = c.undefined();
    c.call_rooted(function, undefined, &values)
}
