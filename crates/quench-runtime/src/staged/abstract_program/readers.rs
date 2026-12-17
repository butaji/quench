//! Dependencies of closed program summaries on shared abstract storage.
use super::{Abstract, BitSet, Solved};
use crate::bytecode::Atom;
use crate::staged::abstract_stage::Site;
use crate::typed_ir::Lattice;
use std::collections::HashMap;

/// A lower bound on every write PC within one summary. PCs in different
/// summaries are incomparable. Implicit writes have no ordering proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirstWrite {
    Unseen,
    Local(usize, u32),
    Unknown,
}

impl Lattice for FirstWrite {
    const BOTTOM: Self = Self::Unseen;
    const TOP: Self = Self::Unknown;

    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unseen, x) | (x, Self::Unseen) => x,
            (Self::Local(a, x), Self::Local(b, y)) if a == b => Self::Local(a, x.min(y)),
            _ => Self::Unknown,
        }
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown, x) | (x, Self::Unknown) => x,
            (Self::Local(a, x), Self::Local(b, y)) if a == b => Self::Local(a, x.max(y)),
            _ => Self::Unseen,
        }
    }
}

/// A named read observes one field and the structure of its site. Whole
/// object readers also observe growth of every individual field.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::staged) enum Location {
    ViewPrototype,
    ArrayIteration,
    RegExpState,
    Activation(u32),
    InitialFields(u32),
    Object(Site),
    Structure(Site),
    Field(Site, Atom),
    Binding(crate::staged::abstract_bindings::Binding),
}

/// Each read subscribes the current solve, even when the cell is still
/// empty. Growth consumes the subscription. The next solve renews it
/// only if the read remains reachable.
#[derive(Default)]
pub(in crate::staged) struct Readers {
    pub(super) current: Option<usize>,
    field_read: Option<usize>,
    field_write: Option<u32>,
    writers: HashMap<Location, FirstWrite>,
    by_location: HashMap<Location, Subscription>,
    pub(super) pending: BitSet,
}

/// Retire a subscription only when every explicit use has disappeared.
/// Implicit consumers keep the full dependency.
struct Subscription {
    bodies: BitSet,
    points: Uses,
}

impl Abstract {
    pub(in crate::staged) fn watch(&mut self, location: Location) {
        if let Some(index) = self.readers.current {
            let point = self.readers.field_read.map(|pc| (index, pc));
            let readers =
                self.readers
                    .by_location
                    .entry(location)
                    .or_insert_with(|| Subscription {
                        bodies: BitSet::default(),
                        points: Uses::None,
                    });
            readers.points.record(point);
            readers.bodies.insert_growing(index);
        }
    }

    pub(in crate::staged) fn reading<T>(
        &mut self,
        pc: u32,
        read: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.readers.field_read.replace(pc as usize);
        let result = read(self);
        self.readers.field_read = previous;
        result
    }

    pub(in crate::staged) fn writing<T>(
        &mut self,
        pc: u32,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.readers.field_write.replace(pc);
        let result = write(self);
        self.readers.field_write = previous;
        result
    }

    /// An earlier writer weakens the order proof even when it stores
    /// the same value. Initialization and implicit writes have no point.
    pub(in crate::staged) fn observe_writer(&mut self, site: Site, atom: Atom) {
        let track = if self.typed_keys() {
            self.bare.is_some() && self.typed_table(site)
        } else {
            self.closed() && self.initially_empty_record(site)
        };
        if !track {
            return;
        }
        self.record_writer(Location::Field(site, atom), self.readers.field_write);
    }

    /// Fields and lexical cells share one ordering fact and invalidation rule.
    pub(in crate::staged) fn record_writer(&mut self, location: Location, pc: Option<u32>) {
        let point = match (self.readers.current, pc) {
            (Some(body), Some(pc)) => FirstWrite::Local(body, pc),
            _ => FirstWrite::TOP,
        };
        let bound = self.readers.writers.entry(location).or_insert(FirstWrite::BOTTOM);
        let next = bound.join(point);
        if *bound != next {
            *bound = next;
            if let Location::Field(site, atom) = location {
                self.changed_field(site, atom);
            } else {
                self.changed(location);
            }
        }
    }

