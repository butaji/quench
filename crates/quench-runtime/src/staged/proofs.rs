//! The solve's facts for the lowering driver, sealed. `Proofs` is a read-only view over one program's solve (its stage
//! and each reached body's `Solved`). The driver never reads a register's slot, an effect or a stage predicate
//! itself: it asks a decision-shaped question (`target_at`, `field_at`, `exit_of`, ...) and gets a typed answer.
//! Every answer is a value only this module builds from the solve, and no answer carries a fact the solve did not
//! prove. The view has no mutable access and no public fields, so the lowering cannot widen a fact it was given.
use super::abstract_flow::Solved;
use super::abstract_frame::{Access, Effect, Slot, Snapshot, TextPart};
use super::abstract_host::Input;
use super::abstract_stage::{Abstract, Site};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::Type;
use crate::ValueType;

/// The solve of a program: its stage's facts and each reached body's solve, by global function id.
#[derive(Clone, Copy)]
pub struct Proofs<'a> {
    stage: &'a Abstract,
    bodies: &'a [Option<Solved>],
}

/// What the solve proves of the call a row makes (`Effect`'s call families), in the lowering's terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The host row proved the call only writes a line.
    Line,
    /// The one closed body the call's callee names.
    Direct(u32),
    /// A clock sample.
    Clock,
    /// An array construction with a dense length, held at its site.
    Allocated(Site),
    /// The callee is read but its body is not one the solve names.
    Ambiguous,
    /// The row proves no callee at all.
    Unresolved,
}

/// How a closed body leaves: where it returns, or where it throws out of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// It returns normally on some path.
    Returns,
    /// No path returns normally: every path leaves abruptly or never leaves.
    NoReturn,
    /// It throws out of itself on some path.
    Throws,
}

/// Frequency of a body: how often one run of the program enters it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    /// At most once per run, and holds no backward target.
    Once,
    /// Anything else.
    Hot,
}

/// What a host row proved of its effect: an input, a text conversion, or a concatenation of parts.
#[derive(Clone, Copy, Debug)]
pub enum Host {
    Input(Input),
    TextNumber(Operand),
    Concatenate([TextPart; 2]),
    Other,
}

/// The record a construction makes: an empty record, or an array literal's record, at its site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Making {
    Record(Site),
    Array(Site),
}

/// Why a construction's result names no single record site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constructed {
    /// The solve never reads the construction's result (no path reaches the next instruction).
    Unread,
    /// The result names no site, or more than one.
    Unnamed,
}

/// Proof that the solve stored to an import binding. A program with one refuses the projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredImport {
    _sealed: (),
}

/// A field access the solve proves, with its receiver's sites.
#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    atom: u32,
    access: Access,
    sites: &'a [Site],
    records: bool,
}

impl<'a> Field<'a> {
    /// The property atom the access names.
    pub fn atom(&self) -> u32 {
        self.atom
    }

    /// The read's destination or the store's value, as the solve names it.
    pub fn access(&self) -> Access {
        self.access
    }

    /// The receiver's one site, if the receiver names exactly one.
    pub fn sole_site(&self) -> Option<Site> {
        match *self.sites {
            [site] => Some(site),
            _ => None,
        }
    }

    /// The receiver's sites, where the solve proves the receiver a record; else the atom, which no record names.
    pub fn record_sites(&self) -> Result<&'a [Site], u32> {
        match self.records {
            true => Ok(self.sites),
            false => Err(self.atom),
        }
    }
}

/// An indexed access the solve bounds within its records' fixed elements.
#[derive(Clone, Copy, Debug)]
pub struct Element<'a> {
    sites: &'a [Site],
    write: Option<Slot>,
}

impl<'a> Element<'a> {
    /// The sites of the array the access indexes.
    pub fn sites(&self) -> &'a [Site] {
        self.sites
    }

    /// The value an element store or a literal's definition stores; `None` for a read.
    pub fn write(&self) -> Option<Slot> {
        self.write
    }
}

impl<'a> Proofs<'a> {
    /// The view of a program's solve: its stage and its bodies' solves, in global function order.
    pub fn of(stage: &'a Abstract, bodies: &'a [Option<Solved>]) -> Self {
        Self { stage, bodies }
    }

