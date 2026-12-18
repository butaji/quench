//! A Map's or Set's key index as two flat open-addressed arrays, by bucket: a tag byte
//! (seven bits of the key hash, or `EMPTY`) and the slot. Buckets are probed a group of
//! eight tags at a time, one word compared against the probe's tag, so a probe reads a slot
//! only on a tag match and a miss usually ends after one group with no data-dependent
//! branch. Slots and their hashes stay in the collection's runs (`arena_table`), which
//! rebuilds the index from the hashes, never reading a key. Nothing is ever unlinked, so a
//! key always sits in the first group, in probe order, that had an empty bucket when it was
//! linked, and a probe stops at the first group holding an empty bucket.
//!
//! The operations take the bucket slices themselves: the index lives in side arena runs
//! (`arena_table`), which the layout code links and rebuilds.

/// The tag of an empty bucket; a key's tag leaves this bit clear.
const EMPTY: u8 = 1 << (u8::BITS - 1);
/// Tags probed at once, one word's bytes.
const GROUP: usize = size_of::<u64>();
/// The low bit of every tag in a group word.
const LOW_BITS: u64 = u64::from_le_bytes([1; GROUP]);
/// The high bit of every tag in a group word: the empty ones there.
const HIGH_BITS: u64 = LOW_BITS * EMPTY as u64;
/// The fewest buckets an index starts with.
const MIN_BUCKETS: usize = 16;
/// Buckets per slot at least: groups rarely fill, so probes stay within one.
const BUCKETS_PER_SLOT: usize = 2;

/// The buckets an index of `slots` slots has: a power of two, at least `BUCKETS_PER_SLOT` per slot.
pub(super) fn bucket_count(slots: usize) -> usize {
    (slots * BUCKETS_PER_SLOT)
        .next_power_of_two()
        .max(MIN_BUCKETS)
}

/// The bytes of an index of `buckets` buckets: a tag and a slot each.
pub(super) fn bytes_of(buckets: usize) -> usize {
    buckets * (size_of::<u8>() + size_of::<u32>())
}

/// Whether an index of `buckets` buckets still holds `slots` slots without growing.
pub(super) fn has_room(buckets: usize, slots: usize) -> bool {
    slots * BUCKETS_PER_SLOT <= buckets
}

/// A hash's tag: its top bits, which the bucket position (its low bits) leaves out.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn tag(hash: u32) -> u8 {
    (hash >> (u32::BITS - u8::BITS + 1)) as u8
}

/// The buckets of `bits`, set at the high bit of a group word's tags, from the group's start.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn buckets_of(bits: u64) -> impl Iterator<Item = usize> {
    let mut remaining = bits;
    std::iter::from_fn(move || {
        (remaining != 0).then(|| {
            let bucket = remaining.trailing_zeros() / u8::BITS;
            remaining &= remaining - 1;
            bucket as usize
        })
    })
}

/// The groups' starts in probe order for `hash`, from the group holding its bucket, with each
/// group's tag word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn probe(tags: &[u8], hash: u32) -> impl Iterator<Item = (usize, u64)> + '_ {
    let mask = tags.len() - 1;
    let first = hash as usize & mask & !(GROUP - 1);
    std::iter::successors(Some(first), move |start| Some((start + GROUP) & mask)).map(
        move |start| {
            let word = tags[start..start + GROUP]
                .try_into()
                .map(u64::from_le_bytes);
            (start, word.expect("a group is a whole word"))
        },
    )
}

/// Links slot `slot`, whose folded hash is `hash`, into the first empty bucket of its probe.
pub(super) fn link(tags: &mut [u8], slots: &mut [u32], hash: u32, slot: usize) {
    let bucket = probe(tags, hash)
        .find_map(|(start, group)| {
            buckets_of(group & HIGH_BITS)
                .next()
                .map(|bucket| start + bucket)
        })
        .expect("an index keeps empty buckets");
    tags[bucket] = tag(hash);
    slots[bucket] = u32::try_from(slot).expect("a collection's slots fit its index");
}

/// Empties `tags` and `slots` (`bucket_count` buckets each) and links the live slots of `hashes`.
pub(super) fn fill(
    tags: &mut [u8],
    slots: &mut [u32],
    keys: &[crate::Value],
    hashes: &[u32],
    hole: crate::Value,
) {
    tags.fill(EMPTY);
    slots.fill(0);
    for (slot, (&key, &hash)) in keys.iter().zip(hashes.iter()).enumerate() {
        if key != hole {
            link(tags, slots, hash, slot);
        }
    }
}

/// The first slot whose tag agrees with `hash` and that `matches` accepts.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn lookup(
    tags: &[u8],
    slots: &[u32],
    hash: u32,
    mut matches: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let repeated = LOW_BITS * u64::from(tag(hash));
    for (start, group) in probe(tags, hash) {
        // A byte of `differing` is zero where the tags agree; the borrow trick can flag
        // a byte past a true match, which the slot's key then rejects.
        let differing = group ^ repeated;
        let agreeing = differing.wrapping_sub(LOW_BITS) & !differing & HIGH_BITS;
        let mut remaining = agreeing;
        while remaining != 0 {
            let bucket = (remaining.trailing_zeros() / u8::BITS) as usize;
            remaining &= remaining - 1;
            let slot = slots[start + bucket] as usize;
            if matches(slot) {
                return Some(slot);
            }
        }
        if group & HIGH_BITS != 0 {
            return None;
        }
    }
    unreachable!("an index keeps empty buckets")
}