    /// Before the first backward target, no path from a later store
    /// reaches this read. A second invocation would break that proof.
    pub(in crate::staged) fn precedes_write(&mut self, location: Location, pc: u32) -> bool {
        let Some(&FirstWrite::Local(summary, write)) = self.readers.writers.get(&location) else {
            return false;
        };
        self.readers.current == Some(summary) && pc < write && self.allocated_once(summary as u32, pc)
    }

    pub(in crate::staged) fn before_write(
        &mut self,
        base: super::Slot,
        atom: Atom,
        pc: u32,
    ) -> bool {
        let Some(site) = super::views::single(self, base) else {
            return false;
        };
        // A missing own cell implies nil only for the bare typed table.
        // JS membership checks the prototype separately.
        if !self.typed_keys() || self.aliases_elements(atom)
            || !self.precedes_write(Location::Field(site, atom), pc)
        {
            return false;
        }
        self.watch_field(site, atom);
        !self.escaped()
            && !self.objects.released.contains(site as usize)
            && !self.objects.links.contains_key(&site)
            && !self
                .objects
                .cells
                .contains_key(&(site, crate::staged::abstract_keys::ANY_KEY))
    }

    pub(in crate::staged) fn watch_field(&mut self, site: Site, atom: Atom) {
        self.watch(Location::Structure(site));
        self.watch(Location::Field(site, atom));
    }

    /// Unknown writes alias every named read. Escape and link changes
    /// take the same broad path, without scanning the site's field keys.
    pub(in crate::staged) fn changed(&mut self, location: Location) {
        if let Location::Object(site) = location {
            self.wake(Location::Structure(site));
        }
        self.wake(location);
    }

    pub(in crate::staged) fn changed_field(&mut self, site: Site, atom: Atom) {
        if atom == crate::staged::abstract_keys::ANY_KEY {
            self.changed(Location::Object(site));
        } else {
            self.wake(Location::Field(site, atom));
            self.wake(Location::Object(site));
        }
    }

    fn wake(&mut self, location: Location) {
        if self.readers.current.is_none() {
            self.mark_grown();
        } else if let Some(readers) = self.readers.by_location.remove(&location) {
            self.readers.pending.union_with(&readers.bodies);
        }
    }

    /// Escape, re-entry and raw heap writes still invalidate all summaries.
    pub(super) fn schedule(&mut self, dirty: &mut BitSet, solved: &[Option<Solved>]) {
        dirty.union_with(&self.readers.pending);
        self.readers.pending.clear();
        if self.grew() {
            for (index, done) in solved.iter().enumerate() {
                if done.is_some() {
                    dirty.insert(index);
                }
            }
        }
    }
}

impl Readers {
    /// A call can disappear after its callee subscribed during an earlier
    /// iteration. Discard a dependency only if every subscriber is dead.
    pub(super) fn retain_live(&mut self, live: &BitSet) {
        self.by_location.retain(|_, readers| {
            readers.bodies.intersect_with(live);
            if readers.bodies.is_empty() { return false }
            // A dead callee can share a field with a surviving copy. Filter
            // the explicit points by the same reachability proof as bodies.
            readers.points.retain_live(live);
            true
        });
    }

    pub(super) fn retire_lookup(&mut self, stage: &Abstract, site: Site, atom: Atom, point: (usize, usize)) {
        self.retire_read(site, atom, point);
        let mut at = site;
        // The chain is acyclic; the bound on its links keeps the walk finite regardless.
        for _ in 0..stage.objects.links.len() {
            let Some(link) = stage.objects.links.get(&at) else { break };
            let Some(parent) = super::views::single(stage, *link) else { break };
            self.retire_read(parent, atom, point);
            at = parent;
        }
    }

    /// The body whose rows are being solved, including argument versions.
    pub(in crate::staged) fn summary(&self) -> Option<u32> {
        self.current.map(|index| index as u32)
    }


