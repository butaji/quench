//! Binding times as types. A value known when the code is built is `Static`; one known while a dependency holds is
//! `Stable`; anything else is `Dyn`. Lifting goes down freely (`Static` to `Stable` to `Dyn`). Promotion goes up only
//! through a `Proven` fact, which only an edge's mint (`EdgeMint`) makes: there is no `From<Dyn<T>>` for `Static<T>` or `Stable<T, D>`.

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
    /// What the fact is about. A proof keeps its subject, so the subject is cheap to copy (a raw word, a record id).
    type Subject: Clone;
    /// Whether `subject` has this fact; run only by an edge's mint (`EdgeMint::prove`).
    fn holds(self, subject: &Self::Subject) -> bool;
}

/// The seal of the edge's mint. Only quench-edge implements it (quench-lint rejects any other impl), so
/// `EdgeMint` is implemented there alone and every public proof comes from quench-edge's checks.
#[doc(hidden)]
pub mod __edge {
    pub trait Sealed {}
}

/// The edge's mint: its provided methods check a fact and mint its proof. The implementor is quench-edge's `Edge`.
pub trait EdgeMint: __edge::Sealed {
    /// The proof that `subject` has `fact`, or `None` where it does not hold.
    fn prove<F: Fact>(&self, fact: F, subject: F::Subject) -> Option<Proven<F>> {
        check(fact, subject)
    }

    /// Promotes exactly the subject checked here: a `Dyn` becomes `Stable` only with the proof that it holds.
    fn promote<F: Fact, D: Dependency>(
        &self,
        fact: F,
        value: Dyn<F::Subject>,
        dependency: D,
        generation: Generation,
    ) -> Result<(Stable<F::Subject, D>, Proven<F>), Dyn<F::Subject>> {
        let Some(proof) = self.prove(fact, value.get().clone()) else {
            return Err(value);
        };
        Ok((Stable { value: value.0, dependency, generation }, proof))
    }
}

/// The check every mint runs. Crate-private: outside this crate a proof comes only from `EdgeMint`.
pub(crate) fn check<F: Fact>(fact: F, subject: F::Subject) -> Option<Proven<F>> {
    fact.holds(&subject).then(|| Proven { fact, subject })
}

/// A fact an edge proved of a subject. No public constructor: holding one is the proof.
#[derive(Clone)]
pub struct Proven<F: Fact> {
    fact: F,
    subject: F::Subject,
}

impl<F: Fact> Proven<F> {
    /// The fact, carrying any data it names.
    pub fn fact(&self) -> F {
        self.fact
    }
    /// The subject the proof holds of (for a value fact, the raw word).
    pub fn subject(&self) -> &F::Subject {
        &self.subject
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
    fn a_proof_exists_only_where_the_fact_holds() {
        let proof = check(Int32, 3.0).expect("3 is an int32");
        assert_eq!(*proof.subject(), 3.0);
        assert!(check(Int32, 0.5).is_none());
    }
}
