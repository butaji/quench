//! The solve's facts for the lowering driver, sealed. `Proofs` is a read-only view over one program's solve (its stage
//! and each reached body's `Solved`). The driver never reads a register's slot, an effect or a stage predicate
//! itself: it asks a decision-shaped question (`target_at`, `field_at`, `exit_of`, ...) and gets a typed answer.
//! Every answer is a value only this module builds from the solve, and no answer carries a fact the solve did not
//! prove. The view has no mutable access and no public fields, so the lowering cannot widen a fact it was given.
use quench_edge::Lattice;
use super::lifetime::{held_of, passable};
use super::abstract_flow::Solved;
use super::abstract_frame::{Effect, Snapshot};
use super::abstract_program::callees_of;
use super::abstract_stage::Abstract;
use super::closed_numbers::Absent;
use super::lifetime::{Evidence, Passable, Plans};
use quench_facts::held::{HeldLifetime, StoredProof};
use quench_facts::thrown::{Caught, Thrown};
use super::thrown::thrown_of;
use crate::bytecode::{Atom, Function, Operand, Register, WideInstruction, unfold};
use crate::staged::demand::{self, Wraps};
use crate::staged::edge_checks::EdgeCheck;
use crate::typed_ir::Type;
use crate::ValueType;

pub use super::abstract_frame::{Access, LiteralChoice, Slot, TextPart, constant_word, text_word};
pub use super::abstract_host::Input;
pub use super::abstract_stage::Site;

mod answers;
mod call_target;
mod facts;
mod rep;
mod row;
pub use call_target::{MessageSource, Target};
pub use facts::RegisterFacts;
pub use rep::{ClosedRep, HeldClass, RepRefusal, RepResult, join_reps, rep_of_slot};
pub use row::{EnvironmentCell, Fit, RowFacts};
use rep::held_class_of;

/// The solve of a program: its stage's facts, each reached body's solve by global function id, and the placement
/// proof of each site (`lifetime::plans`), indexed by site.
#[derive(Clone, Copy)]
pub struct Proofs<'a> {
    stage: &'a Abstract,
    bodies: &'a [Option<Solved>],
    plans: &'a Plans,
}


/// How a closed body leaves: where it returns, or where it throws out of itself. Linear: an answer the lowering reads
/// once, by reference or by move; the solve hands out a fresh one per query.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum BodyExit {
    /// It returns normally on some path.
    Returns,
    /// No path returns normally: every path leaves abruptly or never leaves.
    NoReturn,
    /// It throws out of itself on some path, with the kinds of the values the throws carry (the join of all of them).
    Throws(Caught),
}

/// Frequency of a body: how often one run of the program enters it. The one temperature of a body: the image's
/// compile level and layout (`native_object::Temperature`) are this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// Proof that the solve stored to an import binding. A program with one refuses the projection. Linear.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct StoredImport {
    _sealed: (),
}

/// A row has one receiver effect. Its sites borrow the solve for the duration of the query.
#[must_use]
#[derive(Debug)]
pub enum Property<'a> {
    /// A named access, including one whose receiver still needs a record check.
    Field(Field<'a>),
    /// An indexed access proved within bounds.
    Element(Element<'a>),
}

/// A field access the solve proves, with its receiver's sites. Linear: a fresh answer per query.
#[must_use]
#[derive(Debug)]
pub struct Field<'a> {
    atom: Atom,
    access: Access,
    sites: &'a [Site],
    records: bool,
}

impl Field<'_> {
    /// The property atom the access names.
    pub fn atom(&self) -> Atom {
        self.atom
    }

    /// The read's destination or the store's value, as the solve names it.
    pub fn access(&self) -> Access {
        self.access
    }

    /// The receiver's one site, if the receiver names exactly one.
    pub fn sole_site(&self) -> Option<Site> {
        match self.sites {
            &[site] => Some(site),
            _ => None,
        }
    }

    /// The receiver's sites, where the solve proves the receiver a record; else the atom, which no record names.
    pub fn record_sites(&self) -> Result<&[Site], Atom> {
        match self.records {
            true => Ok(self.sites),
            false => Err(self.atom),
        }
    }
}

/// An indexed access the solve bounds within its records' fixed elements. Linear: a fresh answer per query.
#[must_use]
#[derive(Debug)]
pub struct Element<'a> {
    sites: &'a [Site],
    write: Option<RepResult>,
}

impl Element<'_> {
    /// The sites of the array the access indexes.
    pub fn sites(&self) -> &[Site] {
        self.sites
    }

    /// The representation of the value an element store or a literal's definition stores; `None` for a read.
    pub fn write(&self) -> Option<RepResult> {
        self.write
    }
}

