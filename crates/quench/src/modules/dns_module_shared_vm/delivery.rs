//! How a request's completion is delivered (a callback or a promise), and the value reads
//! every surface shares.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::tables::{IPV4, IPV6};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

/// How a request's completion is delivered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Delivery {
    Callback,
    Promise,
}

impl Delivery {
    pub(super) fn tag(self) -> bool {
        self == Self::Promise
    }
    pub(super) fn of(promise: bool) -> Self {
        if promise {
            Self::Promise
        } else {
            Self::Callback
        }
    }
}

pub(super) fn number(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

pub(super) fn method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    data: RootId,
) -> Result<(), RootedError> {
    let function = c.host_function_named_with_data(operation, name, data)?;
    let key = c.string_rooted(name);
    install_members(
        c,
        target,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[function],
    )?;
    Ok(())
}

/// `isIP(text)`: 4, 6 or 0.
pub(super) fn ip_family(text: &str) -> f64 {
    match crate::modules::net_shared_vm::parse_ip(text) {
        Some(std::net::IpAddr::V4(_)) => IPV4,
        Some(std::net::IpAddr::V6(_)) => IPV6,
        None => 0.0,
    }
}