    fn body(&self, function: u32) -> Option<&'a Solved> {
        self.bodies.get(function as usize)?.as_ref()
    }

    fn before(&self, function: u32, pc: usize) -> Option<&'a Snapshot> {
        self.body(function)?.before.get(pc)?.as_ref()
    }

    fn effect(&self, function: u32, pc: usize) -> Option<Effect> {
        self.before(function, pc)?.effect
    }

    /// The call row `pc` of `function` makes.
    pub fn target_at(&self, function: u32, pc: usize) -> Target {
        match self.effect(function, pc) {
            Some(Effect::Line) => Target::Line,
            Some(Effect::Direct(body)) => Target::Direct(body),
            Some(Effect::Clock) => Target::Clock,
            Some(Effect::Allocated(site)) => Target::Allocated(site),
            Some(Effect::Callee(_)) => Target::Ambiguous,
            _ => Target::Unresolved,
        }
    }

    /// How body `function` leaves, or `None` where the solve does not reach it.
    pub fn exit_of(&self, function: u32) -> Option<Exit> {
        let exits = self.body(function)?.exits;
        Some(match (exits.abrupt, exits.normal) {
            (Some(_), _) => Exit::Throws,
            (None, Some(_)) => Exit::Returns,
            (None, None) => Exit::NoReturn,
        })
    }

    /// What the host row at `pc` proved of its effect.
    pub fn host_at(&self, function: u32, pc: usize) -> Host {
        match self.effect(function, pc) {
            Some(Effect::Input(input)) => Host::Input(input),
            Some(Effect::TextNumber(source)) => Host::TextNumber(source),
            Some(Effect::Concatenate(parts)) => Host::Concatenate(parts),
            _ => Host::Other,
        }
    }

    /// The record `pc` of `function` makes, where the solve proves one.
    pub fn making_at(&self, function: u32, pc: usize) -> Option<Making> {
        match self.effect(function, pc)? {
            Effect::EmptyRecord(site) => Some(Making::Record(site)),
            Effect::Allocated(site) => Some(Making::Array(site)),
            _ => None,
        }
    }

    /// The field access `pc` of `function` makes, with its receiver's sites and whether the receiver is a record.
    pub fn field_at(&self, function: u32, pc: usize) -> Option<Field<'a>> {
        let Effect::Field { base, atom, access } = self.effect(function, pc)? else {
            return None;
        };
        let records = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
        Some(Field {
            atom,
            access,
            sites: self.stage.sites(base.value),
            records: base.ty.is_subtype(records),
        })
    }

    /// The indexed access `pc` of `function` makes, where the solve bounds it within its records' fixed elements.
    pub fn element_at(&self, function: u32, pc: usize) -> Option<Element<'a>> {
        match self.effect(function, pc)? {
            Effect::Element { base, bounded: true, write } => {
                Some(Element { sites: self.stage.sites(base.value), write })
            }
            _ => None,
        }
    }

    /// The local `pc` of `function` opens (a dead-zone marker), where the row is one.
    pub fn open_at(&self, function: u32, pc: usize) -> Option<u16> {
        match self.effect(function, pc)? {
            Effect::Open(slot) => Some(slot),
            _ => None,
        }
    }

    /// The record a construction at `pc` of `function` defines in `result`, read after the row.
    pub fn constructed_at(&self, function: u32, pc: usize, result: Register) -> Result<Site, Constructed> {
        let after = self.before(function, pc + 1).ok_or(Constructed::Unread)?;
        let value = after.slots[usize::from(result)].value;
        match *self.stage.sites(value) {
            [site] => Ok(site),
            _ => Err(Constructed::Unnamed),
        }
    }

    /// The import binding store the solve proved, if any: a program with one has no projection.
    pub fn stored_import(&self) -> Option<StoredImport> {
        self.stage.import_stored().then_some(StoredImport { _sealed: () })
    }

    /// How often body `function` runs in one run of the program.
    pub fn frequency(&self, function: u32) -> Frequency {
        match self.stage.runs_once(function) {
            true => Frequency::Once,
            false => Frequency::Hot,
        }
    }
}
