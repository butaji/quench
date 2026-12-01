use super::*;

impl Lowering<'_, '_> {
    /// Each field cache site the instructions use, whether a loop repeats its use, and the types the run stores through it.
    pub(in super::super) fn entry_field_uses(
        &self,
        instructions: &[WideInstruction],
        loops: &[(usize, usize)],
        leaders: &BitSet,
    ) -> smallvec::SmallVec<[(u16, bool, Type); INLINE_FIELD_BINDINGS]> {
        let mut uses: smallvec::SmallVec<[(u16, bool, Type); INLINE_FIELD_BINDINGS]> =
            smallvec::SmallVec::new();
        for (pc, instruction) in instructions.iter().enumerate() {
            // An inlined call's later alternatives are entered by its switch, an edge
            // the bytecode facts do not see: their sites bind too, or they would read
            // through the VM's caches for the whole run.
            if !self.analysis.facts.reached(pc)
                && !matches!(
                    self.inputs.unit.origins[pc],
                    super::super::lane_unit::Origin::Inlined { .. }
                )
            {
                continue;
            }
            let repeated = loops
                .iter()
                .any(|&(header, back)| (header..=back).contains(&pc));
            for site in self.field_use_sites(instruction) {
                let writes = self.site_write_domain(pc, instruction, site, instructions, leaders);
                if let Some((_, reused, domain)) =
                    uses.iter_mut().find(|(known, _, _)| *known == site)
                {
                    *reused |= repeated;
                    *domain = domain.join(writes);
                } else {
                    uses.push((site, repeated, writes));
                }
            }
        }
        uses
    }
}
