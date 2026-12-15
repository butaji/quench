//! `net.SocketAddress`: the class, its record encoding, option validation and text parsing.

use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::dgram_shared_vm::MAX_PORT;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{is_undefined, methods};

/// A SocketAddress record: family, address, port, flow label.
const SOCKET_FAMILY: usize = 0;
const SOCKET_ADDRESS: usize = SOCKET_FAMILY + 1;
const SOCKET_PORT: usize = SOCKET_ADDRESS + ADDRESS_BYTES;
const SOCKET_FLOWLABEL: usize = SOCKET_PORT + PORT_BYTES;
const SOCKET_RECORD: usize = SOCKET_FLOWLABEL + FLOWLABEL_BYTES;

#[derive(Clone, Copy)]
pub(super) struct SocketAddress {
    pub(super) family: Family,
    pub(super) address: u128,
    pub(super) port: u16,
    pub(super) flowlabel: u32,
}

impl SocketAddress {
    fn encode(self) -> [u8; SOCKET_RECORD] {
        let mut record = [0; SOCKET_RECORD];
        record[SOCKET_FAMILY] = self.family.tag();
        record[SOCKET_ADDRESS..SOCKET_PORT].copy_from_slice(&self.address.to_be_bytes());
        record[SOCKET_PORT..SOCKET_FLOWLABEL].copy_from_slice(&self.port.to_be_bytes());
        record[SOCKET_FLOWLABEL..].copy_from_slice(&self.flowlabel.to_be_bytes());
        record
    }
    fn decode(record: &[u8]) -> Self {
        Self {
            family: Family::from_tag(record[SOCKET_FAMILY]),
            address: u128::from_be_bytes(
                record[SOCKET_ADDRESS..SOCKET_PORT]
                    .try_into()
                    .expect("address field"),
            ),
            port: u16::from_be_bytes(
                record[SOCKET_PORT..SOCKET_FLOWLABEL]
                    .try_into()
                    .expect("port field"),
            ),
            flowlabel: u32::from_be_bytes(
                record[SOCKET_FLOWLABEL..SOCKET_RECORD]
                    .try_into()
                    .expect("flowlabel field"),
            ),
        }
    }
}

const SOCKET_ADDRESS_GETTERS: &[(&str, MarkedOperation)] = &[
    ("address", marked_operation!("netSocketAddressAddress")),
    ("port", marked_operation!("netSocketAddressPort")),
    ("family", marked_operation!("netSocketAddressFamily")),
    ("flowlabel", marked_operation!("netSocketAddressFlowlabel")),
];

const SOCKET_ADDRESS_METHODS: &[(&str, MarkedOperation)] =
    &[("toJSON", marked_operation!("netSocketAddressToJson"))];

const SOCKET_ADDRESS_STATICS: &[(&str, MarkedOperation)] = &[
    ("isSocketAddress", marked_operation!("netIsSocketAddress")),
    ("parse", marked_operation!("netSocketAddressParse")),
];

