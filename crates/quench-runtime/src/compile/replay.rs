//! Recompiling one function of a finished program from its source span.
//!
//! A program is compiled whole at load, so every fact one function's code depends on is
//! decided there: which of its locals its closures capture, the slots of the scopes it
//! closes over, and the index of every constant and site it adds to the program's tables.
//! A replay parses the function's text again and emits it against those decisions, adding
//! nothing to the program: each table entry the function makes already exists at the index
//! the replay reaches, and each function nested in it already has its id and its range.

use crate::bytecode::Atom;
pub(crate) use super::settled::Settled;
use rustc_hash::FxHashMap;
use std::ops::{Index, IndexMut};

/// A program-wide table the compiler appends to. At load the compiler owns its entries. A
/// replay reads the finished program's entries and advances a cursor through those the
/// replayed function adds; an entry it writes is kept beside the program's, so a replay never
/// changes the table it reads.
pub(super) enum SiteTable<'a, T> {
    Owned(Vec<T>),
    Replay {
        entries: &'a [T],
        next: usize,
        written: FxHashMap<usize, T>,
    },
    /// The first replay of a function whose load deferred its rewrites: its entries go
    /// straight into the program's table, in the room the load reserved.
    Grow(&'a crate::bytecode::append_vec::AppendVec<T>),
    /// A first-call chunk's: the program's `below` entries, which it reads, then the entries
    /// it adds, at the indices that follow `base`, the program's length when the chunk began
    /// (`below` is empty for a table the program keeps in another form). The program takes
    /// the added entries once they are all made (`ChunkDelta`).
    Delta {
        below: &'a [T],
        base: usize,
        added: Vec<T>,
    },
}

impl<T> Default for SiteTable<'_, T> {
    fn default() -> Self {
        Self::Owned(Vec::new())
    }
}

impl<'a, T: Clone> SiteTable<'a, T> {
    pub(super) fn replay(entries: &'a [T], next: usize) -> Self {
        Self::Replay {
            entries,
            next,
            written: FxHashMap::default(),
        }
    }

    pub(super) fn grow(table: &'a crate::bytecode::append_vec::AppendVec<T>) -> Self {
        Self::Grow(table)
    }

    /// A chunk's table after the program's `base` entries, of which `below` are at hand.
    pub(super) fn delta(below: &'a [T], base: usize) -> Self {
        Self::Delta { below, base, added: Vec::new() }
    }

    /// The index the next entry takes.
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Owned(entries) => entries.len(),
            Self::Grow(table) => table.len(),
            Self::Replay { next, .. } => *next,
            Self::Delta { base, added, .. } => base + added.len(),
        }
    }

    pub(super) fn push(&mut self, value: T) {
        match self {
            Self::Owned(entries) => entries.push(value),
            Self::Grow(table) => table.append(std::iter::once(value)),
            Self::Delta { added, .. } => added.push(value),
            Self::Replay { next, written, .. } => {
                written.insert(*next, value);
                *next += 1;
            }
        }
    }

    /// Moves a replay's cursor past entries a nested function added at load.
    pub(super) fn skip_to(&mut self, index: usize) {
        if let Self::Replay { next, .. } = self {
            *next = index;
        }
    }

    /// Every entry: at load, those made so far; in a replay, the finished program's.
    pub(super) fn as_slice(&self) -> &[T] {
        match self {
            Self::Owned(entries) => entries,
            Self::Grow(table) => table,
            Self::Replay { entries, .. } => entries,
            Self::Delta { .. } => unreachable!("a chunk's passes never read a table whole"),
        }
    }

    pub(super) fn get(&self, index: usize) -> Option<&T> {
        match self {
            Self::Owned(entries) => entries.get(index),
            Self::Grow(table) => table.get(index),
            Self::Replay { entries, written, .. } => {
                written.get(&index).or_else(|| entries.get(index))
            }
            Self::Delta { below, base, added } => match index.checked_sub(*base) {
                Some(at) => added.get(at),
                None => below.get(index),
            },
        }
    }

    pub(super) fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.get(index)?;
        Some(&mut self[index])
    }

    /// The owned entries; a replay owns none.
    pub(super) fn into_vec(self) -> Vec<T> {
        match self {
            Self::Owned(entries) => entries,
            Self::Replay { .. } | Self::Grow(_) => Vec::new(),
            Self::Delta { added, .. } => added,
        }
    }

    /// The entries a replay wrote, by index.
    #[cfg(feature = "verify-replay")]
    pub(super) fn written(&self) -> impl Iterator<Item = (usize, &T)> {
        match self {
            Self::Owned(_) | Self::Grow(_) | Self::Delta { .. } => None,
            Self::Replay { written, .. } => Some(written.iter().map(|(index, value)| (*index, value))),
        }
        .into_iter()
        .flatten()
    }
}

impl<T: Clone> Index<usize> for SiteTable<'_, T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        self.get(index).expect("site index within its table")
    }
}

impl<T: Clone> IndexMut<usize> for SiteTable<'_, T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        match self {
            Self::Owned(entries) => &mut entries[index],
            Self::Grow(table) => table.entry_mut(index),
            Self::Delta { base, added, .. } => &mut added[index - *base],
            Self::Replay { entries, written, .. } => written
                .entry(index)
                .or_insert_with(|| entries[index].clone()),
        }
    }
}

impl<T> From<Vec<T>> for SiteTable<'_, T> {
    fn from(entries: Vec<T>) -> Self {
        Self::Owned(entries)
    }
}

