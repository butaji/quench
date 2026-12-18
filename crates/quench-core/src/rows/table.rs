//! Kernel rows over associative tables with an array part. A table header is a cell: word 0 the
//! array cell, word 1 the array length n (keys 1..n live at array[0..n-1]), word 2 the hash cell
//! (nil before the first hash key), word 5 the version, bumped by every hash store. A hash cell
//! holds key and value per slot (open addressing, two words a slot). Keys are normalized first:
//! an integral float is its integer. Nil is never a key.

use super::{cell_of, exact_int};
use crate::domain::{Domain, Outcome};
use crate::kernel::Fault;

/// The multiplier that spreads a hash over an open-addressing cell's slots.
const HASH_SPREAD: i64 = 2_654_435;
/// The words of one slot of a hash cell: its key, then its value.
const SLOT_WORDS: usize = 2;
/// The header words: the array cell, the array length, the hash cell, and the version.
const ARRAY_WORD: usize = 0;
const LEN_WORD: usize = 1;
const HASH_WORD: usize = 2;
const VERSION_WORD: usize = 5;
/// A probe's answer is one word: the slot shifted left by `SLOT_SHIFT`, and in the low bit
/// `FOUND` when the slot holds the key (else the bit is clear and the slot is the empty one where
/// the key would go).
const SLOT_SHIFT: u32 = 1;
const FOUND: i64 = 1;

/// The probe of `key` in a hash cell, packed (see `SLOT_SHIFT`): a linear probe from the key's
/// spread hash, stopping at the key or at a nil key. The cell's length is `2 * capacity`, the
/// capacity a power of two.
fn probe<D: Domain>(d: &D, cell: &[D::Value], key: D::Value) -> Result<i64, Fault<D::Value>> {
    let slots = cell.len() / SLOT_WORDS;
    let mask = slots.checked_sub(1).ok_or(Fault::Bounds(key))? as i64;
    let nil = d.nil();
    let mut slot = (d.hash(key) as i64).wrapping_mul(HASH_SPREAD) & mask;
    for _ in 0..slots {
        let k = cell[SLOT_WORDS * slot as usize];
        if d.eq(k, key) {
            return Ok(slot << SLOT_SHIFT | FOUND);
        }
        if d.eq(k, nil) {
            return Ok(slot << SLOT_SHIFT);
        }
        slot = (slot + 1) & mask;
    }
    Err(Fault::Bounds(key))
}

/// The slot a packed probe names.
fn probe_slot(p: i64) -> usize {
    (p >> SLOT_SHIFT) as usize
}

pub fn hash_find<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[cell_t, key] = a else { return Err(Fault::Arity("hash-find")) };
    let (_, cell) = cell_of(d, cell_t)?;
    let p = probe(d, cell, key)?;
    Ok(d.int(p))
}

/// A float key with an integral value, as that integer; every other key is itself.
fn normal_key<D: Domain>(d: &mut D, key: D::Value) -> D::Value {
    match d.as_f64(key).and_then(exact_int) {
        Some(i) => d.int(i),
        None => key,
    }
}

/// The value under `key` in the table whose header is `header`: the array part for integer keys
/// in `1..=n`, else the hash part (a nil where the key is absent, and where it holds a tombstone).
fn table_value<D: Domain>(d: &D, header: &[D::Value], key: D::Value) -> Outcome<D::Value> {
    let &[array_t, n_t, hash_t] = header.get(..=HASH_WORD).ok_or(Fault::Bounds(key))? else {
        return Err(Fault::Bounds(key));
    };
    if let Some(i) = d.as_int(key).filter(|&i| i >= 1 && d.as_int(n_t).is_some_and(|n| i <= n)) {
        let (_, array) = cell_of(d, array_t)?;
        return array.get(i as usize - 1).copied().ok_or(Fault::Bounds(key));
    }
    if d.eq(hash_t, d.nil()) {
        return Ok(d.nil());
    }
    let (_, hash) = cell_of(d, hash_t)?;
    Ok(hash[SLOT_WORDS * probe_slot(probe(d, hash, key)?) + 1])
}

/// `(table-get header key)`: the value under `key`, or nil. The key is normalized first (an
/// integral float is its integer), so `t[1.0]` is `t[1]`.
pub fn table_get<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[header_t, key_t] = a else { return Err(Fault::Arity("table-get")) };
    let key = normal_key(d, key_t);
    let (_, header) = cell_of(d, header_t)?;
    table_value(d, header, key)
}

/// The load limit of a hash part: at most LOAD_LIMIT_NUM / LOAD_DEN of its slots claimed.
const LOAD_LIMIT_NUM: i64 = 3;
const LOAD_DEN: i64 = 4;
/// The used-slot count of a hash part (keys claimed, tombstones included), kept in the header.
const USED_WORD: usize = 3;

/// The store `table-set` makes, with the header words it needs (`cell` the header's cell).
/// `Store` completes in the row; `Claim` is an insertion the caller records (the packed probe names
/// the slot); a decline (`None`) leaves the table to the caller's slow path.
enum Step {
    Done,
    Claim(i64),
}

