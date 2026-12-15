//! Binding times as types. A value known when the code is built is `Static`; one known while a dependency holds is
//! `Stable`; anything else is `Dyn`. Lifting goes down freely (`Static` to `Stable` to `Dyn`). Promotion goes up only
//! through a `Proven` fact, which only an edge makes: there is no `From<Dyn<T>>` for `Static<T>` or `Stable<T, D>`.

use core::marker::PhantomData;

/// A value fixed when the code is built: a specializer folds it into the residual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Static<T>(T);

impl<T> Static<T> {
    /// A build-time value (a const parameter, a catalog entry, a literal of the program).
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    pub const fn get(&self) -> &T {
        &self.0
    }
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// What a `Stable` value depends on: invalidating it retires every residual that assumed the value.
pub trait Dependency: Copy {
    /// The dependency's identity in the registry that invalidates it.
    fn id(self) -> u64;
}

/// An owner space: one kind of dependency, whose owners are dense numbers within it (`Dep::owner`). The fixed spaces
/// are named here; the runtime names its own owner spaces, numbered from 3, where it defines them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Space(pub u8);

impl Space {
    /// The program-wide facts (`Global`).
    pub const GLOBAL: Space = Space(0);
    /// A shape: its field offsets and forms, and its departures.
    pub const SHAPE: Space = Space(1);
    /// A prototype object's identity and contents.
    pub const PROTOTYPE: Space = Space(2);
}

/// A dependency as the registry names it: the concrete `Dependency` snapshots and registries share. Its space is part
/// of its identity, so a shape id and a prototype id never collide, and nothing outside this crate picks raw ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dep(u64);

/// The program-wide facts a specialization may rest on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Global {
    /// The program's text: it never changes.
    ProgramText = 0,
    /// The solver's speculative operand kinds (`BindingTime::Stable`).
    OperandKinds = 1,
    /// The storage forms the layouts hold.
    LayoutForms = 2,
    /// The sites' operand feedback bytes, which only gain bits.
    OperandFeedback = 3,
    /// An AOT image's closed world: fixed for every run.
    ClosedWorld = 4,
    /// The metamethods some attached metatable has held: a set that only grows, at an attachment or a hook's
    /// write onto a metatable. A specialization that a hook's absence decided rests on it.
    MetaHooks = 5,
    /// A prototype object changed after a lookup retained nil under a metatable (the epoch the nil was retained at):
    /// a set that only gains members. A specialization that a lookup's nil decided rests on it.
    PrototypeAfterNil = 6,
    /// The shape ids were renumbered (shape compaction): every shape-keyed answer, whatever shape it names, is stale.
    ShapeTable = 7,
    /// An object's property descriptors changed in place (a side-table descriptor or an attribute of a shape-less
    /// slot): an answer about any holder of the object may be stale, whatever its shape.
    ObjectDescriptors = 8,
    /// An object's prototype or module links changed in place, without a shape change.
    PrototypeLinks = 9,
    /// A function's allocation placements were (re)published: its allocation rows take the placement they name
    /// (`Vm::retire_placements`), so every answer about a placement retires with it.
    Placements = 10,
}

impl Dep {
    /// The dependency at `owner` of `space`: owners are dense within their space, so a registry keeps one flat table
    /// per space.
    pub const fn owner(space: Space, owner: u32) -> Self {
        Self((space.0 as u64) << 32 | owner as u64)
    }
    pub const fn global(fact: Global) -> Self {
        Self::owner(Space::GLOBAL, fact as u32)
    }
    pub const fn shape(id: u32) -> Self {
        Self::owner(Space::SHAPE, id)
    }
    pub const fn prototype(id: u32) -> Self {
        Self::owner(Space::PROTOTYPE, id)
    }
    pub const fn space(self) -> Space {
        Space((self.0 >> 32) as u8)
    }
    /// The owner's number within its space.
    pub const fn index(self) -> u32 {
        self.0 as u32
    }
}

impl Dependency for Dep {
    fn id(self) -> u64 {
        self.0
    }
}

/// The version of a dependency. It advances each time the dependency changes; a value folded at a generation holds
/// only while that generation is still current.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u64);

impl Generation {
    /// The generation a dependency starts at.
    pub const INITIAL: Generation = Generation(1);
}

/// A dependency at a generation: what a folded value rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    pub dependency: Dep,
    pub generation: Generation,
}

impl Stamp {
    /// Evidence is a set of dependency generations. Two generations of one
    /// dependency stay distinct so the older one still rejects a stale plan.
    pub(crate) fn canonical(mut stamps: Vec<Self>) -> Vec<Self> {
        stamps.sort_unstable();
        stamps.dedup();
        stamps
    }
}