/// The next index of every table and counter a function's compilation advances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TableCursors {
    pub(crate) functions: u32,
    pub(crate) constants: u32,
    pub(crate) cache_sites: u16,
    pub(crate) template_sites: u32,
    pub(crate) method_sites: u32,
    pub(crate) field_sites: u32,
    pub(crate) object_sites: u32,
    pub(crate) regexp_literal_sites: u32,
    pub(crate) literal_templates: u32,
}

/// The names a replay interns: the atoms the program's compilation interned, found by their
/// name's hash. A replay of one of its functions interns only names the load did.
pub(crate) struct ProgramAtomIndex {
    atoms: hashbrown::HashTable<Atom>,
}

fn atom_name_hash(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    name.hash(&mut hasher);
    hasher.finish()
}

impl ProgramAtomIndex {
    pub(super) fn new(
        interned: impl Iterator<Item = Atom>,
        atoms: &crate::bytecode::AtomTable,
    ) -> Self {
        let mut interned = interned.collect::<Vec<_>>();
        // A name interned twice is found as its first atom.
        interned.sort_unstable();
        let mut index = hashbrown::HashTable::with_capacity(interned.len());
        for atom in interned {
            let name = &atoms[atom as usize];
            let hash = atom_name_hash(name);
            if index.find(hash, |&known: &Atom| &atoms[known as usize] == name).is_none() {
                index.insert_unique(hash, atom, |&known: &Atom| atom_name_hash(&atoms[known as usize]));
            }
        }
        Self { atoms: index }
    }

    pub(crate) fn find(&self, atoms: &crate::bytecode::AtomTable, name: &str) -> Option<Atom> {
        self.atoms.find(atom_name_hash(name), |&atom| &atoms[atom as usize] == name).copied()
    }
}

/// The index of each constant a compilation added, by value: candidates found by their
/// key's hash, then compared with the constants themselves, which are the one record of
/// each value. At load the compiler's own constants back it; a replay finds every constant
/// of the finished program.
/// The indices of the constants of each key hash, in index order.
type Candidates = FxHashMap<u64, smallvec::SmallVec<[u32; 1]>>;

pub(super) enum ConstantIndex<'a> {
    Owned(Candidates),
    Replay {
        /// Each constant's key hash with its index, in hash then index order.
        hashes: &'a [(u64, u32)],
        constants: &'a [crate::bytecode::Constant],
    },
    /// A first-call chunk's: the program's constants as a replay finds them, then the chunk's
    /// own as the load keeps them.
    Delta {
        hashes: &'a [(u64, u32)],
        constants: &'a [crate::bytecode::Constant],
        added: Candidates,
    },
}

impl Default for ConstantIndex<'_> {
    fn default() -> Self {
        Self::Owned(Candidates::default())
    }
}

fn constant_key_hash(key: super::ConstantKey<'_>) -> u64 {
    use std::hash::BuildHasher as _;
    rustc_hash::FxBuildHasher.hash_one(key)
}

/// The first index in `hashes` of a constant of `hash` that `matches`.
fn find_hashed(
    hashes: &[(u64, u32)],
    constants: &[crate::bytecode::Constant],
    hash: u64,
    matches: impl Fn(&crate::bytecode::Constant) -> bool,
) -> Option<u32> {
    let start = hashes.partition_point(|(candidate, _)| *candidate < hash);
    hashes[start..]
        .iter()
        .take_while(|(candidate, _)| *candidate == hash)
        .map(|(_, index)| *index)
        .find(|index| matches(&constants[*index as usize]))
}

impl<'a> ConstantIndex<'a> {
    /// The index of a chunk's constants over `constants` of its program, whose key hashes are
    /// `hashes`.
    pub(super) fn delta(hashes: &'a [(u64, u32)], constants: &'a [crate::bytecode::Constant]) -> Self {
        Self::Delta { hashes, constants, added: Candidates::default() }
    }

    /// The first index of a constant whose key is `key`; `added` holds the constants the
    /// compiler added, which an owned index names.
    pub(super) fn get(
        &self,
        key: super::ConstantKey<'_>,
        added: &SiteTable<'_, crate::bytecode::Constant>,
    ) -> Option<u32> {
        let hash = constant_key_hash(key);
        let matches = |constant: &crate::bytecode::Constant| super::ConstantKey::from(constant) == key;
        let own = |index: &Candidates| {
            index.get(&hash)?.iter().copied().find(|index| matches(&added[*index as usize]))
        };
        match self {
            Self::Owned(index) => own(index),
            Self::Replay { hashes, constants } => find_hashed(hashes, constants, hash, matches),
            Self::Delta { hashes, constants, added } => find_hashed(hashes, constants, hash, matches).or_else(|| own(added)),
        }
    }

    /// Records the first index of `key`. A replay adds no constant.
    pub(super) fn insert(&mut self, key: super::ConstantKey<'_>, index: u32) {
        match self {
            Self::Owned(entries) | Self::Delta { added: entries, .. } => entries.entry(constant_key_hash(key)).or_default().push(index),
            Self::Replay { .. } => {
                debug_assert!(false, "a replay adds no constant");
            }
        }
    }
}

/// `ConstantIndex::Replay`'s hashes of `constants`.
pub(super) fn constant_hashes(constants: &[crate::bytecode::Constant]) -> Vec<(u64, u32)> {
    let mut hashes: Vec<(u64, u32)> = constants
        .iter()
        .enumerate()
        .map(|(index, constant)| (constant_key_hash(super::ConstantKey::from(constant)), index as u32))
        .collect();
    hashes.sort_unstable();
    hashes
}

pub(super) use super::function_table::{FunctionEntry, FunctionRecords, FunctionTable, ReleasedFunction};

