//! Part of the OSR loop analysis: the register-role admission (`admit_register_roles`). A roles
//! pass scans a region's instructions for the roles its registers take; the checks it must pass
//! and the region those roles admit follow from the scan.

use super::*;

/// What a region's roles pass reads beside its instructions (`RolesPass::new`'s inputs): the
/// registers its field paths hold, its dynamic arrays, its tagged and its defined registers.
struct Tags {
    rooted: std::collections::BTreeMap<Register, FieldPath>,
    paths: std::collections::BTreeMap<Register, FieldPath>,
    dynamic_arrays: std::collections::BTreeSet<Register>,
    tagged: std::collections::BTreeSet<Register>,
    written: std::collections::BTreeSet<Register>,
}

/// The owned findings of a scanned roles pass: the admission its roles built, and the field reads
/// and stores the region names.
struct Scanned<'a> {
    admission: Admission<'a>,
    field_reads: std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: std::collections::BTreeMap<u32, usize>,
    field_stores: std::collections::BTreeMap<u32, usize>,
    field_store_sites: Vec<FieldStore>,
    dynamic_field_stores: std::collections::BTreeMap<u32, (quench_runtime::bytecode::Atom, u16)>,
    stored_fixed: std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)>,
}

/// The roles a region admits: the fields and roles `LoopRegion` takes beside its frame.
struct RegionRoles {
    constants: std::collections::BTreeMap<usize, f64>,
    fields: Vec<FieldUse>,
    numbers: Vec<Register>,
    tagged: Vec<Register>,
    arrays: Vec<ArrayUse>,
    captures: Vec<u16>,
    stored_captures: Vec<u16>,
    field_reads: std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: std::collections::BTreeMap<u32, usize>,
    dynamic_arrays: std::collections::BTreeSet<Register>,
    field_stores: std::collections::BTreeMap<u32, usize>,
    dynamic_field_stores: std::collections::BTreeMap<u32, (quench_runtime::bytecode::Atom, u16)>,
    field_store_sites: Vec<FieldStore>,
    held: std::collections::BTreeMap<Register, (FieldPath, usize)>,
    identity_branches: std::collections::BTreeMap<u32, IdentityBranch>,
}

/// A region's analysis inputs, which each stage of the admission reads.
#[derive(Clone, Copy)]
struct Source<'a> {
    instructions: &'a [WideInstruction],
    constants: &'a [Value],
    sites: &'a [FieldSite],
    objects: &'a std::collections::BTreeSet<Register>,
    header: u32,
    method_calls: MethodCalls,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn admit_register_roles(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header_live: Option<RegisterSet>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    let backedge = header + instructions.len() as u32 - 1;
    let source = Source {
        instructions: &instructions,
        constants,
        sites,
        objects,
        header,
        method_calls,
    };
    let tags = tags_of(source, header_live)?;
    let scanned = scan_roles(source, &tags)?;
    let roles = derive_roles(source, tags, scanned, registers, backedge)?;
    Ok(assemble(roles, instructions, live, header, backedge))
}

/// The tags of a region's registers before its roles pass: the held field paths, the dynamic
/// arrays, the tagged registers, and the registers the region defines.
fn tags_of(
    source: Source<'_>,
    header_live: Option<RegisterSet>,
) -> Result<Tags, RegionAnalysisFailure> {
    let (rooted, paths) = held_paths(
        source.instructions,
        source.sites,
        header_live,
        source.objects,
    );
    let dynamic_arrays = dynamic_arrays(source.instructions, &paths, source.header)?;
    let mut tagged = tagged_or_reject(
        source.instructions,
        source.constants,
        source.objects,
        &paths,
        &dynamic_arrays,
        source.header,
    )?;
    tagged.extend(paths.keys().copied());
    let written = source
        .instructions
        .iter()
        .filter_map(|instruction| instruction.defined_register())
        .collect();
    Ok(Tags {
        rooted,
        paths,
        dynamic_arrays,
        tagged,
        written,
    })
}

