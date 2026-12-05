//! Node's `DNSException`: the error a failed lookup or query delivers.

use super::delivery::number;
use super::tables::{UV_EAI_NODATA, UV_EAI_NONAME};
use crate::modules::js::{Context, Outcome, put};
use quench_runtime::{RootId, RootedError};

/// Node's `DNSException(code, syscall, hostname)`.
pub(super) fn dns_exception(
    c: &mut Context<'_>,
    code: RootId,
    syscall: &str,
    hostname: Option<RootId>,
) -> Outcome {
    let (errno, code) = exception_code(c, code)?;
    let host = match hostname {
        Some(hostname) if c.truthy_rooted(hostname)? => Some(hostname),
        _ => None,
    };
    let message = match host {
        Some(host) => format!("{syscall} {code} {}", c.to_string(host)?),
        None => format!("{syscall} {code}"),
    };
    let error = c.error_rooted(&message)?;
    let errno = match errno {
        Some(errno) => c.number(errno),
        None => c.undefined(),
    };
    put(c, error, "errno", errno)?;
    let code = c.string_rooted(&code);
    put(c, error, "code", code)?;
    let syscall = c.string_rooted(syscall);
    put(c, error, "syscall", syscall)?;
    if let Some(host) = host {
        put(c, error, "hostname", host)?;
    }
    Ok(error)
}

/// The libuv status as an errno and the `code` string Node reports for it.
fn exception_code(c: &mut Context<'_>, code: RootId) -> Result<(Option<f64>, String), RootedError> {
    match number(c, code) {
        Some(errno) => {
            let name = if errno == UV_EAI_NODATA || errno == UV_EAI_NONAME {
                "ENOTFOUND".to_owned()
            } else {
                crate::modules::util_system_error_shared_vm::system_error_name(errno)
            };
            Ok((Some(errno), name))
        }
        None => Ok((None, c.to_string(code)?)),
    }
}
