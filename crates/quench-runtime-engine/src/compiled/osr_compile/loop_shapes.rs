//! The loop region's observed shape: which field reads answer from the entry record, the fields a loop's entry loads, and the BaseJIT fast path for a region.

use super::*;

/// Whether the read of `region`'s field `index` answers from the entry record: a static read
/// of a field, never a `length`, whatever its receiver (a register, `this`, a field or a
/// capture): the loop's element stores may change an array's length word, so native code
/// reads it at the read.
pub(super) fn entry_read(region: &LoopRegion, index: usize, program: &ResidualProgram) -> bool {
    !region.is_dynamic_field(index) && !names_length(program, region.fields[index].atom)
}

/// A plain loop unit's static field reads, by the unit PC each instruction keeps, answered
/// from the entry record.
pub(super) fn plain_entry_fields(
    region: &LoopRegion,
    program: &ResidualProgram,
) -> Vec<Option<u32>> {
    let header = region.header as usize;
    super::super::lane_region::flat_table(
        region
            .field_reads()
            .iter()
            .filter(|(_, index)| entry_read(region, **index, program))
            .filter_map(|(offset, index)| {
                Some((
                    header + *offset as usize,
                    u32::try_from(osr_loop::field_word(region, *index)).ok()?,
                ))
            }),
    )
}

