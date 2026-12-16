//! The memo laws, on toy blocks: transparency, roundtrip, facts keying, reactive retirement, edge
//! checks, lazy children, first-use prefetch order and shared-child dedup.

use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::num::ParseIntError;
use std::path::{Path, PathBuf};

use quench_memo::{
    Assumption, Corrupt, Decoder, DepId, Digest, Encoder, EngineId, Kind, Memo, MemoKey, Persist,
    Store,
};
use quench_stack::lazy::{Block, Lazy, Owned};

thread_local! {
    static BUILDS: Cell<u32> = const { Cell::new(0) };
}

fn builds() -> u32 {
    BUILDS.with(Cell::get)
}

fn built() {
    BUILDS.with(|count| count.set(count.get() + 1));
}

/// Square: the value is `source * factor`, and the factor is the facts the block was built under.
pub struct Square;

impl Block for Square {
    type Source = u64;
    type Ready = u64;
    type Ctx<'c>
        = &'c u64
    where
        Self: 'c;
    type Error = Infallible;

    fn materialize(source: &u64, factor: &u64) -> Result<u64, Infallible> {
        built();
        Ok(source * factor)
    }
}

impl Persist for Square {
    const KIND: Kind = Kind(1);

    fn key(source: &u64, factor: &&u64) -> MemoKey {
        MemoKey {
            block: Digest::of(&source.to_le_bytes()),
            facts: Digest::of(&factor.to_le_bytes()),
        }
    }

    fn assumptions(_: &u64) -> Vec<Assumption> {
        Vec::new()
    }

    fn encode(ready: &u64, out: &mut Encoder<'_>) {
        out.u64(*ready);
    }

    fn decode(input: &mut Decoder<'_>, _: &mut &u64) -> Result<u64, Corrupt> {
        input.u64()
    }
}

/// Parse: a comma-separated list of numbers.
struct Parse;

impl Block for Parse {
    type Source = Owned<String>;
    type Ready = Vec<u32>;
    type Ctx<'c>
        = ()
    where
        Self: 'c;
    type Error = ParseIntError;

    fn materialize(text: &Owned<String>, (): ()) -> Result<Vec<u32>, ParseIntError> {
        built();
        text.split(',').map(|part| part.parse::<u32>()).collect()
    }
}

impl Persist for Parse {
    const KIND: Kind = Kind(2);

    fn key(text: &Owned<String>, (): &()) -> MemoKey {
        MemoKey {
            block: Digest::of(text.as_bytes()),
            facts: Digest::default(),
        }
    }

    fn assumptions(_: &Vec<u32>) -> Vec<Assumption> {
        Vec::new()
    }

    fn encode(ready: &Vec<u32>, out: &mut Encoder<'_>) {
        out.u32(ready.len() as u32);
        for value in ready {
            out.u32(*value);
        }
    }

    fn decode(input: &mut Decoder<'_>, (): &mut ()) -> Result<Vec<u32>, Corrupt> {
        let len = input.u32()?;
        let mut values = Vec::new();
        for _ in 0..len {
            values.push(input.u32()?);
        }
        Ok(values)
    }
}

/// Pair: two square children, each a cold `Lazy<Memo<Square>>` after a decode. Each child keeps
/// its value (its recipe, to rebuild the cell) and its key (what the store names it by).
struct Pair;

pub struct PairReady {
    pub children: [Child; 2],
}

pub struct Child {
    pub value: u64,
    pub key: MemoKey,
    pub cell: Lazy<Memo<Square>>,
}

impl Child {
    fn new(value: u64, factor: &u64) -> Self {
        Self {
            value,
            key: Square::key(&value, &factor),
            cell: Lazy::new(value),
        }
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, Corrupt> {
        let value = input.u64()?;
        let key = input.child()?;
        Ok(Self {
            value,
            key,
            cell: Lazy::new(value),
        })
    }
}

impl Block for Pair {
    type Source = [u64; 2];
    type Ready = PairReady;
    type Ctx<'c>
        = &'c u64
    where
        Self: 'c;
    type Error = Infallible;

    fn materialize(source: &[u64; 2], factor: &u64) -> Result<PairReady, Infallible> {
        built();
        Ok(PairReady {
            children: source.map(|value| Child::new(value, factor)),
        })
    }
}

impl Persist for Pair {
    const KIND: Kind = Kind(3);

