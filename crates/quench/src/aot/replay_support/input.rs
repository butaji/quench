//! Standard input's lines for a residual program (`residual::stdin_lines`): readline's
//! `createInterface({ input: process.stdin, crlfDelay: Infinity })` iterated. A step reads the
//! input a chunk at a time with one `read` each, decodes each chunk once from UTF-8 into UTF-16
//! code units as readline's StringDecoder does (`utf8`), and finds the next line by readline's own rule
//! (`readline_rules`). A line is borrowed from the unit buffer until the next step, which may move
//! it; the residual program proves no line outlives its step.
use super::{arena::OUT_OF_MEMORY, readline_rules, utf8::Utf8};

/// The standard input's descriptor.
const STANDARD_INPUT: i32 = 0;
/// The bytes one `read` asks for: a pipe's whole buffer.
const READ_BYTES: usize = 1 << 16;
/// The units a chunk decodes to beyond one per byte: a sequence the last chunk cut, which this
/// chunk's first byte completes or breaks (`Utf8::decode`).
const CUT_UNITS: usize = 1;
/// The units the buffer reserves at most, and at least where the system refuses more: address
/// space the kernel backs as it is touched, so the resident units are the longest line's.
const MOST_UNITS: usize = 1 << 31;
const LEAST_UNITS: usize = READ_BYTES * 2;
/// The factor a refused reservation shrinks by.
const HALVED: usize = 2;
const LINE_FEED: u16 = b'\n' as u16;
const CARRIAGE_RETURN: u16 = b'\r' as u16;

/// A step's line: its units' address and count; a null address once the input has ended.
#[repr(C)]
pub struct Line {
    pub units: *const u16,
    pub length: usize,
}

/// The decoded input not yet stepped past: units `start..length` of `units`, of which those before
/// `scanned` hold no line ending; the decoder's state, and whether the input has ended.
struct Input {
    units: *mut u16,
    capacity: usize,
    start: usize,
    scanned: usize,
    length: usize,
    decoder: Utf8,
    ended: bool,
}

static mut INPUT: Input = Input {
    units: core::ptr::null_mut(),
    capacity: 0,
    start: 0,
    scanned: 0,
    length: 0,
    decoder: Utf8::START,
    ended: false,
};
static mut BYTES: [u8; READ_BYTES] = [0; READ_BYTES];

/// The next line of standard input (`Line`): readline's next `line` event.
#[unsafe(no_mangle)]
pub extern "C" fn quench_input_line() -> Line {
    // SAFETY: the run's one thread owns the input.
    let input = unsafe { &mut *core::ptr::addr_of_mut!(INPUT) };
    loop {
        if let Some(line) = input.line() {
            return line;
        }
        if input.ended {
            return input.rest();
        }
        input.refill();
    }
}

impl Input {
    /// The decoded units not yet stepped past.
    fn pending(&self) -> &[u16] {
        match self.units.is_null() {
            true => &[],
            // SAFETY: units `0..length` are decoded ones of the reservation.
            false => unsafe { core::slice::from_raw_parts(self.units, self.length) },
        }
    }

    /// Units `from..to` as a line.
    fn line_of(&self, from: usize, to: usize) -> Line {
        Line {
            // SAFETY: `from <= length`, inside the reservation.
            units: unsafe { self.units.add(from) },
            length: to - from,
        }
    }

    /// The next whole line the decoded units hold: a carriage return that ends them waits for the
    /// unit past it until the input ends (`crlfDelay: Infinity`: `\r\n` across chunks is one ending).
    fn line(&mut self) -> Option<Line> {
        let units = self.pending();
        let Some((end, next)) = readline_rules::line_ending(
            units,
            past_text(units, self.scanned),
            LINE_FEED,
            CARRIAGE_RETURN,
        ) else {
            self.scanned = self.length;
            return None;
        };
        if next == units.len() && units.get(end) == Some(&CARRIAGE_RETURN) && !self.ended {
            self.scanned = end;
            return None;
        }
        let line = self.line_of(self.start, end);
        (self.start, self.scanned) = (next, next);
        Some(line)
    }

