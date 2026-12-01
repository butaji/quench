//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

/// The state of the roles pass over a region's instructions (`admit_register_roles`): the field reads and stores the region
/// makes, and the roles its registers take.
pub(crate) struct RolesPass<'a, 'c> {
    pub(crate) instructions: &'a [WideInstruction],
    pub(crate) header: u32,
    pub(crate) constants: &'c [Value],
    pub(crate) sites: &'a [FieldSite],
    pub(crate) objects: &'a std::collections::BTreeSet<Register>,
    pub(crate) method_calls: MethodCalls,
    pub(crate) rooted: &'a std::collections::BTreeMap<Register, FieldPath>,
    pub(crate) paths: &'a std::collections::BTreeMap<Register, FieldPath>,
    pub(crate) dynamic_arrays: &'a std::collections::BTreeSet<Register>,
    pub(crate) tagged: &'a std::collections::BTreeSet<Register>,
    /// The names the region stores on a receiver it never rewrites (`stored_fixed_names`).
    pub(crate) stored_fixed:
        std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)>,
    /// The registers an instruction of the region defines.
    pub(crate) defined_registers: std::collections::BTreeSet<Register>,
    /// Whether the region makes a call the region continues past, which may write any field.
    pub(crate) calls: bool,
    pub(crate) admission: Admission<'c>,
    pub(crate) field_reads: std::collections::BTreeMap<u32, usize>,
    pub(crate) dynamic_field_reads: std::collections::BTreeMap<u32, usize>,
    pub(crate) field_stores: std::collections::BTreeMap<u32, usize>,
    pub(crate) field_store_sites: Vec<FieldStore>,
    pub(crate) dynamic_field_stores:
        std::collections::BTreeMap<u32, (quench_runtime::bytecode::Atom, u16)>,
}

impl<'a, 'c> RolesPass<'a, 'c> {
    /// The pass over `instructions`, before any of them is scanned.
    pub(crate) fn new(
        instructions: &'a [WideInstruction],
        header: u32,
        constants: &'c [Value],
        sites: &'a [FieldSite],
        objects: &'a std::collections::BTreeSet<Register>,
        method_calls: MethodCalls,
        rooted: &'a std::collections::BTreeMap<Register, FieldPath>,
        paths: &'a std::collections::BTreeMap<Register, FieldPath>,
        dynamic_arrays: &'a std::collections::BTreeSet<Register>,
        tagged: &'a std::collections::BTreeSet<Register>,
        written: &std::collections::BTreeSet<Register>,
    ) -> Self {
        Self {
            instructions,
            header,
            constants,
            sites,
            objects,
            method_calls,
            rooted,
            paths,
            dynamic_arrays,
            tagged,
            stored_fixed: stored_fixed_names(instructions, written),
            defined_registers: written.clone(),
            calls: instructions
                .iter()
                .any(|instruction| quench_runtime::staged::calls_ordinary(instruction.op())),
            admission: empty_admission(constants, instructions),
            field_reads: std::collections::BTreeMap::new(),
            dynamic_field_reads: std::collections::BTreeMap::new(),
            field_stores: std::collections::BTreeMap::new(),
            field_store_sites: Vec::new(),
            dynamic_field_stores: std::collections::BTreeMap::new(),
        }
    }