    fn key(source: &[u64; 2], factor: &&u64) -> MemoKey {
        let children = [
            Square::key(&source[0], factor),
            Square::key(&source[1], factor),
        ];
        MemoKey::composed(Self::KIND.0, &children, Digest::of(&factor.to_le_bytes()))
    }

    fn assumptions(_: &PairReady) -> Vec<Assumption> {
        Vec::new()
    }

    fn encode(ready: &PairReady, out: &mut Encoder<'_>) {
        for child in &ready.children {
            out.u64(child.value);
            out.child(child.key);
        }
    }

    fn decode(input: &mut Decoder<'_>, _: &mut &u64) -> Result<PairReady, Corrupt> {
        Ok(PairReady {
            children: [Child::decode(input)?, Child::decode(input)?],
        })
    }
}

const PROGRAM: Digest = Digest(0x51);

fn engine() -> EngineId {
    EngineId(Digest::of(b"engine-1"))
}

fn program_file(dir: &Path) -> PathBuf {
    dir.join(format!("{:032x}.qmem", PROGRAM.0))
}

fn open(dir: &Path) -> RefCell<Store> {
    RefCell::new(Store::open(dir, PROGRAM, engine()))
}

/// Publishes the store and opens it again, as the next run does.
fn reopen(dir: &Path, mut store: RefCell<Store>) -> RefCell<Store> {
    store.get_mut().publish().expect("publish");
    open(dir)
}

fn pair_values(ready: &PairReady, store: &RefCell<Store>, factor: &u64) -> [u64; 2] {
    ready
        .children
        .each_ref()
        .map(|child| *child.cell.get((store, factor)))
}

#[test]
fn transparency_direct_miss_and_hit_agree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factor = 3;
    let store = open(dir.path());
    let direct = Square::materialize(&7, &factor).expect("infallible");
    let miss = *Lazy::<Memo<Square>>::new(7).get((&store, &factor));
    let store = reopen(dir.path(), store);
    let before = builds();
    let hit = *Lazy::<Memo<Square>>::new(7).get((&store, &factor));
    assert_eq!((direct, miss, hit), (21, 21, 21));
    assert_eq!(builds(), before, "a hit builds nothing");

    let text = || Owned::new(String::from("1,2,3"));
    let direct = Parse::materialize(&text(), ()).expect("parses");
    let miss = Lazy::<Memo<Parse>>::new(text())
        .demand((&store, ()))
        .expect("parses")
        .clone();
    let store = reopen(dir.path(), store);
    let before = builds();
    let hit = Lazy::<Memo<Parse>>::new(text())
        .demand((&store, ()))
        .expect("parses")
        .clone();
    assert_eq!(direct, vec![1, 2, 3]);
    assert_eq!((miss, hit), (direct.clone(), direct));
    assert_eq!(builds(), before);

    let direct = pair_values(
        &Pair::materialize(&[3, 4], &factor).expect("infallible"),
        &store,
        &factor,
    );
    let miss = pair_values(
        Lazy::<Memo<Pair>>::new([3, 4]).get((&store, &factor)),
        &store,
        &factor,
    );
    let store = reopen(dir.path(), store);
    let before = builds();
    let hit = pair_values(
        Lazy::<Memo<Pair>>::new([3, 4]).get((&store, &factor)),
        &store,
        &factor,
    );
    assert_eq!((direct, miss, hit), ([9, 12], [9, 12], [9, 12]));
    assert_eq!(
        builds(),
        before,
        "a hit builds no parent, and its children are stored"
    );
}

#[test]
fn decode_of_encode_is_the_value_and_a_hit_does_not_rebuild() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = open(dir.path());
    let text = || Owned::new(String::from("4,5"));
    let built_value = Lazy::<Memo<Parse>>::new(text())
        .demand((&store, ()))
        .expect("parses")
        .clone();
    let store = reopen(dir.path(), store);
    let before = builds();
    let decoded = Lazy::<Memo<Parse>>::new(text())
        .demand((&store, ()))
        .expect("parses")
        .clone();
    assert_eq!(decoded, built_value);
    assert_eq!(decoded, vec![4, 5]);
    assert_eq!(builds(), before, "decode(encode(x)) was read, not rebuilt");
}

