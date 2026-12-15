//! The confinement fact: which parameters of a closed function never let the value they receive outlive the call.
//!
//! `Confined` is keyed by global function and parameter index: index 0 is `this`, index `k + 1` the positional parameter
//! `k`, which the argument at position `k` of a call binds. A parameter is confined when no value it may hold escapes
//! the callee. An escape is one of: a normal or abrupt exit (`Solved::exits`), a write to a binding (`Effect::Environment`), a store
//! into a home that is not a region of the callee's own activation (`Effect::Field`, `Effect::Element`), a pass to a
//! callee whose parameter is not confined, or a row whose operands the solve cannot name (a forwarding call, a packed
//! argument array, an undecoded call form), which makes every value of the body escape.
//!
//! The fact is the greatest fixpoint: every parameter starts confined, and each pass over the solved bodies demotes
//! the parameters an escape reaches, until a pass demotes none. The sites every escape names, in any body, are
//! `Confined::escaped`: the containment fixpoint demotes them to `Heap`. A pass of a region site to a confined
//! parameter therefore escapes nothing and keeps the site a region, and a pass to any other callee does not.

use super::candidate;
use crate::bytecode::{Function, Register, unfold};
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Access, Effect, Slot, Snapshot};
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_program::callees_of;
use crate::staged::abstract_stage::{Abstract, Site};
use crate::staged::program_set::ProgramSet;
use crate::staged::solved_fold::{RowAt, fold_body};
use crate::bitset::BitSet;
use crate::staged::{Invocation, Receiver};
use quench_rows::RowRef;
use quench_rows::interpret::{M, Semantics};

/// Per global function, per parameter index (`0` is `this`): whether the parameter is confined. `escaped` holds every
/// site an escape names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confined {
    bits: ParamBits,
    escaped: Vec<Site>,
}

/// One bit per parameter of every function, flattened: function `f`'s parameter `index` is bit `starts[f] + index`, for an
/// index below its `lengths[f]` (`this` and each positional parameter).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ParamBits {
    starts: Vec<usize>,
    lengths: Vec<usize>,
    confined: BitSet,
}

impl ParamBits {
    /// Every parameter of every function, confined: the greatest fixpoint's start. Built once per closed program.
    #[cfg_attr(not(stencil_build), cold, inline(never))]
    fn all(set: &ProgramSet<'_>) -> Self {
        let mut starts = Vec::with_capacity(set.function_count());
        let mut lengths = Vec::with_capacity(set.function_count());
        let mut total = 0;
        for function in 0..set.function_count() {
            let length = 1 + usize::from(set.record(function as u32).params);
            starts.push(total);
            lengths.push(length);
            total += length;
        }
        Self { starts, lengths, confined: BitSet::from_fn(total, |_| true) }
    }

    /// The bit of parameter `index` of `function`, where the function has that parameter.
    fn bit(&self, function: u32, index: usize) -> Option<usize> {
        let (start, length) = (*self.starts.get(function as usize)?, *self.lengths.get(function as usize)?);
        (index < length).then_some(start + index)
    }

    /// Whether parameter `index` of `function` is confined; an index no parameter has is not.
    fn get(&self, function: u32, index: usize) -> bool {
        self.bit(function, index).is_some_and(|bit| self.confined.contains(bit))
    }

    /// Clears parameter `index` of `function`. Whether its bit changed.
    fn clear(&mut self, function: u32, index: usize) -> bool {
        let Some(bit) = self.bit(function, index) else {
            return false;
        };
        let changed = self.confined.contains(bit);
        self.confined.remove(bit);
        changed
    }
}

/// Proof that every callee a call may enter confines the parameter the call binds a value to. Only `Confined::evidence`
/// makes one.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct Evidence {
    _sealed: (),
}

impl Confined {
    /// The facts of an open solve: no parameter is confined, and no site is proven to escape.
    pub fn none() -> Self {
        Self::default()
    }

    /// The facts of the closed program `set` and its solved bodies (indexed by body).
    pub fn compute(set: &ProgramSet<'_>, stage: &Abstract, solved: &[Option<Solved>]) -> Self {
        let mut bits = ParamBits::all(set);
        loop {
            let (demoted, escaped) = walk_all(set, stage, solved, &bits);
            if !demote(&mut bits, &demoted) {
                return Self { bits, escaped };
            }
        }
    }

    /// Whether parameter `index` of global function `function` is confined.
    pub fn of(&self, function: u32, index: usize) -> bool {
        self.bits.get(function, index)
    }

    /// The evidence that every function of `functions` confines parameter `index`: the meet over a call's callees.
    /// Empty `functions` is no evidence.
    #[cfg_attr(not(stencil_build), cold, inline(never))]
    pub fn evidence(&self, functions: &[u32], index: usize) -> Option<Evidence> {
        let confined = !functions.is_empty() && functions.iter().all(|&function| self.of(function, index));
        confined.then_some(Evidence { _sealed: () })
    }

