//! The interpreter's specializations: the memo of the rows it installed (`quench_rows::memo::Memo`), stamped
//! against the thread's one registry (`code_dependencies::readers::registry`), which published code's readers share,
//! so a shape departure or a hook installed retires both. `Specializations::install` is the only way a quickened form is chosen:
//! a row is the memo's entry for `guard(fact, leaf)` under the site's stamp, admitted by the cost model and
//! generation-checked, and a change to the dependency it rests on evicts it (`retire`).

use crate::vm::engine_types::{LaneRow, LoopRegion};
use crate::vm::field_stubs::FieldStubs;
use crate::vm::{Atom, FieldCache, Vm};
use quench_rows::admission::{Admission, CodeBudget};
use quench_rows::lifecycle::{AffectedFrames, Change, Decline, Pending, Plan, publish};
use quench_rows::memo::{Key, Memo};
use quench_rows::registry::Registry;
use quench_rows::snapshot::Snapshot;
use quench_rows::specialization::{Observed, Site, SiteFact, observe};
use crate::code_dependencies::readers::{self as code_readers, registry};
use quench_rows::{Combinator, Cost, Dep, Edge, FunctionId, Global, GuardedLeaf, Instr, RowRef, Specialization, Stamp};
use std::rc::Rc;

/// The dependency a site's operand kinds rest on: the solver's speculative kinds, which nothing retires.
pub const OPERAND_FEEDBACK: Dep = Dep::global(Global::OperandFeedback);

/// The meta-hook change: a metatable's hooks grew, or a hook's index was written (`Global::MetaHooks`).
pub(in crate::vm) const META_HOOKS: Dep = Dep::global(Global::MetaHooks);
/// A prototype changed after a lookup retained nil under a metatable (`Global::PrototypeAfterNil`).
pub(in crate::vm) const PROTOTYPE_AFTER_NIL: Dep = Dep::global(Global::PrototypeAfterNil);
/// The shape ids were renumbered by compaction (`Global::ShapeTable`).
pub(in crate::vm) const SHAPE_TABLE: Dep = Dep::global(Global::ShapeTable);
/// An object's property descriptors changed in place (`Global::ObjectDescriptors`).
pub(in crate::vm) const OBJECT_DESCRIPTORS: Dep = Dep::global(Global::ObjectDescriptors);
/// An object's prototype or module links changed in place (`Global::PrototypeLinks`).
pub(in crate::vm) const PROTOTYPE_LINKS: Dep = Dep::global(Global::PrototypeLinks);
/// The program-wide assumptions every store site's fact rests on besides its shape: a store's field hint answers to them.
const META_ASSUMPTIONS: [Dep; 2] = [META_HOOKS, PROTOTYPE_AFTER_NIL];

/// The instruction at `pc` of `function`, as the site its specialization names; `None` past a `u32` pc.
pub fn instr_site(function: u32, pc: usize) -> Option<Instr> {
    Some(Instr { function: FunctionId(function), pc: u32::try_from(pc).ok()? })
}

/// A quickened form adds no code (its row is one of the staged rows) and costs one record write to install; it
/// saves its generic row's dispatch on the fact at least once.
const QUICKENED: Admission = Admission {
    remaining: 1,
    saving: Cost::ir(1),
    compile: Cost::ZERO,
    publish: Cost::ZERO,
    entry: Cost::ZERO,
    exit: Cost::ZERO,
    invalidation: Cost::ZERO,
    code: 0,
};
/// The code quickened forms may add: none, since every form's row is already compiled.
const NO_CODE: CodeBudget = CodeBudget(0);

/// The memo. Private: a row is installed only through `install`.
#[derive(Default)]
pub struct Specializations {
    installed: Memo<Key<GuardedLeaf>, LaneRow>,
    /// The non-row facts the sites proved (a store site's shape), one per site, stamped in the same registry. The
    /// residual names its site, so a retirement reports which sites it evicted.
    facts: Memo<Site, (Site, SiteFact)>,
    /// The admitted loop regions, keyed by the loop's kernel over its function's call and the stamp of its header's
    /// operand feedback, so a retired feedback misses.
    regions: Memo<Key, Rc<LoopRegion>>,
    /// The megamorphic read stub cache (`field_stubs`): copies of site entries by receiver shape and name, each
    /// resting on its receiver's shape in the registry, so a retirement of the shape evicts it.
    pub(in crate::vm) stubs: FieldStubs,
}