/// Where a function declaration or expression is made: everything its compilation reads
/// beyond its own syntax.
#[derive(Clone)]
pub(crate) struct PlainFunctionContext {
    /// A function expression binds its own name inside its body.
    pub(super) expression: bool,
    /// `export default function () {}`, which is named `default`.
    pub(super) default_export: bool,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) parent: u32,
    pub(super) with_depth: u16,
    pub(super) inherited_strict: bool,
    /// A function expression whose `prototype` no program text observes (`call_only`).
    pub(super) prototype_unobservable: bool,
}

/// Where an arrow function is made: everything its compilation reads beyond its own syntax,
/// which includes the `this`, `super` and home object of the code around it.
#[derive(Clone)]
pub(crate) struct ArrowContext {
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) parent: Option<u32>,
    pub(super) super_static: bool,
    pub(super) super_home: bool,
    pub(super) super_home_atom: Option<Atom>,
    pub(super) inherited_strict: bool,
    pub(super) class_initializer: bool,
    pub(super) lexical_this_atom: Option<Atom>,
    pub(super) super_call_binds_this: bool,
    pub(super) with_depth: u16,
}

/// Where an object literal's method is made: its property's span, the home object `super`
/// reads, and the scopes and strictness around it.
#[derive(Clone)]
pub(crate) struct ObjectMethodContext {
    pub(super) property_span: oxc_span::Span,
    pub(super) home_atom: Atom,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) parent: u32,
    pub(super) with_depth: u16,
    pub(super) inherited_strict: bool,
}

/// Where a class's method, getter or setter (not its constructor) is made: the class
/// element's span, which includes `static`, and the home object of its class side.
#[derive(Clone)]
pub(crate) struct ClassMethodContext {
    pub(super) element_span: oxc_span::Span,
    pub(super) home_atom: Atom,
    pub(super) scopes: super::capture_scope::ScopeChain,
    pub(super) parent: Option<u32>,
    pub(super) with_depth: u16,
}

/// How a replayable function was compiled at load.
#[derive(Clone)]
pub(crate) enum ReplayCall {
    Plain(PlainFunctionContext),
    Arrow(ArrowContext),
    ObjectMethod(ObjectMethodContext),
    ClassMethod(ClassMethodContext),
}

impl ReplayCall {
    /// The source the function is parsed from again: its own text, or, for a class method,
    /// its class element's, which also says whether it is static.
    fn source_span(&self, function: Option<crate::bytecode::SourceSpan>) -> Option<(u32, u32)> {
        match self {
            Self::ClassMethod(context) => Some((context.element_span.start, context.element_span.end)),
            Self::ObjectMethod(context) => Some((context.property_span.start, context.property_span.end)),
            Self::Plain(_) | Self::Arrow(_) => function.map(|span| (span.start, span.end)),
        }
    }
}

/// What a replay of one function reads beyond the program.
pub(crate) struct FunctionReplay {
    /// The cursors the load compiled the function from.
    pub(super) entry: TableCursors,
    pub(super) call: ReplayCall,
    pub(super) layout: super::capture_layout::LayoutInputs,
    /// The `arguments` slot `Compiler::compile_function` decided, before layout: it depends on
    /// the code of the arrows nested in the function, which a replay does not compile.
    pub(super) arguments_slot: Option<u16>,
    pub(super) rewrite: Rewrite,
}

/// Where the sites a function's rewrites make start in the field-site and superinstruction tables.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RewriteStart {
    pub(super) field_sites: u32,
    pub(super) superinstructions: u32,
}

/// When a function's rewrites ran. A released function's record is made again by its replay,
/// so its load need only run them for the sites they add to the program's tables.
#[derive(Clone, Copy)]
pub(crate) enum Rewrite {
    /// The load ran them, starting at these cursors.
    Loaded(RewriteStart),
    /// The first replay runs them, and appends their sites to the program's tables
    /// (`ResidualProgram::rewrite_ranges`), in the room the load reserved for them.
    Deferred,
}

/// The rewrites a program's load left to its functions' first reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct RewriteRanges {
    /// Some kept record still awaits its rewrites, which its first read runs
    /// (`compile::settle_deferred_rewrite`). A program's chunks append only to such a program
    /// (`ResidualProgram::has_room_for`).
    pub(crate) kept_pending: bool,
    /// The functions whose rewrites wait for their first read, ascending. Each is kept
    /// unlowered and unrewritten, so its encoding says so (`binary::encode_program`) and its
    /// first read settles it; every other kept record was rewritten at load.
    pub(crate) deferred: Box<[u32]>,
    /// Per function id: where a replay or first read put its rewrites' sites, or that they
    /// stayed unrun; `Settled::UNSETTLED` before either.
    pub(crate) settled: std::cell::RefCell<Vec<Settled>>,
}

impl RewriteRanges {
    /// The ranges of a program whose functions `deferred` lists in any order.
    pub(crate) fn new(kept_pending: bool, mut deferred: Vec<u32>) -> Self {
        deferred.sort_unstable();
        Self { kept_pending, deferred: deferred.into_boxed_slice(), settled: Default::default() }
    }

    /// Whether function `id`'s rewrites wait for its first read.
    pub(crate) fn defers(&self, id: usize) -> bool {
        self.deferred.binary_search(&(id as u32)).is_ok()
    }
}

/// Lazily derived views of a finished program that its replays share.
#[derive(Default)]
pub(super) struct ReplayViews {
    pub(super) constants: std::cell::OnceCell<Vec<(u64, u32)>>,
}

