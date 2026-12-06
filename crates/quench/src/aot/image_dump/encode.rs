//! The dump's bytes: the header of its statics, thread-local words, mappings and foreign ranges,
//! and the runs of its pages, which `Dump::encode` places in the image and `Header::parse` reads
//! back.

use super::*;

impl Dump {
    /// The header's fields before its runs: the magic, the header's length (filled in by `encode`),
    /// the wait, the root, the fixed space's next byte, the mappings, the statics and thread-local
    /// words, and the foreign ranges.
    fn encode_fields(&self) -> Vec<u8> {
        let mut header = Vec::new();
        header.extend_from_slice(&MAGIC);
        // The header's length, filled in below.
        put(&mut header, 0);
        for value in [self.wait, self.root, self.fixed_next] {
            put(&mut header, value);
        }
        put(&mut header, self.regions.len() as u64);
        for &(start, length, protection) in &self.regions {
            for value in [start, length, protection] {
                put(&mut header, value);
            }
        }
        for patches in [&self.statics, &self.tls] {
            put(&mut header, patches.len() as u64);
            for (at, bytes) in patches.iter() {
                put(&mut header, *at);
                put(&mut header, bytes.len() as u64);
                header.extend_from_slice(bytes);
                header.resize(header.len().next_multiple_of(DUMP_WORD_BYTES), 0);
            }
        }
        put(&mut header, self.foreign.len() as u64);
        for (start, end, name) in &self.foreign {
            put(&mut header, *start);
            put(&mut header, *end);
            put(&mut header, name.len() as u64);
            header.extend_from_slice(name.as_bytes());
            header.resize(header.len().next_multiple_of(DUMP_WORD_BYTES), 0);
        }
        header
    }

    /// The dump as bytes at file offset `at`: a header holding the statics and thread-local
    /// words, then the pages no earlier dump in `pool` holds, each page aligned so a run maps
    /// straight from the file.
    pub(crate) fn encode(
        &self,
        at: u64,
        pool: &mut std::collections::HashMap<Vec<u8>, u64>,
    ) -> Vec<u8> {
        let mut header = self.encode_fields();
        let (pages, fresh) = self.place_pages(pool);
        // A pooled page lies before this dump's header and a new one after it, so neither
        // continues the other: the run count, which sizes the table and so places the new
        // pages, does not depend on that place.
        let count = cut_runs(&pages, UNPLACED_DATA).len();
        let data = at
            + (header.len() + DUMP_WORD_BYTES * (1 + WORDS_PER_RUN * count)).next_multiple_of(PAGE)
                as u64;
        let runs = cut_runs(&pages, data);
        debug_assert_eq!(runs.len(), count);
        put(&mut header, runs.len() as u64);
        put_runs(&mut header, &runs);
        let length = header.len() as u64;
        header[HEADER_LENGTH_FIELD].copy_from_slice(&length.to_le_bytes());
        let mut out = header;
        out.resize(out.len().next_multiple_of(PAGE), 0);
        for (index, page) in fresh.iter().enumerate() {
            pool.insert(page.to_vec(), data + (index * PAGE) as u64);
            out.extend_from_slice(page);
            out.resize(out.len().next_multiple_of(PAGE), 0);
        }
        out
    }

    /// Reads `encode`'s bytes back.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let header = Header::parse(bytes)?;
        let mut dump = Self {
            wait: header.wait,
            root: header.root,
            fixed_next: header.fixed_next,
            regions: header.regions,
            statics: header
                .statics
                .into_iter()
                .map(|(at, range)| (at, bytes[range].to_vec()))
                .collect(),
            tls: header
                .tls
                .into_iter()
                .map(|(at, range)| (at, bytes[range].to_vec()))
                .collect(),
            foreign: header.foreign,
            ..Self::default()
        };
        for (address, length, place, mapped) in header.runs {
            dump.runs.push((
                address,
                bytes
                    .get(place..place + length)
                    .ok_or("truncated image dump")?
                    .to_vec(),
                mapped,
            ));
        }
        Ok(dump)
    }
}

/// Where a page's bytes lie once the dump lies at `data`: a pooled page where it is, a new one
/// after the dump's header.
fn place_of(place: &Place, data: u64) -> u64 {
    match *place {
        Place::Pooled(place) => place,
        Place::New(index) => data + (index * PAGE) as u64,
    }
}

