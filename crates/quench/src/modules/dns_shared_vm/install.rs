//! The resolver half of `internalBinding('cares_wrap')`: the `QueryReqWrap` request class and
//! the `ChannelWrap` class with its methods.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::answers::QUERIES;
use crate::host::shared_vm::marked_operation;
use crate::modules::js::{functions, Context};
use quench_runtime::{RootId, RootedError};

/// Add the resolver half to `cares_binding`'s `internalBinding('cares_wrap')`: the
/// `QueryReqWrap` request class and the `ChannelWrap` class, whose instances carry their
/// channel id in a private slot and release the channel when collected.
pub(crate) fn install_channel(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    functions(
        c,
        binding,
        &[
            ("canonicalizeIP", marked_operation!("caresCanonicalizeIp")),
            (
                "convertIpv6StringToBuffer",
                marked_operation!("caresIpv6Buffer"),
            ),
            ("strerror", marked_operation!("caresStrerror")),
        ],
    )?;
    let request = c.host_constructor_named(
        crate::host::shared_vm::operation!("dnsRequestConstruct"),
        "QueryReqWrap",
    )?;
    install_members(
        c,
        binding,
        &[
            Member::Data(Key::Name("QueryReqWrap"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[request],
    )?;
    let channel = c.host_constructor_named(
        crate::host::shared_vm::operation!("caresChannelConstruct"),
        "ChannelWrap",
    )?;
    let key = c.string_rooted("prototype");
    let prototype = c.get_property_rooted(channel, key)?;
    install_channel_methods(c, prototype)?;
    install_members(
        c,
        binding,
        &[
            Member::Data(Key::Name("ChannelWrap"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[channel],
    )?;
    Ok(())
}

/// The `ChannelWrap` prototype's methods: one query method per kind, then the channel's own.
fn install_channel_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_query_methods(c, prototype)?;
    functions(
        c,
        prototype,
        &[
            ("getServers", marked_operation!("caresChannelGetServers")),
            ("setServers", marked_operation!("caresChannelSetServers")),
            (
                "setLocalAddress",
                marked_operation!("caresChannelSetLocalAddress"),
            ),
            ("cancel", marked_operation!("caresChannelCancel")),
        ],
    )
}

/// One query method per DNS query kind on the `ChannelWrap` prototype, each carrying its kind
/// as its data.
fn install_query_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (index, (name, _)) in QUERIES.iter().enumerate() {
        let kind = c.number(index as f64);
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("caresChannelQuery"),
            name,
            kind,
        )?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, prototype, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[function])?;
        }
    }
    Ok(())
}