/// How a program's functions can be compiled again, one at a time.
pub(crate) struct ProgramReplay {
    pub(super) source_type: oxc_span::SourceType,
    pub(super) root_strict: bool,
    pub(super) module_goal: bool,
    /// The starts of the bodies the load compiled from their source parsed again (`lazy_bodies`),
    /// in order: a replay stands each in, so the code around it compiles as the load did.
    pub(super) lazy_bodies: Box<[u32]>,
    /// The starts of the functions whose bodies the load's check found free of early errors
    /// (`BodyFacts::checked`), sorted. A first-call chunk of one skips its own semantic syntax
    /// check, which repeats the load's. Empty where the load kept no check (a kept form's chunks),
    /// so the chunk checks itself.
    pub(super) checked_bodies: Box<[u32]>,
    pub(super) specialized: bool,
    /// Tagged template sites: a global eval of a program with any (own template objects) is never cached.
    pub(crate) template_sites: u32,
    pub(super) atoms: ProgramAtomIndex,
    /// Where the load left the tables once each function was compiled.
    pub(super) exits: Box<[TableCursors]>,
    /// The functions a replay can compile, by id.
    pub(super) functions: FxHashMap<u32, FunctionReplay>,
    /// The cache sites the load shared by name (`Compiler::name_shared_cache_site`).
    pub(super) name_shared_sites: super::NameSharedSiteMap,
    /// The program's stubs include arrow functions, and its chunks skim the functions inside them.
    pub(super) direct_stubs: bool,
    /// The name-shared sites the program's chunks give out after its load's.
    pub(super) chunk_name_sites: ChunkNameSites,
    /// In verifying builds, the records of released functions, which their replays must equal.
    #[cfg(feature = "verify-replay")]
    pub(super) released: FxHashMap<u32, crate::bytecode::Function>,
    pub(super) views: ReplayViews,
}

/// The name-shared cache sites (`NAME_SHARED_CACHE_SITES`) the chunks of one program gave out
/// after its load's, by access and atom, so a name's loads share one site across chunks.
pub(super) struct ChunkNameSites {
    sites: std::cell::RefCell<super::NameSharedSiteMap>,
    next: std::cell::Cell<u16>,
}

impl ChunkNameSites {
    /// No site given out yet; the next is `next`, where the load stopped.
    pub(super) fn new(next: u16) -> Self {
        Self { sites: Default::default(), next: std::cell::Cell::new(next) }
    }

    /// The site of `atom`'s `access`, given out on first use; the shared uncached one once all
    /// are given out.
    pub(super) fn site(&self, access: super::NamedAccess, atom: u32) -> u16 {
        let mut sites = self.sites.borrow_mut();
        if let Some(&site) = sites.get(&(access, atom)) {
            return site;
        }
        let site = self.next.get();
        if site == crate::bytecode::SHARED_UNCACHED_SITE {
            return site;
        }
        self.next.set(site + 1);
        sites.insert((access, atom), site);
        site
    }
}

impl ProgramReplay {
    /// What a program's first-call chunks read of its replay, which its kept form records
    /// (`bytecode::binary`): whether its stubs include arrows, and the next name-shared site.
    pub(crate) fn chunk_state(&self) -> (bool, u16) {
        (self.direct_stubs, self.chunk_name_sites.next.get())
    }

    /// The name-shared sites the load gave out (`Compiler::name_shared_cache_site`), as
    /// (store, atom, site), which a chunk's accesses of the same name take too.
    pub(crate) fn name_shared_entries(&self) -> Vec<(bool, u32, u16)> {
        let mut entries: Vec<_> = self.name_shared_sites.iter()
            .map(|(&(access, atom), &site)| (access == super::NamedAccess::Store, atom, site)).collect();
        entries.sort_unstable();
        entries
    }

    /// The replay of a program decoded from its kept form, for its first-call chunks alone:
    /// it replays no function (its records are encoded); its chunks share the load's
    /// name-shared sites, `name_shared` as (store, atom, site), and give out new ones from
    /// `next_site` on.
    pub(crate) fn for_chunks(specialized: bool, direct_stubs: bool, next_site: u16, name_shared: &[(bool, u32, u16)], typescript: bool) -> Self {
        Self {
            source_type: oxc_span::SourceType::script().with_typescript(typescript),
            root_strict: false,
            module_goal: false,
            lazy_bodies: Box::default(),
            checked_bodies: Box::default(),
            specialized,
            template_sites: 0,
            atoms: ProgramAtomIndex { atoms: hashbrown::HashTable::new() },
            exits: Box::default(),
            functions: FxHashMap::default(),
            name_shared_sites: name_shared.iter()
                .map(|&(store, atom, site)| ((if store { super::NamedAccess::Store } else { super::NamedAccess::Load }, atom), site))
                .collect(),
            direct_stubs,
            chunk_name_sites: ChunkNameSites::new(next_site),
            #[cfg(feature = "verify-replay")]
            released: FxHashMap::default(),
            views: ReplayViews::default(),
        }
    }

    /// The ids of the functions a replay can compile.
    pub(crate) fn replayable(&self) -> impl Iterator<Item = &u32> {
        self.functions.keys()
    }

    /// Whether the load checked the body of the function at `start` alone, with its early errors
    /// found by the semantic analysis (`checked_bodies`).
    pub(super) fn checked_at_load(&self, start: u32) -> bool {
        self.checked_bodies.binary_search(&start).is_ok()
    }
}

impl std::fmt::Debug for ProgramReplay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ProgramReplay").field("functions", &self.functions.len()).finish_non_exhaustive()
    }
}

/// The atoms of a finished program as the prefix of a replay, which adds none.
struct ReplayAtoms<'p> {
    table: &'p crate::bytecode::AtomTable,
    index: &'p ProgramAtomIndex,
    specialized: bool,
}