/// What `Specializations::retire` retired: the frames the registry invalidated, and the sites whose facts they held.
pub struct Retired {
    pub affected: AffectedFrames,
    pub sites: Vec<Site>,
}

impl Specializations {
    /// The specialization of `site` (an instruction, or an inline-cache site) to `fact`, where what it saw (`seen`)
    /// has it, resting on `dependency`: the one place a site's fact is checked and stamped
    /// (`quench_rows::specialization::observe`).
    pub fn observe(
        &self,
        site: impl Into<Site>,
        dependency: Dep,
        (fact, seen): (SiteFact, Observed),
    ) -> Option<Specialization> {
        registry(|registry| Edge::scope(|edge| observe(edge, registry, site, dependency, fact, &seen)))
    }

    /// The row `specialization` quickens `combinator` to: the memo's live entry, or the one `build` specializes from
    /// the snapshot of the specialization's proof; `None` where it declines, the model refuses it, or it is stale.
    pub fn install<F>(
        &mut self,
        specialization: &Specialization,
        leaf: RowRef,
        build: impl FnOnce(&GuardedLeaf, &Snapshot) -> Result<Plan<Pending, LaneRow>, Decline<F>>,
    ) -> Option<LaneRow> {
        let request = GuardedLeaf { fact: specialization.proof().fact(), leaf };
        let key = Key::single(request, specialization.stamp());
        let mut budget = NO_CODE;
        registry(|registry| {
            self.installed
                .get_or_specialize(registry, &QUICKENED, &mut budget, key, || {
                    let snapshot = Snapshot::new(vec![], vec![], vec![], vec![specialization.proof()]);
                    build(&request, &snapshot)
                })
                .ok()
                .map(|entry| *entry.residual())
        })
        .inspect(|_| crate::vm::cost_facts::note_specialization())
    }

    /// Publishes `specialization`'s fact as its site's entry of the facts memo, resting on its stamp and on the meta
    /// assumptions (`META_ASSUMPTIONS`), replacing the site's previous fact (whose frame is freed). `false` where the
    /// stamp is already stale.
    pub fn publish_fact(&mut self, specialization: &Specialization) -> bool {
        let site = specialization.site();
        registry(|registry| {
            let stamps = fact_stamps(specialization, &*registry);
            let Ok(entry) = publish((site, specialization.fact()), &stamps, registry) else {
                return false;
            };
            if let Some(old) = self.facts.remove(&site) {
                registry.release(old.frame());
            }
            self.facts.insert(site, entry);
            true
        })
    }

    /// Retires every installed row, every site fact and every published code resting on `change`'s dependency, which
    /// advances once in the one registry: the frames the engine requickens generic, and the sites whose facts went.
    pub fn retire(&mut self, change: &Change) -> Retired {
        let (affected, codes) = code_readers::readers(|table| table.change(change.dependency));
        code_readers::retire_codes(codes);
        self.installed.follow(&affected);
        self.regions.follow(&affected);
        registry(|registry| self.stubs.retire(registry, &affected));
        let sites = self.facts.follow(&affected).into_iter().map(|(site, _)| site).collect();
        Retired { affected, sites }
    }

    /// The prototype dependencies (`Dep::prototype`) that some live frame rests on: what a shared prototype event
    /// (`ALL_PROTOTYPES`) retires.
    pub(in crate::vm) fn resting_prototypes(&self) -> Vec<Dep> {
        registry(|registry| {
            registry
                .rested()
                .filter(|dependency| dependency.space() == quench_rows::Space::PROTOTYPE)
                .collect()
        })
    }

    /// Records `entry` as the stub answer of reads of `atom` (`FieldStubs::insert`), enrolled on its receiver's shape.
    pub(in crate::vm) fn record_field_stub(&mut self, atom: Atom, entry: FieldCache) {
        registry(|registry| self.stubs.insert(registry, atom, entry));
    }

