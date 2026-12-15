//! `net.BlockList`: an ordered list of address, range and subnet rules, each stored as a
//! byte record under the list's private slot, newest first.

use super::socket_address::{
    convert, instantiate, socket_address_from_options, socket_record, text_address_options,
};
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::methods;
use crate::modules::{node_errors_shared_vm, stream_shared_vm, util_shared_vm};

/// The `family` argument of `addRange(start, end, family)` and `addSubnet(network, prefix, family)`.
const FAMILY_ARGUMENT: usize = 2;

/// A BlockList rule record: kind, family, subnet prefix, first and last address.
const RULE_KIND: usize = 0;
const RULE_FAMILY: usize = RULE_KIND + 1;
const RULE_PREFIX: usize = RULE_FAMILY + 1;
const RULE_START: usize = RULE_PREFIX + 1;
const RULE_END: usize = RULE_START + ADDRESS_BYTES;
const RULE_RECORD: usize = RULE_END + ADDRESS_BYTES;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rule {
    kind: RuleKind,
    family: Family,
    prefix: u8,
    start: u128,
    end: u128,
}

impl Rule {
    fn encode(self, into: &mut Vec<u8>) {
        into.push(
            RuleKind::ALL
                .iter()
                .position(|kind| *kind == self.kind)
                .expect("listed kind") as u8,
        );
        into.push(self.family.tag());
        into.push(self.prefix);
        into.extend_from_slice(&self.start.to_be_bytes());
        into.extend_from_slice(&self.end.to_be_bytes());
    }
    fn decode(record: &[u8]) -> Self {
        Self {
            kind: RuleKind::ALL[usize::from(record[RULE_KIND])],
            family: Family::from_tag(record[RULE_FAMILY]),
            prefix: record[RULE_PREFIX],
            start: u128::from_be_bytes(
                record[RULE_START..RULE_END]
                    .try_into()
                    .expect("start field"),
            ),
            end: u128::from_be_bytes(record[RULE_END..RULE_RECORD].try_into().expect("end field")),
        }
    }
    fn applies(self, address: u128) -> bool {
        match self.kind {
            RuleKind::Address => address == self.start,
            RuleKind::Range => (self.start..=self.end).contains(&address),
            RuleKind::Subnet => {
                let shift = IPV6_BITS - self.family.unified_prefix(self.prefix);
                let mask = u128::MAX.checked_shl(u32::from(shift)).unwrap_or(0);
                address & mask == self.start & mask
            }
        }
    }
    fn text(self) -> String {
        let start = self.family.text(self.start);
        let kind = self.kind.label();
        let family = self.family.label();
        match self.kind {
            RuleKind::Address => format!("{kind}: {family} {start}"),
            RuleKind::Range => format!("{kind}: {family} {start}-{}", self.family.text(self.end)),
            RuleKind::Subnet => format!("{kind}: {family} {start}/{}", self.prefix),
        }
    }
}

const BLOCK_LIST_METHODS: &[(&str, MarkedOperation)] = &[
    ("addAddress", marked_operation!("netBlockListAddAddress")),
    ("addRange", marked_operation!("netBlockListAddRange")),
    ("addSubnet", marked_operation!("netBlockListAddSubnet")),
    ("check", marked_operation!("netBlockListCheck")),
    ("toJSON", marked_operation!("netBlockListToJson")),
    ("fromJSON", marked_operation!("netBlockListFromJson")),
];

const BLOCK_LIST_GETTERS: &[(&str, MarkedOperation)] =
    &[("rules", marked_operation!("netBlockListRules"))];

const BLOCK_LIST_STATICS: &[(&str, MarkedOperation)] =
    &[("isBlockList", marked_operation!("netIsBlockList"))];

