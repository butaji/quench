//! The class home a lane private-name access found last, per access site. A private name's
//! home depends on the running function and the environment its frame captures from, never
//! on the accessed object (`Vm::private_name_home`); a lane record belongs to one function of
//! one program, so its site fixes all but the environment. An entry names the environment,
//! which names the same cell, and so the same home, for as long as it lives: each collection
//! drops the entries a value of which it freed (`prune_dead`), as `Vm::private_homes` drops
//! its own, and keeps the rest. Only functions without binding sites record, whose homes no
//! eval-introduced private binding can change.
//!
//! An entry also keeps the private method or accessor the site's name resolved to under that
//! home, once found (`PrivateElement`): a class evaluation makes its private methods and
//! accessors once, under its own home, and no program can redefine them. The element follows
//! the home alone, so it outlives a new environment that finds the same home again (an arrow
//! field's closure per instance).
//!
//! A site whose private name belongs to a class evaluated once (`PrivateClasses`) meets one
//! home for good: a home is made by a class evaluation, which is a closure of the class's
//! constructor (`Vm::note_class_evaluation`). A site's shape and slot recorded under that home
//! then hold for any environment, so an access compares the receiver's shape alone
//! (`PrivateSiteHomes::unique_field_slot`): the shape names the private key with its home, so
//! it proves the brand, and no environment is found. A class evaluated again, or a name eval
//! code can see, disables only the sites of its own names.

use super::{Atom, ProgramId, ResidualProgram, Value, Vm};
use crate::bitset::BitSet;
use crate::heap::PrivateBrand;
use rustc_hash::FxHashMap;

#[path = "private_site_home/site_homes.rs"]
mod site_homes;
pub use site_homes::{PrivateElement, PrivateSiteHomes};

/// `PrivateClasses::ids` of a class constructor no class id could be given: evaluated
/// again for all the table knows.
const UNTRACKED_CLASS: u32 = u32::MAX;

/// `PrivateClasses::owners` of a private name no class owns for good: two classes' homes
/// registered it (the same identity in two programs), its class was evaluated again, or eval
/// code can name it (`PrivateClasses::share`). No name leaves it before a heap reset.
const SHARED_NAME: u32 = u32::MAX;

/// Which private names belong to a class evaluated once, so that each site of one meets one
/// home for good (`Vm::note_class_evaluation`).
///
/// A class evaluation is one closure of the class's constructor, keyed by program and
/// function; it makes the homes of the private names the class declares, the constructor
/// (static names) and its prototype (instance names), both new objects. A private name's atom
/// is its declaration's identity (`Compiler::private_name_atom`), which eval code that names
/// it shares. A site's home is the binding of its name in the scope of an evaluation of the
/// class that declares the name, the innermost one around the site: a nested class's names
/// have its homes, and a site of an inner class naming an enclosing class's name has that
/// class's home. While that class has one evaluation, the site has one home.
///
/// A name becomes a class's own when a site records a shape under a home of that class
/// (`register`), and unique (`unique_name`) until the class is evaluated again, another
/// class's home registers it, or eval code can name it: then it is shared for good, and only
/// the sites of that name stop answering from shapes alone.
#[derive(Default)]
pub struct PrivateClasses {
    /// The dense id of each class constructor a closure was made of (`UNTRACKED_CLASS` past
    /// `u32` ids), by program and function. A program id that a freed program's reuses finds
    /// its classes evaluated already: a false second evaluation, which shares their names.
    ids: FxHashMap<(ProgramId, u32), u32>,
    /// Per class id: the names registered as the class's own while it was evaluated once,
    /// `None` once it was evaluated again.
    classes: Vec<Option<Vec<Atom>>>,
    /// The homes a class's one evaluation made, by value: a home of a class evaluated again
    /// is removed, so an address a freed home's took again never names a class wrongly.
    homes: FxHashMap<Value, u32>,
    /// The class id each registered name belongs to, or `SHARED_NAME`, by atom: `None` for a
    /// name no class has registered.
    owners: Vec<Option<u32>>,
    /// The atoms whose names belong to a class evaluated once (`owners`): the one bit a
    /// site's shape-alone answer reads.
    unique: BitSet,
}

crate::snapshot::snap_struct!(PrivateClasses {
    ids,
    classes,
    homes,
    owners,
    unique
});

/// The owner slot of private name `name`, grown to cover it.
fn owner_slot(owners: &mut Vec<Option<u32>>, name: Atom) -> &mut Option<u32> {
    let index = name as usize;
    if owners.len() <= index {
        owners.resize(index + 1, None);
    }
    &mut owners[index]
}