/// `pages` cut into runs of contiguous addresses in contiguous places, of one kind (whether
/// mapped), once the dump lies at `data`: address, length, place and whether mapped.
fn cut_runs(pages: &[(u64, bool, Place)], data: u64) -> Vec<(u64, u64, u64, bool)> {
    let mut runs: Vec<(u64, u64, u64, bool)> = Vec::new();
    for (address, mapped, place) in pages {
        let place = place_of(place, data);
        match runs.last_mut() {
            Some((start, length, at, kind))
                if *kind == *mapped && *start + *length == *address && *at + *length == place =>
            {
                *length += PAGE as u64
            }
            _ => runs.push((*address, PAGE as u64, place, *mapped)),
        }
    }
    runs
}

/// Where a page of a dump lies in the file: a page an earlier dump in the image holds
/// (`Dump::encode`'s pool), at its file offset, or this dump's new page of that index.
enum Place {
    Pooled(u64),
    New(usize),
}

/// The widest hole between two mapped runs `Dump::place_pages` fills with zero pages so that
/// one mapping covers both: the kernel's fault-around window, so the filler adds at most one
/// window's read of the file where it saves a mapping (2-3 us each on the measured host).
const MAPPED_HOLE_BYTES: u64 = 64 << 10;

/// The bytes of a page that reads zero.
const ZERO_PAGE: [u8; PAGE] = [0; PAGE];

impl Dump {
    /// Each page's address, whether it maps from the file and its place, with the new pages
    /// in file order. A copied page goes where `pool` holds the same bytes (another saved run's
    /// dump in this image, or this one's); a mapped page goes there only where that continues
    /// its run in the file, and a hole of at most `MAPPED_HOLE_BYTES` between mapped runs is
    /// filled with zero pages: each run the file does not continue costs the start a mapping.
    fn place_pages<'a>(
        &'a self,
        pool: &std::collections::HashMap<Vec<u8>, u64>,
    ) -> (Vec<(u64, bool, Place)>, Vec<&'a [u8]>) {
        let mut pages: Vec<(u64, bool, Place)> = Vec::new();
        let mut fresh: Vec<&[u8]> = Vec::new();
        let mut seen: std::collections::HashMap<&[u8], usize> = std::collections::HashMap::new();
        for (address, bytes, mapped) in &self.runs {
            let hole = hole_before(&pages, *address, *mapped);
            let filler = if hole <= MAPPED_HOLE_BYTES {
                hole as usize / PAGE
            } else {
                0
            };
            let pages_of = std::iter::repeat_n(&ZERO_PAGE[..], filler).chain(bytes.chunks(PAGE));
            for (index, page) in pages_of.enumerate() {
                let at = address + (index * PAGE) as u64 - (filler * PAGE) as u64;
                let place = page_place(page, *mapped, at, &pages, pool, &mut fresh, &mut seen);
                pages.push((at, *mapped, place));
            }
        }
        (pages, fresh)
    }
}

/// Where `page`, at `at` in a run that is mapped or not, lives: a pooled place where one fits, else
/// a fresh page, deduplicated among the unmapped ones.
fn page_place<'a>(
    page: &'a [u8],
    mapped: bool,
    at: u64,
    pages: &[(u64, bool, Place)],
    pool: &std::collections::HashMap<Vec<u8>, u64>,
    fresh: &mut Vec<&'a [u8]>,
    seen: &mut std::collections::HashMap<&'a [u8], usize>,
) -> Place {
    let continued = |place: u64| match pages.last() {
        Some(&(last, true, Place::Pooled(previous))) => {
            last + PAGE as u64 == at && previous + PAGE as u64 == place
        }
        Some(&(last, _, _)) => last + PAGE as u64 != at,
        None => true,
    };
    let pooled = pool
        .get(page)
        .copied()
        .filter(|&place| !mapped || continued(place));
    match pooled {
        Some(place) => Place::Pooled(place),
        None if mapped => {
            fresh.push(page);
            Place::New(fresh.len() - 1)
        }
        None => Place::New(*seen.entry(page).or_insert_with(|| {
            fresh.push(page);
            fresh.len() - 1
        })),
    }
}

