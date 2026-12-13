//! An object's extras in a snapshot: its inline properties, rare fields and the stack data they end with.

use super::stack::write_stack_data;
use super::*;
use crate::bitset::{BitSet, words_contain, words_for};

pub(super) fn write_extras(writer: &mut Writer, extras: &ObjectExtras) -> SnapshotResult<()> {
    let ObjectExtras {
        head:
            ObjectExtrasHead {
                inline_properties,
                arena_start,
                // Every object's elements are written after its header (`write_object`).
                elements: _,
                element_facts,
            },
        prototype_lookup: lookup,
        // Descriptors stay out of a snapshot (`read_extras` restores none).
        is_meta_descriptor: _,
        meta_descriptor: _,
        // A restored heap gives each prototype a new watch (`Heap::register_restored_prototypes`).
        watch: _,
        rare,
    } = extras;
    let default_rare = RareExtras::default();
    let rare = rare.as_deref().unwrap_or(&default_rare);
    if rare.external_address.is_some() {
        return Err(SnapshotError::unsupported(
            "an object whose address an embedder observed",
        ));
    }
    prototype_lookup::write(writer, *lookup);
    writer.values(&inline_properties.0);
    writer.u32(*arena_start);
    write_rare_extras(writer, rare, ElementFacts(*element_facts))
}

/// The rare fields of an object's extras, in the order the snapshot holds them.
fn write_rare_extras(
    writer: &mut Writer,
    rare: &RareExtras,
    element_facts: ElementFacts,
) -> SnapshotResult<()> {
    let RareExtras {
        arguments_map,
        brand,
        external_address: _,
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
        value_keys: _,
        sparse,
        // Derived from the metatable's slots, which a restored heap derives again.
        descriptor_hooks: _,
    } = rare;
    writer.bool(arguments_map.is_some());
    if let Some(map) = arguments_map {
        write_arguments_map(writer, map);
    }
    writer.u8(*brand as u8);
    writer.bool(*structured_transfer_forbidden);
    writer.u8(element_facts.0);
    writer.option_value(*boxed_primitive);
    write_function_realm(writer, *function_realm);
    structured_serialization::write(writer, *serialization);
    write_sparse(writer, sparse);
    write_module_and_stack(writer, module_bindings, deferred_module, stack_data)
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
    deferred_module: &Option<crate::ModuleSource>,
    stack_data: &Option<StackData>,
) -> SnapshotResult<()> {
    writer.len(module_bindings.len());
    for (atom, program, slot) in module_bindings {
        writer.u32(*atom);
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

/// An object's element facts: a byte of known flags.
fn read_element_facts(reader: &mut Reader<'_>) -> SnapshotResult<ElementFacts> {
    let element_facts = reader.u8()?;
    if element_facts & !ElementFacts::ALL != 0 {
        return Err(SnapshotError("invalid snapshot element facts".into()));
    }
    // A prototype's values have readers (`ElementFacts::OBSERVED_VALUES`), whichever build wrote it.
    let observed = if element_facts & ElementFacts::PROTOTYPE != 0 {
        ElementFacts::OBSERVED_VALUES
    } else {
        0
    };
    Ok(ElementFacts(element_facts | observed))
}

pub(super) fn read_extras(reader: &mut Reader<'_>) -> SnapshotResult<ObjectExtras> {
    let prototype_lookup = prototype_lookup::read(reader)?;
    let inline = reader.values()?;
    let inline_properties = DisplacedInline(
        inline
            .try_into()
            .map_err(|_| SnapshotError("invalid snapshot inline properties".into()))?,
    );
    let arena_start = reader.u32()?;
    let arguments_map = if reader.bool()? {
        Some(read_arguments_map(reader)?)
    } else {
        None
    };
    let brand = ObjectBrand::from_u8(reader.u8()?)
        .ok_or_else(|| SnapshotError("invalid snapshot object brand".into()))?;
    let structured_transfer_forbidden = reader.bool()?;
    let element_facts = read_element_facts(reader)?;
    let rare = read_rare_extras(reader, arguments_map, brand, structured_transfer_forbidden)?;
    Ok(ObjectExtras {
        head: ObjectExtrasHead {
            inline_properties,
            arena_start,
            elements: Default::default(),
            element_facts: element_facts.0,
        },
        prototype_lookup,
        is_meta_descriptor: false,
        meta_descriptor: None,
        watch: Default::default(),
        rare: Some(Box::new(rare)),
    })
}

/// The rare fields of an object's extras, read in the order `write_rare_extras` writes them.
fn read_rare_extras(
    reader: &mut Reader<'_>,
    arguments_map: Option<BitSet>,
    brand: ObjectBrand,
    structured_transfer_forbidden: bool,
) -> SnapshotResult<RareExtras> {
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
    Vec<(Atom, ProgramId, u16)>,
    Option<crate::ModuleSource>,
    Option<StackData>,
)> {
    let module_bindings = read_list(reader, |reader| {
        Ok((
            reader.u32()?,
            ProgramId::from_raw(reader.u32()?),
            reader.u16()?,
        ))
    })?;
    let deferred_module = if reader.bool()? {
        Some(read_module_source(reader)?)
    } else {
        None
    };
    let stack_data = if reader.bool()? {
        Some(read_stack_data(reader)?)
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
