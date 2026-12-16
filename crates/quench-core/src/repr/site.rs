//! Sites: a use of a named slot in code. A site resolves its key once (`Layouts::link`), subscribes
//! a dependent on the resolved layout, and then reads and writes in O(1) with no key. The layout
//! being left (a widening or an added key) retires the dependent, and the next use relinks.

use crate::repr::deps::{DepId, Dependents};
use crate::repr::layout::{Key, LayoutId, Layouts, SlotRef};
use crate::repr::lattice::Repr;
use crate::repr::table::{Table, stored_word};
use crate::repr::word::Unboxable;

/// The lifecycle of a site: unlinked, or linked to a proven slot while `dep` is live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteState {
    Unlinked,
    Linked { slot: SlotRef, dep: DepId },
}

/// One named-slot use in code.
pub struct Site {
    state: SiteState,
}

impl Default for Site {
    fn default() -> Self {
        Self::new()
    }
}

impl Site {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: SiteState::Unlinked,
        }
    }

    /// The word of `key` in `table` with its representation, or `None` when the key is absent.
    pub fn read(
        &mut self,
        table: &Table,
        layouts: &Layouts,
        deps: &mut Dependents,
        key: Key,
    ) -> Option<(Repr, u64)> {
        let slot = self.slot(table.layout(), layouts, deps, key)?;
        Some((slot.repr, table.read(slot)))
    }

    /// Stores `word` (in `repr`) under `key`. A fitting write into a proven slot is O(1); any
    /// other write takes the widening path (`Table::set_by_key`), which retires this site's link.
    pub fn write(
        &mut self,
        table: &mut Table,
        layouts: &mut Layouts,
        deps: &mut Dependents,
        key: Key,
        repr: Repr,
        word: u64,
    ) -> Result<(), Unboxable> {
        match self.slot(table.layout(), layouts, deps, key) {
            Some(slot) if repr.le(slot.repr) => {
                table.write(slot, stored_word(slot.repr, repr, word)?);
                Ok(())
            }
            _ => table.set_by_key(layouts, deps, key, repr, word),
        }
    }

    /// The proven slot for `layout`: the linked one while its dependent is live and it names
    /// `layout`, otherwise a fresh link.
    fn slot(
        &mut self,
        layout: LayoutId,
        layouts: &Layouts,
        deps: &mut Dependents,
        key: Key,
    ) -> Option<SlotRef> {
        match self.state {
            SiteState::Linked { slot, dep } if slot.layout == layout && deps.is_live(dep) => {
                Some(slot)
            }
            _ => self.relink(layout, layouts, deps, key),
        }
    }

    fn relink(
        &mut self,
        layout: LayoutId,
        layouts: &Layouts,
        deps: &mut Dependents,
        key: Key,
    ) -> Option<SlotRef> {
        if let SiteState::Linked { dep, .. } = self.state {
            deps.cancel(dep);
        }
        self.state = SiteState::Unlinked;
        let slot = layouts.link(layout, key)?;
        let dep = deps.new_dep();
        deps.subscribe(layout, dep);
        self.state = SiteState::Linked { slot, dep };
        Some(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repr::layout::{A, B};
    use crate::repr::word::{Boxed, Word, unbox};

    /// Small (48-bit) integers, the edge values of each raw representation, and every tagged one.
    const SMALL_MAX: i64 = (1 << 47) - 1;
    const SMALL_MIN: i64 = -(1 << 47);

    fn samples() -> Vec<(Repr, Word)> {
        vec![
            (Repr::I32, Word::from_i64(i64::from(i32::MIN))),
            (Repr::I32, Word::from_i64(i64::from(i32::MAX))),
            (Repr::I64, Word::from_i64(0)),
            (Repr::I64, Word::from_i64(-1)),
            (Repr::I64, Word::from_i64(SMALL_MAX)),
            (Repr::I64, Word::from_i64(SMALL_MIN)),
            (Repr::F64, Word::from_f64(1.5)),
            (Repr::F64, Word::from_f64(-0.0)),
            (Repr::F64, Word::from_f64(f64::INFINITY)),
            (Repr::Bool, Word::from_bool(false)),
            (Repr::Bool, Word::from_bool(true)),
            (Repr::Nil, Word::NIL),
            (Repr::Str, Word::from_ref(0)),
            (Repr::Str, Word::from_ref(u32::MAX)),
            (Repr::Ref, Word::from_ref(12345)),
            (Repr::Func, Word::from_ref(7)),
        ]
    }

    /// Two tables sharing an `Any` slot under `A`, so `Site::write` must box.
    fn any_table(layouts: &mut Layouts, deps: &mut Dependents) -> Table {
        let mut t = Table::new();
        t.set_by_key(layouts, deps, A, Repr::F64, 0).expect("box");
        t.set_by_key(layouts, deps, A, Repr::I64, 0).expect("box");
        assert_eq!(layouts.slot_repr(t.layout(), 0), Repr::Any);
        t
    }

    #[test]
    fn site_links_once_and_reads_without_relinking() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set_by_key(&mut layouts, &mut deps, A, Repr::I64, 41)
            .expect("box");
        let mut site = Site::new();
        for _ in 0..1000 {
            assert_eq!(site.read(&t, &layouts, &mut deps, A), Some((Repr::I64, 41)));
        }
        assert_eq!(layouts.link_calls(), 1);
    }

    #[test]
    fn site_relinks_after_widening_retires_its_dependent() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set_by_key(&mut layouts, &mut deps, A, Repr::I64, 41)
            .expect("box");
        let mut site = Site::new();
        site.read(&t, &layouts, &mut deps, A);
        let SiteState::Linked { dep, .. } = site.state else {
            panic!("linked")
        };
        t.set_by_key(&mut layouts, &mut deps, A, Repr::F64, 2.5f64.to_bits())
            .expect("box");
        assert!(!deps.is_live(dep));
        let (repr, bits) = site.read(&t, &layouts, &mut deps, A).expect("present");
        assert_eq!(
            (repr, unbox(Boxed::from_bits(bits))),
            (Repr::Any, (Repr::F64, Word::from_f64(2.5)))
        );
        assert_eq!(layouts.link_calls(), 2);
    }

    #[test]
    fn widening_one_site_leaves_the_other_linked() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t1 = Table::new();
        let mut t2 = Table::new();
        t1.set_by_key(&mut layouts, &mut deps, A, Repr::I64, 1)
            .expect("box");
        t2.set_by_key(&mut layouts, &mut deps, B, Repr::I64, 2)
            .expect("box");
        let (mut s1, mut s2) = (Site::new(), Site::new());
        s1.read(&t1, &layouts, &mut deps, A);
        s2.read(&t2, &layouts, &mut deps, B);
        let linked = layouts.link_calls();
        s1.write(
            &mut t1,
            &mut layouts,
            &mut deps,
            A,
            Repr::F64,
            2.5f64.to_bits(),
        )
        .expect("box");
        assert_eq!(s2.read(&t2, &layouts, &mut deps, B), Some((Repr::I64, 2)));
        assert_eq!(layouts.link_calls(), linked, "s2 stays linked");
        assert_eq!(
            s1.read(&t1, &layouts, &mut deps, A),
            Some((Repr::Any, 2.5f64.to_bits()))
        );
        assert_eq!(layouts.link_calls(), linked + 1, "only s1 relinks");
    }

    #[test]
    fn fitting_write_into_a_raw_slot_is_in_place() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set_by_key(&mut layouts, &mut deps, A, Repr::I64, 0)
            .expect("box");
        let layout = t.layout();
        let mut site = Site::new();
        site.write(
            &mut t,
            &mut layouts,
            &mut deps,
            A,
            Repr::I32,
            Word::from_i64(-5).to_bits(),
        )
        .expect("raw");
        site.write(&mut t, &mut layouts, &mut deps, A, Repr::I64, 1 << 60)
            .expect("raw");
        assert_eq!(t.layout(), layout);
        assert_eq!(
            site.read(&t, &layouts, &mut deps, A),
            Some((Repr::I64, 1 << 60))
        );
        assert_eq!(layouts.link_calls(), 1);
    }

    #[test]
    fn narrower_write_into_any_slot_boxes_and_round_trips_every_repr() {
        for (repr, w) in samples() {
            let mut layouts = Layouts::new();
            let mut deps = Dependents::new();
            let mut t = any_table(&mut layouts, &mut deps);
            let mut site = Site::new();
            site.write(&mut t, &mut layouts, &mut deps, A, repr, w.to_bits())
                .expect("boxes");
            let (slot_repr, bits) = site.read(&t, &layouts, &mut deps, A).expect("present");
            assert_eq!(slot_repr, Repr::Any, "{repr:?}");
            assert_eq!(unbox(Boxed::from_bits(bits)), (repr, w), "{repr:?}");
        }
    }

    #[test]
    fn integer_beyond_48_bits_is_refused_by_an_any_slot() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = any_table(&mut layouts, &mut deps);
        let wide = Word::from_i64(SMALL_MAX + 1).to_bits();
        let mut site = Site::new();
        let err = site.write(&mut t, &mut layouts, &mut deps, A, Repr::I64, wide);
        assert_eq!(
            err,
            Err(Unboxable {
                repr: Repr::I64,
                bits: wide
            })
        );
        let (_, bits) = site.read(&t, &layouts, &mut deps, A).expect("present");
        assert_eq!(
            unbox(Boxed::from_bits(bits)).0,
            Repr::I64,
            "the old value stays"
        );
    }
}
