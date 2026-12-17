//! Persistent register files. Neighboring program points share their directory
//! and unchanged pages. Copying a page detaches only the registers it covers.

use super::{Abstract, Effect, Register, Slot};
use crate::compile::liveness::RegisterSet;
use std::ops::{Index, IndexMut};
use std::rc::Rc;

/// Keep a write's slot payload within one KiB, rounding down to a power of
/// two for constant-time addressing. The bound is checked against the slot layout.
const PAGE: usize = 8;
const _: () = assert!(size_of::<[Slot; PAGE]>() <= 1024);

/// The facts retained at an instruction, without transient solver state.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub slots: Registers,
    pub this: Slot,
    pub effect: Option<Effect>,
    /// Only a fused return has a second program point after the row
    /// writes its destination, before the return reads that register.
    pub returned: Option<Box<Snapshot>>,
    /// A fused producer that never reads its destination gives that register
    /// exactly one read point in this row, after the write.
    pub(in crate::staged) output_only: Option<Register>,
    /// The call arguments after applying a packed array or composing a proven tail.
    pub arguments: Option<crate::staged::Arguments>,
}

impl Snapshot {
    /// Facts for the register's read within the composed row. Input facts
    /// remain available in slots even when a dead temporary is reused.
    pub fn read_slot(&self, register: Register) -> Option<Slot> {
        // The original producer and its specialization must both leave
        // the destination unread. An alias specializes to a move, so its
        // source is still an input even if the original row never read it.
        let point = match (&self.returned, self.output_only, self.effect.as_ref()) {
            (Some(after), Some(dst), None) if dst == register => after.as_ref(),
            // A direct call keeps its original input registers unless
            // specialization substitutes an argument window. In that case
            // the producer's liveness proof alone cannot exclude a new read.
            (Some(after), Some(dst), Some(Effect::Direct(_)))
                if dst == register && self.arguments.is_none() => after.as_ref(),
            // A field load may reuse a temporary of a different type.
            // The output-only proof excludes reads of the old receiver.
            (Some(after), Some(dst), Some(Effect::Field { access: super::Access::Read(out, _), .. }))
                if dst == register && *out == dst => after.as_ref(),
            (Some(after), Some(dst), Some(Effect::Alias(src)))
                if dst == register && *src != dst => after.as_ref(),
            _ => self,
        };
        point.slots.get(register.index()).copied()
    }
}

impl From<&super::AbstractFrame> for Snapshot {
    fn from(frame: &super::AbstractFrame) -> Self {
        Self {
            slots: frame.slots.clone(),
            this: frame.this,
            effect: None,
            returned: None,
            output_only: None,
            arguments: None,
        }
    }
}

/// A partial last page copies exactly its visible facts on write.
type Page = Rc<[Slot]>;

/// Three slice pointers fit alongside the length and tag in a cache line.
/// Wide functions share the directory itself, keeping clones constant-time.
const INLINE_PAGES: usize = 3;

#[derive(Clone, Debug, PartialEq)]
enum Directory {
    Inline(arrayvec::ArrayVec<Page, INLINE_PAGES>),
    Shared(Rc<[Page]>),
}

impl Directory {
    fn new(len: usize, initial: Slot) -> Self {
        let count = len.div_ceil(PAGE);
        let mut full = None;
        let pages = (0..count).map(|index| {
            let remaining = len - index * PAGE;
            if remaining >= PAGE {
                return Rc::clone(full.get_or_insert_with(|| Page::from([initial; PAGE])));
            }
            std::iter::repeat_n(initial, remaining).collect::<Page>()
        });
        if count <= INLINE_PAGES {
            Self::Inline(pages.collect())
        } else {
            Self::Shared(pages.collect())
        }
    }

    #[inline]
    fn pages(&self) -> &[Page] {
        match self {
            Self::Inline(pages) => pages,
            Self::Shared(pages) => pages,
        }
    }