impl super::atoms::AtomPrefix for ReplayAtoms<'_> {
    fn len(&self) -> usize {
        self.table.len()
    }

    fn name(&self, atom: Atom) -> &str {
        &self.table[atom as usize]
    }

    fn find(&self, name: &str) -> Option<Atom> {
        self.index.find(self.table, name)
    }

    fn table(&self) -> crate::bytecode::AtomTable {
        self.table.clone()
    }

    fn specialized(&self) -> bool {
        self.specialized
    }
}

/// The text around a function's source that gives it the syntactic context it had. A function
/// declaration parses again as one, and an expression as one: their names follow different
/// rules (`function* yield() {}` declares a generator only). A method's computed key belongs
/// to the code around it, which may be a generator or async function, so a method parses inside
/// an async generator, whose `yield` and `await` its own body does not see. An arrow keeps the
/// `this`, `super` and `new.target` of a constructor (strict code) or of a method (sloppy
/// code, which has no `super()` to keep).
/// `prefix` with the JSDoc comment that types the function at `start` from outside its text put
/// after it (`DeclaredTypes::leading_doc`), so the tree is the one the load annotated.
fn documented_prefix(program: &crate::bytecode::ResidualProgram, text: &str, start: u32, prefix: &str) -> String {
    let doc = program.declared_types.as_deref().and_then(|declared| declared.leading_doc(start))
        .and_then(|(from, to)| text.get(from as usize..to as usize));
    match doc { Some(doc) => format!("{prefix}{doc} "), None => prefix.to_string() }
}

fn replay_wrapper(call: &ReplayCall, strict: bool) -> (&'static str, &'static str) {
    match call {
        ReplayCall::Plain(context) => plain_function_wrapper(context),
        ReplayCall::ObjectMethod(_) => OBJECT_METHOD_WRAPPER,
        ReplayCall::ClassMethod(_) => CLASS_METHOD_WRAPPER,
        ReplayCall::Arrow(_) => arrow_wrapper(strict),
    }
}

/// The text around an object literal's method that parses it again, and around a class's.
pub(super) const OBJECT_METHOD_WRAPPER: (&str, &str) = ("(async function*(){({", "})})");
pub(super) const CLASS_METHOD_WRAPPER: (&str, &str) = ("(async function*(){(class{", "})})");

/// The method of an object literal `replay_wrapper` placed in an async generator.
pub(super) fn wrapped_object_method<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Function<'a>> {
    let Some(oxc_ast::ast::Expression::ObjectExpression(object)) = wrapped_method_holder(program) else { return None };
    match object.properties.as_slice() {
        [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] => match &property.value {
            oxc_ast::ast::Expression::FunctionExpression(function) => Some(function),
            _ => None,
        },
        _ => None,
    }
}

/// The method of a class `replay_wrapper` placed in an async generator.
pub(super) fn wrapped_class_method<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::MethodDefinition<'a>> {
    let Some(oxc_ast::ast::Expression::ClassExpression(class)) = wrapped_method_holder(program) else { return None };
    match class.body.body.as_slice() {
        [oxc_ast::ast::ClassElement::MethodDefinition(method)] => Some(method),
        _ => None,
    }
}

/// The text around an arrow function's source that parses it again where it keeps the `this`,
/// `super` and `new.target` of the code around it.
pub(super) fn arrow_wrapper(strict: bool) -> (&'static str, &'static str) {
    if strict { ("(class extends Object{constructor(){(", ")}})") } else { ("({m(){(", ")}})") }
}

/// The text around a function declaration's or expression's source that parses it again as
/// one (`replay_wrapper`).
pub(super) fn plain_function_wrapper(context: &PlainFunctionContext) -> (&'static str, &'static str) {
    if context.expression {
        ("(", ")")
    } else if context.default_export {
        ("export default ", "")
    } else {
        ("", "")
    }
}

/// Moves every span of a tree parsed from wrapped text by `delta`, so the function's own
/// spans are offsets into the program's text again.
pub(super) struct ShiftSpans(pub(super) u32);

impl<'a> oxc_ast_visit::VisitMut<'a> for ShiftSpans {
    fn visit_span(&mut self, span: &mut oxc_span::Span) {
        span.start = span.start.wrapping_add(self.0);
        span.end = span.end.wrapping_add(self.0);
    }
}

fn parenthesized<'s, 'a>(
    expression: &'s oxc_ast::ast::Expression<'a>,
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match expression {
        oxc_ast::ast::Expression::ParenthesizedExpression(inner) => Some(&inner.expression),
        _ => None,
    }
}

pub(super) fn single_expression<'s, 'a>(
    statements: &'s [oxc_ast::ast::Statement<'a>],
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match statements {
        [oxc_ast::ast::Statement::ExpressionStatement(statement)] => {
            parenthesized(&statement.expression)
        }
        _ => None,
    }
}

/// The function `replay_wrapper` placed a plain function's source as.
pub(super) fn wrapped_function<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Function<'a>> {
    match program.body.as_slice() {
        [oxc_ast::ast::Statement::FunctionDeclaration(function)] => Some(function),
        [oxc_ast::ast::Statement::ExportDefaultDeclaration(export)] => match &export.declaration {
            oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                Some(function)
            }
            _ => None,
        },
        body => match single_expression(body)? {
            oxc_ast::ast::Expression::FunctionExpression(function) => Some(function),
            _ => None,
        },
    }
}

/// The arrow function a first-call chunk's text is, parenthesized.
pub(super) fn wrapped_arrow_function<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::ArrowFunctionExpression<'a>> {
    match single_expression(program.body.as_slice())? {
        oxc_ast::ast::Expression::ArrowFunctionExpression(arrow) => Some(arrow),
        _ => None,
    }
}

