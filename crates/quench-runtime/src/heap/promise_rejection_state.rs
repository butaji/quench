//! Where a promise's rejection is in the host's reporting, as the snapshot tags it.

/// Where a promise's rejection is in the host's reporting. From `AwaitingReport` on, the
/// state carries the identifier the host knows the rejection by (they start at one), which
/// is allocated as the rejection is queued for report, so no reported state lacks one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromiseRejectionState {
    Unobserved,
    Observed,
    AwaitingReport(std::num::NonZeroU64),
    Reporting(std::num::NonZeroU64),
    Reported(std::num::NonZeroU64),
    HandledReported(std::num::NonZeroU64),
    Handled(std::num::NonZeroU64),
}

/// `PromiseRejectionState` without its identifier. A promise record keeps it as its `code`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PromiseRejectionPhase {
    Unobserved,
    Observed,
    AwaitingReport,
    Reporting,
    Reported,
    HandledReported,
    Handled,
}

impl PromiseRejectionPhase {
    const ALL: [Self; 7] = [
        Self::Unobserved,
        Self::Observed,
        Self::AwaitingReport,
        Self::Reporting,
        Self::Reported,
        Self::HandledReported,
        Self::Handled,
    ];

    /// The `u8` code a promise record keeps the phase as; `from_code` takes it back.
    #[inline]
    pub(crate) const fn code(self) -> u8 {
        self as u8
    }

    /// The phase with this code, `None` for an unknown one.
    #[inline]
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(usize::from(code)).copied()
    }
}

impl PromiseRejectionState {
    /// The phase and the identifier it carries, for the snapshot.
    pub(crate) fn parts(self) -> (PromiseRejectionPhase, Option<std::num::NonZeroU64>) {
        use PromiseRejectionPhase as P;
        match self {
            Self::Unobserved => (P::Unobserved, None),
            Self::Observed => (P::Observed, None),
            Self::AwaitingReport(id) => (P::AwaitingReport, Some(id)),
            Self::Reporting(id) => (P::Reporting, Some(id)),
            Self::Reported(id) => (P::Reported, Some(id)),
            Self::HandledReported(id) => (P::HandledReported, Some(id)),
            Self::Handled(id) => (P::Handled, Some(id)),
        }
    }

    /// The state of a phase and identifier, `None` for a reported phase without one. The
    /// unreported phases ignore it.
    pub(crate) fn from_parts(
        phase: PromiseRejectionPhase,
        id: Option<std::num::NonZeroU64>,
    ) -> Option<Self> {
        use PromiseRejectionPhase as P;
        Some(match (phase, id) {
            (P::Unobserved, _) => Self::Unobserved,
            (P::Observed, _) => Self::Observed,
            (P::AwaitingReport, Some(id)) => Self::AwaitingReport(id),
            (P::Reporting, Some(id)) => Self::Reporting(id),
            (P::Reported, Some(id)) => Self::Reported(id),
            (P::HandledReported, Some(id)) => Self::HandledReported(id),
            (P::Handled, Some(id)) => Self::Handled(id),
            _ => return None,
        })
    }
}