#[test]
fn facts_change_the_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (two, three) = (2u64, 3u64);
    let store = open(dir.path());
    assert_eq!(*Lazy::<Memo<Square>>::new(7).get((&store, &two)), 14);
    let store = reopen(dir.path(), store);
    assert!(
        store
            .borrow()
            .get(&Square::key(&7, &&three), Square::KIND)
            .is_none()
    );
    let before = builds();
    assert_eq!(*Lazy::<Memo<Square>>::new(7).get((&store, &three)), 21);
    assert_eq!(builds() - before, 1, "a different fact set is a miss");
}

#[test]
fn retire_drops_dependents_and_the_tombstone_survives_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = MemoKey {
        block: Digest::of(b"x"),
        facts: Digest::default(),
    };
    let dep = DepId(42);
    let mut store = Store::open(dir.path(), PROGRAM, engine());
    store.record(
        key,
        Square::KIND,
        &9u64.to_le_bytes(),
        &[],
        &[Assumption { dep, observed: 1 }],
    );
    assert!(store.get(&key, Square::KIND).is_some());
    assert_eq!(store.retire(dep).len(), 1);
    assert_eq!(store.get(&key, Square::KIND), None);
    store.publish().expect("publish");
    let store = Store::open(dir.path(), PROGRAM, engine());
    assert_eq!(store.get(&key, Square::KIND), None);
}

#[test]
fn foreign_truncated_or_garbage_files_open_empty_without_panic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = MemoKey {
        block: Digest::of(b"x"),
        facts: Digest::default(),
    };
    let mut store = Store::open(dir.path(), PROGRAM, engine());
    store.record(key, Square::KIND, &9u64.to_le_bytes(), &[], &[]);
    store.publish().expect("publish");
    let other_engine = EngineId(Digest::of(b"engine-2"));
    assert!(Store::open(dir.path(), PROGRAM, other_engine).is_empty());
    let path = program_file(dir.path());
    let bytes = std::fs::read(&path).expect("read");
    std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("truncate");
    assert!(Store::open(dir.path(), PROGRAM, engine()).is_empty());
    std::fs::write(&path, b"not a memo file").expect("garbage");
    assert!(Store::open(dir.path(), PROGRAM, engine()).is_empty());
}

#[test]
fn a_hit_leaves_the_children_cold_until_demanded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factor = 2u64;
    let store = open(dir.path());
    Lazy::<Memo<Pair>>::new([3, 4]).get((&store, &factor));
    let store = reopen(dir.path(), store);
    let parent = Lazy::<Memo<Pair>>::new([3, 4]);
    let ready = parent.get((&store, &factor));
    assert!(
        ready
            .children
            .iter()
            .all(|child| child.cell.peek().is_none())
    );
    assert_eq!(*ready.children[0].cell.get((&store, &factor)), 6);
    assert_eq!(ready.children[0].cell.peek(), Some(&6));
    assert!(ready.children[1].cell.peek().is_none());
}

#[test]
fn prefetch_order_persists_and_is_read_back_as_first_use() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factor = 2u64;
    let store = open(dir.path());
    // Run 1 demands c (3), a (1), b (2), in that order.
    Lazy::<Memo<Square>>::new(3).get((&store, &factor));
    Lazy::<Memo<Square>>::new(1).get((&store, &factor));
    Lazy::<Memo<Square>>::new(2).get((&store, &factor));
    // Publishing renumbers entries by key, so the ids are read from the reopened store.
    let store = reopen(dir.path(), store);
    let store = store.borrow();
    let id = |value: u64| {
        store
            .get(&Square::key(&value, &&factor), Square::KIND)
            .expect("stored")
    };
    let (c, a, b) = (id(3), id(1), id(2));
    assert_eq!(store.order().head(3), &[c, a, b][..]);
    assert_eq!(store.order().note(c), Some(a));
}

#[test]
fn two_parents_sharing_a_child_store_it_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let factor = 2u64;
    let store = open(dir.path());
    let first = Lazy::<Memo<Pair>>::new([3, 4]);
    let second = Lazy::<Memo<Pair>>::new([3, 5]);
    let (one, two) = (first.get((&store, &factor)), second.get((&store, &factor)));
    for child in one.children.iter().chain(two.children.iter()) {
        child.cell.get((&store, &factor));
    }
    // Two parents plus three distinct squares (3, 4, 5): the shared square 3 is one entry.
    assert_eq!(store.borrow().len(), 2 + 3);
}
