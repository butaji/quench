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

/// Where `table-set` stores: a slot of the array part, a hash slot that holds the key, or the
/// empty hash slot (packed probe) where an absent key would go.
enum Target {
    Array { cell: usize, index: usize },
    Hash { cell: usize, word: usize },
    Absent { packed: i64 },
}

/// The store target of `key` in the table with header words `header`, or `None` when the row
/// leaves the key to the caller: a nil hash part, or the array's next index (an append).
fn target<D: Domain>(d: &D, header: &[D::Value], key: D::Value, value: D::Value) -> Option<Target> {
    let (array_t, n_t, hash_t) = (header[ARRAY_WORD], header[LEN_WORD], header[HASH_WORD]);
    let n = d.as_int(n_t)?;
    if let Some(i) = d.as_int(key).filter(|&i| i >= 1 && i <= n) {
        if i < n || !d.eq(value, d.nil()) {
            let cell = d.cell_addr(array_t)?;
            return Some(Target::Array { cell, index: i as usize - 1 });
        }
        return None;
    }
    if d.as_int(key) == Some(n + 1) || d.eq(hash_t, d.nil()) {
        return None;
    }
    let cell = d.cell_addr(hash_t)?;
    let slots = d.cell_items(cell)?;
    let p = probe(d, slots, key).ok()?;
    Some(if p & FOUND != 0 {
        Target::Hash { cell, word: SLOT_WORDS * probe_slot(p) + 1 }
    } else {
        Target::Absent { packed: p }
    })
}

/// `(table-set header key value)`, for a key the table already has a slot for: stores `value`
/// there and answers `true`. For an absent hash key it answers the packed probe of the empty
/// slot (`hash-find`'s word), so the caller inserts there without probing again; a nil value
/// is then nothing to store, and answers `true`. Otherwise it answers nil and changes nothing.
/// A hash store bumps the version. A nil key is never stored.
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
    let Some(found) = target(d, header, key, value) else { return Ok(d.nil()) };
    let stored = match found {
        Target::Array { cell, index } => d.cell_store(cell, index, value),
        Target::Hash { cell, word } => {
            d.cell_store(cell, word, value).and_then(|()| bump_version(d, header_cell))
        }
        Target::Absent { packed } => return Ok(if d.eq(value, d.nil()) { d.truth(true) } else { d.int(packed) }),
    };
    stored.ok_or(Fault::Bounds(key_t))?;
    Ok(d.truth(true))
}

/// The version word of a header, incremented.
fn bump_version<D: Domain>(d: &mut D, header_cell: usize) -> Option<()> {
    let version = d.cell_items(header_cell)?.get(VERSION_WORD).copied()?;
    let next = d.as_int(version)?.wrapping_add(1);
    let next = d.int(next);
    d.cell_store(header_cell, VERSION_WORD, next)
}
