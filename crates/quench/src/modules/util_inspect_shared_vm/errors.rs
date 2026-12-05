//! Errors (`formatError`): the name and stack a message prints, the frames a cause shares, and
//! the bracketed form a stack without frames takes.

use super::*;
use quench_runtime::BuiltinBrand;

/// `identicalSequenceRange`: shared frame runs shorter than this are not elided.
const MIN_IDENTICAL_FRAMES: usize = 3;
/// The frames an elided run keeps visible around its message.
const KEPT_IDENTICAL_FRAMES: usize = 2;

/// `isError`: the native error brand, or an instance of `Error`.
pub(crate) fn is_error(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if c.has_builtin_brand_rooted(value, BuiltinBrand::NativeError)? {
        return Ok(true);
    }
    let error = primordial(c, "Error")?;
    Ok(c.instance_of_rooted(value, error).unwrap_or(false))
}

/// `getStackString`.
pub(super) fn stack_string(c: &mut Context<'_>, error: RootId) -> Result<String, RootedError> {
    let stack = get(c, error, "stack")?;
    if c.truthy_rooted(stack)? {
        return c.to_string(stack);
    }
    let text = call_primordial(c, "errorToString", error, &[])?;
    c.to_string(text)
}

impl Inspector {
    /// `formatError`.
    pub(super) fn format_error(
        &mut self,
        c: &mut Context<'_>,
        error: RootId,
        constructor: Option<&str>,
        tag: &str,
        keys: &mut Vec<RootId>,
    ) -> Result<String, RootedError> {
        let name = error_name(c, error)?;
        let stack = stack_string(c, error)?;
        if !self.options.show_hidden && !keys.is_empty() {
            hide_repeated_keys(c, error, &stack, keys)?;
        }
        add_cause_and_errors_keys(c, error, keys)?;
        let stack = improve_stack(&stack, constructor, &name, tag);
        let position = message_end(c, error, &stack)?;
        let mut stack = self.frames_text(c, error, stack, position)?;
        if self.indentation != 0 {
            stack = stack.replace('\n', &format!("\n{}", " ".repeat(self.indentation)));
        }
        Ok(stack)
    }

    /// The stack after its message: a stack without frames is bracketed, otherwise its frames
    /// follow the message.
    fn frames_text(
        &mut self,
        c: &mut Context<'_>,
        error: RootId,
        stack: String,
        position: usize,
    ) -> Result<String, RootedError> {
        match stack[position..].find("\n    at").map(|at| at + position) {
            None => Ok(format!("[{stack}]")),
            Some(start) => {
                let frames = self.stack_frames(c, error, &stack[start + 1..])?;
                Ok(format!("{}\n{}", &stack[..start], frames.join("\n")))
            }
        }
    }

    /// `getStackFrames`: the frames, with a run shared with the cause's stack elided.
    fn stack_frames(
        &mut self,
        c: &mut Context<'_>,
        error: RootId,
        stack: &str,
    ) -> Result<Vec<String>, RootedError> {
        let mut frames = stack.split('\n').map(str::to_owned).collect::<Vec<_>>();
        let Ok(cause) = get(c, error, "cause") else {
            return Ok(frames);
        };
        if is_nullish(c, cause) || !is_error(c, cause)? {
            return Ok(frames);
        }
        let cause_stack = stack_string(c, cause)?;
        if let Some(start) = cause_stack.find("\n    at") {
            let cause_frames = cause_stack[start + 1..].split('\n').collect::<Vec<_>>();
            if let Some((length, offset)) = identical_sequence_range(&frames, &cause_frames) {
                let skipped = length - KEPT_IDENTICAL_FRAMES;
                let message = self.stylize(
                    c,
                    &format!("    ... {skipped} lines matching cause stack trace ..."),
                    "undefined",
                )?;
                frames.splice(offset + 1..offset + 1 + skipped, [message]);
            }
        }
        Ok(frames)
    }
}

/// The error's `name`, `Error` when it is missing.
fn error_name(c: &mut Context<'_>, error: RootId) -> Result<String, RootedError> {
    let name_value = get(c, error, "name")?;
    if is_nullish(c, name_value) {
        Ok("Error".to_owned())
    } else {
        c.to_string(name_value)
    }
}

/// Drops `name`, `message` and `stack` from the keys when the stack already prints them.
fn hide_repeated_keys(
    c: &mut Context<'_>,
    error: RootId,
    stack: &str,
    keys: &mut Vec<RootId>,
) -> Result<(), RootedError> {
    for property in ["name", "message", "stack"] {
        if let Some(index) = key_position(c, keys, property)? {
            let value = get(c, error, property)?;
            let text = c.to_string(value)?;
            if stack.contains(&text) {
                keys.remove(index);
            }
        }
    }
    Ok(())
}

