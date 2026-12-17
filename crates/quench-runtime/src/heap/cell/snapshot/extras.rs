//! The side arena's rare extras in a snapshot: the rare slab's slots, each with an object's rare fields
//! (addresses excluded), and the free list. An object's record is in the arena section, which a
//! restore maps verbatim, so an object writes only the record's id.

use super::stack::write_stack_data;
use super::*;
use crate::bitset::{BitSet, words_contain, words_for};
use crate::heap::extras_arena::ExtrasArena;
use crate::heap::side_arena::NO_PART;
use crate::heap::slab::Slab;

/// The rare table: its slot count, each slot's rare fields in slot order (an empty slot writes the
/// default), then the free slots.
pub(in crate::heap) fn write_rare_table(
    writer: &mut Writer,
    table: &ExtrasArena,
) -> SnapshotResult<()> {
    let slots = table.rare.slots();
    let default = RareExtras::default();
    writer.len(slots.len());
    for rare in slots {
        write_rare_slot(writer, rare.as_ref().unwrap_or(&default))?;
    }
    writer.u32s(table.rare.free());
    Ok(())
}

/// Restores the rare table `write_rare_table` wrote, into the heap's `extras`.
pub(in crate::heap) fn read_rare_table(
    reader: &mut Reader<'_>,
    extras: &mut ExtrasArena,
) -> SnapshotResult<()> {
    let count = reader.len()?;
    let values = (0..count)
        .map(|_| read_rare_slot(reader))
        .collect::<SnapshotResult<Vec<RareExtras>>>()?;
    let free = reader.u32s()?;
    // Slot 0 and the free slots hold no value, as `Slab` keeps them.
    let mut slots: Vec<Option<RareExtras>> = values.into_iter().map(Some).collect();
    for index in free.iter().copied().chain(std::iter::once(NO_PART)) {
        if let Some(slot) = slots.get_mut(index as usize) {
            *slot = None;
        }
    }
    extras.rare = Slab::restore(slots, free)
        .ok_or_else(|| SnapshotError("snapshot rare extras do not fit".into()))?;
    Ok(())
}

/// One rare slot's fields, in the order `read_rare_slot` reads them.
fn write_rare_slot(writer: &mut Writer, rare: &RareExtras) -> SnapshotResult<()> {
    let RareExtras {
        prototype_lookup: lookup,
        // A restored heap gives each prototype a new watch (`Heap::register_restored_prototypes`).
        watch: _,
        arguments_map,
        brand,
        external_address,
        boxed_primitive,
        function_realm,
        structured_serialization: serialization,
        structured_transfer_forbidden,
        module_bindings,
        deferred_module,
        stack_data,
        // Its code holds no global value; a restored heap runs no lane activation.
        global_values: _,
        window_depth: _,
        // Descriptors stay out of a snapshot (`read_rare_slot` restores none).
        descriptor_hooks: _,
        value_keys: _,
        sparse,
    } = rare;
    reject_observed_address(external_address)?;
    prototype_lookup::write(writer, *lookup);
    writer.bool(arguments_map.is_some());
    if let Some(map) = arguments_map.as_deref() {
        write_arguments_map(writer, map);
    }
    writer.u8(*brand as u8);
    writer.bool(*structured_transfer_forbidden);
    writer.option_value(*boxed_primitive);
    write_function_realm(writer, *function_realm);
    structured_serialization::write(writer, *serialization);
    write_sparse(writer, sparse);
    write_module_and_stack(
        writer,
        module_bindings.as_deref().map_or(&[], Vec::as_slice),
        deferred_module.as_deref(),
        stack_data.as_deref(),
    )
}

/// An object whose address an embedder observed has no snapshot: its address is not restored.
fn reject_observed_address<T>(external_address: &Option<T>) -> SnapshotResult<()> {
    if external_address.is_some() {
        return Err(SnapshotError::unsupported(
            "an object whose address an embedder observed",
        ));
    }
    Ok(())
}

/// A function's realm, written only for a function of another realm than the main one.
fn write_function_realm(writer: &mut Writer, function_realm: Option<Value>) {
    writer.bool(function_realm.is_some());
    if let Some(realm) = function_realm {
        writer.value(realm);
    }
}

/// The sparse elements of an object's extras: a flag, then the length and the indexed values.
fn write_sparse(writer: &mut Writer, sparse: &Option<Box<crate::heap::SparseElements>>) {
    writer.bool(sparse.is_some());
    if let Some(sparse) = sparse {
        writer.len(sparse.length);
        writer.len(sparse.values.len());
        for (index, value) in &sparse.values {
            writer.len(*index);
            writer.value(*value);
        }
    }
}

/// An arguments mapping: its bound, then its membership words.
fn write_arguments_map(writer: &mut Writer, map: &BitSet) {
    writer.len(map.len());
    for word in map.words() {
        writer.u64(*word);
    }
}