    /// A binding has one identity independent of its current contents.
    #[cold]
    pub(super) fn observed(&self, location: Location, live: &BitSet) -> bool {
        self.by_location
            .get(&location)
            .is_some_and(|r| r.bodies.iter().any(|i| live.contains(i)))
    }

    /// A guard and its sole external consumer, in either discovery order.
    pub(super) fn other_read(&self, site: Site, atom: Atom, at: Point) -> Option<Point> {
        if self.by_location.contains_key(&Location::Object(site)) { return None }
        match self.by_location.get(&Location::Field(site, atom))?.points {
            Uses::Pair(a, b) if a == at => Some(b),
            Uses::Pair(a, b) if b == at => Some(a),
            _ => None,
        }
    }

    pub(super) fn sole_read(&self, site: Site, atom: Atom, at: Point) -> bool {
        self.reads_covered(site, atom, |point| point == at)
    }

    /// A publication may feed several projections. Every explicit use
    /// must be discharged together and implicit observers must stay live.
    pub(super) fn reads_covered(&self, site: Site, atom: Atom, covers: impl Fn(Point) -> bool) -> bool {
        !self.by_location.contains_key(&Location::Object(site))
            && self.by_location.get(&Location::Field(site, atom))
                .is_some_and(|r| match &r.points {
                    Uses::One(point) => covers(*point),
                    Uses::Pair(a, b) => covers(*a) && covers(*b),
                    Uses::Many(points) => !points.is_empty() && points.iter().copied().all(covers),
                    _ => false,
                })
    }

    pub(super) fn retire_read(&mut self, site: Site, atom: Atom, point: (usize, usize)) {
        let key = Location::Field(site, atom);
        if self.by_location.get_mut(&key).is_some_and(|r| r.points.retire(point)) {
            self.by_location.remove(&key);
        }
    }

    /// A whole-record read can observe any of its fields.
    pub(super) fn observers(&self, site: Site, atom: Atom) -> impl Iterator<Item = usize> + '_ {
        [Location::Field(site, atom), Location::Object(site)]
            .into_iter()
            .filter_map(|key| self.by_location.get(&key))
            .flat_map(|set| set.bodies.iter())
    }
}

type Point = (usize, usize);

/// Keep the common single and paired reads inline. Further explicit
/// reads must still be individually removable. Implicit uses stay live.
enum Uses {
    None,
    One(Point),
    Pair(Point, Point),
    Many(Box<std::collections::HashSet<Point>>),
    Shared,
}

impl Uses {
    fn record(&mut self, point: Option<Point>) {
        let Some(at) = point else { *self = Self::Shared; return };
        match *self {
            Self::None => *self = Self::One(at),
            Self::One(a) if a != at => *self = Self::Pair(a, at),
            Self::Pair(a, b) if a != at && b != at =>
                *self = Self::Many(Box::new([a, b, at].into_iter().collect())),
            Self::Many(ref mut points) => { points.insert(at); }
            _ => {}
        }
    }

    fn retain_live(&mut self, live: &BitSet) {
        match self {
            Self::Pair(a, b) if !live.contains(a.0) => *self = Self::One(*b),
            Self::Pair(a, b) if !live.contains(b.0) => *self = Self::One(*a),
            Self::Many(points) => points.retain(|&(body, _)| live.contains(body)),
            // Singletons are already filtered by the subscription's body set.
            // Implicit reads have no program point and must remain barriers.
            _ => {}
        }
    }

    fn retire(&mut self, at: Point) -> bool {
        match *self {
            Self::Many(ref mut points) => {
                points.remove(&at);
                return points.is_empty()
            }
            Self::One(a) => return a == at,
            Self::Pair(a, b) if a == at => *self = Self::One(b),
            Self::Pair(a, b) if b == at => *self = Self::One(a),
            _ => {}
        }
        false
    }
}

#[test]
fn first_write_laws() {
    use FirstWrite::Local;
    let early = Local(1, 3);
    let late = Local(1, 7);
    let other = Local(2, 3);
    quench_rows::lattice::assert_laws(&[early, late, other, Local(2, 0)]);
    assert_eq!(late.join(early), early);
    assert_eq!(early.join(other), FirstWrite::TOP);
}
