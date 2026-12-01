use super::*;

impl LoweringJob<'_> {
    /// The body's unit admitted without facts, or none when admission refuses it.
    pub(super) fn admit_body(&self) -> Option<CompiledUnit> {
        super::admission::specialize(super::admission::UnitRequest {
            kind: super::admission::UnitKind::Body,
            facts: Default::default(),
        })
        .compiled()
    }
}