/// Define the BlockList class on `holder`.
pub(super) fn build_class(
    c: &mut Context<'_>,
    holder: RootId,
    inspect: RootId,
) -> Result<(), RootedError> {
    let block_list = c.host_constructor_named(
        crate::host::shared_vm::operation!("netBlockListConstruct"),
        "BlockList",
    )?;
    let prototype = get(c, block_list, "prototype")?;
    methods(c, prototype, BLOCK_LIST_METHODS)?;
    getters(c, prototype, BLOCK_LIST_GETTERS)?;
    define_inspect(
        c,
        prototype,
        inspect,
        marked_operation!("netBlockListInspect"),
    )?;
    methods(c, block_list, BLOCK_LIST_STATICS)?;
    install_members(
        c,
        holder,
        &[Member::Data(Key::Name("BlockList"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[block_list],
    )?;
    Ok(())
}

fn rules_table(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(None);
    }
    let slot = intrinsics(c)?.rules_slot;
    let table = c.get_property_rooted(value, slot)?;
    Ok(c.with_view_bytes_rooted(table, |_| ()).map(|()| table))
}

fn rules_root(c: &mut Context<'_>, this: RootId) -> Outcome {
    if let Some(table) = rules_table(c, this)? {
        return Ok(table);
    }
    let error = c.type_error_rooted("Illegal invocation")?;
    Err(c.throw(error))
}

fn rules(c: &mut Context<'_>, this: RootId) -> Result<Vec<Rule>, RootedError> {
    let root = rules_root(c, this)?;
    Ok(c.with_view_bytes_rooted(root, |bytes| {
        bytes
            .as_chunks::<RULE_RECORD>()
            .0
            .iter()
            .map(|record| Rule::decode(record))
            .collect()
    })
    .unwrap_or_default())
}

/// Record `rule` as the list's newest.
fn insert(c: &mut Context<'_>, this: RootId, rule: Rule) -> Result<(), RootedError> {
    let root = rules_root(c, this)?;
    let mut bytes = Vec::with_capacity(RULE_RECORD);
    rule.encode(&mut bytes);
    c.with_view_bytes_rooted(root, |existing| bytes.extend_from_slice(existing));
    let slot = intrinsics(c)?.rules_slot;
    let table = c.uint8_array_from_rooted(bytes)?;
    install_members(
        c,
        this,
        &[Member::Data(Key::Rooted(slot), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[table],
    )?;
    Ok(())
}

pub(crate) fn block_list_construct(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "BlockList", None)?;
    let slot = intrinsics(c)?.rules_slot;
    let table = c.uint8_array_rooted(&[])?;
    install_members(
        c,
        this,
        &[Member::Data(Key::Rooted(slot), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[table],
    )?;
    Ok(this)
}

pub(crate) fn add_address(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    rules_root(c, this)?;
    let (address, family) = (arg(c, args, 0), arg(c, args, 1));
    let address = convert(c, address, family)?;
    insert(
        c,
        this,
        Rule {
            kind: RuleKind::Address,
            family: address.family,
            prefix: address.family.bits(),
            start: address.address,
            end: address.address,
        },
    )?;
    Ok(c.undefined())
}

pub(crate) fn add_range(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    rules_root(c, this)?;
    let (start_value, end_value, family) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, FAMILY_ARGUMENT),
    );
    let start = convert(c, start_value, family)?;
    let end = convert(c, end_value, family)?;
    if start.address > end.address {
        let shown = instantiate(c, start)?;
        return Err(util_shared_vm::argument_value_error(
            c,
            shown,
            "start",
            "must come before end",
        )?);
    }
    insert(
        c,
        this,
        Rule {
            kind: RuleKind::Range,
            family: start.family,
            prefix: start.family.bits(),
            start: start.address,
            end: end.address,
        },
    )?;
    Ok(c.undefined())
}

pub(crate) fn add_subnet(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    rules_root(c, this)?;
    let (network, prefix, family) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, FAMILY_ARGUMENT),
    );
    let network = convert(c, network, family)?;
    let maximum = c.number(f64::from(network.family.bits()));
    let prefix = util_shared_vm::validate_integer(c, prefix, "prefix", 0.0, maximum)? as u8;
    insert(
        c,
        this,
        Rule {
            kind: RuleKind::Subnet,
            family: network.family,
            prefix,
            start: network.address,
            end: network.address,
        },
    )?;
    Ok(c.undefined())
}

pub(crate) fn check(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let root = rules_root(c, this)?;
    let (address, family) = (arg(c, args, 0), arg(c, args, 1));
    let address = match socket_record(c, address)? {
        Some(record) => record,
        None => {
            let options = text_address_options(c, address, family)?;
            match stream_shared_vm::attempt(socket_address_from_options(c, options))? {
                Ok(record) => record,
                Err(_) => return Ok(c.boolean(false)),
            }
        }
    };
    let blocked = c
        .with_view_bytes_rooted(root, |bytes| {
            bytes
                .as_chunks::<RULE_RECORD>()
                .0
                .iter()
                .any(|record| Rule::decode(record).applies(address.address))
        })
        .unwrap_or(false);
    Ok(c.boolean(blocked))
}

pub(crate) fn rules_getter(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let rules = rules(c, this)?;
    let texts = rules
        .into_iter()
        .map(|rule| c.string_rooted(&rule.text()))
        .collect::<Vec<_>>();
    c.array_rooted(&texts)
}

pub(crate) fn block_list_inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let rules = rules_getter(c, this, &[])?;
    let shown = c.object_rooted()?;
    c.assign_named_property_rooted(shown, "rules", rules)?;
    inspect_as(c, this, "BlockList", shown, args)
}