/// The class or object `replay_wrapper` placed a method's source in, inside an async
/// generator.
fn wrapped_method_holder<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::Expression<'a>> {
    match single_expression(&program.body)? {
        oxc_ast::ast::Expression::FunctionExpression(holder) => {
            single_expression(&holder.body.as_ref()?.statements)
        }
        _ => None,
    }
}

/// The arrow `replay_wrapper` placed in the body of a constructor or method.
pub(super) fn wrapped_arrow<'s, 'a>(
    program: &'s oxc_ast::ast::Program<'a>,
) -> Option<&'s oxc_ast::ast::ArrowFunctionExpression<'a>> {
    let method = match single_expression(&program.body)? {
        oxc_ast::ast::Expression::ClassExpression(class) => match class.body.body.as_slice() {
            [oxc_ast::ast::ClassElement::MethodDefinition(method)] => &method.value,
            _ => return None,
        },
        oxc_ast::ast::Expression::ObjectExpression(object) => match object.properties.as_slice() {
            [oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property)] => {
                match &property.value {
                    oxc_ast::ast::Expression::FunctionExpression(function) => function,
                    _ => return None,
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    match single_expression(&method.body.as_ref()?.statements)? {
        oxc_ast::ast::Expression::ArrowFunctionExpression(arrow) => Some(arrow),
        _ => None,
    }
}

/// A function of a finished program, compiled again, and the table entries it wrote.
#[cfg_attr(not(feature = "verify-replay"), allow(dead_code))]
pub(crate) struct Recompiled {
    pub(crate) function: crate::bytecode::Function,
    /// Each entry the replay wrote, rendered, beside the program's entry at its index.
    pub(crate) entries: Vec<(&'static str, usize, String, String)>,
}

/// Compiles function `id` of `program` again from its source, as the load compiled it.
/// Without the source routes (`source_routes`) a function never compiles again.
pub(crate) fn recompile(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
) -> Result<Recompiled, String> {
    super::source_routes::routes().map_or_else(|| Err("source compilation is unavailable".to_owned()), |routes| (routes.recompile)(program, id))
}

pub(crate) fn recompile_source(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
) -> Result<Recompiled, String> {
    let replay = program.replay.as_deref().ok_or("the program keeps no replay")?;
    let function_replay = replay.functions.get(&id).ok_or("the function is not replayable")?;
    let source = program.source.as_ref().ok_or("the program keeps no source")?;
    if source.base != 0 {
        return Err("the program keeps part of its compiled source".into());
    }
    let text: &str = &source.text;
    let header = program.functions.get(id as usize).ok_or("no such function")?.header();
    let (start, end) = function_replay
        .call
        .source_span(header.source_span)
        .ok_or("the function has no source span")?;
    let snippet = replay_snippet(program, text, replay, &function_replay.call, start, end)?;
    // Sized as a program's parse is (`lazy_bodies::arena`, 32 bytes per source byte), so a large
    // function's tree fits its first chunk instead of adding chunks past the 6 bytes per byte here.
    let allocator = super::lazy_bodies::arena(&snippet.wrapped);
    let mut parsed = parse_wrapped(&allocator, &snippet.wrapped, replay.source_type)?;
    oxc_ast_visit::VisitMut::visit_program(&mut ShiftSpans(snippet.delta), &mut parsed.program);
    let lazy_bodies = lazy_bodies_within(&replay.lazy_bodies, start, end);
    super::lazy_bodies::stand_in(&allocator, &mut parsed.program, &lazy_bodies);
    let atoms = ReplayAtoms { table: &program.atoms, index: &replay.atoms, specialized: replay.specialized };
    let mut compiler = replay_compiler(program, replay, text, &atoms);
    configure_replay(&mut compiler, program, replay, &parsed.program, snippet.delta);
    configure_sites(&mut compiler, program, id, replay);
    compiler.lazy_bodies = lazy_bodies;
    compiler.seek(function_replay.entry);
    compile_replayed_call(&mut compiler, &function_replay.call, &parsed.program, id)?;
    let mut function = finish_replayed(&mut compiler, program, id, function_replay)?;
    // The function making this one named it after compiling it.
    function.inferred_name = header.inferred_name;
    let entries = replay_entries(&compiler, program);
    Ok(Recompiled { function, entries })
}

/// The source a replay of one function parses: its span wrapped as the call needs, and the
/// shift that puts the parsed spans back at the source's offsets.
struct ReplaySnippet {
    wrapped: String,
    delta: u32,
}

fn replay_snippet(
    program: &crate::bytecode::ResidualProgram,
    text: &str,
    replay: &ProgramReplay,
    call: &ReplayCall,
    start: u32,
    end: u32,
) -> Result<ReplaySnippet, String> {
    let snippet = text
        .get(start as usize..end as usize)
        .ok_or("the source span lies outside the source")?;
    let strict = replay.module_goal
        || match call {
            ReplayCall::Plain(context) => context.inherited_strict,
            ReplayCall::Arrow(context) => context.inherited_strict,
            ReplayCall::ObjectMethod(context) => context.inherited_strict,
            ReplayCall::ClassMethod(_) => true,
        };
    let (prefix, suffix) = replay_wrapper(call, strict);
    let prefix = documented_prefix(program, text, start, prefix);
    let delta = start.wrapping_sub(prefix.len() as u32);
    Ok(ReplaySnippet { wrapped: format!("{prefix}{snippet}{suffix}"), delta })
}

fn parse_wrapped<'a>(
    allocator: &'a oxc_allocator::Allocator,
    wrapped: &'a str,
    source_type: oxc_span::SourceType,
) -> Result<oxc_parser::ParserReturn<'a>, String> {
    let parsed = super::annex_b_targets::parse_program(allocator, wrapped, source_type);
    if parsed.stack_exhausted || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "the function's source does not parse alone: {}",
            parsed
                .diagnostics
                .first()
                .map_or_else(String::new, ToString::to_string)
        ));
    }
    Ok(parsed)
}