/// The static and thread-local patch lists of a dump: each entry a place and the byte range of its
/// patch.
fn take_patches(
    bytes: &[u8],
    at: &mut usize,
) -> Result<[Vec<(u64, std::ops::Range<usize>)>; 2], String> {
    let mut patches = [Vec::new(), Vec::new()];
    for list in &mut patches {
        for _ in 0..take(bytes, at)? {
            let place = take(bytes, at)?;
            let length = take(bytes, at)? as usize;
            list.push((place, *at..*at + length));
            *at = (*at + length).next_multiple_of(DUMP_WORD_BYTES);
        }
    }
    Ok(patches)
}

/// A dump's header: what the image reads before it maps anything.
pub(super) struct Header {
    pub(super) wait: u64,
    pub(super) root: u64,
    pub(super) fixed_next: u64,
    pub(super) regions: Vec<(u64, u64, u64)>,
    pub(super) statics: Vec<(u64, std::ops::Range<usize>)>,
    pub(super) tls: Vec<(u64, std::ops::Range<usize>)>,
    pub(super) foreign: Vec<(u64, u64, String)>,
    /// Address, length, offset in the dump, whether it maps from the file.
    pub(super) runs: Vec<(u64, usize, usize, bool)>,
}

impl Header {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.get(..MAGIC.len()) != Some(&MAGIC) {
            return Err("not an image dump".into());
        }
        let mut at = HEADER_PREFIX_BYTES;
        let wait = take(bytes, &mut at)?;
        let root = take(bytes, &mut at)?;
        let fixed_next = take(bytes, &mut at)?;
        let mut regions = Vec::new();
        for _ in 0..take(bytes, &mut at)? {
            regions.push((
                take(bytes, &mut at)?,
                take(bytes, &mut at)?,
                take(bytes, &mut at)?,
            ));
        }
        let [statics, tls] = take_patches(bytes, &mut at)?;
        let foreign = take_foreign(bytes, &mut at)?;
        let runs = take_runs(bytes, &mut at)?;
        if bytes.len() < at
            || statics
                .iter()
                .chain(&tls)
                .any(|(_, range)| range.end > bytes.len())
        {
            return Err("truncated image dump".into());
        }
        Ok(Self {
            wait,
            root,
            fixed_next,
            regions,
            statics,
            tls,
            foreign,
            runs,
        })
    }
}

/// The foreign ranges of a header, each as start, end and name.
fn take_foreign(bytes: &[u8], at: &mut usize) -> Result<Vec<(u64, u64, String)>, String> {
    let mut foreign = Vec::new();
    for _ in 0..take(bytes, at)? {
        let start = take(bytes, at)?;
        let end = take(bytes, at)?;
        let length = take(bytes, at)? as usize;
        let name =
            String::from_utf8_lossy(bytes.get(*at..*at + length).ok_or("truncated image dump")?)
                .into_owned();
        *at = (*at + length).next_multiple_of(DUMP_WORD_BYTES);
        foreign.push((start, end, name));
    }
    Ok(foreign)
}

/// The runs of a header, each as address (its mapped flag stripped), length, offset in the dump,
/// and whether it maps from the file.
fn take_runs(bytes: &[u8], at: &mut usize) -> Result<Vec<(u64, usize, usize, bool)>, String> {
    let mut runs = Vec::new();
    for _ in 0..take(bytes, at)? {
        let address = take(bytes, at)?;
        let packed = take(bytes, at)?;
        runs.push((
            address & !(1 << MAPPED_FLAG_BIT),
            (packed >> RUN_LENGTH_SHIFT) as usize,
            (packed & RUN_PAGE_MASK) as usize * PAGE,
            address >> MAPPED_FLAG_BIT != 0,
        ));
    }
    Ok(runs)
}

/// The bytes between a mapped run's `address` and the last page placed, when the run is mapped
/// and that page is mapped too; `u64::MAX` when there is no such hole.
fn hole_before(pages: &[(u64, bool, Place)], address: u64, mapped: bool) -> u64 {
    match pages.last() {
        Some(&(last, true, _)) if mapped && address > last + PAGE as u64 => {
            address - last - PAGE as u64
        }
        _ => u64::MAX,
    }
}

/// Appends each run's address and mapped flag, then its length and place, to `header`.
fn put_runs(header: &mut Vec<u8>, runs: &[(u64, u64, u64, bool)]) {
    for (address, length, place, mapped) in runs {
        put(header, address | (u64::from(*mapped) << MAPPED_FLAG_BIT));
        put(header, (length << RUN_LENGTH_SHIFT) | (place / PAGE as u64));
    }
}