    /// Scans the instruction at `offset`: its field read or store, a method call the inliner does not take, and its role.
    pub(crate) fn scan(
        &mut self,
        offset: usize,
        instruction: WideInstruction,
    ) -> Result<(), RegionAnalysisFailure> {
        if quench_runtime::staged::reads_named_field(instruction.op()) {
            self.read_field(offset, instruction)?;
        }
        if admitted_store(instruction) {
            self.store_field(offset, instruction)?;
        }
        self.check_method_call(offset, instruction)?;
        if let Some(register) =
            object_reads(instruction).filter(|register| self.paths.contains_key(register))
        {
            self.admission.field_arrays.entry(register).or_insert(false);
        }
        if admit(
            &mut self.admission,
            instruction,
            self.constants,
            self.tagged,
            &self.defined_registers,
            self.dynamic_arrays,
        )
        .is_none()
        {
            self.trace_reject(offset, instruction);
            return Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            ));
        }
        Ok(())
    }

    /// A named field read: its field use, and whether it reads the receiver's current slot (`dynamic_field_reads`).
    pub(crate) fn read_field(
        &mut self,
        offset: usize,
        instruction: WideInstruction,
    ) -> Result<(), RegionAnalysisFailure> {
        let path = field_path(instruction, self.sites, self.rooted).ok_or_else(|| {
            RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            )
        })?;
        let index = intern_field(
            &mut self.admission.fields,
            &path,
            self.tagged.contains(&instruction.result_register()),
        );
        self.field_reads.insert(offset as u32, index);
        if path.steps.len() == 1
            && let FieldReceiver::Register(receiver) = path.root
            && self.defined_registers.contains(&receiver)
            // A field result used as an array base is entry-pinned separately by the
            // array lowering, so leave that combination on the conservative path.
            && !self.feeds_array_base(instruction.result_register())
        {
            self.dynamic_field_reads.insert(offset as u32, index);
        } else if path.steps.len() == 1
            && (self.calls || self.stored_fixed.contains(&(path.steps[0].0, path.root)))
        {
            self.dynamic_field_reads.insert(offset as u32, index);
            if path.root == FieldReceiver::This && !self.admission.captures.contains(&THIS_CAPTURE)
            {
                self.admission.captures.push(THIS_CAPTURE);
            }
        }
        Ok(())
    }

    /// Whether a register is read as an array base by an instruction of the region.
    pub(crate) fn feeds_array_base(&self, register: Register) -> bool {
        self.instructions.iter().any(|candidate| {
            quench_runtime::staged::indexes_receiver(candidate.op())
                && object_reads(*candidate) == Some(register)
        })
    }

    /// A named field store: a store on a receiver the region redefines (`redefined_store`), else on a fixed one (`fixed_store`).
    pub(crate) fn store_field(
        &mut self,
        offset: usize,
        instruction: WideInstruction,
    ) -> Result<(), RegionAnalysisFailure> {
        if instruction.result_flags() != 0 || instruction.returns_from_frame() {
            return Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            ));
        }
        let receiver = instruction
            .field_store_register()
            .map_or(FieldReceiver::This, FieldReceiver::Register);
        let atom = instruction.atom_index();
        let cache_site = instruction.cache_site_index();
        if let FieldReceiver::Register(register) = receiver
            && self.defined_registers.contains(&register)
        {
            self.redefined_store(offset, atom, cache_site)
        } else {
            self.fixed_store(offset, receiver, atom, cache_site)
        }
    }

    /// A store through a receiver the region redefines: it stores through the VM's cached store at the instruction, so every
    /// read of its name must read the current slot too.
    pub(crate) fn redefined_store(
        &mut self,
        offset: usize,
        atom: quench_runtime::bytecode::Atom,
        cache_site: u16,
    ) -> Result<(), RegionAnalysisFailure> {
        let current = |candidate: &WideInstruction| {
            field_path(*candidate, self.sites, self.rooted).is_some_and(|path| {
                path.steps.len() == 1
                    && matches!(path.root, FieldReceiver::Register(register) if self.defined_registers.contains(&register))
            })
        };
        if self
            .instructions
            .iter()
            .any(|candidate| reads_name(*candidate, self.sites, atom) && !current(candidate))
        {
            return Err(RegionAnalysisFailure::at(
                RegionRejection::FieldMutation,
                self.header,
                offset,
            ));
        }
        self.dynamic_field_stores
            .insert(offset as u32, (atom, cache_site));
        Ok(())
    }

    /// A store through a receiver the region never rewrites: the slot pointer is captured at entry. A read of the name through
    /// that receiver reads the current slot (`stored_fixed`), as does one through another receiver the region stores the name
    /// on, which may be the same object; any other read of it could alias and keep a stale value.
    pub(crate) fn fixed_store(
        &mut self,
        offset: usize,
        receiver: FieldReceiver,
        atom: quench_runtime::bytecode::Atom,
        cache_site: u16,
    ) -> Result<(), RegionAnalysisFailure> {
        if self.instructions.iter().any(|candidate| {
            reads_name(*candidate, self.sites, atom)
                && !field_path(*candidate, self.sites, self.rooted).is_some_and(|path| {
                    path.steps.len() == 1
                        && (path.root == receiver || self.stored_fixed.contains(&(atom, path.root)))
                })
        }) {
            return Err(RegionAnalysisFailure::at(
                RegionRejection::FieldMutation,
                self.header,
                offset,
            ));
        }
        let site = FieldStore {
            receiver,
            atom,
            cache_site,
        };
        let index = self
            .field_store_sites
            .iter()
            .position(|existing| *existing == site)
            .unwrap_or_else(|| {
                self.field_store_sites.push(site);
                self.field_store_sites.len() - 1
            });
        self.field_stores.insert(offset as u32, index);
        Ok(())
    }

    /// A field-resolved method call is the inliner's (`MethodCalls::inlined`), unless the inliner declined it: a call of a
    /// register defined by a named field read is refused. Dynamic and direct calls have no such owner.
    pub(crate) fn check_method_call(
        &self,
        offset: usize,
        instruction: WideInstruction,
    ) -> Result<(), RegionAnalysisFailure> {
        if self.method_calls.inlined(self.objects)
            && quench_runtime::staged::calls_ordinary(instruction.op())
        {
            let callee_register = instruction.register_b();
            if self.instructions[..offset]
                .iter()
                .rev()
                .find(|candidate| candidate.defined_register() == Some(callee_register))
                .is_some_and(|definition| {
                    quench_runtime::staged::reads_named_field(definition.op())
                })
            {
                return Err(RegionAnalysisFailure::at(
                    RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                    self.header,
                    offset,
                ));
            }
        }
        Ok(())
    }

    /// Traces the instruction the roles pass rejects (`QUENCH_JS_JIT_OSR_REJECT`).
    pub(crate) fn trace_reject(&self, offset: usize, instruction: WideInstruction) {
        if quench_runtime::trace::Channel::OsrReject.on() {
            let constant = (quench_runtime::staged::loads_constant(instruction.op()))
                .then(|| self.constants.get(instruction.constant_index()).copied());
            let result = instruction.defined_register();
            eprintln!(
                "QUENCH_JS_JIT_OSR_REJECT header={header} offset={offset} op={:?} a={} b={} c={} imm={} constants_len={} result={result:?} tagged_result={} result_role={:?} constant={:?}",
                instruction.op(),
                instruction.a(),
                instruction.b(),
                instruction.c(),
                instruction.imm(),
                self.constants.len(),
                result.is_some_and(|register| self.tagged.contains(&register)),
                result.and_then(|register| self.admission.roles.get(&register)),
                constant.flatten(),
                header = self.header,
            );
        }
    }
}