    /// The sites an escape names: the containment fixpoint demotes each to `Heap`.
    pub fn escaped(&self) -> &[Site] {
        &self.escaped
    }
}

/// Clears each demoted parameter's bit. Whether any bit changed.
fn demote(bits: &mut ParamBits, demoted: &[(u32, usize)]) -> bool {
    demoted.iter().fold(false, |changed, &(function, index)| bits.clear(function, index) | changed)
}

/// Every reached body's walk under `bits`: the parameters an escape reaches, by function and index, and the sites
/// every escape names.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn walk_all(
    set: &ProgramSet<'_>,
    stage: &Abstract,
    solved: &[Option<Solved>],
    bits: &ParamBits,
) -> (Vec<(u32, usize)>, Vec<Site>) {
    let mut demoted = Vec::new();
    let mut escaped = Vec::new();
    for body in solved.iter().flatten() {
        let (indexes, sites) = walk_body(set, stage, solved, body, bits);
        demoted.extend(indexes.into_iter().map(|index| (body.source, index)));
        escaped.extend(sites);
    }
    (demoted, escaped)
}

/// One body's walk: the indexes of its function's parameters an escape reaches, and the sites its escapes name. A body
/// whose rows the walk cannot name (`Found::unknown`, or code that does not match its solve) escapes everything.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn walk_body<'s>(
    set: &ProgramSet<'_>,
    stage: &'s Abstract,
    solved: &'s [Option<Solved>],
    body: &'s Solved,
    bits: &'s ParamBits,
) -> (Vec<usize>, Vec<Site>) {
    let record = set.record(body.source);
    if record.instructions().len() != body.before.len() {
        return unknown_body(record, stage, body);
    }
    let start = Found { sites: exit_sites(stage, body).collect(), unknown: false };
    let escapes = Escapes { set, stage, solved, bits };
    let found = fold_body(set, body, &escapes, start);
    if found.unknown {
        return unknown_body(record, stage, body);
    }
    let params = entry_sites(stage, record, body);
    let reached: Vec<usize> = (0..params.len())
        .filter(|&index| params[index].iter().any(|site| found.sites.contains(site)))
        .collect();
    (reached, found.sites)
}

/// The walk of a body the solve cannot name: every parameter is reached, and every site the body names escapes.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn unknown_body(record: &Function, stage: &Abstract, body: &Solved) -> (Vec<usize>, Vec<Site>) {
    ((0..=usize::from(record.params)).collect(), named_sites(stage, body))
}

/// Every site any slot or `this` of any row names, and each exit payload.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn named_sites(stage: &Abstract, body: &Solved) -> Vec<Site> {
    let rows = body.before.iter().flatten();
    let values = rows.flat_map(|snapshot| snapshot.slots.iter().map(|slot| slot.value).chain([snapshot.this.value]));
    values
        .flat_map(|value| stage.sites(value).iter().copied())
        .chain(exit_sites(stage, body))
        .collect()
}

/// Values that leave through either exit can carry a parameter with them.
fn exit_sites<'a>(stage: &'a Abstract, body: &Solved) -> impl Iterator<Item = Site> + 'a {
    body.exits.normal.into_iter().chain(body.exits.abrupt)
        .flat_map(|slot| stage.reachable_sites(slot.value).iter().copied())
}

/// The sites each parameter of `body`'s function holds on entry: index 0 is `this`, index `k + 1` the position `k`.
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn entry_sites(stage: &Abstract, record: &Function, body: &Solved) -> Vec<Vec<Site>> {
    let arity = usize::from(record.params);
    let Some(entry) = body.before.first().and_then(Option::as_ref) else {
        return vec![Vec::new(); arity + 1];
    };
    let homes = unfold::parameter_homes(record);
    let mut sites = vec![stage.sites(entry.this.value).to_vec()];
    sites.extend((0..arity).map(|position| {
        homes
            .iter()
            .find(|&&(home, _)| usize::from(home) == position)
            .map_or_else(Vec::new, |&(_, register)| sites_of(stage, entry, register).to_vec())
    }));
    sites
}

/// The sites register `register` names in `snapshot`.
fn sites_of<'a>(stage: &'a Abstract, snapshot: &Snapshot, register: Register) -> &'a [Site] {
    match snapshot.slots.get(register.index()) {
        Some(slot) => stage.sites(slot.value),
        None => &[],
    }
}

/// What the escapes of the rows walked so far name: the sites they name, and whether some row's values are unnameable.
struct Found {
    sites: Vec<Site>,
    /// A row whose values the walk cannot name: every parameter of the body is then taken to escape.
    unknown: bool,
}

/// The escape rules as a semantics over the fold's rows: each row adds the escapes its effect and its call make.
struct Escapes<'a, 's> {
    set: &'s ProgramSet<'a>,
    stage: &'s Abstract,
    solved: &'s [Option<Solved>],
    bits: &'s ParamBits,
}

