//! The reads `GetField` records keep as their hints beside the site caches: a prototype's
//! method (`HolderHint`) and a getter's own-field return (`GetterHint`).
use super::*;
use crate::staged::holder::concrete_own_constant_read;

/// A `GetField` record's read of `atom` that a receiver's immediate prototype answered
/// (`Vm::holder_hint_hit`, `Vm::string_hint_hit`): a receiver whose whole auxiliary word, exact
/// shape and storage form, is `receiver` (`Object::hint_shape`), which lacks the name
/// (`NO_FIELD_RECEIVER` for a string primitive, whose own names a site that reads
/// `String.prototype` does not read), whose prototype is `holder`, read `value` under
/// `watch`, which a change to the holder's slot values or its own layout retires
/// (`heap::watch_prototype_values`): the holder is the receiver's immediate prototype, so no
/// other prototype stands between them.
#[derive(Clone)]
pub(super) struct HolderHint {
    /// The receiver's header words (`Object::guard_word`): its shape and storage form with
    /// its prototype link, `holder`'s.
    pub(super) guard: u64,
    pub(super) atom: Atom,
    pub(super) holder: Value,
    pub(super) value: Value,
    pub(super) watch: crate::heap::PrototypeValueWatch,
    /// The holder's exact shape when `watch` was taken: the dependency (`Dep::prototype`) the site
    /// that installs the hint rests on, so a write to that shape retires the hint's record.
    pub(super) shape: u32,
}

/// How many times a record's `GetterHint` is made again before its site is left to the general
/// read: a site that keeps meeting receivers of other shapes gains nothing from a hint.
const GETTER_HINT_REMAKES: u8 = 2;

/// A `GetField` record's read of `atom` whose getter, on the immediate prototype `holder`,
/// returns the own field at `slot` of a receiver whose header words are `guard` (`return
/// this.field`), under `watch` as for a `HolderHint`. `remakes` counts the times the record
/// made its hint again.
#[derive(Clone)]
pub(super) struct GetterHint {
    guard: u64,
    atom: Atom,
    pub(super) holder: Value,
    slot: u16,
    remakes: u8,
    watch: crate::heap::PrototypeValueWatch,
    /// The holder's exact shape when `watch` was taken (`HolderHint::shape`).
    pub(super) shape: u32,
}

/// The hints of every `GetField` record, by index within their kind.
#[derive(Default)]
pub(super) struct PrototypeHints {
    pub(super) holder: Vec<HolderHint>,
    pub(super) getter: Vec<GetterHint>,
    /// Own constants (`Vm::own_constant_hint_hit`): a `HolderHint` whose holder is the receiver
    /// itself and whose guard is its record's address.
    pub(super) own: Vec<HolderHint>,
    /// First direct receiver per program field site. Views of the same site share
    /// evidence. A value is folded only under the resulting hint's own guard and watch.
    pub(super) probes: site_table::CacheSiteTable<u32>,
}

// A zero-filled CacheSiteTable<u32> decodes to u32::MAX. Reserve its neighbor
// for refusal. An object whose index would collide stays on the ordinary row.
const UNSEEN: u32 = u32::MAX;
const REFUSED: u32 = UNSEEN - 1;

/// The next specialization after a register's own-field hit.
pub enum OwnConstantProbe {
    ObserveAgain,
    Constant(u16),
    Ordinary,
}

impl PrototypeHints {
    pub(super) fn clear(&mut self) {
        self.holder.clear();
        self.getter.clear();
        self.own.clear();
        self.probes.clear();
    }

    /// Retires the watch of every hint whose prototype `live` no longer holds: a hint names its
    /// prototype by record id, which an allocation may give another object once it is swept.
    pub(super) fn retire_dead(&mut self, live: impl Fn(Value) -> bool) {
        let holders = self
            .holder
            .iter()
            .chain(&self.own)
            .map(|hint| (hint.holder, &hint.watch));
        let getters = self.getter.iter().map(|hint| (hint.holder, &hint.watch));
        holders
            .chain(getters)
            .filter(|(holder, _)| !live(*holder))
            .for_each(|(_, watch)| watch.retire());
    }
}

