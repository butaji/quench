//! Linux glibc translation: symbol mapping owned by vendored libuv getaddrinfo.c.
//! UV numbers come from the existing generated authoritative UV_ERRORS table.
use super::backend::{GaiCode, ResolveError};
use crate::modules::util_system_error_shared_vm::system_error_number;
pub fn status(error: ResolveError) -> i32 {
    let uv =
        |name: &str| system_error_number(name).expect("libuv generated table contains EAI status");
    match error {
        ResolveError::InteriorNul => -libc::EINVAL,
        ResolveError::NoData => uv("EAI_NODATA"),
        ResolveError::Gai(code) => uv(gai_name(code)),
        ResolveError::System(errno) => -errno.expect("EAI_SYSTEM preserves errno"),
        // A platform code libuv does not name reports the generic failure.
        ResolveError::Unrecognized => uv("EAI_FAIL"),
    }
}

/// The libuv name of a named `getaddrinfo` code: the first group's names, then the rest.
fn gai_name(code: GaiCode) -> &'static str {
    address_gai_name(code)
        .or_else(|| resolver_gai_name(code))
        .expect("every named getaddrinfo code has a libuv name")
}

/// The libuv names of the family, flag and memory codes.
fn address_gai_name(code: GaiCode) -> Option<&'static str> {
    Some(match code {
        GaiCode::AddrFamily => "EAI_ADDRFAMILY",
        GaiCode::Again => "EAI_AGAIN",
        GaiCode::BadFlags => "EAI_BADFLAGS",
        GaiCode::Canceled => "EAI_CANCELED",
        GaiCode::Fail => "EAI_FAIL",
        GaiCode::Family => "EAI_FAMILY",
        _ => return None,
    })
}

/// The libuv names of the memory, name, service and socket codes.
fn resolver_gai_name(code: GaiCode) -> Option<&'static str> {
    Some(match code {
        GaiCode::Memory => "EAI_MEMORY",
        GaiCode::NoName => "EAI_NONAME",
        GaiCode::Overflow => "EAI_OVERFLOW",
        GaiCode::Service => "EAI_SERVICE",
        GaiCode::SockType => "EAI_SOCKTYPE",
        _ => return None,
    })
}
