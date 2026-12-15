//! The realm's intact-intrinsic fuses: the proofs the dependency table keeps and the writes
//! that pop them.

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
}

/// The one list of fuses: each variant with its holder's key and the realm's intrinsic. The
/// enum, its count and its key/intrinsic table (`IntactFuse::SPEC`) are derived from it.
macro_rules! intact_fuses {
    ($($(#[$doc:meta])* $name:ident => ($key:expr, $native:ident),)*) => {
        /// A fact about one realm's intrinsic method that fast paths rely on with no check per use
        /// (a fuse): the realm's holder keeps the fuse's key as an own data property holding the
        /// realm's intrinsic. A lookup proves it once (`Vm::fuse_intact`); a write to that slot of the
        /// holder pops it for good (`Fuses::note_slot_write`), and a change of the holder's layout,
        /// which may move the slot, breaks the proof (`Fuses::note_layout_change`) and sends the next
        /// use back to one proof. Caches that rest on a fuse retire with each break (`retire_fuses`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub(crate) enum IntactFuse {
            $($(#[$doc])* $name,)*
        }

        impl IntactFuse {
            pub(crate) const COUNT: usize = [$(IntactFuse::$name),*].len();
            /// Each fuse's key and intrinsic, in variant order.
            pub(crate) const SPEC: [(FuseKey, crate::heap::Native); IntactFuse::COUNT] =
                [$(($key, crate::heap::Native::$native)),*];
        }
    };
}

intact_fuses! {
    /// `Array.prototype[@@iterator]` is the realm's `Array.prototype.values`.
    ArrayIterator => (FuseKey::IteratorSymbol, ArrayValues),
    /// `%ArrayIteratorPrototype%.next` is the realm's intrinsic `next`.
    ArrayIteratorNext => (FuseKey::Next, ArrayIteratorNext),
    /// `Set.prototype[@@iterator]` is the realm's `Set.prototype.values`.
    SetIterator => (FuseKey::IteratorSymbol, SetValues),
    /// `%SetIteratorPrototype%.next` is the realm's intrinsic `next`.
    SetIteratorNext => (FuseKey::Next, IteratorNext),
    /// `Map.prototype[@@iterator]` is the realm's `Map.prototype.entries`.
    MapIterator => (FuseKey::IteratorSymbol, MapEntries),
    /// `%MapIteratorPrototype%.next` is the realm's intrinsic `next`.
    MapIteratorNext => (FuseKey::Next, IteratorNext),
    /// `String.prototype[@@iterator]` is the realm's intrinsic.
    StringIterator => (FuseKey::IteratorSymbol, StringValues),
    /// `%StringIteratorPrototype%.next` is the realm's intrinsic `next`.
    StringIteratorNext => (FuseKey::Next, StringIteratorNext),
    StringCharCodeAt => (FuseKey::Method, StringCharCodeAt),
    StringIncludes => (FuseKey::Method, StringIncludes),
    RegExpTest => (FuseKey::Named("test"), RegExpTest),
    RegExpExec => (FuseKey::Named("exec"), RegExpExec),
    /// `Array.prototype.constructor` is the realm's `Array`.
    ArrayConstructor => (FuseKey::Named("constructor"), Array),
    /// `Array[@@species]` is the intrinsic getter, a getter-only accessor.
    ArraySpecies => (FuseKey::SpeciesSymbol, ArraySpecies),
    /// `RegExp[@@species]` is the intrinsic getter, a getter-only accessor: the splitter
    /// `@@split` constructs is the realm's RegExp (`Vm::regexp_literal_argument_of`).
    RegExpSpecies => (FuseKey::SpeciesSymbol, RegExpSpecies),
}

/// One fuse's proof; the state is the variant. A proof names `holder`, the object whose method
/// the fuse is, and `subject`, the watched prototype whose writes and layout changes it hears.
/// `Intact` also names `slot`, where `holder` keeps the intrinsic. `Unproved` names nothing: a
/// layout change of the subject sends the next use back to one proof.
#[derive(Default)]
enum Proof {
    #[default]
    Unproved,
    Intact {
        holder: crate::Value,
        subject: u32,
        slot: u32,
    },
    /// The intrinsic was written over (or was not held when proved): the fuse holds no more.
    Popped { holder: crate::Value, subject: u32 },
}

impl Proof {
    /// Whether this proof names watched prototype `subject`; `Unproved` names none.
    fn names(&self, subject: u32) -> bool {
        match self {
            Proof::Intact { subject: proved, .. } | Proof::Popped { subject: proved, .. } => {
                *proved == subject
            }
            Proof::Unproved => false,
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
    #[inline(always)]
    pub(crate) fn intact(&self, fuse: IntactFuse, holder: crate::Value) -> Option<bool> {
        match self.records[fuse as usize] {
            Proof::Intact { holder: proved, .. } if proved == holder => Some(true),
            Proof::Popped { holder: proved, .. } if proved == holder => Some(false),
            Proof::Intact { .. } | Proof::Popped { .. } | Proof::Unproved => None,
        }
    }

    /// The slot where a proof of `fuse` finds its holder's intrinsic: `Some` only while intact.
    #[inline(always)]
    pub(crate) fn slot(&self, fuse: IntactFuse) -> Option<usize> {
        match self.records[fuse as usize] {
            Proof::Intact { slot, .. } => Some(slot as usize),
            Proof::Unproved | Proof::Popped { .. } => None,
        }
    }

    /// Records the proof of `fuse`: `holder`, watched as `subject`, holds the intrinsic at
    /// `slot`, or (`None`) does not. Gives whether the proof it replaces breaks code that rests
    /// on it: a proof that pops, or one moved from another holder, whose subscribers then retire.
    pub(crate) fn prove(
        &mut self,
        fuse: IntactFuse,
        holder: crate::Value,
        subject: u32,
        slot: Option<u32>,
    ) -> bool {
        let next = match slot {
            Some(slot) => Proof::Intact {
                holder,
                subject,
                slot,
            },
            None => Proof::Popped { holder, subject },
        };
        let breaks = match (&self.records[fuse as usize], &next) {
            (Proof::Intact { holder: held, .. }, Proof::Intact { holder: proved, .. }) => held != proved,
            (_, Proof::Popped { .. }) => true,
            (_, Proof::Intact { .. }) | (_, Proof::Unproved) => false,
        };
        self.records[fuse as usize] = next;
        breaks
    }

    /// A write to `slot` of watched prototype `subject`: each fuse it held there pops. Gives the mask of the fuses
    /// that popped, whose subscribers retire (`retire_fuses`) once the table is free.
    #[inline(always)]
    pub(crate) fn note_slot_write(&mut self, subject: u32, slot: usize) -> u16 {
        let mut popped: u16 = 0;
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

    /// A change of watched prototype `subject`'s layout or elements: the slots its fuses name
    /// may move, so each is proved again on its next use. Gives the mask of the intact fuses it
    /// broke, whose subscribers retire (`retire_fuses`): their caches named the old slots.
    #[inline]
    pub(crate) fn note_layout_change(&mut self, subject: u32) -> u16 {
        let mut broken: u16 = 0;
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if matches!(*record, Proof::Intact { subject: proved, .. } if proved == subject) {
                *record = Proof::Unproved;
                broken |= 1 << fuse;
            }
        }
        broken
    }

    /// Watched prototype `subject` died: no proof names it. Gives the mask of the intact fuses it
    /// dropped, whose subscribers retire (`retire_fuses`).
    pub(crate) fn forget(&mut self, subject: u32) -> u16 {
        let mut dropped: u16 = 0;
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.names(subject) {
                if matches!(record, Proof::Intact { .. }) {
                    dropped |= 1 << fuse;
                }
                *record = Proof::Unproved;
            }
        }
        dropped
    }

    /// Every proof is made again: no subject names the change (a restored heap). Gives the mask of
    /// the intact fuses it dropped, whose subscribers retire (`retire_fuses`).
    #[inline]
    pub(crate) fn forget_all(&mut self) -> u16 {
        let mut dropped: u16 = 0;
        for (fuse, record) in self.records.iter().enumerate() {
            if matches!(record, Proof::Intact { .. }) {
                dropped |= 1 << fuse;
            }
        }
        *self = Self::default();
        dropped
    }
}