impl<'a, 's> Semantics for Escapes<'a, 's> {
    type State = Found;
    type Event = RowAt<'s>;

    fn step(&self, _: RowRef, mut found: Found, at: RowAt<'s>) -> M<Found> {
        self.escapes(&at, &mut found);
        M::pure(found)
    }
}

impl Escapes<'_, '_> {
    /// Records the escapes of one row into `found`.
    fn escapes(&self, at: &RowAt<'_>, found: &mut Found) {
        let snapshot = at.before;
        match at.decoded.call {
            Some(call) if call.forwards => found.unknown = true,
            // A parent entered with the derived `this` may keep it: every parameter then escapes.
            Some(_) if matches!(snapshot.effect, Some(Effect::Super(_) | Effect::SuperError(_))) => found.unknown = true,
            Some(call) => self.call(at.function, snapshot, &call, found),
            None if matches!(snapshot.effect, Some(Effect::Direct(_) | Effect::Pack(_))) => found.unknown = true,
            None => self.operation(at.function, snapshot, found),
        }
    }

    /// The escapes of a row that is no call: a store, a binding write, or an argument array packed for a call.
    fn operation(&self, function: u32, snapshot: &Snapshot, found: &mut Found) {
        match snapshot.effect {
            Some(Effect::Field { base, access: Access::Store(value), .. }) => {
                self.store(function, base, sites_of(self.stage, snapshot, value), found);
            }
            Some(Effect::Element { base, write: Some(slot), .. }) => {
                self.store(function, base, self.stage.sites(slot.value), found);
            }
            Some(Effect::Environment { value, write: true, .. }) => {
                found.sites.extend_from_slice(self.stage.sites(value.value));
            }
            _ => {}
        }
    }

    /// A store of `value` into `home`: no escape where every site of the home is a region of this activation.
    fn store(&self, function: u32, home: Slot, value: &[Site], found: &mut Found) {
        if !self.region_home(function, self.stage.sites(home.value)) {
            found.sites.extend_from_slice(value);
        }
    }

    /// Whether `homes` is a non-empty set of region candidates that `function` allocates.
    #[cfg_attr(not(stencil_build), cold, inline(never))]
    fn region_home(&self, function: u32, homes: &[Site]) -> bool {
        !homes.is_empty()
            && homes.iter().all(|&home| owner(self.stage, home) == Some(function) && candidate(self.stage, home))
    }

    /// The escapes of a call row: each argument and the receiver pass to the parameter they bind.
    fn call(&self, function: u32, snapshot: &Snapshot, call: &Invocation, found: &mut Found) {
        let (program, _) = self.set.function(function);
        let arguments = call.arguments.registers(&program.method_arguments);
        let receiver = match call.receiver {
            Receiver::Register(register) => Some(register),
            _ => None,
        };
        match snapshot.effect {
            Some(Effect::Line | Effect::Clock) => {}
            effect => match callees_of(self.stage, self.solved, effect) {
                Some(callees) => self.pass(snapshot, &callees, receiver, arguments, found),
                None => self.escape_registers(snapshot, receiver, arguments, found),
            },
        }
    }

    /// A call of the closures `callees`: each value passed escapes unless, for some callee, the parameter it binds is
    /// not confined. That is the meet over the set; a set of one is a direct call.
    fn pass(
        &self,
        snapshot: &Snapshot,
        callees: &[u32],
        receiver: Option<Register>,
        arguments: impl Iterator<Item = Register> + Clone,
        found: &mut Found,
    ) {
        for &callee in callees {
            if let Some(register) = receiver {
                self.pass_to(snapshot, register, (callee, 0), found);
            }
            for (position, register) in arguments.clone().enumerate() {
                self.pass_to(snapshot, register, (callee, position + 1), found);
            }
        }
    }

    /// A pass of the value `register` names to parameter `(function, index)`.
    fn pass_to(&self, snapshot: &Snapshot, register: Register, (function, index): (u32, usize), found: &mut Found) {
        if !self.bits.get(function, index) {
            found.sites.extend_from_slice(sites_of(self.stage, snapshot, register));
        }
    }

    /// Every value a call row passes escapes: its receiver and its arguments.
    fn escape_registers(
        &self,
        snapshot: &Snapshot,
        receiver: Option<Register>,
        arguments: impl Iterator<Item = Register>,
        found: &mut Found,
    ) {
        for register in receiver.into_iter().chain(arguments) {
            found.sites.extend_from_slice(sites_of(self.stage, snapshot, register));
        }
    }
}

/// The function whose instruction makes `site`'s record; `None` for a site no instruction makes.
fn owner(stage: &Abstract, site: Site) -> Option<u32> {
    match stage.sites[site as usize].0 {
        Position::Allocation(owner, _) => Some(owner),
        _ => None,
    }
}
