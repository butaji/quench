//! Registry evidence: the one way a residual may depend on a fact. Every subject a fact can be about (a shape, a
//! site's operand kinds, a call target, a binding's range) has a generation in the registry; a fact proven at an
//! edge is bound to the subject and the generation it was proven at (`Evidence`), and only the registry issues
//! evidence. A plan carries its evidence; `install` takes the plan whole and refuses it if any evidence is stale, so
//! a plan specialized on a fact that changed while it compiled is discarded, never run. `invalidate` bumps the
//! subject's generation and hands back every live entry that depended on it with the exact point each resumes at
//! (the one state lens), pushed to the consumer, never polled.
//!
//! Category theory: subjects and their generations are a functor from mutations to versions; invalidation is a
//! natural transformation from live entries to resume points, the same for every tier.

use crate::admission::Admitted;
use crate::region::Instr;

/// A thing a fact can be about. Made only by the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Subject(u32);

impl Subject {
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// A fact's proof of currency: the subject it is about and the generation it was proven at. No public constructor:
/// the registry issues it when an edge proves a fact (`Registry::observe` in `specialization`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Evidence {
    subject: Subject,
    generation: u32,
}

impl Evidence {
    pub const fn subject(self) -> Subject {
        self.subject
    }
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

/// A plan before install: its payload (a residual, an IC memo, a quickened form) and the evidence it assumed, with
/// the point each of its frames resumes at in the interpreter if the evidence goes stale.
pub struct Plan<T> {
    payload: T,
    evidence: Vec<Evidence>,
    resume: Instr,
}

impl<T> Plan<T> {
    /// A plan over `payload` resting on `evidence`; `resume` is where a frame in it continues in the interpreter.
    pub fn new(payload: T, evidence: Vec<Evidence>, resume: Instr) -> Self {
        Self {
            payload,
            evidence,
            resume,
        }
    }
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }
}

/// An installed entry. It exists only while every piece of its evidence is current: the registry hands its id back
/// from `invalidate` the moment one is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryId(u32);

impl EntryId {
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// A plan the registry accepted: its payload and its id.
pub struct Entry<T> {
    pub id: EntryId,
    pub payload: T,
}

/// Why `install` refused a plan: the first piece of evidence that was stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stale(pub Evidence);

/// A live entry that depended on an invalidated subject, and where its frames resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Affected {
    pub entry: EntryId,
    pub resume: Instr,
}

#[derive(Default)]
struct Live {
    resume: Option<Instr>,
    evidence: Vec<Evidence>,
}

/// The one registry of subjects, generations and the live entries that depend on them.
#[derive(Default)]
pub struct Registry {
    generations: Vec<u32>,
    dependents: Vec<Vec<EntryId>>,
    entries: Vec<Live>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new subject at generation 0.
    pub fn subject(&mut self) -> Subject {
        self.generations.push(0);
        self.dependents.push(Vec::new());
        Subject(self.generations.len() as u32 - 1)
    }

    /// Evidence for `subject` at its current generation. Crate-private: only `observe` (an edge) issues it.
    pub(crate) fn issue(&self, subject: Subject) -> Evidence {
        Evidence {
            subject,
            generation: self.generations[subject.0 as usize],
        }
    }

    /// Whether `evidence` is still current.
    pub fn current(&self, evidence: Evidence) -> bool {
        self.generations[evidence.subject.0 as usize] == evidence.generation
    }

    /// Installs `plan` if every piece of its evidence is current, recording it against each subject. A plan that
    /// compiled across an invalidation (reentrant mutation, a mutation during compile) is refused here.
    pub fn install<T>(&mut self, plan: Plan<T>, admitted: Admitted) -> Result<Entry<T>, Stale> {
        let _ = admitted;
        if let Some(&stale) = plan.evidence.iter().find(|&&e| !self.current(e)) {
            return Err(Stale(stale));
        }
        let id = EntryId(self.entries.len() as u32);
        for evidence in &plan.evidence {
            self.dependents[evidence.subject.0 as usize].push(id);
        }
        self.entries.push(Live {
            resume: Some(plan.resume),
            evidence: plan.evidence,
        });
        Ok(Entry {
            id,
            payload: plan.payload,
        })
    }

    /// The subject changed: every fact about it is stale from now on. Returns each live entry that rested on it,
    /// once, with its resume point; those entries are retired (a later invalidation does not name them again).
    pub fn invalidate(&mut self, subject: Subject) -> Vec<Affected> {
        let index = subject.0 as usize;
        self.generations[index] = self.generations[index].wrapping_add(1);
        let mut affected = Vec::new();
        for entry in core::mem::take(&mut self.dependents[index]) {
            if let Some(resume) = self.entries[entry.0 as usize].resume.take() {
                affected.push(Affected { entry, resume });
            }
        }
        affected
    }

    /// Whether `entry` is still live (none of its evidence was invalidated).
    pub fn live(&self, entry: EntryId) -> bool {
        self.entries[entry.0 as usize].resume.is_some()
    }

    /// The evidence an entry was installed on.
    pub fn evidence_of(&self, entry: EntryId) -> &[Evidence] {
        &self.entries[entry.0 as usize].evidence
    }
}

#[cfg(test)]
#[path = "evidence/tests.rs"]
mod tests;
