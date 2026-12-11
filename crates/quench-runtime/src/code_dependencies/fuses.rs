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
        /// which may move the slot, only sends the next use back to one proof.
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum FuseState {
    #[default]
    Unproved,
    Intact,
    Popped,
}

/// One fuse's proof: of `holder`, a watched prototype, whose `slot` held the intrinsic.
#[derive(Clone, Copy)] // AUDIT(TOD-2542 #37) open work order (do it, then delete this comment; never delete it unfixed): replace holder/subject/slot sentinels with enum Proof {Unproved, Intact{holder,slot}, Popped{holder}}; the state is the variant.
struct FuseRecord {
    holder: crate::Value,
    subject: u32,
    slot: u32,
    state: FuseState,
}

impl Default for FuseRecord {
    fn default() -> Self {
        Self {
            holder: crate::Value::UNDEFINED, // AUDIT(TOD-2542 #37) open work order (do it, then delete this comment; never delete it unfixed): drop this UNDEFINED/u32::MAX default; Proof::Unproved carries no holder or subject.
            subject: u32::MAX,
            slot: 0,
            state: FuseState::Unproved,
        }
    }
}

/// Every fuse's proof, kept by the heap's dependency table, which hears the writes and layout
/// changes of the watched prototypes they name (`heap::dependencies::Watch`).
#[derive(Default)]
pub(crate) struct Fuses {
    records: [FuseRecord; IntactFuse::COUNT],
    /// Per fuse, whether its holder changed after a proof (a value it guarded may have reached
    /// guest code, `Vm::regexp_literal_receiver`), and whether a cached value relies on it.
    changed: u16,
    guarded: u16,
}

impl Fuses {
    /// Whether `fuse` holds for `holder`; `None` where no proof for `holder` is held.
    #[inline(always)]
    pub(crate) fn intact(&self, fuse: IntactFuse, holder: crate::Value) -> Option<bool> {
        let record = &self.records[fuse as usize];
        match record.state {
            _ if record.holder != holder => None,
            FuseState::Intact => Some(true),
            FuseState::Popped => Some(false),
            FuseState::Unproved => None,
        }
    }

    /// The slot a proof of `fuse` names: where its holder keeps the intrinsic while it is
    /// intact.
    #[inline(always)]
    pub(crate) fn slot(&self, fuse: IntactFuse) -> usize {
        self.records[fuse as usize].slot as usize
    }

    /// Whether `fuse`'s holder ever changed the slot or layout a proof of it named.
    #[inline(always)]
    pub(crate) fn ever_changed(&self, fuse: IntactFuse) -> bool {
        self.changed >> fuse as usize & 1 != 0
    }

    /// Notes that a cached value relies on `fuse` never changing: dropping every proof
    /// (`forget_all`) counts as a change of it.
    #[inline]
    pub(crate) fn guard(&mut self, fuse: IntactFuse) {
        self.guarded |= 1 << fuse as usize;
    }

    /// Records the proof of `fuse`: `holder`, watched as `subject`, holds the intrinsic at
    /// `slot`, or (`None`) does not.
    pub(crate) fn prove(
        &mut self,
        fuse: IntactFuse,
        holder: crate::Value,
        subject: u32,
        slot: Option<u32>,
    ) {
        let state = if slot.is_some() {
            FuseState::Intact
        } else {
            FuseState::Popped
        };
        self.records[fuse as usize] = FuseRecord {
            holder,
            subject,
            slot: slot.unwrap_or(0),
            state,
        };
    }

    /// A write to `slot` of watched prototype `subject`: each fuse it held there pops.
    #[inline(always)]
    pub(crate) fn note_slot_write(&mut self, subject: u32, slot: usize) {
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.subject == subject
                && record.slot as usize == slot
                && record.state == FuseState::Intact
            {
                record.state = FuseState::Popped;
                self.changed |= 1 << fuse;
            }
        }
    }

    /// A change of watched prototype `subject`'s layout or elements: the slots its fuses name
    /// may move, so each is proved again on its next use.
    #[inline]
    pub(crate) fn note_layout_change(&mut self, subject: u32) {
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.subject == subject && record.state == FuseState::Intact {
                record.state = FuseState::Unproved;
                self.changed |= 1 << fuse;
            }
        }
    }

    /// Watched prototype `subject` died: no proof names it.
    pub(crate) fn forget(&mut self, subject: u32) {
        for (fuse, record) in self.records.iter_mut().enumerate() {
            if record.subject == subject {
                if record.state == FuseState::Intact {
                    self.changed |= 1 << fuse;
                }
                *record = FuseRecord::default();
            }
        }
    }

    /// Every proof is made again: no subject names the change (a restored heap).
    #[inline]
    pub(crate) fn forget_all(&mut self) {
        let changed = self.changed | self.guarded;
        *self = Self {
            changed,
            guarded: self.guarded,
            ..Self::default()
        };
    }
}