/// `new ERR_IP_BLOCKED(ip)`: a connection or datagram a block list refused.
pub(crate) fn ip_blocked(c: &mut Context<'_>, ip: &str) -> Outcome {
    let error = c.error_rooted(&format!("IP({ip}) is blocked by net.BlockList"))?;
    node_errors_shared_vm::decorate_error(c, error, crate::modules::codes::IP_BLOCKED)?;
    Ok(error)
}

pub(crate) fn is_block_list(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let is = rules_table(c, value)?.is_some();
    Ok(c.boolean(is))
}

/// A rule's text (`'Subnet: IPv4 10.0.0.0/8'`) as the rule it names.
fn parse_rule(text: &str) -> Option<Rule> {
    let (kind, rest) = text.split_once(": ")?;
    let kind = RuleKind::ALL
        .into_iter()
        .find(|candidate| candidate.label() == kind)?;
    let (family, data) = rest.split_once(' ')?;
    let family = Family::ALL
        .into_iter()
        .find(|candidate| candidate.label() == family)?;
    let (start, end, prefix) = match kind {
        RuleKind::Address => (data, data, family.bits()),
        RuleKind::Range => {
            let (start, end) = data.split_once('-')?;
            (start, end, family.bits())
        }
        RuleKind::Subnet => {
            let (network, prefix) = data.rsplit_once('/')?;
            let prefix = prefix
                .parse::<u8>()
                .ok()
                .filter(|prefix| *prefix <= family.bits())?;
            (network, network, prefix)
        }
    };
    let (start, end) = (family.parse(start)?, family.parse(end)?);
    (start <= end).then_some(Rule {
        kind,
        family,
        prefix,
        start,
        end,
    })
}

pub(crate) fn to_json(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    rules_getter(c, this, &[])
}

/// `fromJSON(rules)`: add each rule `toJSON` lists (a JSON text or an array of rule texts),
/// oldest first so the list reads back in the same order.
pub(crate) fn from_json(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    rules_root(c, this)?;
    let mut data = arg(c, args, 0);
    if c.string_text(data)?.is_some() {
        let global = c.global_root()?;
        let json = get(c, global, "JSON")?;
        let parse = get(c, json, "parse")?;
        data = c.call_rooted(parse, json, &[data])?;
    }
    if !c.is_array_rooted(data)? {
        return Err(util_shared_vm::argument_type_error(
            c, data, "data", "Array",
        )?);
    }
    let entries = c.array_like_values_rooted(data)?;
    let mut parsed = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = util_shared_vm::validate_string(c, entry, "data")?;
        parsed.extend(parse_rule(&text));
    }
    let existing = rules(c, this)?;
    for rule in parsed.into_iter().rev() {
        if !existing.contains(&rule) {
            insert(c, this, rule)?;
        }
    }
    Ok(c.undefined())
}