/// Keys and live entries keep one dependency inline. Group storage preserves the
/// producer's order, since only key construction requests canonical set order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Evidence {
    One(Stamp),
    Group(Box<[Stamp]>),
}

impl Evidence {
    pub(crate) fn new(stamps: std::borrow::Cow<'_, [Stamp]>) -> Self {
        match stamps.as_ref() {
            [stamp] => Self::One(*stamp),
            _ => Self::Group(stamps.into_owned().into_boxed_slice()),
        }
    }

    pub(crate) fn stamps(&self) -> &[Stamp] {
        match self {
            Self::One(stamp) => std::slice::from_ref(stamp),
            Self::Group(stamps) => stamps,
        }
    }
}

/// A value fixed while `D` holds: a residual may fold it, recorded against `D` at a generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stable<T, D: Dependency> {
    value: T,
    dependency: D,
    generation: Generation,
}

impl<T, D: Dependency> Stable<T, D> {
    /// A static value is stable under any dependency, still recorded at `generation`.
    pub fn lift(value: Static<T>, dependency: D, generation: Generation) -> Self {
        Self { value: value.0, dependency, generation }
    }
    pub fn get(&self) -> &T {
        &self.value
    }
    pub fn dependency(&self) -> D {
        self.dependency
    }
    pub fn generation(&self) -> Generation {
        self.generation
    }
}

/// A value known only when the code runs: a residual computes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dyn<T>(T);

impl<T> Dyn<T> {
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    /// Any static value can be used where a dynamic one is.
    pub fn lift(value: Static<T>) -> Self {
        Self(value.0)
    }
    pub fn get(&self) -> &T {
        &self.0
    }
}

/// A fact about a subject: a type, a shape, a range. Checking it is the edge's job, once.
pub trait Fact: Copy {
    type Subject;
    /// Whether `subject` has this fact; run only by `Edge::check`.
    fn holds(self, subject: &Self::Subject) -> bool;
}

/// The point where a fact is checked: an entry, a mutation, a call boundary. Facts proven here travel with values.
pub struct Edge<'edge> {
    _scope: PhantomData<&'edge mut ()>,
}

impl<'edge> Edge<'edge> {
    /// Runs `body` with an edge: the proofs it makes cannot leave it (`'edge`).
    pub fn scope<R>(body: impl for<'e> FnOnce(&Edge<'e>) -> R) -> R {
        body(&Edge { _scope: PhantomData })
    }
    /// Promote exactly the subject checked at this edge. The proof can also
    /// enter a snapshot, but cannot be reused to promote a different value.
    pub fn promote<F: Fact, D: Dependency>(
        &self,
        fact: F,
        value: Dyn<F::Subject>,
        dependency: D,
        generation: Generation,
    ) -> Result<(Stable<F::Subject, D>, Proven<'edge, F>), Dyn<F::Subject>> {
        let Some(proof) = self.check(fact, value.get()) else {
            return Err(value);
        };
        Ok((Stable { value: value.0, dependency, generation }, proof))
    }

    /// Checks `fact` of `subject` here, once: the proof is the only way to promote the subject's binding time.
    pub fn check<F: Fact>(&self, fact: F, subject: &F::Subject) -> Option<Proven<'edge, F>> {
        fact.holds(subject).then_some(Proven { fact, _edge: PhantomData })
    }
}

/// A fact an edge proved. It has no public constructor: holding one is the proof.
#[derive(Clone, Copy)]
pub struct Proven<'edge, F: Fact> {
    fact: F,
    _edge: PhantomData<&'edge ()>,
}

impl<F: Fact> Proven<'_, F> {
    pub fn fact(&self) -> F {
        self.fact
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Int32;
    impl Fact for Int32 {
        type Subject = f64;
        fn holds(self, subject: &f64) -> bool {
            f64::from(*subject as i32) == *subject
        }
    }

    #[test]
    fn promotion_needs_an_edge_proof() {
        Edge::scope(|edge| {
            let value = Dyn::new(3.0);
            let (stable, _) = edge.promote(Int32, value, Dep::owner(Space(9), 7), Generation::INITIAL)
                .expect("3 is an int32");
            assert_eq!(*stable.get(), 3.0);
            assert_eq!(stable.dependency(), Dep::owner(Space(9), 7));
            assert_eq!(stable.generation(), Generation::INITIAL);
            let rejected = edge.promote(Int32, Dyn::new(0.5), Dep::owner(Space(9), 7), Generation::INITIAL);
            assert_eq!(*rejected.err().expect("fraction").get(), 0.5);
        });
    }
}