/// Define the SocketAddress class on `holder`.
pub(super) fn build_class(
    c: &mut Context<'_>,
    holder: RootId,
    inspect: RootId,
) -> Result<(), RootedError> {
    let socket_address = c.host_constructor_named(
        crate::host::shared_vm::operation!("netSocketAddressConstruct"),
        "SocketAddress",
    )?;
    let prototype = get(c, socket_address, "prototype")?;
    getters(c, prototype, SOCKET_ADDRESS_GETTERS)?;
    methods(c, prototype, SOCKET_ADDRESS_METHODS)?;
    define_inspect(
        c,
        prototype,
        inspect,
        marked_operation!("netSocketAddressInspect"),
    )?;
    methods(c, socket_address, SOCKET_ADDRESS_STATICS)?;
    install_members(
        c,
        holder,
        &[Member::Data(
            Key::Name("SocketAddress"),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[socket_address],
    )?;
    Ok(())
}

/// Node's `validatePort(port, name)`: a number or numeric string within 0..=65535.
fn validate_port(c: &mut Context<'_>, value: RootId, name: &str) -> Result<u16, RootedError> {
    let candidate = if let Some(number) = c.rooted_value(value).and_then(|value| value.as_number())
    {
        Some(number)
    } else if let Some(text) = c.string_text(value)? {
        (!text.trim().is_empty())
            .then(|| c.to_number(value))
            .transpose()?
    } else {
        None
    };
    match candidate {
        Some(port) if port.fract() == 0.0 && (0.0..=MAX_PORT).contains(&port) => Ok(port as u16),
        _ => {
            let received = crate::modules::util_shared_vm::argument_type_description(c, value)?;
            let limit = u32::from(u16::MAX) + 1;
            let error = c.range_error_rooted(&format!(
                "{name} should be >= 0 and < {limit}. Received {received}."
            ))?;
            crate::modules::node_errors_shared_vm::decorate_range_error(
                c,
                error,
                crate::modules::codes::SOCKET_BAD_PORT,
            )?;
            Err(c.throw(error))
        }
    }
}

/// The `family` option (`'ipv4'` or `'ipv6'`, case-insensitive), IPv4 when undefined.
fn family_option(c: &mut Context<'_>, options: RootId) -> Result<Family, RootedError> {
    let family_value = get(c, options, "family")?;
    let family_value = if is_undefined(c, family_value) {
        c.string_rooted(Family::V4.option())
    } else {
        family_value
    };
    let family_text = c.string_text(family_value)?.map(|text| text.to_lowercase());
    let Some(family) = Family::ALL
        .into_iter()
        .find(|family| family_text.as_deref() == Some(family.option()))
    else {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            family_value,
            "options.family",
            "is invalid",
        )?);
    };
    Ok(family)
}

/// The `address` option as text, the family's default address when undefined.
fn address_option(
    c: &mut Context<'_>,
    options: RootId,
    family: Family,
) -> Result<String, RootedError> {
    let address = get(c, options, "address")?;
    let address = if is_undefined(c, address) {
        c.string_rooted(family.default_address())
    } else {
        address
    };
    crate::modules::util_shared_vm::validate_string(c, address, "options.address")
}

/// The `flowlabel` option, an integer in `0..=u32::MAX`, zero when undefined.
fn flowlabel_option(c: &mut Context<'_>, options: RootId) -> Result<u32, RootedError> {
    let flowlabel = get(c, options, "flowlabel")?;
    if is_undefined(c, flowlabel) {
        return Ok(0);
    }
    let maximum = c.number(f64::from(u32::MAX));
    let flowlabel = crate::modules::util_shared_vm::validate_integer(
        c,
        flowlabel,
        "options.flowlabel",
        0.0,
        maximum,
    )?;
    Ok(flowlabel as u32)
}

/// The SocketAddress described by an options object's `family`, `address`, `port` and
/// `flowlabel`.
pub(super) fn socket_address_from_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<SocketAddress, RootedError> {
    if !c.is_object_rooted(options)?
        || c.is_callable_rooted(options)?
        || c.is_array_rooted(options)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let family = family_option(c, options)?;
    let address = address_option(c, options, family)?;
    let port = get(c, options, "port")?;
    let port = if is_undefined(c, port) {
        c.number(0.0)
    } else {
        port
    };
    let flowlabel = flowlabel_option(c, options)?;
    let port = validate_port(c, port, "options.port")?;
    let Some(address) = family.parse(&address) else {
        return Err(crate::modules::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::INVALID_ADDRESS,
            "Invalid socket address",
        ));
    };
    Ok(SocketAddress {
        family,
        address,
        port,
        flowlabel,
    })
}

/// A fresh SocketAddress object holding `address`'s record.
pub(super) fn instantiate(c: &mut Context<'_>, address: SocketAddress) -> Outcome {
    let intrinsics = intrinsics(c)?;
    let prototype = get(c, intrinsics.socket_address, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let record = c.uint8_array_rooted(&address.encode())?;
    install_members(
        c,
        object,
        &[Member::Data(
            Key::Rooted(intrinsics.socket_slot),
            DataValue::Capture(0),
        )],
        Attrs::of(&[]),
        &[record],
    )?;
    Ok(object)
}

/// The record of a SocketAddress, if `value` is one.
pub(super) fn socket_record(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<SocketAddress>, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(None);
    }
    let slot = intrinsics(c)?.socket_slot;
    let record = c.get_property_rooted(value, slot)?;
    Ok(c.with_view_bytes_rooted(record, SocketAddress::decode))
}