impl Vm {
    /// The operands of getter hint `index` for a read of `atom` (`IcOp::GetterOwn`): the guard
    /// word of the receivers it answers, its watch's address and the own slot it returns, for a
    /// receiver of the hint's shape and prototype while the watch holds. `None` for any other
    /// name, or no such hint.
    #[inline(always)]
    pub fn getter_hint_operands(&self, index: u16, atom: Atom) -> Option<(u64, u64, u16)> {
        let hint = self.field.holder_hints.getter.get(usize::from(index))?;
        (hint.atom == atom).then_some({
            (
                hint.guard,
                std::rc::Rc::as_ptr(&hint.watch) as u64,
                hint.slot,
            )
        })
    }

    /// Makes the own field `slot` of the direct object `object`, which its immediate prototype's
    /// getter returns for a read of `atom`, a record's hint: in place of `owned`, the hint the
    /// record holds, else as a new one, its index below `limit`. `None` once the record has made
    /// its hint again too often, or for another receiver. The prototype is marked first, so a
    /// change to its values retires the hint's watch.
    pub fn hold_getter_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        object: Value,
        slot: u16,
        limit: u16,
    ) -> Option<u16> {
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        let (guard, prototype) = (receiver.guard_word(), receiver.proto());
        let owned =
            owned.filter(|&index| usize::from(index) < self.field.holder_hints.getter.len());
        let remakes = owned.map_or(0, |index| {
            self.field.holder_hints.getter[usize::from(index)].remakes + 1
        });
        if remakes > GETTER_HINT_REMAKES {
            return None;
        }
        self.heap.mark_prototype(prototype);
        let shape = self.heap.object(prototype)?.exact_shape();
        let watch = crate::heap::watch_prototype_values(shape)?;
        let hint = GetterHint {
            guard,
            atom,
            holder: prototype,
            slot,
            remakes,
            watch,
            shape,
        };
        self.place_getter_hint(owned, hint, limit)
    }

    /// Stores `hint` in the getter hint `owned` of its record, else as a new getter hint below `limit`.
    fn place_getter_hint(
        &mut self,
        owned: Option<u16>,
        hint: GetterHint,
        limit: u16,
    ) -> Option<u16> {
        if let Some(index) = owned {
            self.field.holder_hints.getter[usize::from(index)] = hint;
            return Some(index);
        }
        let index = u16::try_from(self.field.holder_hints.getter.len())
            .ok()
            .filter(|&index| index < limit)?;
        self.field.holder_hints.getter.push(hint);
        Some(index)
    }
}

