//! Node's mutable public `STATUS_CODES` object.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

pub(crate) fn codes(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let object = c.object_rooted()?;
    let mut members = Vec::with_capacity(super::http_protocol::STATUS_CODES.len());
    let mut reasons = Vec::with_capacity(super::http_protocol::STATUS_CODES.len());
    for (index, &(status, reason)) in super::http_protocol::STATUS_CODES.iter().enumerate() {
        let key = c.string_rooted(&status.to_string());
        reasons.push(c.string_rooted(reason));
        members.push(Member::Data(Key::Rooted(key), DataValue::Capture(index)));
    }
    install_members(c, object, &members, Attrs::ENUMERABLE, &reasons)?;
    Ok(object)
}
