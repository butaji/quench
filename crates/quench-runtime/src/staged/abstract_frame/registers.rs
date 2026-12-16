//! Persistent register files. Neighboring program points share their directory
//! and unchanged pages. Copying a page detaches only the registers it covers.

use super::{Abstract, Effect, Register, Slot};
use std::ops::{Index, IndexMut};
use std::rc::Rc;

/// Keep a write's slot payload within one KiB, rounding down to a power of
/// two for constant-time addressing. A slot currently occupies 120 bytes.
const PAGE: usize = 8;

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
        let point = match &self.returned {
            Some(after) if self.output_only == Some(register) && self.effect.is_none() => after.as_ref(),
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

#[derive(Clone, Debug, PartialEq)]
pub struct Registers {
    pages: Rc<[Rc<[Slot]>]>,
    len: usize,
}

impl super::AbstractFrame {
    /// An empty lattice accumulator. No path has supplied a value yet.
    pub fn new(registers: usize, this: Slot) -> Self {
        Self::with_slots(Registers::new(registers, Slot::UNSET), this)
    }

    /// A reachable function entry. Incoming values are unknown until
    /// the caller supplies facts. Bottom would drop them at the first join.
    pub fn entry(function: &crate::bytecode::Function, this: Slot) -> Self {
        Self::with_slots(Registers::new(usize::from(function.registers), Slot::ANY), this)
    }
}

impl Registers {
    #[cold]
    fn new(len: usize, initial: Slot) -> Self {
        let pages = (0..len)
            .step_by(PAGE)
            .map(|start| Rc::from(vec![initial; PAGE.min(len - start)]))
            .collect();
        Self { pages, len }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &Slot> {
        self.pages.iter().flat_map(|page| page.iter())
    }

    pub fn fill(&mut self, value: Slot) {
        for page in Rc::make_mut(&mut self.pages) {
            Rc::make_mut(page).fill(value);
        }
    }

    pub fn get(&self, at: usize) -> Option<&Slot> {
        self.pages.get(at / PAGE)?.get(at % PAGE)
    }

    pub(in crate::staged) fn get_mut(&mut self, at: usize) -> Option<&mut Slot> {
        (at < self.len).then(|| &mut self[at])
    }

    /// Leave unchanged pages shared, including when two paths meet again.
    /// Widen a growing slot while its previous value is still available.
    /// Keeping a snapshot here would force copy-on-write on every changed page.
    pub(super) fn join(&mut self, stage: &mut Abstract, other: &Self, widen: bool) -> bool {
        debug_assert_eq!(self.len, other.len);
        if Rc::ptr_eq(&self.pages, &other.pages) {
            return false;
        }
        let mut changed = false;
        for (index, page) in other.pages.iter().enumerate() {
            if Rc::ptr_eq(&self.pages[index], page) {
                continue;
            }
            for (offset, &incoming) in page.iter().enumerate() {
                let at = index * PAGE + offset;
                let old = self[at];
                if old != incoming {
                    let new = old.join(stage, incoming);
                    if new != old {
                        self[at] = if widen { new.widen_at(stage, old) } else { new };
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

impl Slot {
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
        &self.pages[at / PAGE][at % PAGE]
    }
}

impl IndexMut<usize> for Registers {
    fn index_mut(&mut self, at: usize) -> &mut Slot {
        let page = &mut Rc::make_mut(&mut self.pages)[at / PAGE];
        &mut Rc::make_mut(page)[at % PAGE]
    }
}