/// Scans the region's instructions with a roles pass, and takes the pass's owned findings.
fn scan_roles<'a>(source: Source<'a>, tags: &Tags) -> Result<Scanned<'a>, RegionAnalysisFailure> {
    let mut pass = RolesPass::new(
        source.instructions,
        source.header,
        source.constants,
        source.sites,
        source.objects,
        source.method_calls,
        &tags.rooted,
        &tags.paths,
        &tags.dynamic_arrays,
        &tags.tagged,
        &tags.written,
    );
    for (offset, instruction) in source.instructions.iter().copied().enumerate() {
        pass.scan(offset, instruction)?;
    }
    Ok(Scanned {
        admission: pass.admission,
        field_reads: pass.field_reads,
        dynamic_field_reads: pass.dynamic_field_reads,
        field_stores: pass.field_stores,
        field_store_sites: pass.field_store_sites,
        dynamic_field_stores: pass.dynamic_field_stores,
        stored_fixed: pass.stored_fixed,
    })
}

/// Checks the scanned roles against the region's limits, and derives what the region holds of them.
fn derive_roles(
    source: Source<'_>,
    tags: Tags,
    mut scanned: Scanned<'_>,
    registers: usize,
    backedge: u32,
) -> Result<RegionRoles, RegionAnalysisFailure> {
    let held = held_fields(&mut scanned.admission, tags.paths);
    check_scanned(&scanned, source, registers, backedge)?;
    let identity_branches =
        identity_branch_map(source.instructions, source.constants, source.header);
    let (numbers, tagged) = register_roles(&scanned.admission);
    let arrays = array_uses(
        &scanned.admission,
        source.instructions,
        &tags.dynamic_arrays,
        &held,
        backedge,
    )?;
    let (stored_captures, captures) =
        split_stored_captures(scanned.admission.captures, source.instructions);
    Ok(RegionRoles {
        constants: scanned.admission.numbers,
        fields: scanned.admission.fields,
        numbers,
        tagged,
        arrays,
        captures,
        stored_captures,
        field_reads: scanned.field_reads,
        dynamic_field_reads: scanned.dynamic_field_reads,
        dynamic_arrays: tags.dynamic_arrays,
        field_stores: scanned.field_stores,
        dynamic_field_stores: scanned.dynamic_field_stores,
        field_store_sites: scanned.field_store_sites,
        held,
        identity_branches,
    })
}

/// The field stores, field limits, read receivers and register limits a scanned region must pass.
fn check_scanned(
    scanned: &Scanned<'_>,
    source: Source<'_>,
    registers: usize,
    backedge: u32,
) -> Result<(), RegionAnalysisFailure> {
    check_field_stores(
        &scanned.admission,
        source.instructions,
        &scanned.field_stores,
        &scanned.field_store_sites,
        &scanned.stored_fixed,
        source.header,
    )?;
    check_field_limits(&scanned.admission, &scanned.field_store_sites, backedge)?;
    check_read_receivers(
        &scanned.admission,
        source.instructions,
        &scanned.field_reads,
        &scanned.dynamic_field_reads,
        source.header,
    )?;
    check_role_limits(&scanned.admission, registers, backedge)
}

/// The region the roles admit over `instructions`, which `LoopRegion` holds beside its frame.
fn assemble(
    roles: RegionRoles,
    instructions: Vec<WideInstruction>,
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
) -> LoopRegion {
    LoopRegion {
        stencil_only: false,
        header,
        backedge,
        numbers: roles.numbers,
        tagged: roles.tagged,
        arrays: roles.arrays,
        captures: roles.captures,
        stored_captures: roles.stored_captures,
        fields: roles.fields,
        field_reads: roles.field_reads,
        dynamic_field_reads: roles.dynamic_field_reads,
        dynamic_arrays: roles.dynamic_arrays,
        field_stores: roles.field_stores,
        dynamic_field_stores: roles.dynamic_field_stores,
        field_store_sites: roles.field_store_sites,
        held: roles.held,
        identity_branches: roles.identity_branches,
        instructions,
        constants: roles.constants,
        live,
        inlining: None,
    }
}
