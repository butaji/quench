//! `net.BlockList` and `net.SocketAddress`. An address is one 128-bit value in which an
//! IPv4 address is its IPv4-mapped IPv6 form, so a rule of either family applies to both
//! spellings of the same host. Each object keeps its native state as a byte record under a
//! private slot: a SocketAddress one record, a BlockList its rules newest first.

use crate::modules::event_target_shared_vm::{Accessor, AccessorName, MethodData};
use crate::host::shared_vm::MarkedOperation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{arg, get, Context, Outcome};
use quench_runtime::{RootId, RootedError};
use std::net::{Ipv4Addr, Ipv6Addr};

#[path = "net_block_list/block_list.rs"]
mod block_list;
#[path = "net_block_list/socket_address.rs"]
mod socket_address;

pub(crate) use block_list::{
    add_address, add_range, add_subnet, block_list_construct, block_list_inspect, check, from_json,
    ip_blocked, is_block_list, rules_getter, to_json,
};
pub(crate) use socket_address::{
    is_socket_address, socket_address_address, socket_address_construct, socket_address_family,
    socket_address_flowlabel, socket_address_inspect, socket_address_parse, socket_address_port,
    socket_address_to_json,
};

const IPV4_MAPPED_PREFIX: u128 = 0xffff_0000_0000;
const IPV4_BITS: u8 = 32;
const IPV6_BITS: u8 = 128;
const ADDRESS_BYTES: usize = 16;
const PORT_BYTES: usize = 2;
const FLOWLABEL_BYTES: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    V4,
    V6,
}

impl Family {
    const ALL: [Self; 2] = [Self::V4, Self::V6];

    fn tag(self) -> u8 {
        match self {
            Self::V4 => super::net_config::IPV4_FAMILY,
            Self::V6 => super::net_config::IPV6_FAMILY,
        }
    }
    fn from_tag(tag: u8) -> Self {
        if tag == super::net_config::IPV4_FAMILY {
            Self::V4
        } else {
            Self::V6
        }
    }
    /// The option spelling (`'ipv4'`), as `family` options and SocketAddress report it.
    fn option(self) -> &'static str {
        match self {
            Self::V4 => "ipv4",
            Self::V6 => "ipv6",
        }
    }
    /// The rule spelling (`'IPv4'`).
    fn label(self) -> &'static str {
        match self {
            Self::V4 => "IPv4",
            Self::V6 => "IPv6",
        }
    }
    fn bits(self) -> u8 {
        match self {
            Self::V4 => IPV4_BITS,
            Self::V6 => IPV6_BITS,
        }
    }
    fn default_address(self) -> &'static str {
        match self {
            Self::V4 => "127.0.0.1",
            Self::V6 => "::",
        }
    }
    fn parse(self, text: &str) -> Option<u128> {
        match self {
            Self::V4 => text
                .parse::<Ipv4Addr>()
                .ok()
                .map(|ip| IPV4_MAPPED_PREFIX | u128::from(u32::from(ip))),
            Self::V6 => {
                let address = text.split_once('%').map_or(text, |(address, _)| address);
                address.parse::<Ipv6Addr>().ok().map(u128::from)
            }
        }
    }
    fn text(self, value: u128) -> String {
        match self {
            Self::V4 => Ipv4Addr::from(value as u32).to_string(),
            Self::V6 => Ipv6Addr::from(value).to_string(),
        }
    }
    /// A prefix of this family as a prefix of the unified 128-bit value.
    fn unified_prefix(self, prefix: u8) -> u8 {
        IPV6_BITS - self.bits() + prefix
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleKind {
    Address,
    Range,
    Subnet,
}

impl RuleKind {
    const ALL: [Self; 3] = [Self::Address, Self::Range, Self::Subnet];

    fn label(self) -> &'static str {
        match self {
            Self::Address => "Address",
            Self::Range => "Range",
            Self::Subnet => "Subnet",
        }
    }
}

/// The module's fixed members: the record slots and the two classes.
struct Intrinsics {
    socket_slot: RootId,
    rules_slot: RootId,
    socket_address: RootId,
}

fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    let holder =
        crate::host::shared_vm::commonjs::cached_native_binding(c, "\0net:block-list", build)?;
    Ok(Intrinsics {
        socket_slot: get(c, holder, "socketSlot")?,
        rules_slot: get(c, holder, "rulesSlot")?,
        socket_address: get(c, holder, "SocketAddress")?,
    })
}

fn registered_symbol(c: &mut Context<'_>, key: &str) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let registry = get(c, symbol, "for")?;
    let key = c.string_rooted(key);
    c.call_rooted(registry, symbol, &[key])
}

fn getters(
    c: &mut Context<'_>,
    target: RootId,
    members: &[(&str, MarkedOperation)],
) -> Result<(), RootedError> {
    for &(name, operation) in members {
        let key = c.string_rooted(name);
        install_members(
            c,
            target,
            &[Member::Accessor(Accessor {
                key: Key::Rooted(key),
                getter: operation,
                setter: None,
                getter_data: MethodData::Plain,
                setter_data: MethodData::Plain,
                naming: AccessorName::Keyed,
            })],
            Attrs::CONFIGURABLE,
            &[],
        )?;
    }
    Ok(())
}

/// Define `prototype[inspect.custom]` as the host function `operation`.
fn define_inspect(
    c: &mut Context<'_>,
    prototype: RootId,
    inspect: RootId,
    operation: MarkedOperation,
) -> Result<(), RootedError> {
    let custom = c.host_function_named(operation.id(), "[nodejs.util.inspect.custom]")?;
    install_members(
        c,
        prototype,
        &[Member::Data(Key::Rooted(inspect), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[custom],
    )?;
    Ok(())
}

fn build(c: &mut Context<'_>) -> Outcome {
    let holder = c.null_object_rooted()?;
    let socket_slot = c.private_symbol_rooted(Some("kHandle"));
    install_members(
        c,
        holder,
        &[Member::Data(Key::Name("socketSlot"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[socket_slot],
    )?;
    let rules_slot = c.private_symbol_rooted(Some("kHandle"));
    install_members(
        c,
        holder,
        &[Member::Data(Key::Name("rulesSlot"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[rules_slot],
    )?;
    let inspect = registered_symbol(c, "nodejs.util.inspect.custom")?;
    socket_address::build_class(c, holder, inspect)?;
    block_list::build_class(c, holder, inspect)?;
    Ok(holder)
}

/// `net.BlockList` and `net.SocketAddress`.
pub(crate) fn classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let holder =
        crate::host::shared_vm::commonjs::cached_native_binding(c, "\0net:block-list", build)?;
    Ok((
        get(c, holder, "BlockList")?,
        get(c, holder, "SocketAddress")?,
    ))
}

use crate::modules::util_shared_vm::require_new;

/// `${name} ${inspect(value, { ...options, depth: options.depth - 1 })}`, or the object itself
/// below the inspection depth.
fn inspect_as(
    c: &mut Context<'_>,
    this: RootId,
    name: &str,
    value: RootId,
    args: &[RootId],
) -> Outcome {
    let depth = arg(c, args, 0);
    if c.rooted_value(depth)
        .and_then(|depth| depth.as_number())
        .is_some_and(|depth| depth < 0.0)
    {
        return Ok(this);
    }
    let options = arg(c, args, 1);
    let copy = c.object_rooted()?;
    if c.is_object_rooted(options)? {
        let global = c.global_root()?;
        let object = get(c, global, "Object")?;
        let assign = get(c, object, "assign")?;
        c.call_rooted(assign, object, &[copy, options])?;
        let depth = get(c, options, "depth")?;
        let depth = match c.rooted_value(depth).and_then(|depth| depth.as_number()) {
            Some(depth) => c.number(depth - 1.0),
            None => c.null(),
        };
        c.assign_named_property_rooted(copy, "depth", depth)?;
    }
    let inspect = super::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[value, copy])?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("{name} {text}")))
}
