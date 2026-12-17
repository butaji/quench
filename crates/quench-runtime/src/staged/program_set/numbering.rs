//! The numbering of a program set: the global ids its files share. Texts and atoms unify by
//! content across files, and each file's method sites take the global atoms of its own.
//!
//! These functions run once, when a program set is built (a set's setup, not an operation of a
//! running program), so each is `#[cold]`: its allocations and lookups are the cost of numbering.
use std::collections::HashMap;
use std::rc::Rc;

use crate::ResidualProgram;
use quench_facts::ids::TextId;
use crate::bytecode::{Atom, Constant as Pool, MethodSite, ReceiverPath};

/// The start of each of a run of blocks with the given lengths, in order: block `i` begins at the sum of
/// the lengths before it.
#[cold]
pub(super) fn prefix_starts(lengths: impl Iterator<Item = usize>) -> Vec<u32> {
    let mut total = 0u32;
    lengths
        .map(|length| {
            let start = total;
            total += length as u32;
            start
        })
        .collect()
}

/// The text table under construction: each id's text, and the id a text's content first took.
#[derive(Default)]
pub(super) struct Texts {
    texts: Vec<Option<Rc<str>>>,
    ids: HashMap<Rc<str>, u32>,
}

impl Texts {
    /// A computed string can denote a property whose spelling appeared only
    /// as an atom. Append missing spellings after all pool IDs are fixed,
    /// sharing storage with the atom table and retaining the first text ID.
    #[cold]
    pub(super) fn finish(mut self, names: &[Rc<str>]) -> Vec<Option<Rc<str>>> {
        for name in names {
            self.add(Some(name), true);
        }
        self.texts
    }

    /// A new id holding `text`, unless `unify` and an earlier id holds the same text, which it then takes.
    fn add(&mut self, text: Option<&Rc<str>>, unify: bool) -> u32 {
        let known = text.and_then(|text| self.ids.get(&**text).copied()).filter(|_| unify);
        known.unwrap_or_else(|| {
            let id = self.texts.len() as u32;
            if let Some(text) = text {
                self.ids.entry(Rc::clone(text)).or_insert(id);
            }
            self.texts.push(text.map(Rc::clone));
            id
        })
    }
}

/// The global text table of `files`, and each file's pool index to text id map. Every pool index takes
/// its own id, so file 0's ids are its pool indices (and a single program's). A later file's string takes
/// the id of an earlier file's string with the same content.
#[cold]
pub(super) fn unify_texts(files: &[&ResidualProgram]) -> (Texts, Vec<Vec<Option<TextId>>>) {
    let mut table = Texts::default();
    let mut maps = Vec::with_capacity(files.len());
    for (file, program) in files.iter().enumerate() {
        let mut map = Vec::with_capacity(program.constants.len());
        for constant in program.constants.iter() {
            let (text, string) = match constant {
                Pool::String(text) => (Some(text), true),
                Pool::StringUnits(_) => (None, true),
                _ => (None, false),
            };
            let id = TextId::from_raw(table.add(text, file > 0));
            map.push(string.then_some(id));
        }
        maps.push(map);
    }
    // Appended past every pool index, so no pool index's id shifts: a construction with no message holds the empty string.
    let empty: Rc<str> = Rc::from("");
    table.add(Some(&empty), true);
    (table, maps)
}

/// `site` with the atoms it names (its own, and its receiver path's) as the set numbers them, through
/// `atoms`, its file's atom map.
fn global_site(site: &MethodSite, atoms: &[Atom]) -> MethodSite {
    let path = site.receiver_path.get().map(|(atom, cache)| (atoms[atom.index()], cache));
    MethodSite {
        atom: atoms[site.atom.index()],
        receiver_path: ReceiverPath::from(path),
        ..*site
    }
}

/// The global atom names of `files`, and each file's atoms among them. The first file keeps its
/// atom ids as they are; a later file's atom that names an earlier atom takes that atom's id.
#[cold]
pub(super) fn unify_atoms(files: &[&ResidualProgram]) -> (Vec<Rc<str>>, Vec<Vec<Atom>>) {
    let mut names: Vec<Rc<str>> = Vec::new();
    let mut by_name: HashMap<Rc<str>, Atom> = HashMap::new();
    let mut maps = Vec::with_capacity(files.len());
    for (file, program) in files.iter().enumerate() {
        let mut map = Vec::with_capacity(program.atoms.len());
        for name in program.atoms.iter() {
            let known = by_name.get(name).copied().filter(|_| file > 0);
            let global = known.unwrap_or_else(|| {
                let text: Rc<str> = Rc::from(name);
                let global = Atom::from_raw(names.len() as u32);
                by_name.entry(Rc::clone(&text)).or_insert(global);
                names.push(text);
                global
            });
            map.push(global);
        }
        maps.push(map);
    }
    (names, maps)
}
/// The method sites of each file, with the atoms they name taken as the set numbers them.
#[cold]
pub(super) fn global_method_sites(sites: &[&[MethodSite]], atoms: &[Vec<Atom>]) -> Vec<Vec<MethodSite>> {
    sites
        .iter()
        .zip(atoms)
        .map(|(file_sites, map)| file_sites.iter().map(|site| global_site(site, map)).collect())
        .collect()
}