    #[inline]
    fn page_mut(&mut self, index: usize) -> &mut [Slot] {
        let pages: &mut [Page] = match self {
            Self::Inline(pages) => pages,
            Self::Shared(pages) => Rc::make_mut(pages),
        };
        Rc::make_mut(&mut pages[index])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Registers {
    directory: Directory,
    len: usize,
}

/// Widening belongs to the edge feeding a previously reached point.
/// A forward edge never widens, even after many incoming paths.
pub(in crate::staged) enum Join {
    Forward,
    Cycle,
    UnconstrainedCycle,
}

impl super::AbstractFrame {
    /// The pointwise join with `other`: the registers and receiver either path reaches.
    pub fn join(&mut self, stage: &mut Abstract, other: &Self) -> bool {
        self.merge(stage, other, false, None)
    }

    /// A call entry can be recursive. Only backedges can cycle within a body.
    /// Count actual growth on every edge, including forward edges.
    pub(in crate::staged) fn join_round(
        &mut self,
        stage: &mut Abstract,
        incoming: &Self,
        edge: Join,
        live: Option<&RegisterSet>,
    ) -> bool {
        let widen = match edge {
            Join::Forward => false,
            Join::Cycle => crate::dataflow::widens_at(self.rounds + 1),
            Join::UnconstrainedCycle => true,
        };
        let grew = self.merge(stage, incoming, widen, live);
        self.rounds += u32::from(grew);
        grew
    }

    fn merge(
        &mut self,
        stage: &mut Abstract,
        other: &Self,
        widen: bool,
        live: Option<&RegisterSet>,
    ) -> bool {
        let mut grew = false;
        if let Some(joined) = self.this.join_delta(stage, &other.this, false) {
            self.this = joined;
            grew = true;
        }
        // A binding is stored on every path here only where it is on each joined one.
        grew |= self.stored.join(&other.stored, widen);
        if let Some(proof) = self.present {
            self.present = proof.intersect(other.present);
            grew |= self.present != Some(proof);
        }
        grew |= self.copies.intersect(&other.copies);
        grew |= self.slots.join(stage, &other.slots, widen, live);
        grew
    }

    /// An empty lattice accumulator. No path has supplied a value yet.
    pub fn new(registers: usize, this: Slot) -> Self {
        Self::with_slots(Registers::new(registers, Slot::UNSET), this)
    }

    /// A reachable function entry. Incoming values are unknown until
    /// the caller supplies facts. Bottom would drop them at the first join.
    pub fn entry(function: &crate::bytecode::Function, this: Slot) -> Self {
        Self::unknown(usize::from(function.registers), this)
    }

    pub(in crate::staged) fn unknown(registers: usize, this: Slot) -> Self {
        Self::with_slots(Registers::new(registers, Slot::ANY), this)
    }
}

impl Registers {
    #[cold]
    fn new(len: usize, initial: Slot) -> Self {
        let pages = Directory::new(len, initial);
        Self { directory: pages, len }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &Slot> {
        self.directory.pages().iter().flat_map(|page| page.iter())
    }

    pub fn fill(&mut self, value: Slot) {
        self.directory = Directory::new(self.len, value);
    }

    pub fn get(&self, at: usize) -> Option<&Slot> {
        (at < self.len).then(|| &self[at])
    }

    pub(in crate::staged) fn get_mut(&mut self, at: usize) -> Option<&mut Slot> {
        (at < self.len).then(|| &mut self[at])
    }

    /// Edge proofs can repeat an existing bound. Preserve the shared page
    /// unless applying the proof actually changes the register.
    pub(super) fn refine(&mut self, register: Register, apply: impl FnOnce(&mut Slot)) {
        let index = register.index();
        let Some(old) = self.get(index) else { return };
        let mut next = *old;
        apply(&mut next);
        if next != *old {
            self[index] = next;
        }
    }

    /// Read through the shared directory until a fact grows. Once a page
    /// changes, join its remaining slots through a single exclusive borrow.
    fn join(
        &mut self,
        stage: &mut Abstract,
        other: &Self,
        widen: bool,
        live: Option<&RegisterSet>,
    ) -> bool {
        debug_assert_eq!(self.len, other.len);
        if std::ptr::eq(self.directory.pages(), other.directory.pages()) {
            return false;
        }
        let mut changed = false;
        for (index, incoming) in other.directory.pages().iter().enumerate() {
            let old = &self.directory.pages()[index];
            if Rc::ptr_eq(old, incoming) {
                continue;
            }
            let mut offsets = live_offsets(live, index, incoming.len());
            let first = offsets.find_map(|i| {
                old[i].join_delta(stage, &incoming[i], widen).map(|slot| (i, slot))
            });
            if let Some((offset, slot)) = first {
                let page = self.directory.page_mut(index);
                page[offset] = slot;
                for i in offsets {
                    if let Some(next) = page[i].join_delta(stage, &incoming[i], widen) {
                        page[i] = next;
                    }
                }
                changed = true;
            }
        }
        changed
    }
}

/// Each page fits in one mask word. An uncovered page remains wholly live.
fn live_offsets(live: Option<&RegisterSet>, index: usize, len: usize) -> impl Iterator<Item = usize> {
    const { assert!(PAGE.is_power_of_two() && PAGE < u64::BITS as usize) };
    let start = index * PAGE;
    let bits = live.filter(|_| start < RegisterSet::BITS as usize).map_or(u64::MAX, |set| {
        set.word(start / u64::BITS as usize) >> (start % u64::BITS as usize)
    });
    crate::bitset::word_members(0, bits & ((1 << len) - 1))
}

impl Slot {
    /// Join is idempotent. Widen only a growing fact, while its old value
    /// is still available. The receiver uses the same join without widening.
    pub(super) fn join_delta(&self, stage: &mut Abstract, incoming: &Self, widen: bool) -> Option<Self> {
        if self == incoming {
            return None;
        }
        let joined = self.join_distinct(stage, *incoming);
        (joined != *self).then(|| if widen { joined.widen_at(stage, *self) } else { joined })
    }

    fn widen_at(self, stage: &Abstract, old: Self) -> Self {
        let widened = self.widened(old);
        let cuts = &stage.thresholds;
        if cuts.is_empty() {
            return widened;
        }
        let (Some(joined), Some(mut next)) = (self.integer_range(), widened.integer_range()) else {
            return widened;
        };
        // Only trim the part added by widening. Even a skipped guard
        // must preserve every incoming value and the machine encoding.
        if !next.fits_int32() || !next.contains(joined) {
            return widened;
        }
        if let Some(&min) = cuts.range(next.min..=joined.min).next_back() {
            next.min = min;
        }
        if let Some(&max) = cuts.range(joined.max..=next.max).next() {
            next.max = max;
        }
        if self.ty.is_int32() {
            Self::of_ints(next)
        } else {
            Self::of_reals(crate::typed_ir::Reals::of_ints(next))
        }
    }
}

impl Index<usize> for Registers {
    type Output = Slot;

    fn index(&self, at: usize) -> &Slot {
        assert!(at < self.len);
        &self.directory.pages()[at / PAGE][at % PAGE]
    }
}

impl IndexMut<usize> for Registers {
    fn index_mut(&mut self, at: usize) -> &mut Slot {
        assert!(at < self.len);
        &mut self.directory.page_mut(at / PAGE)[at % PAGE]
    }
}
