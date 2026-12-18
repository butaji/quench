//! The loop region's observed shape: which field reads answer from the entry record, the fields a loop's entry loads, and the BaseJIT fast path for a region.

use super::*;
use quench_edge::{LayoutId, ShapeId};

/// The loop-invariant receivers whose field reads all saw one exact shape at entry: each register a field read of the loop
/// names and the loop never writes, when every observed load of its reads (`native_field_loads`) holds the same shape. The
/// entry checks that shape once (`Heap::Shape`), so the reads of the receiver keep their known-shape rows, and the layout
/// they all observed (`ShapeProto::layout`) is the one the entry checks when there is one.
pub(crate) fn loop_shapes(
    region: &LoopRegion,
    observation: &Observation,
) -> Vec<super::super::base_region::function::ShapeProto> {
    let code = region.instructions();
    read_shapes(region, observation)
        .into_iter()
        .filter_map(|(register, known)| {
            let (shape, layout) = known?;
            Some(super::super::base_region::function::ShapeProto {
                register,
                param: None,
                shape,
                layout,
            })
        })
        .filter(|proto| {
            !code.iter().any(|instruction| {
                instruction
                    .written_registers()
                    .any(|written| written == proto.register)
            })
        })
        .collect()
}

/// Each register's shape, and the layout id its loads all observed: a later read that disagrees on the shape drops the
/// register; one that disagrees on the layout clears the layout only.
fn read_shapes(
    region: &LoopRegion,
    observation: &Observation,
) -> std::collections::BTreeMap<quench_runtime::bytecode::Register, Option<(ShapeId, Option<LayoutId>)>> {
    let mut shapes = std::collections::BTreeMap::new();
    for (offset, index) in region.field_reads() {
        let Some((register, shape, layout)) = read_shape(region, observation, offset, index) else {
            continue;
        };
        let merged = shapes.entry(register).or_insert(Some((shape, layout)));
        *merged = match *merged {
            Some((known, both)) if known == shape => {
                Some((known, both.filter(|word| Some(*word) == layout)))
            }
            _ => None,
        };
    }
    shapes
}

/// The register a field read at `offset` names, with the shape and layout id of its observed loads (`index` into
/// `native_field_loads`), or `None` where it is no atom read or its loads disagree on the shape. The layout is the one
/// every load's lane record named (`NativeFieldLoad::formed`), where they all named one.
fn read_shape(
    region: &LoopRegion,
    observation: &Observation,
    offset: u32,
    index: usize,
) -> Option<(quench_runtime::bytecode::Register, ShapeId, Option<LayoutId>)> {
    let Some(FieldLookup::Atom { base, .. }) =
        region.instructions()[offset as usize].field_lookup()
    else {
        return None;
    };
    let (Some(register), Some(loads)) = (
        base.register_index(),
        observation.native_field_loads.get(index),
    ) else {
        return None;
    };
    // A string's reads are its prototype's: the register holds no object of any shape, and a shape guard would refuse every entry.
    if observation.string_entries.contains(&register) {
        return None;
    }
    let shape = loads
        .first()
        .and_then(|load| load.shape())
        .filter(|shape| loads.iter().all(|load| load.shape() == Some(*shape)))?;
    let layout = loads
        .first()
        .and_then(|load| load.formed)
        .filter(|layout| loads.iter().all(|load| load.formed == Some(*layout)));
    Some((register, shape, layout.map(LayoutId::from_raw)))
}

/// A store site the observation names no load for, whose receiver register the loop just read the
/// same field of (`o.f = o.f + x`), takes that read's loads: the store meets the shapes the read
/// met, whose facts the region already names, and its row guards the shape it holds.
pub(crate) fn stored_after_reads(
    instructions: &[quench_runtime::bytecode::WideInstruction],
    fields: &mut Vec<Option<Vec<std::rc::Rc<NativeFieldLoad>>>>,
) {
    for (at, store) in instructions.iter().enumerate() {
        let Some(receiver) = store.field_store_register() else {
            continue;
        };
        let site = usize::from(store.cache_site_index());
        if fields
            .get(site)
            .is_some_and(|loads| loads.as_ref().is_some_and(|loads| !loads.is_empty()))
        {
            continue;
        }
        let atom = store.atom_index();
        let read = earlier_read_site(&instructions[..at], receiver, atom);
        let Some(loads) = read.and_then(|read| fields.get(usize::from(read)).cloned().flatten())
        else {
            continue;
        };
        if fields.len() <= site {
            fields.resize_with(site + 1, || None);
        }
        fields[site] = Some(loads);
    }
}

/// The cache site of the nearest read of `atom` through `receiver` among `earlier`, which no redefinition of
/// `receiver` cuts off.
fn earlier_read_site(
    earlier: &[quench_runtime::bytecode::WideInstruction],
    receiver: quench_runtime::bytecode::Register,
    atom: quench_runtime::bytecode::Atom,
) -> Option<u16> {
    earlier
        .iter()
        .rev()
        .take_while(|earlier| earlier.defined_register() != Some(receiver))
        .find_map(|earlier| {
            match quench_runtime::staged::meaning_facts::read_field_lookup(
                quench_runtime::staged::meaning::performed(earlier).as_ref(),
            ) {
                Some(FieldLookup::Atom {
                    atom: read,
                    cache_site,
                    ..
                }) if read == atom && earlier.register_b() == receiver => Some(cache_site),
                _ => None,
            }
        })
}