/// The bodies in the function's source (`start..end`) the load compiled from their source parsed
/// again, its own included.
fn lazy_bodies_within(all: &[u32], start: u32, end: u32) -> rustc_hash::FxHashSet<u32> {
    let from = all.partition_point(|body| *body < start);
    let to = all.partition_point(|body| *body < end);
    all[from..to].iter().copied().collect()
}

/// A compiler replaying one function of the program, over the program's atoms.
fn replay_compiler<'a>(
    program: &'a crate::bytecode::ResidualProgram,
    replay: &ProgramReplay,
    text: &'a str,
    atoms: &'a ReplayAtoms<'a>,
) -> super::Compiler<'a> {
    let mode = if replay.specialized {
        super::SpecializationMode::Enabled
    } else {
        super::SpecializationMode::Disabled
    };
    super::Compiler::new(&program.source_name, text, mode, atoms, FxHashMap::default())
}

/// Points a replay compiler at the function's parsed source and the program's type and atom facts.
fn configure_replay<'p>(
    compiler: &mut super::Compiler<'p>,
    program: &'p crate::bytecode::ResidualProgram,
    replay: &'p ProgramReplay,
    parsed: &oxc_ast::ast::Program<'_>,
    delta: u32,
) {
    compiler.source_comments = parsed
        .comments
        .iter()
        .map(|comment| {
            let mut span = comment.span;
            ShiftSpans(delta).shift(&mut span);
            span
        })
        .collect();
    // A body inside it compiled from its text alone gets its JSDoc back the same way (`Compiler::leading_doc`).
    compiler.declared_types.docs = program.declared_types.as_deref().map(|declared| declared.docs.clone()).unwrap_or_default();
    compiler.source_type = replay.source_type;
    compiler.root_strict = replay.root_strict;
    compiler.module_goal = replay.module_goal;
    compiler.constant_index = ConstantIndex::Replay {
        hashes: replay
            .views
            .constants
            .get_or_init(|| constant_hashes(&program.constants)),
        constants: &program.constants,
    };
}

/// Points a replay compiler at the program's tables: each site table reads the entries the
/// function's replay continues from, and the function table reads the function's record.
fn configure_sites<'p>(compiler: &mut super::Compiler<'p>, program: &'p crate::bytecode::ResidualProgram, id: u32, replay: &'p ProgramReplay) {
    compiler.constants = SiteTable::replay(&program.constants, 0);
    // A replay reads method sites from the program (`Compiler::method_arguments`).
    compiler.method_sites = SiteTable::replay(&[], 0);
    compiler.replay_program = Some(program);
    compiler.field_sites = SiteTable::replay(&program.field_sites, 0);
    compiler.object_sites = SiteTable::replay(&program.object_sites, 0);
    compiler.regexp_literal_sites = SiteTable::replay(&program.regexp_literal_sites, 0);
    compiler.literal_templates = SiteTable::replay(&program.literal_templates, 0);
    compiler.superinstructions = SiteTable::replay(&program.superinstructions, 0);
    compiler.functions = FunctionTable::Replay {
        program: &program.functions,
        target: id,
        next: 0,
        record: None,
    };
    compiler.replay_target = Some((id, &replay.exits));
    compiler.name_shared_sites = super::NameSharedSites::Replay(&replay.name_shared_sites);
}

/// Compiles the wrapped source's function as `call` says the load compiled it: it must be
/// function `id`, and compile without errors.
fn compile_replayed_call(
    compiler: &mut super::Compiler<'_>,
    call: &ReplayCall,
    program: &oxc_ast::ast::Program<'_>,
    id: u32,
) -> Result<(), String> {
    let made = match call {
        ReplayCall::Plain(context) => {
            let function = wrapped_function(program).ok_or("the wrapped source holds no function")?;
            compiler.compile_plain_function(function, context.clone())
        }
        ReplayCall::Arrow(context) => {
            let arrow = wrapped_arrow(program).ok_or("the wrapped source holds no arrow")?;
            compiler.compile_replayable_arrow(arrow, context.clone())
        }
        ReplayCall::ObjectMethod(context) => {
            let function = wrapped_object_method(program).ok_or("the wrapped source holds no method")?;
            compiler.compile_replayable_object_method(function, context.clone())
        }
        ReplayCall::ClassMethod(context) => {
            let method = wrapped_class_method(program).ok_or("the wrapped source holds no method")?;
            compiler.compile_replayable_class_method(method, context.clone())
        }
    };
    if made != id {
        return Err(format!("the replay compiled function {made}, not {id}"));
    }
    if let Some(error) = compiler.errors.first() {
        return Err(format!("the replay failed to compile: {}", error.message));
    }
    Ok(())
}

/// The record of the replayed function, lowered and with its captures and rewrites applied.
fn finish_replayed<'p>(
    compiler: &mut super::Compiler<'p>,
    program: &'p crate::bytecode::ResidualProgram,
    id: u32,
    function_replay: &FunctionReplay,
) -> Result<crate::bytecode::Function, String> {
    use super::{Constant, capture_layout, liveness};
    let mut function = std::mem::take(&mut compiler.functions)
        .into_replayed()
        .ok_or("the replay made no record")?;
    function.arguments_slot = function_replay.arguments_slot;
    capture_layout::apply_function(&mut function, id as usize, &function_replay.layout, &compiler.atoms);
    compiler.rewrite_replayed(program, id, function_replay.rewrite, &mut function);
    let undefined_constant = compiler.constant(Constant::Undefined);
    let solved = compiler.lower_function(&mut function, undefined_constant);
    function.register_roots = liveness::register_roots_from(
        &function,
        compiler.method_arguments(),
        compiler.field_sites.as_slice(),
        compiler.superinstructions.as_slice(),
        solved,
    );
    function.shrink_to_fit();
    Ok(function)
}