impl PrivateClasses {
    /// Records an evaluation of the class whose constructor is `class`, which made the homes
    /// `constructor` and `prototype`. A second one shares the names the class owns.
    fn note_evaluation(
        &mut self,
        class: (ProgramId, u32),
        constructor: Value,
        prototype: Option<Value>,
    ) {
        let homes = std::iter::once(constructor).chain(prototype);
        match self.ids.entry(class) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                let id = u32::try_from(self.classes.len())
                    .ok()
                    .filter(|id| *id != UNTRACKED_CLASS);
                entry.insert(id.unwrap_or(UNTRACKED_CLASS));
                if let Some(id) = id {
                    self.classes.push(Some(Vec::new()));
                    homes.for_each(|home| {
                        self.homes.insert(home, id);
                    });
                }
            }
            std::collections::hash_map::Entry::Occupied(entry) => {
                let id = *entry.get() as usize;
                for name in self
                    .classes
                    .get_mut(id)
                    .and_then(Option::take)
                    .into_iter()
                    .flatten()
                {
                    *owner_slot(&mut self.owners, name) = Some(SHARED_NAME);
                    self.unique.remove(name as usize);
                }
                homes.for_each(|home| {
                    self.homes.remove(&home);
                });
            }
        }
    }

    /// Registers private name `name` as the own name of the class whose evaluation made
    /// `home`, where a site recorded a shape under `home`: whether the name is that class's,
    /// the class evaluated once. A name another class registered is shared from now on.
    pub fn register(&mut self, name: Atom, home: Value) -> bool {
        let Some(&class) = self.homes.get(&home) else {
            return false;
        };
        let Some(Some(names)) = self.classes.get_mut(class as usize) else {
            return false;
        };
        let owner = owner_slot(&mut self.owners, name);
        match *owner {
            None => {
                *owner = Some(class);
                names.push(name);
                self.unique.insert_growing(name as usize);
                true
            }
            Some(current) => {
                if current != class && current != SHARED_NAME {
                    *owner = Some(SHARED_NAME);
                    self.unique.remove(name as usize);
                }
                current == class
            }
        }
    }

    /// Shares private name `name` for good: eval code that can name it is shared by every
    /// caller of its direct-eval key, whatever home each one's evaluation found.
    fn share(&mut self, name: Atom) {
        let previous = owner_slot(&mut self.owners, name).replace(SHARED_NAME);
        if previous.is_some_and(|owner| owner != SHARED_NAME) {
            self.unique.remove(name as usize);
        }
    }

    /// Whether private name `name` belongs to a class evaluated once (`register`): a site's
    /// entry recorded under its class's home (`SiteHome::unique`), or a record's hint made of
    /// one, then answers from the receiver's shape alone.
    #[inline(always)]
    pub fn unique_name(&self, name: Atom) -> bool {
        self.unique.contains(name as usize)
    }

    /// Drops the homes `live` reports freed: no site meets them again, and a cell that takes
    /// one's address is a new home only through `note_evaluation`, which names it anew.
    pub(super) fn prune_dead(&mut self, live: impl Fn(Value) -> bool) {
        self.homes.retain(|home, _| live(*home));
    }

    /// Forgets every class: the heap reset discards every class closure and home.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Vm {
    /// Records a closure `constructor` of class constructor `function` of the active program,
    /// whose prototype object is `prototype`: a class evaluation, which makes the homes of the
    /// private names the class declares (`PrivateClasses`). A constructor of another program
    /// is another class's: a site's code belongs to the program whose evaluation made its
    /// function (a first-call chunk to its stub's).
    pub(super) fn note_class_evaluation(
        &mut self,
        function: u32,
        constructor: Value,
        prototype: Option<Value>,
    ) {
        self.shape_proofs.private_classes.note_evaluation(
            (self.program_state.active_program, function),
            constructor,
            prototype,
        );
    }

    /// Shares the private names eval code being compiled can see, by their identities: each
    /// caller of its direct-eval key runs the same code, whatever home its class's evaluation
    /// made (`PrivateClasses::share`). Names it does not see keep their sites' answers.
    pub(super) fn share_eval_private_names(&mut self, identities: &[(String, String)]) {
        for (_, identity) in identities {
            let name = self.intern_atom(identity);
            self.shape_proofs.private_classes.share(name);
        }
    }

    /// The private brand of `atom` at lane site `site` of `function`, whose frame captures
    /// from `environment`: the home the site found last for that environment, inline, else
    /// `site_private_brand_miss`. `None` leaves the access to the general path.
    #[inline(always)]
    pub fn site_private_brand(
        &mut self,
        p: &ResidualProgram,
        site: usize,
        environment: Value,
        function: u32,
        frame: bool,
        atom: Atom,
    ) -> Option<PrivateBrand> {
        match self.shape_proofs.private_site_homes.home(site, environment) {
            Some(home) => Some(PrivateBrand { home, name: atom }),
            None => self.site_private_brand_miss(p, site, environment, function, frame, atom),
        }
    }

    /// `site_private_brand` past the site's entry: the running frame's home
    /// (`private_name_home`) when `frame` is set, or the memoized one
    /// (`memoized_private_brand`) for a frameless activation, recorded for the site where no
    /// eval-introduced private binding can change it.
    #[inline(never)]
    fn site_private_brand_miss(
        &mut self,
        p: &ResidualProgram,
        site: usize,
        environment: Value,
        function: u32,
        frame: bool,
        atom: Atom,
    ) -> Option<PrivateBrand> {
        let brand = if frame {
            PrivateBrand {
                home: self.private_name_home(p, atom)?,
                name: atom,
            }
        } else {
            self.memoized_private_brand(p, environment, function, atom)?
        };
        if p.function_get(function as usize)
            .is_some_and(|body| body.binding_sites.is_empty())
        {
            self.shape_proofs
                .private_site_homes
                .record(site, environment, brand.home);
        }
        Some(brand)
    }
}
