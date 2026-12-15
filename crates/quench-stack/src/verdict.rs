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

/// One value of every kind, with empty payloads: the label table's rows.
static KINDS: [Verdict; 7] = [
    Verdict::Pass,
    Verdict::Fail {
        reason: String::new(),
    },
    Verdict::Skip {
        reason: String::new(),
    },
    Verdict::GuestExit { code: 0 },
    Verdict::Timeout,
    Verdict::Crash,
    Verdict::Unclassified,
];

impl Verdict {
    /// The one string vocabulary for a verdict, used by reports and worker results.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail { .. } => "fail",
            Self::Skip { .. } => "skip",
            Self::GuestExit { .. } => "guestexit",
            Self::Timeout => "timeout",
            Self::Crash => "crash",
            Self::Unclassified => "unclassified",
        }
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
        let kind = KINDS.iter().find(|kind| kind.label() == label)?;
        let reason = reason.unwrap_or_default();
        let code = code.unwrap_or_default();
        Some(match kind {
            Self::Pass => Self::Pass,
            Self::Fail { .. } => Self::Fail { reason },
            Self::Skip { .. } => Self::Skip { reason },
            Self::GuestExit { .. } => Self::GuestExit { code },
            Self::Timeout => Self::Timeout,
            Self::Crash => Self::Crash,
            Self::Unclassified => Self::Unclassified,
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

/// How many cases of a run reached each verdict kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub pass: usize,
    pub fail: usize,
    pub skip: usize,
    pub guest_exit: usize,
    pub timeout: usize,
    pub crash: usize,
    pub unclassified: usize,
}

impl Tally {
    /// Counts one verdict; a payload does not change its kind.
    pub fn record(&mut self, verdict: &Verdict) {
        let count = match verdict {
            Verdict::Pass => &mut self.pass,
            Verdict::Fail { .. } => &mut self.fail,
            Verdict::Skip { .. } => &mut self.skip,
            Verdict::GuestExit { .. } => &mut self.guest_exit,
            Verdict::Timeout => &mut self.timeout,
            Verdict::Crash => &mut self.crash,
            Verdict::Unclassified => &mut self.unclassified,
        };
        *count += 1;
    }

    /// The count of every verdict kind, labelled, in the label table's order.
    pub fn rows(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        KINDS
            .iter()
            .map(|kind| (kind.label(), self.count(kind)))
    }

    fn count(&self, kind: &Verdict) -> usize {
        match kind {
            Verdict::Pass => self.pass,
            Verdict::Fail { .. } => self.fail,
            Verdict::Skip { .. } => self.skip,
            Verdict::GuestExit { .. } => self.guest_exit,
            Verdict::Timeout => self.timeout,
            Verdict::Crash => self.crash,
            Verdict::Unclassified => self.unclassified,
        }
    }
}