/// `(table-set header key value)`: the store of `value` under `key`, in the array or the hash part,
/// made here when the part has room: an index in 1..n, the append at n+1 within the array cell's
/// capacity (the hash part must hold no keys to migrate), a present hash key, an absent hash key
/// into a free slot of a part that is not full. Nil values store nothing beyond clearing a present
/// slot. Answers `true` for a store that is complete, the packed probe for a new hash key the
/// caller must record in its shape, and nil where a part must grow (the caller's slow path).
/// A nil key is never stored.
pub fn table_set<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[header_t, key_t, value] = a else { return Err(Fault::Arity("table-set")) };
    let key = normal_key(d, key_t);
    if d.eq(key, d.nil()) {
        return Ok(d.nil());
    }
    let (header_cell, header) = cell_of(d, header_t)?;
    if header.len() <= VERSION_WORD {
        return Err(Fault::Bounds(header_t));
    }
    let Some(step) = set_step(d, header_cell, key, value) else { return Ok(d.nil()) };
    Ok(match step {
        Step::Done => d.truth(true),
        Step::Claim(p) => d.int(p),
    })
}

/// The header words a store reads: the array cell, the length, the hash cell, the used count.
#[derive(Clone, Copy)]
struct Header<V> {
    cell: usize,
    array: V,
    n: i64,
    hash: V,
    used: i64,
}

fn header_of<D: Domain>(d: &D, cell: usize) -> Option<Header<D::Value>> {
    let words = d.cell_items(cell)?;
    let (array, hash) = (*words.get(ARRAY_WORD)?, *words.get(HASH_WORD)?);
    let n = d.as_int(*words.get(LEN_WORD)?)?;
    let used = d.as_int(*words.get(USED_WORD)?)?;
    Some(Header { cell, array, n, hash, used })
}

/// The store of `key` in the table at `header_cell`, or `None` where a part must grow.
fn set_step<D: Domain>(d: &mut D, header_cell: usize, key: D::Value, value: D::Value) -> Option<Step> {
    let h = header_of(d, header_cell)?;
    let cleared = d.eq(value, d.nil());
    match d.as_int(key) {
        Some(i) if i >= 1 && i <= h.n => index_step(d, &h, i, value, cleared),
        Some(i) if i == h.n + 1 => append_step(d, &h, value, cleared),
        _ => hash_step(d, &h, key, value, cleared),
    }
}

/// A store at index i in 1..n: a nil at the last index shrinks the array, so it declines.
fn index_step<D: Domain>(d: &mut D, h: &Header<D::Value>, i: i64, value: D::Value, cleared: bool) -> Option<Step> {
    if i == h.n && cleared {
        return None;
    }
    array_store(d, h.array, i as usize - 1, value)?;
    Some(Step::Done)
}

/// The append at n+1: within the array cell's capacity, and only while the hash part has no keys
/// (a key n+1 is never in the hash, and the append does not migrate keys from it).
fn append_step<D: Domain>(d: &mut D, h: &Header<D::Value>, value: D::Value, cleared: bool) -> Option<Step> {
    if h.used != 0 {
        return None;
    }
    if cleared {
        return Some(Step::Done);
    }
    array_store(d, h.array, h.n as usize, value)?;
    let len = d.int(h.n + 1);
    d.cell_store(h.cell, LEN_WORD, len)?;
    Some(Step::Done)
}

/// A key in the hash part: overwritten in its slot when present, else (non-nil) claimed in the probed
/// slot of a part that is not full.
fn hash_step<D: Domain>(d: &mut D, h: &Header<D::Value>, key: D::Value, value: D::Value, cleared: bool) -> Option<Step> {
    if d.eq(h.hash, d.nil()) {
        return None;
    }
    let hash_cell = d.cell_addr(h.hash)?;
    let (p, capacity) = {
        let slots = d.cell_items(hash_cell)?;
        (probe(d, slots, key).ok()?, slots.len() / SLOT_WORDS)
    };
    if p & FOUND != 0 {
        d.cell_store(hash_cell, SLOT_WORDS * probe_slot(p) + 1, value)?;
        bump_version(d, h.cell)?;
        return Some(Step::Done);
    }
    if cleared {
        return Some(Step::Done);
    }
    if is_full(capacity, h.used) {
        return None;
    }
    let slot = SLOT_WORDS * probe_slot(p);
    d.cell_store(hash_cell, slot, key)?;
    d.cell_store(hash_cell, slot + 1, value)?;
    let used = d.int(h.used + 1);
    d.cell_store(h.cell, USED_WORD, used)?;
    bump_version(d, h.cell)?;
    Some(Step::Claim(p))
}

/// Whether a hash part of `capacity` slots with `used` claimed would pass the load limit with one more.
fn is_full(capacity: usize, used: i64) -> bool {
    LOAD_DEN * (used + 1) > LOAD_LIMIT_NUM * capacity as i64
}

fn array_store<D: Domain>(d: &mut D, array_t: D::Value, index: usize, value: D::Value) -> Option<()> {
    let cell = d.cell_addr(array_t)?;
    if index >= d.cell_items(cell)?.len() {
        return None;
    }
    d.cell_store(cell, index, value)
}

/// The version word of a header, incremented.
fn bump_version<D: Domain>(d: &mut D, header_cell: usize) -> Option<()> {
    let version = d.cell_items(header_cell)?.get(VERSION_WORD).copied()?;
    let next = d.as_int(version)?.wrapping_add(1);
    let next = d.int(next);
    d.cell_store(header_cell, VERSION_WORD, next)
}