    /// Drops every stub, for a program reset that replaces the sites the stubs were recorded at.
    pub(in crate::vm) fn flush_field_stubs(&mut self) {
        registry(|registry| self.stubs.flush(registry));
    }

    /// The key of the loop headed at `header` in `function`: its kernel over the function's call, resting on the
    /// operand feedback of the header instruction (proven as the function's own target). `None` where the feedback
    /// has no id.
    pub fn region_key(&self, function: u32, header: u32) -> Option<Key> {
        let site = instr_site(function, header as usize)?;
        let fact = SiteFact::Target(function);
        let specialization = self.observe(site, OPERAND_FEEDBACK, (fact, Observed::Target(function)))?;
        let combinator = Combinator::kernel(header, 0, Combinator::call(FunctionId(function)));
        Some(Key::single(combinator, specialization.stamp()))
    }

    /// The published region under `key`: a region whose stamp has retired misses.
    pub fn region(&self, key: &Key) -> Option<Rc<LoopRegion>> {
        self.regions.get(key).cloned()
    }

    /// The published region of the loop headed at `header` in `function`, under its current stamp.
    pub fn region_at(&self, function: u32, header: u32) -> Option<Rc<LoopRegion>> {
        let key = self.region_key(function, header)?;
        self.region(&key)
    }

    /// Publishes `region` as the entry of `key`, resting on the key's stamps: the one place a loop region enters the
    /// memo. `false` where the key already holds a region or its stamps are stale.
    pub fn publish_region(&mut self, key: Key, region: Rc<LoopRegion>) -> bool {
        if self.regions.contains(&key) {
            return false;
        }
        registry(|registry| {
            let Ok(entry) = publish(region, key.evidence(), registry) else {
                return false;
            };
            self.regions.insert(key, entry);
            true
        })
    }
}

/// The stamps a site's fact rests on: the shape its specialization stamped, then each meta assumption at its current
/// generation.
fn fact_stamps(specialization: &Specialization, registry: &impl Registry) -> Vec<Stamp> {
    let meta = META_ASSUMPTIONS.map(|dependency| Stamp { dependency, generation: registry.generation(dependency) });
    std::iter::once(specialization.stamp()).chain(meta).collect()
}

impl Vm {
    /// Settles the prototype changes the heap queued (`ExtrasArena::push_retired_prototype`): each retires what
    /// rests on its prototype shape (`Dep::prototype`), and `ALL_PROTOTYPES` retires every resting prototype.
    /// Its choke points, where control can reach a quickened hit after a write: the start and the exit of
    /// every lane run (`Vm::drive_lane`, so an embedder's writes settle before the next lane run), the return
    /// of a native the lane calls (`call_native_out_in_lane`), and the return of the general step (the lane's
    /// `general_step`, and the VM's general loop). A write entry that the choke points do not follow settles
    /// at its own end. A single length test when nothing is pending.
    pub fn settle_prototype_writes(&mut self) {
        if !self.heap.extras_arena().has_retired_prototypes() {
            return;
        }
        for holder in self.heap.extras_arena_mut().take_retired_prototypes() {
            if holder == crate::heap::extras_arena::ALL_PROTOTYPES {
                let all = self.specializations().borrow().resting_prototypes();
                for dependency in all {
                    self.retire_dependency(dependency);
                }
            } else {
                self.retire_dependency(Dep::prototype(holder));
            }
        }
    }

    /// The one invalidation path. Retires what rests on `dependency` (`Specializations::retire`), clears the per-site
    /// and shape-derived caches and the method caches, then resets each retired store site's record to a generic field
    /// hint, so it requickens generic on its next run. A site names a function and no program, so the record is reset
    /// in every program's view of that function (`ProgramStore::reset_field_hint`): a generic hint is always sound, so
    /// the extra resets cost speed only.
    pub(in crate::vm) fn retire_dependency(&mut self, dependency: Dep) {
        let retired = self.specializations().borrow_mut().retire(&Change { dependency });
        self.clear_retired_caches();
        self.invalidate_method_caches();
        for site in retired.sites {
            if let Site::Instr(Instr { function, pc }) = site {
                self.programs.reset_field_hint(function.0, pc);
            }
        }
    }
}