/// Adds `cause` when the error has one, and `errors` when it is an array, to the keys shown.
fn add_cause_and_errors_keys(
    c: &mut Context<'_>,
    error: RootId,
    keys: &mut Vec<RootId>,
) -> Result<(), RootedError> {
    let cause = c.string_rooted("cause");
    if c.has_property_rooted(error, cause)? && key_position(c, keys, "cause")?.is_none() {
        keys.push(cause);
    }
    let errors = get(c, error, "errors")?;
    if c.is_array_rooted(errors)? && key_position(c, keys, "errors")?.is_none() {
        let key = c.string_rooted("errors");
        keys.push(key);
    }
    Ok(())
}

/// Where the error's message ends in its stack, or 0 without a message.
fn message_end(c: &mut Context<'_>, error: RootId, stack: &str) -> Result<usize, RootedError> {
    let message = get(c, error, "message")?;
    let message = if c.truthy_rooted(message)? {
        Some(c.to_string(message)?)
    } else {
        None
    };
    Ok(message
        .as_deref()
        .and_then(|message| stack.find(message).map(|at| at + message.len()))
        .unwrap_or(0))
}

fn key_position(
    c: &mut Context<'_>,
    keys: &[RootId],
    name: &str,
) -> Result<Option<usize>, RootedError> {
    for (index, key) in keys.iter().enumerate() {
        if c.string_text(*key)?.as_deref() == Some(name) {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// `improveStack`: names the constructor and tag in a regular error's first line.
fn improve_stack(stack: &str, constructor: Option<&str>, name: &str, tag: &str) -> String {
    let mut length = name.len();
    if constructor.is_some() && !is_regular_error(stack, name) {
        return stack.to_owned();
    }
    let mut fallback = "Error".to_owned();
    if constructor.is_none() {
        let start = null_prototype_error_name(stack);
        length = start.len();
        if !start.is_empty() {
            fallback = start;
        }
    }
    let prefix = prefix(constructor, tag, &fallback, "");
    let prefix = &prefix[..prefix.len() - 1];
    if name == prefix {
        return stack.to_owned();
    }
    if prefix.contains(name) {
        if length == 0 {
            format!("{prefix}: {stack}")
        } else {
            format!("{prefix}{}", &stack[length..])
        }
    } else {
        format!("{prefix} [{name}]{}", &stack[length..])
    }
}

/// `regular` in `improveStack`: the name ends in `Error` and begins the stack's first line.
fn is_regular_error(stack: &str, name: &str) -> bool {
    let length = name.len();
    name.ends_with("Error")
        && stack.starts_with(name)
        && (stack.len() == length || matches!(stack.as_bytes()[length], b':' | b'\n'))
}

/// `/^([A-Z][a-z_ A-Z0-9[\]()-]+)(?::|\n\s+at)/` or `/^([a-z_A-Z0-9-]*Error)$/` on a stack.
fn null_prototype_error_name(stack: &str) -> String {
    if let Some(end) = leading_name_end(stack) {
        return stack[..end].to_owned();
    }
    if stack.ends_with("Error")
        && stack
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return stack.to_owned();
    }
    String::new()
}

/// The end of a stack's leading capitalised name, when `:` or a frame follows it.
fn leading_name_end(stack: &str) -> Option<usize> {
    let bytes = stack.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_uppercase) {
        return None;
    }
    let end = bytes[1..]
        .iter()
        .position(|byte| !(byte.is_ascii_alphanumeric() || b"_ []()-".contains(byte)))
        .map_or(bytes.len(), |end| end + 1);
    let rest = &stack[end..];
    (end > 1 && (rest.starts_with(':') || starts_frame(rest))).then_some(end)
}

/// Whether `rest` begins a stack frame: a line break, indentation, then `at`.
fn starts_frame(rest: &str) -> bool {
    rest.strip_prefix('\n').is_some_and(|rest| {
        let trimmed = rest.trim_start();
        trimmed.len() < rest.len() && trimmed.starts_with("at")
    })
}

/// `identicalSequenceRange`: the longest run of `frames` the cause's frames share, as
/// (length, offset), when it is long enough to elide.
fn identical_sequence_range(frames: &[String], cause: &[&str]) -> Option<(usize, usize)> {
    for offset in 0..frames.len().saturating_sub(MIN_IDENTICAL_FRAMES) {
        let Some(position) = cause.iter().position(|frame| *frame == frames[offset]) else {
            continue;
        };
        let rest = cause.len() - position;
        if rest > MIN_IDENTICAL_FRAMES {
            let maximum = (frames.len() - offset).min(rest);
            let mut length = 1;
            while maximum > length && frames[offset + length] == cause[position + length] {
                length += 1;
            }
            if length > MIN_IDENTICAL_FRAMES {
                return Some((length, offset));
            }
        }
    }
    None
}
