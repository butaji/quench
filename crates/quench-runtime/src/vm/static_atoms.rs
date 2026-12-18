//! The static atoms: the names every VM and every program spell by literal, with fixed ids.
//!
//! `static_atoms/names.rs` lists them in id order, so atom id `i` is `NAMES[i]` in every build.
//! Every atom sequence and program atom table begins with these names, which costs nothing at
//! VM creation or program installation. A static name is found by one probe of a table built
//! at compile time (`find`), never interned, and `atom` resolves a literal to its id at compile
//! time.

use crate::bytecode::Atom;
use crate::fibonacci::slot32;
use crate::vm::wtf16::{TextHash, ascii_text_hash, str_text_hash};

macro_rules! declare_static_atoms {
    ($($name:literal),* $(,)?) => {
        /// Every static name, in atom id order.
        pub(crate) const NAMES: [&str; [$($name),*].len()] = [$($name),*];
    };
}

include!("static_atoms/names.rs");

/// The number of static atoms: the ids below it are static.
pub(crate) const COUNT: usize = NAMES.len();

/// The static names as a slice a table can borrow for the program's lifetime.
pub(crate) static STATIC_NAMES: &[&str] = &NAMES;

/// The text hash of each name, by id.
const HASHES: [TextHash; COUNT] = name_hashes();

/// Bits of a slot index: the table keeps at least two slots per name.
const SLOT_BITS: u32 = (2 * COUNT).next_power_of_two().trailing_zeros();
const SLOT_COUNT: usize = 1 << SLOT_BITS;

/// Open-addressed slots holding each name's id plus one, zero when empty.
const SLOTS: [u32; SLOT_COUNT] = build_slots();

/// The class bits of each name (`vm::object::class_bits`), by id.
const CLASS_BITS: [u8; COUNT] = class_table();

const fn name_hashes() -> [TextHash; COUNT] {
    let mut hashes = [0; COUNT];
    let mut id = 0;
    while id < COUNT {
        assert!(NAMES[id].is_ascii());
        hashes[id] = ascii_text_hash(NAMES[id].as_bytes());
        id += 1;
    }
    hashes
}

const fn build_slots() -> [u32; SLOT_COUNT] {
    let mut slots = [0u32; SLOT_COUNT];
    let mut id = 0;
    while id < COUNT {
        let mut slot = slot32(HASHES[id], SLOT_BITS);
        while slots[slot] != 0 {
            slot = (slot + 1) & (SLOT_COUNT - 1);
        }
        slots[slot] = id as u32 + 1;
        id += 1;
    }
    slots
}

const fn class_table() -> [u8; COUNT] {
    let mut bits = [0u8; COUNT];
    let mut id = 0;
    while id < COUNT {
        let name = NAMES[id];
        // Only these two static names spell canonical numeric strings.
        let numeric = str_eq(name, "NaN") || str_eq(name, "Infinity");
        bits[id] = crate::vm::object::class_bits(name, numeric);
        id += 1;
    }
    bits
}

/// Whether `a` and `b` spell the same bytes, in a const context.
pub(crate) const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `name` begins with `prefix`, in a const context.
pub(crate) const fn starts_with(name: &str, prefix: &str) -> bool {
    let (name, prefix) = (name.as_bytes(), prefix.as_bytes());
    if prefix.len() > name.len() {
        return false;
    }
    let mut at = 0;
    while at < prefix.len() {
        if name[at] != prefix[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `name` contains `needle`, in a const context.
pub(crate) const fn contains(name: &str, needle: &str) -> bool {
    let (bytes, sub) = (name.as_bytes(), needle.as_bytes());
    let mut start = 0;
    while start + sub.len() <= bytes.len() {
        let mut at = 0;
        while at < sub.len() && bytes[start + at] == sub[at] {
            at += 1;
        }
        if at == sub.len() {
            return true;
        }
        start += 1;
    }
    false
}

/// The static atom spelling `name`, resolved at compile time: a name with no static atom
/// fails the build.
pub(crate) const fn atom(name: &str) -> Atom {
    let mut id = 0;
    while id < COUNT {
        if str_eq(NAMES[id], name) {
            return Atom::from_raw(id as u32);
        }
        id += 1;
    }
    panic!("the name has no static atom")
}

/// The static atom with text hash `hash` for which `matches` holds, if any.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn find(hash: TextHash, mut matches: impl FnMut(Atom) -> bool) -> Option<Atom> {
    let mut slot = slot32(hash, SLOT_BITS);
    loop {
        let entry = SLOTS[slot];
        if entry == 0 {
            return None;
        }
        let id = entry - 1;
        if HASHES[id as usize] == hash && matches(Atom::from_raw(id)) {
            return Some(Atom::from_raw(id));
        }
        slot = (slot + 1) & (SLOT_COUNT - 1);
    }
}

/// The static atom spelling `name`, if one does.
pub(crate) fn find_str(name: &str) -> Option<Atom> {
    find(str_text_hash(name), |atom| NAMES[atom.index()] == name)
}

/// The class bits of the static atom `atom`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn class_bits_of(atom: Atom) -> u8 {
    CLASS_BITS[atom.index()]
}

#[cfg(test)]
#[path = "static_atoms/tests.rs"]
mod tests;
