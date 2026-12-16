//! The realm's intact-intrinsic fuses: the proofs the dependency table keeps and the writes
//! that pop them.

use crate::heap::Native;

/// How a fuse's holder names its method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FuseKey {
    IteratorSymbol,
    /// `next`, of an iterator prototype.
    Next,
    Named(&'static str),
    /// The method a row names: its key is the row's name (`native_rows::row_name`).
    Method,
    /// `@@species`, a getter-only accessor whose slot holds the getter.
    SpeciesSymbol,
    /// `@@toPrimitive`.
    ToPrimitiveSymbol,
    /// `@@toStringTag`.
    ToStringTagSymbol,
    /// `@@hasInstance`.
    HasInstanceSymbol,
}

/// What a fuse's holder keeps under its key, which a proof checks: the realm's intrinsic `Native`
/// in a slot (a callee proof), or no property at all (an absence proof).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Expect {
    Native(Native),
    Absent,
}

/// What a proof finds where its holder keeps the fuse's key: the slot holding the intrinsic, the
/// key's absence, or anything else, which pops the fuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Slot(u32),
    Absent,
    Other,
}

/// The one list of fuses: each variant with its holder's key and what the holder keeps there. The
/// enum, its count and its key/expectation table (`IntactFuse::SPEC`) are derived from it.
macro_rules! intact_fuses {
    ($($(#[$doc:meta])* $name:ident => ($key:expr, $expect:expr),)*) => {
        /// A fact about one realm's holder that fast paths rely on with no check per use (a fuse):
        /// the holder keeps the fuse's key as its expectation says, either the realm's intrinsic
        /// as an own data property (a callee proof) or no property at all (an absence proof). A
        /// lookup proves it once (`Vm::fuse_intact`); a write to the intrinsic's slot of the holder
        /// pops it for good (`Fuses::note_slot_write`), and a change of the holder's layout, which
        /// may move the slot or add the key, breaks the proof (`Fuses::note_layout_change`) and
        /// sends the next use back to one proof. Caches that rest on a fuse retire with each break
        /// (`retire_fuses`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub(crate) enum IntactFuse {
            $($(#[$doc])* $name,)*
        }

        impl IntactFuse {
            pub(crate) const COUNT: usize = [$(IntactFuse::$name),*].len();
            /// Each fuse's key and expectation, in variant order.
            pub(crate) const SPEC: [(FuseKey, Expect); IntactFuse::COUNT] =
                [$(($key, $expect)),*];
        }
    };
}

intact_fuses! {
    /// `Array.prototype[@@iterator]` is the realm's `Array.prototype.values`.
    ArrayIterator => (FuseKey::IteratorSymbol, Expect::Native(Native::ArrayValues)),
    /// `%ArrayIteratorPrototype%.next` is the realm's intrinsic `next`.
    ArrayIteratorNext => (FuseKey::Next, Expect::Native(Native::ArrayIteratorNext)),
    /// `Set.prototype[@@iterator]` is the realm's `Set.prototype.values`.
    SetIterator => (FuseKey::IteratorSymbol, Expect::Native(Native::SetValues)),
    /// `%SetIteratorPrototype%.next` is the realm's intrinsic `next`.
    SetIteratorNext => (FuseKey::Next, Expect::Native(Native::IteratorNext)),
    /// `Map.prototype[@@iterator]` is the realm's `Map.prototype.entries`.
    MapIterator => (FuseKey::IteratorSymbol, Expect::Native(Native::MapEntries)),
    /// `%MapIteratorPrototype%.next` is the realm's intrinsic `next`.
    MapIteratorNext => (FuseKey::Next, Expect::Native(Native::IteratorNext)),
    /// `String.prototype[@@iterator]` is the realm's intrinsic.
    StringIterator => (FuseKey::IteratorSymbol, Expect::Native(Native::StringValues)),
    /// `%StringIteratorPrototype%.next` is the realm's intrinsic `next`.
    StringIteratorNext => (FuseKey::Next, Expect::Native(Native::StringIteratorNext)),
    StringCharCodeAt => (FuseKey::Method, Expect::Native(Native::StringCharCodeAt)),
    StringIncludes => (FuseKey::Method, Expect::Native(Native::StringIncludes)),
    RegExpTest => (FuseKey::Named("test"), Expect::Native(Native::RegExpTest)),
    RegExpExec => (FuseKey::Named("exec"), Expect::Native(Native::RegExpExec)),
    /// `Array.prototype.constructor` is the realm's `Array`.
    ArrayConstructor => (FuseKey::Named("constructor"), Expect::Native(Native::Array)),
    /// `Array[@@species]` is the intrinsic getter, a getter-only accessor.
    ArraySpecies => (FuseKey::SpeciesSymbol, Expect::Native(Native::ArraySpecies)),
    /// `RegExp[@@species]` is the intrinsic getter, a getter-only accessor: the splitter
    /// `@@split` constructs is the realm's RegExp (`Vm::regexp_literal_argument_of`).
    RegExpSpecies => (FuseKey::SpeciesSymbol, Expect::Native(Native::RegExpSpecies)),
    /// `Object.prototype` keeps no `@@toPrimitive`: an ordinary object whose prototype it is has
    /// none on its chain (`Vm::is_to_primitive_absent`).
    ObjectToPrimitiveAbsent => (FuseKey::ToPrimitiveSymbol, Expect::Absent),
    /// `Function.prototype[@@hasInstance]` is the realm's intrinsic.
    FunctionHasInstance => (FuseKey::HasInstanceSymbol, Expect::Native(Native::FunctionPrototypeHasInstance)),
    /// `Object.prototype.toString` is the realm's intrinsic: an ordinary object's ToPrimitive
    /// answers its builtin tag without a read of either method (`Vm::plain_object_to_primitive_intact`).
    ObjectToString => (FuseKey::Method, Expect::Native(Native::ObjectPrototypeToString)),
    /// `Object.prototype.valueOf` is the realm's intrinsic, which answers the object itself.
    ObjectValueOf => (FuseKey::Method, Expect::Native(Native::ObjectPrototypeValueOf)),
    /// `Object.prototype` keeps no `@@toStringTag`, so an ordinary object's builtin tag is its own.
    ObjectToStringTagAbsent => (FuseKey::ToStringTagSymbol, Expect::Absent),
}

// The retirement masks (`Fuses::note_slot_write` and its kin) hold one bit per fuse.
const _: () = assert!(IntactFuse::COUNT <= u32::BITS as usize);

/// One fuse's proof; the state is the variant. A proof names `holder`, the object whose key the
/// fuse is about, and `subject`, the watched prototype whose writes and layout changes it hears.
/// `Intact` also names `slot`, where `holder` keeps the intrinsic; `Absent` names no slot, since
/// `holder` keeps no key. `Unproved` names nothing: a layout change of the subject sends the next
/// use back to one proof.
#[derive(Default)]
enum Proof {
    #[default]
    Unproved,
    Intact {
        holder: crate::Value,
        subject: u32,
        slot: u32,
    },
    Absent {
        holder: crate::Value,
        subject: u32,
    },
    /// The expectation failed (or was not met when proved): the fuse holds no more.
    Popped {
        holder: crate::Value,
        subject: u32,
    },
}

impl Proof {
    /// Whether this proof names watched prototype `subject`; `Unproved` names none.
    fn names(&self, subject: u32) -> bool {
        match self {
            Proof::Intact {
                subject: proved, ..
            }
            | Proof::Absent {
                subject: proved, ..
            }
            | Proof::Popped {
                subject: proved, ..
            } => *proved == subject,
            Proof::Unproved => false,
        }
    }

    /// Whether this proof holds (`Intact` or `Absent`), so a change of its subject breaks it.
    fn holds(&self) -> bool {
        self.held_holder().is_some()
    }

    /// The holder of a proof that holds (`Intact` or `Absent`); `None` for the others.
    fn held_holder(&self) -> Option<crate::Value> {
        match self {
            Proof::Intact { holder, .. } | Proof::Absent { holder, .. } => Some(*holder),
            Proof::Popped { .. } | Proof::Unproved => None,
        }
    }
}

/// Every fuse's proof, kept by the heap's dependency table, which hears the writes and layout
/// changes of the watched prototypes they name (`heap::dependencies::Watch`).
#[derive(Default)]
pub(crate) struct Fuses {
    records: [Proof; IntactFuse::COUNT],
}

impl Fuses {
    /// Whether `fuse` holds for `holder`; `None` where no proof for `holder` is held.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn intact(&self, fuse: IntactFuse, holder: crate::Value) -> Option<bool> {
        match self.records[fuse as usize] {
            Proof::Intact { holder: proved, .. } | Proof::Absent { holder: proved, .. }
                if proved == holder =>
            {
                Some(true)
            }
            Proof::Popped { holder: proved, .. } if proved == holder => Some(false),
            Proof::Intact { .. }
            | Proof::Absent { .. }
            | Proof::Popped { .. }
            | Proof::Unproved => None,
        }
    }

    /// The slot where a proof of `fuse` finds its holder's intrinsic: `Some` only while intact.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn slot(&self, fuse: IntactFuse) -> Option<usize> {
        match self.records[fuse as usize] {
            Proof::Intact { slot, .. } => Some(slot as usize),
            Proof::Absent { .. } | Proof::Unproved | Proof::Popped { .. } => None,
        }
    }

    /// Records the proof of `fuse`: `holder`, watched as `subject`, is what `found` says. Gives
    /// whether the proof it replaces breaks code that rests on it: a proof that pops, or one moved
    /// from another holder, whose subscribers then retire.
    pub(crate) fn prove(
        &mut self,
        fuse: IntactFuse,
        holder: crate::Value,
        subject: u32,
        found: Found,
    ) -> bool {
        let next = match found {
            Found::Slot(slot) => Proof::Intact {
                holder,
                subject,
                slot,
            },
            Found::Absent => Proof::Absent { holder, subject },
            Found::Other => Proof::Popped { holder, subject },
        };
        let breaks = match (&self.records[fuse as usize], &next) {
            (_, Proof::Popped { .. }) => true,
            (held, Proof::Intact { holder: proved, .. } | Proof::Absent { holder: proved, .. }) => {
                held.held_holder().is_some_and(|held| held != *proved)
            }
            (_, Proof::Unproved) => false,
        };
        self.records[fuse as usize] = next;
        breaks
    }

    /// A write to `slot` of watched prototype `subject`: each fuse it held there pops. Gives the mask of the fuses
    /// that popped, whose subscribers retire (`retire_fuses`) once the table is free.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_slot_write(&mut self, subject: u32, slot: usize) -> u32 {
        let mut popped: u32 = 0;
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if let Proof::Intact {
                holder,
                subject: proved,
                slot: proved_slot,
            } = *record
                && proved == subject
                && proved_slot as usize == slot
            {
                *record = Proof::Popped {
                    holder,
                    subject: proved,
                };
                popped |= 1 << fuse;
            }
        }
        popped
    }

    /// A change of watched prototype `subject`'s layout or elements: the slots its fuses name may
    /// move, and a key may be added, so each is proved again on its next use. Gives the mask of the
    /// holding fuses it broke, whose subscribers retire (`retire_fuses`): their caches named the old
    /// slots, or the absence.
    #[inline]
    pub(crate) fn note_layout_change(&mut self, subject: u32) -> u32 {
        let mut broken: u32 = 0;
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.holds() && record.names(subject) {
                *record = Proof::Unproved;
                broken |= 1 << fuse;
            }
        }
        broken
    }

    /// Watched prototype `subject` died: no proof names it. Gives the mask of the holding fuses it
    /// dropped, whose subscribers retire (`retire_fuses`).
    pub(crate) fn forget(&mut self, subject: u32) -> u32 {
        let mut dropped: u32 = 0;
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.names(subject) {
                if record.holds() {
                    dropped |= 1 << fuse;
                }
                *record = Proof::Unproved;
            }
        }
        dropped
    }

    /// Every proof is made again: no subject names the change (a restored heap). Gives the mask of
    /// the holding fuses it dropped, whose subscribers retire (`retire_fuses`).
    #[inline]
    pub(crate) fn forget_all(&mut self) -> u32 {
        let mut dropped: u32 = 0;
        for (fuse, record) in self.records.iter().enumerate() {
            if record.holds() {
                dropped |= 1 << fuse;
            }
        }
        *self = Self::default();
        dropped
    }
}