fn read_arguments_map(reader: &mut Reader<'_>) -> SnapshotResult<BitSet> {
    let len = reader.len()?;
    let words = (0..words_for(len))
        .map(|_| reader.u64())
        .collect::<SnapshotResult<Vec<u64>>>()?;
    Ok(BitSet::from_fn(len, |index| words_contain(&words, index)))
}

/// The module bindings, deferred module source and stack data, which end an object's extras.
fn write_module_and_stack(
    writer: &mut Writer,
    module_bindings: &[(Atom, ProgramId, u16)],
    deferred_module: Option<&crate::ModuleSource>,
    stack_data: Option<&StackData>,
) -> SnapshotResult<()> {
    writer.len(module_bindings.len());
    for (atom, program, slot) in module_bindings {
        writer.u32(atom.raw());
        writer.u32(program.raw());
        writer.u16(*slot);
    }
    writer.bool(deferred_module.is_some());
    if let Some(module) = deferred_module {
        write_module_source(writer, module);
    }
    writer.bool(stack_data.is_some());
    if let Some(stack) = stack_data {
        write_stack_data(writer, stack)?;
    }
    Ok(())
}

/// One rare slot, read in the order `write_rare_slot` writes it.
fn read_rare_slot(reader: &mut Reader<'_>) -> SnapshotResult<RareExtras> {
    let prototype_lookup = prototype_lookup::read(reader)?;
    let arguments_map = if reader.bool()? {
        Some(Box::new(read_arguments_map(reader)?))
    } else {
        None
    };
    let brand = ObjectBrand::from_u8(reader.u8()?)
        .ok_or_else(|| SnapshotError("invalid snapshot object brand".into()))?;
    let structured_transfer_forbidden = reader.bool()?;
    let boxed_primitive = reader.option_value()?;
    let function_realm = if reader.bool()? {
        Some(reader.value()?)
    } else {
        None
    };
    let structured_serialization = structured_serialization::read(reader)?;
    let sparse = read_sparse(reader)?;
    let (module_bindings, deferred_module, stack_data) = read_module_and_stack(reader)?;
    Ok(RareExtras {
        prototype_lookup,
        watch: Default::default(),
        arguments_map,
        brand,
        external_address: None,
        boxed_primitive,
        function_realm,
        structured_serialization,
        structured_transfer_forbidden,
        module_bindings,
        deferred_module,
        stack_data,
        global_values: None,
        window_depth: None,
        value_keys: None,
        sparse,
        descriptor_hooks: None,
    })
}

/// The sparse elements of an object's extras, read in the order `write_sparse` writes them.
fn read_sparse(
    reader: &mut Reader<'_>,
) -> SnapshotResult<Option<Box<crate::heap::SparseElements>>> {
    if !reader.bool()? {
        return Ok(None);
    }
    let length = reader.len()?;
    let values = read_list(reader, |reader| Ok((reader.len()?, reader.value()?)))?;
    Ok(Some(Box::new(crate::heap::SparseElements {
        values: values.into_iter().collect(),
        length,
    })))
}

/// The module bindings, deferred module source and stack data that end an object's extras.
fn read_module_and_stack(
    reader: &mut Reader<'_>,
) -> SnapshotResult<(
    Option<Box<Vec<(Atom, ProgramId, u16)>>>,
    Option<Box<crate::ModuleSource>>,
    Option<Box<StackData>>,
)> {
    let module_bindings = read_list(reader, |reader| {
        Ok((
            Atom::from_raw(reader.u32()?),
            ProgramId::from_raw(reader.u32()?),
            reader.u16()?,
        ))
    })?;
    let module_bindings = (!module_bindings.is_empty()).then(|| Box::new(module_bindings));
    let deferred_module = if reader.bool()? {
        Some(Box::new(read_module_source(reader)?))
    } else {
        None
    };
    let stack_data = if reader.bool()? {
        Some(Box::new(read_stack_data(reader)?))
    } else {
        None
    };
    Ok((module_bindings, deferred_module, stack_data))
}

fn write_module_source(writer: &mut Writer, module: &crate::ModuleSource) {
    writer.str(&module.name);
    writer.str(&module.source);
    writer.bool(module.typescript);
    writer.bool(module.original_bytes.is_some());
    if let Some(bytes) = &module.original_bytes {
        writer.bytes(bytes);
    }
}

fn read_module_source(reader: &mut Reader<'_>) -> SnapshotResult<crate::ModuleSource> {
    Ok(crate::ModuleSource {
        name: reader.string()?,
        source: reader.string()?.into(),
        typescript: reader.bool()?,
        original_bytes: if reader.bool()? {
            Some(reader.bytes()?.into())
        } else {
            None
        },
    })
}