#[cfg(feature = "verify-replay")]
fn replay_entries(
    compiler: &super::Compiler<'_>,
    program: &crate::bytecode::ResidualProgram,
) -> Vec<(&'static str, usize, String, String)> {
    let mut entries = Vec::new();
    fn written<T: Clone + std::fmt::Debug>(
        entries: &mut Vec<(&'static str, usize, String, String)>,
        table: &'static str,
        replayed: &SiteTable<'_, T>,
    ) {
        for (index, value) in replayed.written() {
            let loaded = replayed
                .as_slice()
                .get(index)
                .map_or_else(|| "<none>".to_owned(), |loaded| format!("{loaded:?}"));
            entries.push((table, index, format!("{value:?}"), loaded));
        }
    }
    written(&mut entries, "constants", &compiler.constants);
    // A replay keeps no method-site table of its own; the program's are flattened.
    for (index, value) in compiler.method_sites.written() {
        let loaded = program.method_sites.get(index).map_or_else(
            || "<none>".to_owned(),
            |site| {
                let start = site.argument_start as usize;
                let arguments =
                    program.method_arguments[start..start + usize::from(site.argument_count)].to_vec();
                format!("{:?}", (site.atom, site.cache, arguments, site.receiver_path.get()))
            },
        );
        entries.push(("method_sites", index, format!("{value:?}"), loaded));
    }
    written(&mut entries, "field_sites", &compiler.field_sites);
    written(&mut entries, "object_sites", &compiler.object_sites);
    written(&mut entries, "regexp_literal_sites", &compiler.regexp_literal_sites);
    written(&mut entries, "literal_templates", &compiler.literal_templates);
    written(&mut entries, "superinstructions", &compiler.superinstructions);
    entries
}

#[cfg(not(feature = "verify-replay"))]
fn replay_entries(
    _compiler: &super::Compiler<'_>,
    _program: &crate::bytecode::ResidualProgram,
) -> Vec<(&'static str, usize, String, String)> {
    Vec::new()
}

impl ShiftSpans {
    pub(super) fn shift(&self, span: &mut oxc_span::Span) {
        oxc_ast_visit::VisitMut::visit_span(&mut Self(self.0), span);
    }
}

/// Recompiles every replayable function of `program` and appends to the file named by
/// the `replay` trace channel's path one line per function whose record or table entries differ from the
/// load's, or that does not recompile, and one summary line.
#[cfg(feature = "verify-replay")]
pub(crate) fn verify(program: &crate::bytecode::ResidualProgram) {
    use std::io::Write as _;
    let Some(replay) = program.replay.as_deref() else {
        return;
    };
    let Some(path) = crate::trace::Channel::Replay.value() else {
        return;
    };
    let mut ids: Vec<u32> = replay.functions.keys().copied().collect();
    ids.sort_unstable();
    let mut lines = Vec::new();
    let (mut same, mut differ, mut failed) = (0usize, 0usize, 0usize);
    for id in ids {
        let loaded = match program.functions[id as usize].record() {
            Some(record) => format!("{record:?}"),
            None => format!("{:?}", replay.released[&id]),
        };
        match recompile(program, id) {
            Ok(recompiled) => {
                let replayed = format!("{:?}", recompiled.function);
                let entry = recompiled
                    .entries
                    .iter()
                    .find(|(_, _, replayed, loaded)| replayed != loaded);
                if replayed == loaded && entry.is_none() {
                    same += 1;
                    continue;
                }
                differ += 1;
                let at = replayed
                    .bytes()
                    .zip(loaded.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(replayed.len().min(loaded.len()));
                let window = |text: &str| {
                    let start = at.saturating_sub(120);
                    text.get(start..(at + 240).min(text.len())).unwrap_or("").to_owned()
                };
                lines.push(format!(
                    "{{\"kind\":\"replay-differs\",\"program\":{:?},\"function\":{id},\"replayed\":{:?},\"loaded\":{:?},\"entry\":{:?}}}",
                    program.source_name,
                    window(&replayed),
                    window(&loaded),
                    entry
                ));
            }
            Err(error) => {
                failed += 1;
                lines.push(format!(
                    "{{\"kind\":\"replay-failed\",\"program\":{:?},\"function\":{id},\"error\":{:?}}}",
                    program.source_name, error
                ));
            }
        }
    }
    lines.push(format!(
        "{{\"kind\":\"replay-summary\",\"program\":{:?},\"functions\":{},\"same\":{same},\"differ\":{differ},\"failed\":{failed}}}",
        program.source_name,
        program.functions.len()
    ));
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all((lines.join("\n") + "\n").as_bytes());
    }
}

impl Default for super::NameSharedSites<'_> {
    /// A load's, which has given out none yet.
    fn default() -> Self {
        Self::Load { sites: FxHashMap::default(), next: crate::bytecode::UNIQUE_CACHE_SITES }
    }
}

#[cfg(test)]
mod tests {
    /// An entry costs a pointer plus its tag however large a record is: a released entry,
    /// which most of a large program's are while it compiles, holds nothing else.
    #[test]
    fn function_entries_hold_records_out_of_line() {
        assert_eq!(size_of::<super::FunctionEntry>(), 2 * size_of::<usize>());
    }
}