fn this_socket(c: &mut Context<'_>, this: RootId) -> Result<SocketAddress, RootedError> {
    match socket_record(c, this)? {
        Some(address) => Ok(address),
        None => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
    }
}

/// The options object that `convert` and `check` build from a text address and its family.
pub(super) fn text_address_options(
    c: &mut Context<'_>,
    address: RootId,
    family: RootId,
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::validate_string(c, address, "address")?;
    let family = if is_undefined(c, family) {
        c.string_rooted(Family::V4.option())
    } else {
        family
    };
    crate::modules::util_shared_vm::validate_string(c, family, "family")?;
    let options = c.object_rooted()?;
    c.assign_named_property_rooted(options, "address", address)?;
    c.assign_named_property_rooted(options, "family", family)?;
    Ok(options)
}

/// `address` (a SocketAddress, or text of `family`) as a SocketAddress record.
pub(super) fn convert(
    c: &mut Context<'_>,
    address: RootId,
    family: RootId,
) -> Result<SocketAddress, RootedError> {
    if let Some(record) = socket_record(c, address)? {
        return Ok(record);
    }
    let options = text_address_options(c, address, family)?;
    socket_address_from_options(c, options)
}

pub(crate) fn socket_address_construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "SocketAddress", None)?;
    let options = args
        .first()
        .copied()
        .filter(|options| !is_undefined(c, *options));
    let options = match options {
        Some(options) => options,
        None => c.object_rooted()?,
    };
    let address = socket_address_from_options(c, options)?;
    let slot = intrinsics(c)?.socket_slot;
    let record = c.uint8_array_rooted(&address.encode())?;
    install_members(
        c,
        this,
        &[Member::Data(Key::Rooted(slot), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[record],
    )?;
    Ok(this)
}

pub(crate) fn socket_address_address(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = this_socket(c, this)?;
    Ok(c.string_rooted(&address.family.text(address.address)))
}

pub(crate) fn socket_address_port(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = this_socket(c, this)?;
    Ok(c.number(f64::from(address.port)))
}

pub(crate) fn socket_address_family(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = this_socket(c, this)?;
    Ok(c.string_rooted(address.family.option()))
}

pub(crate) fn socket_address_flowlabel(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = this_socket(c, this)?;
    Ok(c.number(f64::from(address.flowlabel)))
}

pub(crate) fn socket_address_to_json(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let address = this_socket(c, this)?;
    let json = c.object_rooted()?;
    let text = c.string_rooted(&address.family.text(address.address));
    c.assign_named_property_rooted(json, "address", text)?;
    let port = c.number(f64::from(address.port));
    c.assign_named_property_rooted(json, "port", port)?;
    let family = c.string_rooted(address.family.option());
    c.assign_named_property_rooted(json, "family", family)?;
    let flowlabel = c.number(f64::from(address.flowlabel));
    c.assign_named_property_rooted(json, "flowlabel", flowlabel)?;
    Ok(json)
}

pub(crate) fn socket_address_inspect(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let json = socket_address_to_json(c, this, &[])?;
    inspect_as(c, this, "SocketAddress", json, args)
}

pub(crate) fn is_socket_address(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let is = socket_record(c, value)?.is_some();
    Ok(c.boolean(is))
}

/// `SocketAddress.parse('host:port')`: the address a URL authority names, or undefined.
pub(crate) fn socket_address_parse(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let input = arg(c, args, 0);
    let input = crate::modules::util_shared_vm::validate_string(c, input, "input")?;
    let (host, port) = match input.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((host, tail)) => (host, tail.strip_prefix(':')),
            None => return Ok(c.undefined()),
        },
        None => match input.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            _ => (input.as_str(), None),
        },
    };
    let family = if host.contains(':') {
        Family::V6
    } else {
        Family::V4
    };
    let port = match port {
        None | Some("") => 0,
        Some(port) => match port.parse::<u16>() {
            Ok(port) => port,
            Err(_) => return Ok(c.undefined()),
        },
    };
    match family.parse(host) {
        Some(address) => instantiate(
            c,
            SocketAddress {
                family,
                address,
                port,
                flowlabel: 0,
            },
        ),
        None => Ok(c.undefined()),
    }
}