impl<'a> Proofs<'a> {
    /// The view of a program's solve: its stage, its bodies' solves in global function order, and its placements.
    pub fn of(stage: &'a Abstract, bodies: &'a [Option<Solved>], plans: &'a Plans) -> Self {
        Self { stage, bodies, plans }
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
            Some(Effect::Super(body)) => Target::Super(body),
            Some(Effect::SuperError(site)) => Target::SuperError(site),
            Some(Effect::Clock) => Target::Clock,
            Some(Effect::Allocated(site)) => Target::Allocated(site),
            Some(Effect::Callee(_)) => self.callees_at(function, pc).map_or(Target::Ambiguous, Target::Among),
            _ => Target::Unresolved,
        }
    }

    /// The global functions the call row `pc` of `function` may enter, where the solve names them all (`callees_of`).
    pub fn callees_at(&self, function: u32, pc: usize) -> Option<Vec<u32>> {
        callees_of(self.stage, self.bodies, self.effect(function, pc))
    }

    /// How body `function` leaves, or `None` where the solve does not reach it.
    pub fn exit_of(&self, function: u32) -> Option<BodyExit> {
        let exits = self.body(function)?.exits;
        Some(match (exits.abrupt, exits.normal) {
            (Some(_), _) => BodyExit::Throws(exits.kinds),
            (None, Some(_)) => BodyExit::Returns,
            (None, None) => BodyExit::NoReturn,
        })
    }

    /// The kind of the value a throw at row `pc` of `function` raises from `register`. `Other` where the row is not a
    /// throw of its register's value (`Effect::Abrupt`), or no path reaches it.
    pub fn thrown_at(&self, function: u32, pc: usize, register: Register) -> Thrown {
        match self.effect(function, pc) {
            Some(Effect::Abrupt) => Thrown::Other,
            _ => self.slot(function, pc, register).map_or(Thrown::Other, |slot| thrown_of(self.stage, slot)),
        }
    }

    /// The kinds a handler at `target` (its target pc) of `function` binds: the join of the kinds of every throw that
    /// enters it (`Solved::caught`). None where no throw enters it, which binds as a word.
    pub fn caught_at(&self, function: u32, target: usize) -> Caught {
        let caught = self.body(function).and_then(|solved| solved.caught.iter().find(|(at, _)| *at as usize == target));
        caught.map_or(Caught::NONE, |&(_, kinds)| kinds)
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
            // An Error record is made once, by its construction call (`Target::Allocated`), which writes its message: the
            // row's plan makes no second record.
            Effect::Allocated(site) if self.stage.error_class(site).is_some() => None,
            Effect::Allocated(site) => Some(Making::Array(site)),
            _ => None,
        }
    }

    /// Project the row's receiver once, without copying its points-to set.
    pub fn property_at(&self, function: u32, pc: usize) -> Option<Property<'_>> {
        match self.effect(function, pc)? {
            Effect::Field { base, atom, access } => {
                let records = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
                Some(Property::Field(Field {
                    atom,
                    access,
                    sites: self.stage.sites(base.value),
                    records: base.ty.is_subtype(records),
                }))
            }
            Effect::Element { base, bounded: true, write } => Some(Property::Element(Element {
                sites: self.stage.sites(base.value),
                write: write.map(|slot| rep_of_slot(self.stage, slot)),
            })),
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
        let value = after.slots[result.index()].value;
        match *self.stage.sites(value) {
            [site] => Ok(site),
            _ => Err(Constructed::Unnamed),
        }
    }

    /// The import binding store the solve proved, if any: a program with one has no projection.
    pub fn stored_import(&self) -> Option<StoredImport> {
        self.stage.import_stored().then_some(StoredImport { _sealed: () })
    }

    /// Whether some path reaches row `pc` of `function`.
    pub fn reached(&self, function: u32, pc: usize) -> bool {
        self.before(function, pc).is_some()
    }

    /// The row `pc` of `function` as its decided facts; `None` where no path reaches the row.
    pub fn row(&self, function: u32, pc: usize) -> Option<RowFacts> {
        self.before(function, pc).map(RowFacts::of)
    }

    /// The call edge test the solve proves at `pc` of `function`, if it tests one (`Solved::edge_checks`), minted fresh.
    pub fn edge_check_at(&self, function: u32, pc: usize) -> Option<EdgeCheck> {
        self.body(function)?.edge_checks.iter().find(|check| check.pc() as usize == pc).map(EdgeCheck::mint)
    }

    /// The global function whose rows `function` is defined by (`Solved::source`).
    pub fn source_of(&self, function: u32) -> Option<u32> {
        Some(self.body(function)?.source)
    }

    /// The wrapping int32 sums of `code`, the rows of `function` (`demand::wraps`): `int32` is the solve's proof
    /// that an operand holds an int32 before its pc.
    pub fn wraps_of(
        &self,
        function: u32,
        code: &[WideInstruction],
        registers: usize,
        int32: impl Fn(usize, Operand) -> bool,
    ) -> Option<Wraps> {
        let solved = self.body(function)?;
        let operation = |pc: usize| crate::staged::Operation::number_of(code[pc]);
        Some(demand::wraps(code, registers, operation, int32, &solved.demand))
    }

    /// The slot register `register` holds before row `pc` of `function`; `None` where no path reaches the row.
    fn slot(&self, function: u32, pc: usize, register: Register) -> Option<Slot> {
        self.before(function, pc)?.slots.get(register.index()).copied()
    }

    /// The representation register `register` holds before row `pc` of `function`.
    pub fn rep_at(&self, function: u32, pc: usize, register: Register) -> RepResult {
        self.slot(function, pc, register).map_or(Ok(None), |slot| rep_of_slot(self.stage, slot))
    }

    /// The representation of `function`'s `this` on entry.
    pub fn rep_of_this(&self, function: u32) -> RepResult {
        self.before(function, 0).map_or(Ok(None), |row| rep_of_slot(self.stage, row.this))
    }

    /// The representation `function` returns, where the solve reaches it (`Solved::returned`).
    pub fn rep_returned(&self, function: u32) -> RepResult {
        self.body(function).map_or(Ok(None), |solved| rep_of_slot(self.stage, solved.returned))
    }

    /// The representation register `register` takes from the normal results of row `pc` (`Solved::normal_result`).
    pub fn rep_normal(&self, function: u32, pc: usize, instruction: WideInstruction, register: Register) -> RepResult {
        let normal = self.body(function).and_then(|solved| solved.normal_result(pc, instruction, register));
        normal.map_or(Ok(None), |slot| rep_of_slot(self.stage, slot))
    }

    /// The join of the placements of `sites`: the lifetime a value naming them may hold. A site with no placement is
    /// `Mixed`, which no escape or home accepts.
    fn sites_lifetime(&self, sites: &[Site]) -> HeldLifetime {
        sites.iter().fold(HeldLifetime::Unallocated, |held, &site| {
            held.join(self.plans.get(site as usize).map_or(HeldLifetime::Mixed, held_of))
        })
    }

    /// The lifetime of the value register `register` holds before row `pc` of `function`. `Unallocated` where no path
    /// reaches the row, since then the register holds nothing.
    pub fn lifetime_at(&self, function: u32, pc: usize, register: Register) -> HeldLifetime {
        self.slot(function, pc, register).map_or(HeldLifetime::Unallocated, |slot| self.sites_lifetime(self.stage.sites(slot.value)))
    }

    /// The proof that register `register`, before row `pc` of `function`, may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`, `k + 1` the positional `k`). A region value passes only where every
    /// callee the row may enter (`callees_at`) confines that parameter (`Confined`).
    /// On refusal return the same lifetime that failed admission, for the caller's diagnostic.
    pub fn passable_at(&self, function: u32, pc: usize, index: usize, register: Register) -> Result<Passable, HeldLifetime> {
        let held = self.lifetime_at(function, pc, register);
        if let Some(passable) = passable(held) {
            return Ok(passable);
        }
        if held != HeldLifetime::Region {
            return Err(held);
        }
        self.callee_confined(function, pc, index).map(Passable::confined).ok_or(held)
    }

    /// The evidence that the call at `pc` of `function` confines its parameter `index`: every callee it may enter does.
    fn callee_confined(&self, function: u32, pc: usize, index: usize) -> Option<Evidence> {
        let callees = self.callees_at(function, pc)?;
        self.plans.confined().evidence(&callees, index)
    }

    /// The lifetime of the value `function` returns, over all its returns (`Solved::returned`).
    pub fn lifetime_returned(&self, function: u32) -> HeldLifetime {
        self.body(function).map_or(HeldLifetime::Unallocated, |solved| {
            self.sites_lifetime(self.stage.sites(solved.returned.value))
        })
    }

    /// The proof that the field store at row `pc` of `function` may hold its value in its object's home: the value's
    /// lifetime against the lifetime of the sites the object names. `None` where the row is not a store, or the rule
    /// refuses it.
    pub fn store_proof(&self, function: u32, pc: usize) -> Option<StoredProof> {
        let Effect::Field { base, access: Access::Store(value), .. } = self.effect(function, pc)? else {
            return None;
        };
        self.store_of(self.lifetime_at(function, pc, value), self.stage.sites(base.value))
    }

    /// The proof that register `value`, before row `pc` of `function`, may be stored into a home naming `sites` (the
    /// rule `store_proof` applies to a field store, for a store the row makes into records of `sites` itself).
    pub fn store_into(&self, function: u32, pc: usize, value: Register, sites: &[Site]) -> Option<StoredProof> {
        self.store_of(self.lifetime_at(function, pc, value), sites)
    }

    /// The one store rule: a value of lifetime `held` into a home naming `sites` (`StoredProof::new`).
    fn store_of(&self, held: HeldLifetime, sites: &[Site]) -> Option<StoredProof> {
        StoredProof::new(held, self.sites_lifetime(sites))
    }

    /// The proof that the element write at row `pc` of `function` (an element store or a literal's definition) may hold
    /// its value in its array's home: the rule `store_into` applies, to the write's value slot against its base's sites.
    /// `None` where the row is no bounded write, or the rule refuses it.
    pub fn element_store_proof(&self, function: u32, pc: usize) -> Option<StoredProof> {
        let Effect::Element { base, bounded: true, write: Some(written) } = self.effect(function, pc)? else {
            return None;
        };
        self.store_of(self.sites_lifetime(self.stage.sites(written.value)), self.stage.sites(base.value))
    }

    /// The class of the value register `register` holds before row `pc` of `function`.
    pub fn held_class(&self, function: u32, pc: usize, register: Register) -> Option<HeldClass> {
        self.slot(function, pc, register).map(held_class_of)
    }

    /// Whether register `register` holds an int32 before row `pc` of `function`.
    pub fn holds_int32(&self, function: u32, pc: usize, register: Register) -> bool {
        self.held_class(function, pc, register) == Some(HeldClass::Int32)
    }

    /// Whether register `register` holds a text word before row `pc` of `function`.
    pub fn text_at(&self, function: u32, pc: usize, register: Register) -> bool {
        self.slot(function, pc, register).is_some_and(|slot| text_word(slot.ty))
    }

    /// The absent word register `register` holds whole before row `pc` of `function`: `undefined`'s or `null`'s.
    pub fn held_absent(&self, function: u32, pc: usize, register: Register) -> Option<Absent> {
        let slot = self.slot(function, pc, register)?;
        if slot.value.word.as_constant().is_none() {
            return None;
        }
        if slot.ty == Type::language(ValueType::Undefined) {
            Some(Absent::Undefined)
        } else if slot.ty == Type::language(ValueType::Null) {
            Some(Absent::Null)
        } else {
            None
        }
    }

    /// Whether register `register` holds `undefined` as a constant word before row `pc` of `function`: the criterion
    /// `abstract_errors` reads a construction's missing message by, so the message word the lowering writes is the
    /// empty string exactly where the solve holds one.
    pub fn held_undefined(&self, function: u32, pc: usize, register: Register) -> bool {
        self.slot(function, pc, register).is_some_and(|slot| {
            slot.value.word.as_constant().is_some()
                && slot.ty.is_subtype(Type::language(ValueType::Undefined))
        })
    }

    /// Whether register `register` holds an object or function value before row `pc` of `function`.
    pub fn object_valued(&self, function: u32, pc: usize, register: Register) -> bool {
        let objects = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
        self.slot(function, pc, register).is_some_and(|slot| slot.ty != Type::NEVER && slot.ty.is_subtype(objects))
    }

    /// Whether register `register` may lack an address before row `pc` of `function` while no representation proof
    /// gives it a word, so a word home of it is not read.
    pub fn word_unproven(&self, function: u32, pc: usize, register: Register) -> bool {
        self.slot(function, pc, register).is_some_and(|slot| {
            self.stage.may_lack_address(slot) && !matches!(rep_of_slot(self.stage, slot), Ok(Some(ClosedRep::Word)))
        })
    }

    /// The parameters of `function` (its record) in the order its calling convention passes them: the bytecode's
    /// parameter homes, and each environment parameter they omit must be a static capture of `source` the solve proves.
    pub fn parameter_homes(&self, function: &Function, source: u32) -> Result<Vec<(u16, Register)>, String> {
        // A materialized rest array belongs to the activation. A positional
        // machine argument at the same index would supply its first element.
        if function.rest && !function.rest_view() {
            return Err("a rest array requiring an activation".into());
        }
        let homes = unfold::parameter_homes(function);
        if homes.len() != usize::from(function.params) {
            for parameter in 0..function.params {
                if homes.binary_search_by_key(&parameter, |&(position, _)| position).is_ok() {
                    continue;
                }
                let value = self
                    .stage
                    .captured_parameter(source, parameter)
                    .ok_or_else(|| format!("an unproven environment parameter {parameter}"))?;
                if rep_of_slot(self.stage, value).map_err(|why| why.to_string())? != Some(ClosedRep::Static) {
                    return Err(format!("a dynamic environment parameter {parameter}"));
                }
            }
        }
        Ok(homes)
    }

    /// How often body `function` runs in one run of the program.
    pub fn frequency(&self, function: u32) -> Frequency {
        match self.stage.runs_once(function) {
            true => Frequency::Once,
            false => Frequency::Hot,
        }
    }
}