impl Vm {
    /// The dependency of holder (or string or number) hint `index`: its holder's shape when the hint was taken.
    pub(crate) fn holder_hint_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        let hint = self.field.holder_hints.holder.get(usize::from(index))?;
        Some(quench_rows::Dep::prototype(hint.shape))
    }

    /// The dependency of own-constant hint `index`: the hinted object's shape when the hint was taken.
    pub(crate) fn own_constant_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        let hint = self.field.holder_hints.own.get(usize::from(index))?;
        Some(quench_rows::Dep::prototype(hint.shape))
    }

    /// The dependency of getter hint `index`: its holder's shape when the hint was taken.
    pub(crate) fn getter_hint_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        let hint = self.field.holder_hints.getter.get(usize::from(index))?;
        Some(quench_rows::Dep::prototype(hint.shape))
    }

    /// What the own-constant hint `index` answers for a read of `atom` from the direct object
    /// `object`: the value the hint recorded, for the hinted object itself while nothing has
    /// written its values or changed its layout. `None` for any other receiver or name.
    #[quench_macros::test_visible]
    #[inline(always)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn own_constant_hint_hit(
        &self,
        index: u16,
        atom: Atom,
        object: Value,
    ) -> Option<Value> {
        let hint = self.field.holder_hints.own.get(usize::from(index))?;
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        (hint.atom == atom && hint.watch.is_published())
            .then(|| concrete_own_constant_read(receiver, hint.guard, hint.value))?
    }

    /// Makes `value`, the own field `atom` of the direct object `object` that a site keeps
    /// reading from that one object, a record's own-constant hint: in place of `owned`, else as
    /// a new one below `limit`. The object is marked (`Heap::mark_own_constant`), so a write to
    /// any of its values or a change of its layout retires the watch and clears the mark; a
    /// site whose hint retired should not make one again (the object is written after all).
    #[quench_macros::test_visible]
    pub(super) fn hold_own_constant_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        object: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        self.heap.mark_own_constant(object)?;
        let record = self.heap.object_record_by_id(object.direct_object_index()?);
        let (guard, shape) = (
            record as *const crate::heap::Object as u64,
            record.exact_shape(),
        );
        let watch = crate::heap::watch_prototype_values(shape)?;
        let hint = HolderHint {
            guard,
            atom,
            holder: object,
            value,
            watch,
            shape,
        };
        let own = &mut self.field.holder_hints.own;
        if let Some(index) = owned.filter(|&index| usize::from(index) < own.len()) {
            own[usize::from(index)] = hint;
            return Some(index);
        }
        let index = u16::try_from(own.len())
            .ok()
            .filter(|&index| index < limit)?;
        own.push(hint);
        Some(index)
    }

    /// The operands of own-constant hint `index` as a generated row reads it from the receiver's
    /// word (`IcOp::OwnConstant` over the word): the object's value bits, its watch's address and
    /// its value's bits; `None` where no hint is held at `index`. The object's word names its
    /// record alone, so equal words prove the hinted object, whatever site made the hint at that
    /// index: no atom compare. A swept object's hint has its watch retired (`retire_dead`)
    /// before its record id can name another object.
    #[inline(always)]
    pub fn own_constant_word_operands(&self, index: u16) -> Option<(u64, u64, u64)> {
        let hint = self.field.holder_hints.own.get(usize::from(index))?;
        Some((
            hint.holder.to_bits(),
            std::rc::Rc::as_ptr(&hint.watch) as u64,
            hint.value.to_bits(),
        ))
    }

    /// Demand-map the probe column only once a register read needs it.
    fn own_probe(&mut self, site: u16) -> (&mut site_table::CacheSiteTable<u32>, usize) {
        let index = self.field_cache_index(site);
        let probes = &mut self.field.holder_hints.probes;
        if index >= probes.len() {
            probes.extend_empty(self.field.caches.len() - probes.len());
        }
        (probes, index)
    }

    /// The second hit consumes the probe. Only an object already watched as a
    /// prototype qualifies: marking an ordinary object would slow all its stores.
    #[cold]
    pub fn probe_own_constant(
        &mut self,
        site: u16,
        atom: Atom,
        id: u32,
        value: Value,
        limit: u16,
    ) -> OwnConstantProbe {
        use OwnConstantProbe::*;
        let (probes, index) = self.own_probe(site);
        let previous = probes.get(index);
        if previous == REFUSED {
            return Ordinary;
        }
        if previous == UNSEEN && id < REFUSED {
            probes.set(index, id);
            return ObserveAgain;
        }
        probes.set(index, REFUSED);
        if previous != id || id >= REFUSED {
            return Ordinary;
        }
        let record = self.heap.object_record_by_id(id);
        if !self.heap.object_was_used_as_prototype(Value::direct_object(id)) || record.watched_subject(&self.heap.extras_arena).is_none() {
            return Ordinary;
        }
        self.hold_own_constant_hint(None, atom, Value::direct_object(id), value, limit)
            .map_or(Ordinary, Constant)
    }

    /// A missed constant goes back to the ordinary row, even if the site was reset.
    #[cold]
    pub fn refuse_own_constant(&mut self, site: u16) {
        let (probes, index) = self.own_probe(site);
        probes.set(index, REFUSED);
    }

    /// Whether own-constant hint `index` is held and its watch still published.
    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
    pub(super) fn own_constant_hint_live(&self, index: u16) -> bool {
        self.field
            .holder_hints
            .own
            .get(usize::from(index))
            .is_some_and(|hint| hint.watch.is_published())
    }
}

thread_local! {
    /// A watch no write retires (`never_retired`).
    static NEVER_RETIRED: crate::heap::PrototypeValueWatch = crate::code_dependencies::new_dependency();
}

/// The address of a watch no write retires, for a held read whose answer no prototype value
/// decides (an absent inherited name, which the entry's proof alone keeps). It lives as long as
/// the thread, which outlives every read given it.
pub(super) fn never_retired() -> *const crate::code_dependencies::PublishedCode<()> {
    NEVER_RETIRED.with(std::rc::Rc::as_ptr)
}
