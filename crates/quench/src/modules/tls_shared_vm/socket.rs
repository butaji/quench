//! TLS session operations share the existing physical net socket owner.
use crate::modules::js::{call_method, get, node_state, set};
use crate::modules::node_errors_shared_vm::{Plain, plain_text_coded, throw_plain_coded};
use foreign_types::ForeignTypeRef;
use openssl::ssl::{Ssl, SslContextRef, SslSession, SslVerifyMode};
use quench_runtime::{NativeContext, RootId, RootedError};

#[path = "socket/connect.rs"]
mod connect;
#[path = "socket/construct.rs"]
mod construct;
#[path = "socket/control.rs"]
mod control;
#[path = "socket/info.rs"]
mod info;
#[path = "socket/lifecycle.rs"]
mod lifecycle;
#[path = "socket/ownership.rs"]
mod ownership;
#[path = "socket/secure.rs"]
mod secure;
#[path = "socket/session.rs"]
mod session;
#[path = "socket/verify.rs"]
mod verify;

use control::handshake_timeout;
pub(crate) use control::{
    enable_keylog, release_control, start, start_for_write_operation, tls_error, transport_error,
};
pub(crate) use lifecycle::{init_read, upgrade};
use ownership::{allow_unauthorized, copy_options, session_buffer, validate_alpn_wire};
pub(crate) use ownership::{owner, physical_owner};
use session::create_session;
use verify::verify_error;

pub(crate) use connect::connect;
pub(crate) use construct::construct;
pub(crate) use info::info;
pub(crate) use secure::secure;
