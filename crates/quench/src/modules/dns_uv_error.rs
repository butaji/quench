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

/// The libuv name of a named `getaddrinfo` code.
fn gai_name(code: GaiCode) -> &'static str {
    match code {
        GaiCode::AddrFamily => "EAI_ADDRFAMILY",
        GaiCode::Again => "EAI_AGAIN",
        GaiCode::BadFlags => "EAI_BADFLAGS",
        GaiCode::Canceled => "EAI_CANCELED",
        GaiCode::Fail => "EAI_FAIL",
        GaiCode::Family => "EAI_FAMILY",
        GaiCode::Memory => "EAI_MEMORY",
        GaiCode::NoName => "EAI_NONAME",
        GaiCode::Overflow => "EAI_OVERFLOW",
        GaiCode::Service => "EAI_SERVICE",
        GaiCode::SockType => "EAI_SOCKTYPE",
    }
}