/// The held paths of the region: the registers whose value a path of field reads holds at entry (`rooted`), and those with
/// a path of steps (`paths`). A held register keeps the value its path read at entry, which a store to any name on the path
/// could change: a path through a name the region stores is not held.
pub(crate) fn held_paths(
    instructions: &[WideInstruction],
    sites: &[FieldSite],
    header_live: Option<RegisterSet>,
    objects: &std::collections::BTreeSet<Register>,
) -> (
    std::collections::BTreeMap<Register, FieldPath>,
    std::collections::BTreeMap<Register, FieldPath>,
) {
    let stored_names: std::collections::BTreeSet<quench_runtime::bytecode::Atom> = instructions
        .iter()
        .filter(|instruction| admitted_store(**instruction))
        .map(|instruction| instruction.atom_index())
        .collect();
    let rooted: std::collections::BTreeMap<Register, FieldPath> =
        held_registers(instructions, sites, header_live, objects)
            .into_iter()
            .filter(|(_, path)| {
                path.steps
                    .iter()
                    .all(|(atom, _)| !stored_names.contains(atom))
            })
            .collect();
    let paths = rooted
        .iter()
        .filter(|(_, path)| !path.steps.is_empty())
        .map(|(register, path)| (*register, path.clone()))
        .collect();
    (rooted, paths)
}
