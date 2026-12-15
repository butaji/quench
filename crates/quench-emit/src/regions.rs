//! The alias region and mutability of every native memory access: the one place a
//! `quench_runtime::staged::Region` becomes Cranelift `MemFlagsData`. Cranelift keeps its alias regions in
//! the function, numbered in insertion order, so every function declares `Region::ALL` in order
//! (`declare_regions`, called where a function is compiled) and a region's handle is its number.

use cranelift_codegen::ir::{self, AliasRegion, AliasRegionData, MemFlagsData};

use quench_runtime::staged::region::{Access, Mutability, Region};

/// The flags of a trusted (aligned, non-trapping) access: tagged with its region so Cranelift
/// reorders it past accesses to other regions, and where nothing changes the memory while code
/// runs, readonly and movable so it hoists and merges freely.
pub fn flags(access: Access) -> MemFlagsData {
    let tagged = MemFlagsData::new()
        .with_notrap()
        .with_aligned()
        .with_alias_region(Some(AliasRegion::from_u32(access.region as u32)));
    match access.mutability {
        Mutability::Mutable => tagged,
        Mutability::Readonly => tagged.with_readonly().with_can_move(),
    }
}

/// The first user id of a field word's region by its offset (`Region::Fields`): past every `Region`'s number.
const FIELD_REGIONS: u32 = 1 << 16;
/// The first user id of a field word's region by its property (`Access::property`): past every offset's.
const PROPERTY_REGIONS: u32 = FIELD_REGIONS << 1;

/// The flags of `access` at byte `offset` of its base: a field word's region is its property, else its
/// offset (`Region::Fields`), declared in `function` where first used; any other access is `flags`.
pub fn flags_at(function: &mut ir::Function, access: Access, offset: i32) -> MemFlagsData {
    if access.region != Region::Fields {
        return flags(access);
    }
    declare_regions(function);
    let (user_id, description) = match access.property.map(quench_runtime::bytecode::Atom::raw) {
        Some(atom) => (PROPERTY_REGIONS + atom, format!("Property{atom}")),
        None => (FIELD_REGIONS + offset as u32, format!("Field{offset}")),
    };
    let region = function.dfg.alias_regions.insert(AliasRegionData {
        user_id,
        description: description.into(),
    });
    flags(access).with_alias_region(Some(region))
}

/// Declares every region in `function` unless it already names its own (the Wasm tier numbers
/// its regions itself), so that `flags` handles are valid.
pub fn declare_regions(function: &mut ir::Function) {
    if function.dfg.alias_regions.len() != 0 {
        return;
    }
    for region in Region::ALL {
        let handle = function.dfg.alias_regions.insert(AliasRegionData {
            user_id: *region as u32,
            description: format!("{region:?}").into(),
        });
        debug_assert_eq!(
            handle.as_u32(),
            *region as u32,
            "regions are declared in order"
        );
    }
}