/// The loop-invariant receivers whose field reads all saw one exact shape at entry: each register a field read of the loop
/// names and the loop never writes, when every observed load of its reads (`native_field_loads`) holds the same shape. The
/// entry checks that shape once (`Heap::Shape`), so the reads of the receiver keep their known-shape rows.
pub(super) fn loop_shapes(
    region: &LoopRegion,
    observation: &Observation<'_>,
) -> Vec<super::super::base_region::function::ShapeProto> {
    let code = region.instructions();
    // Each register's shape, and whether every load of its reads is flat (`Form::Arena`): a later read that disagrees on the
    // shape drops the register; one that is not flat clears the flat flag only.
    let mut shapes: std::collections::BTreeMap<
        quench_runtime::bytecode::Register,
        Option<(u32, bool)>,
    > = std::collections::BTreeMap::new();
    for (&offset, &index) in region.field_reads() {
        let Some(FieldLookup::Atom { base, .. }) = code[offset as usize].field_lookup() else {
            continue;
        };
        let (Some(register), Some(loads)) = (
            base.register_index(),
            observation.native_field_loads.get(index),
        ) else {
            continue;
        };
        // A string's reads are its prototype's: the register holds no object of any shape, and a shape guard would refuse every entry.
        if observation.string_entries.contains(&register) {
            continue;
        }
        let Some(shape) = loads
            .first()
            .map(|load| load.shape)
            .filter(|shape| loads.iter().all(|load| load.shape == *shape))
        else {
            continue;
        };
        let flat = loads.iter().all(|load| {
            quench_runtime::staged::object::Form::of(load.storage, load.storage_len)
                == quench_runtime::staged::object::Form::Arena
        });
        let merged = shapes.entry(register).or_insert(Some((shape, flat)));
        *merged = match *merged {
            Some((known, both)) if known == shape => Some((known, both && flat)),
            _ => None,
        };
    }
    shapes
        .into_iter()
        .filter_map(|(register, known)| {
            let (shape, flat) = known?;
            Some(super::super::base_region::function::ShapeProto {
                register,
                shape,
                flat,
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

/// The loop's cached field reads, keyed by their field-cache site: the lane specializer's
/// field-site map, from the observation's descriptors.
pub(super) fn loop_fields(
    region: &LoopRegion,
    observation: &Observation<'_>,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    let reads = region.field_reads().iter().filter_map(|(&offset, &index)| {
        let Some(FieldLookup::Atom { cache_site, .. }) =
            region.instructions()[offset as usize].field_lookup()
        else {
            return None;
        };
        Some((
            usize::from(cache_site),
            observation.native_field_loads.get(index)?.clone(),
        ))
    });
    let stores = observation
        .store_loads
        .iter()
        .map(|(site, loads)| (usize::from(*site), loads.clone()));
    super::super::lane_region::flat_table(reads.chain(stores))
}

/// A store site the observation names no load for, whose receiver register the loop just read the
/// same field of (`o.f = o.f + x`), takes that read's loads: the store meets the shapes the read
/// met, whose facts the region already names, and its row guards the shape it holds.
pub(super) fn stored_after_reads(
    instructions: &[quench_runtime::bytecode::WideInstruction],
    fields: &mut Vec<Option<Vec<NativeFieldLoad>>>,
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
            fields.resize(site + 1, None)
        }
        fields[site] = Some(loads);
    }
}

/// The cache site of the nearest read of `atom` through `receiver` among `earlier`, which no redefinition of
/// `receiver` cuts off.
fn earlier_read_site(
    earlier: &[quench_runtime::bytecode::WideInstruction],
    receiver: quench_runtime::bytecode::Register,
    atom: u32,
) -> Option<u16> {
    earlier
        .iter()
        .rev()
        .take_while(|earlier| earlier.defined_register() != Some(receiver))
        .find_map(|earlier| {
            match super::super::meaning_compiled::is_get_field(*earlier)
                .then(|| earlier.field_lookup())
                .flatten()
            {
                Some(FieldLookup::Atom {
                    atom: read,
                    cache_site,
                    ..
                }) if read == atom && earlier.register_b() == receiver => Some(cache_site),
                _ => None,
            }
        })
}
/// The BaseJIT tier's answer for `region`: `Some(code)` where it builds or (under `--b-jit`) declines the
/// region, `None` where Cranelift compiles it. A region BaseJIT builds skips Cranelift: every instruction has a lowering (`base_region::steps`).
/// Its small monomorphic calls run as their callees' rows (`calls`, the function's and the realm's they were found in).
pub(super) fn fast_pending(
    region: &LoopRegion,
    views: super::super::ElementViews,
    known: super::super::base_region::Known,
    widened: &[usize],
    observation: &Observation<'_>,
    helpers: LaneHelpers,
    (function, calls, invalidation): (u32, RegionCalls, Invalidation),
    base: bool,
) -> Option<Option<PendingOsrRegion>> {
    let base_only = crate::compiled::admission::stencil_only();
    // A u-jit region lowers in Cranelift. A b-jit region BaseJIT declines is declined here, in every mode: the default
    // mode compiles the site again as a u-jit region, from the u-jit region's own inputs (`loop_compile_in_lane`).
    if !base {
        return base_only.then_some(None);
    }
    if region.inlining.is_some() {
        return Some(None);
    }
    let registers = known.program.function(function as usize).registers;
    let spec = BodySpec {
        function,
        registers,
        known,
        realm: Some(calls.realm),
        widened,
        seen: observation.entry_types,
        kinds: observation.operand_kinds,
        typed: observation.typed_rows,
    };
    // SAFETY: `calls` was made of the call sites' records this compile (`Vm::region_calls`), whose entry cells are live.
    let built = unsafe { build_region(region, &spec, views, &calls.callees, helpers) };
    let Ok(Body {
        code,
        bare,
        frames,
        records,
        stable,
        atoms,
        holders,
        chains,
        instanceofs,
        layouts,
        slot_types,
        resumes,
        ..
    }) = built
    else {
        return Some(None);
    };
    if let Some(directory) = native_dump_directory() {
        dump_native_bytes(
            directory,
            DumpSite::Loop {
                header: region.header,
            },
            &code,
            None,
            "",
        );
    }
    let held = calls
        .callees
        .captured_identities(region.header as usize..=region.backedge as usize)
        .map(|(_, callee)| callee)
        .collect();
    let calls = CallCode {
        held,
        ..CallCode::of(
            (frames, calls.callees.owned, records),
            registers,
            invalidation,
        )
    };
    let facts = OsrFacts {
        stable: StableFacts {
            globals: stable,
            holders,
            chains,
            instanceofs,
            atoms,
            layouts,
            slots: slot_types,
            ..Default::default()
        },
        calls: LaneDependencies::of(std::iter::empty(), &calls.direct),
        ..OsrFacts::observed(observation)
    };
    let watch = Rc::new(quench_runtime::code_dependencies::PublishedCode::new(()));
    let code = quench_runtime::vm::jit_backend::OffThread::ready(Some(LoopLowered {
        plan: 0,
        stable: StableFacts::default(),
        roots: Default::default(),
        clif: None,
        code: Ok(code),
    }));
    let call_frame = (registers, calls.invalidation.clone());
    Some(Some(PendingOsrRegion {
        code,
        watch,
        header: region.header,
        crossing: if bare {
            super::super::Crossing::Bare
        } else {
            super::super::Crossing::Lean
        },
        resumes,
        facts,
        calls: Some(calls),
        directs: Vec::new(),
        call_frame,
        taken: Vec::new(),
        function,
    }))
}