    /// The text past the last line ending once the input ended: a last line where it is not
    /// empty (readline's `end`), else the end of the lines.
    fn rest(&mut self) -> Line {
        if self.start == self.length {
            return Line {
                units: core::ptr::null(),
                length: 0,
            };
        }
        let line = self.line_of(self.start, self.length);
        (self.start, self.scanned) = (self.length, self.length);
        line
    }

    /// Moves the pending units to the buffer's front, then decodes the input's next chunk after
    /// them, or ends the input.
    fn refill(&mut self) {
        self.compact();
        // SAFETY: the run's one thread owns the byte buffer.
        let bytes = unsafe { &mut *core::ptr::addr_of_mut!(BYTES) };
        // SAFETY: the buffer holds `READ_BYTES` writable bytes.
        let read = unsafe { super::system::read(STANDARD_INPUT, bytes.as_mut_ptr(), READ_BYTES) };
        // SAFETY: `compact` left room for a chunk's units past `length`.
        let out = unsafe { self.units.add(self.length) };
        if read <= 0 {
            self.ended = true;
            if let Some(unit) = self.decoder.end() {
                // SAFETY: as above.
                unsafe { *out = unit };
                self.length += 1;
            }
            return;
        }
        // SAFETY: `read` bytes of the buffer are the chunk's; `out` has room for its units.
        self.length += unsafe {
            let chunk = core::slice::from_raw_parts(bytes.as_ptr(), read as usize);
            self.decoder.decode(chunk, out)
        };
    }

    /// Moves units `start..length` to the front, reserving the buffer at the first refill.
    fn compact(&mut self) {
        if self.units.is_null() {
            (self.units, self.capacity) = reserve();
        }
        // SAFETY: both ranges are inside the reservation; `copy` allows them to overlap.
        unsafe {
            core::ptr::copy(
                self.units.add(self.start),
                self.units,
                self.length - self.start,
            )
        };
        (self.length, self.scanned) = (self.length - self.start, self.scanned - self.start);
        self.start = 0;
        if self.length + READ_BYTES + CUT_UNITS > self.capacity {
            super::system::exit(OUT_OF_MEMORY);
        }
    }
}

/// The units a word holds, and each lane's low and high bit.
const WORD_UNITS: usize = core::mem::size_of::<u64>() / core::mem::size_of::<u16>();
const LANE_LOW: u64 = 0x0001_0001_0001_0001;
const LANE_HIGH: u64 = 0x8000_8000_8000_8000;
const LANE_BITS: u32 = u16::BITS;

/// The first unit at or after `from` that is a line feed or a carriage return, or the last whole
/// word's end: the units before it hold no line ending, which `readline_rules` then finds from
/// there. A word at a time, each lane tested against both units at once.
fn past_text(units: &[u16], from: usize) -> usize {
    let (feeds, returns) = (
        LANE_LOW * u64::from(LINE_FEED),
        LANE_LOW * u64::from(CARRIAGE_RETURN),
    );
    let mut at = from;
    while at + WORD_UNITS <= units.len() {
        // SAFETY: a whole word lies inside the units.
        let word = u64::from_le(unsafe { units.as_ptr().add(at).cast::<u64>().read_unaligned() });
        // A zero lane of `word ^ feeds` or `word ^ returns` is an ending; the lowest one is exact.
        let endings = zero_lanes(word ^ feeds) | zero_lanes(word ^ returns);
        if endings != 0 {
            return at + (endings.trailing_zeros() / LANE_BITS) as usize;
        }
        at += WORD_UNITS;
    }
    at
}

/// The high bit of each zero lane of `word`, exact up to the lowest one.
fn zero_lanes(word: u64) -> u64 {
    word.wrapping_sub(LANE_LOW) & !word & LANE_HIGH
}

/// The unit buffer's reservation and its capacity in units, halved down to `LEAST_UNITS` where the
/// system refuses more; the process ends where it gives none.
fn reserve() -> (*mut u16, usize) {
    let mut units = MOST_UNITS;
    while units >= LEAST_UNITS {
        let base = super::system::reserve(units * core::mem::size_of::<u16>());
        if !base.is_null() {
            return (base.cast(), units);
        }
        units /= HALVED;
    }
    super::system::exit(OUT_OF_MEMORY)
}
