//! The verdict of one test case, shared by every test harness, and the counts of verdicts in a run.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _, ser::SerializeMap};

/// What one test case concluded. Harnesses map their engine and process results into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The case ran to completion without an abrupt completion.
    Pass,
    /// The engine rejected or threw while running the case.
    Fail { reason: String },
    /// The case declined to run, with the reason it gave.
    Skip { reason: String },
    /// The guest called `exit` with this code.
    GuestExit { code: i32 },
    /// The case outlived its deadline.
    Timeout,
    /// The case process ended without a result (a signal, or a panic).
    Crash,
    /// The case's result did not match any verdict the harness can prove.
    Unclassified,
}

/// The kind of a verdict, without its payload: the index of its count in a [`Tally`], and its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pass,
    Fail,
    Skip,
    GuestExit,
    Timeout,
    Crash,
    Unclassified,
}

impl Kind {
    pub const COUNT: usize = 7;
    /// Every kind, in the order of the label table and of [`Tally`].
    pub const ALL: [Kind; Self::COUNT] = [
        Kind::Pass,
        Kind::Fail,
        Kind::Skip,
        Kind::GuestExit,
        Kind::Timeout,
        Kind::Crash,
        Kind::Unclassified,
    ];
    /// The one string vocabulary for a verdict kind, used by reports and worker results.
    const LABELS: [&'static str; Self::COUNT] = [
        "pass",
        "fail",
        "skip",
        "guestexit",
        "timeout",
        "crash",
        "unclassified",
    ];

    pub const fn label(self) -> &'static str {
        Self::LABELS[self as usize]
    }
}

impl Verdict {
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Pass => Kind::Pass,
            Self::Fail { .. } => Kind::Fail,
            Self::Skip { .. } => Kind::Skip,
            Self::GuestExit { .. } => Kind::GuestExit,
            Self::Timeout => Kind::Timeout,
            Self::Crash => Kind::Crash,
            Self::Unclassified => Kind::Unclassified,
        }
    }

    /// The one string vocabulary for a verdict, used by reports and worker results.
    pub const fn label(&self) -> &'static str {
        self.kind().label()
    }

    /// The failure or skip reason, when this verdict carries one.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Fail { reason } | Self::Skip { reason } => Some(reason.as_str()),
            Self::Pass
            | Self::GuestExit { .. }
            | Self::Timeout
            | Self::Crash
            | Self::Unclassified => None,
        }
    }

    /// The verdict named by `label`, with the payload fields it carries; `None` for an unknown label.
    pub fn from_label(label: &str, reason: Option<String>, code: Option<i32>) -> Option<Self> {
        let kind = Kind::ALL.into_iter().find(|kind| kind.label() == label)?;
        let reason = reason.unwrap_or_default();
        let code = code.unwrap_or_default();
        Some(match kind {
            Kind::Pass => Self::Pass,
            Kind::Fail => Self::Fail { reason },
            Kind::Skip => Self::Skip { reason },
            Kind::GuestExit => Self::GuestExit { code },
            Kind::Timeout => Self::Timeout,
            Kind::Crash => Self::Crash,
            Kind::Unclassified => Self::Unclassified,
        })
    }
}

impl Serialize for Verdict {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("outcome", self.label())?;
        match self {
            Self::Fail { reason } | Self::Skip { reason } => {
                map.serialize_entry("reason", reason)?;
            }
            Self::GuestExit { code } => map.serialize_entry("code", code)?,
            Self::Pass | Self::Timeout | Self::Crash | Self::Unclassified => {}
        }
        map.end()
    }
}

/// The wire form of a verdict: its label and the payload fields that label carries.
#[derive(Deserialize)]
struct Wire {
    outcome: String,
    reason: Option<String>,
    code: Option<i32>,
}

impl<'de> Deserialize<'de> for Verdict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        Self::from_label(&wire.outcome, wire.reason, wire.code)
            .ok_or_else(|| D::Error::custom(format!("unknown outcome `{}`", wire.outcome)))
    }
}

/// How many cases of a run reached each verdict kind, indexed by [`Kind`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally([usize; Kind::COUNT]);

impl Tally {
    /// Counts one verdict; a payload does not change its kind.
    pub fn record(&mut self, verdict: &Verdict) {
        self.0[verdict.kind() as usize] += 1;
    }

    /// How many cases reached `kind`.
    pub fn get(&self, kind: Kind) -> usize {
        self.0[kind as usize]
    }

    /// The count of every verdict kind, labelled, in the label table's order.
    pub fn rows(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        Kind::ALL.into_iter().map(|kind| (kind.label(), self.get(kind)))
    }
}
