//! Standard input's lines for a residual program (`residual::stdin_lines`): readline's
//! `createInterface({ input: process.stdin, crlfDelay: Infinity })` iterated. A step reads the
//! input a chunk at a time with one `read` each, decodes each chunk once from UTF-8 into UTF-16
//! code units as readline's StringDecoder does (one U+FFFD per maximal invalid subpart, a sequence
//! cut by the chunk's end carried to the next), and finds the next line by readline's own rule
//! (`readline_rules`). A line is borrowed from the unit buffer until the next step, which may move
//! it; the residual program proves no line outlives its step.
use super::readline_rules;

/// The standard input's descriptor.
const STANDARD_INPUT: i32 = 0;
/// The bytes one `read` asks for: a pipe's whole buffer.
const CHUNK_BYTES: usize = 1 << 16;
/// The bytes of a sequence a chunk's end may cut, which the next chunk completes.
const MOST_CARRIED: usize = 3;
/// The units the buffer reserves at most, and at least where the system refuses more: address
/// space the kernel backs as it is touched, so the resident units are the longest line's.
const MOST_UNITS: usize = 1 << 31;
const LEAST_UNITS: usize = CHUNK_BYTES * 2;
/// The exit status where a line outgrows the reservation: Node's on a failed allocation.
const OUT_OF_MEMORY: i32 = 134;
const LINE_FEED: u16 = b'\n' as u16;
const CARRIAGE_RETURN: u16 = b'\r' as u16;

/// A step's line: its units' address and count; a null address once the input has ended.
#[repr(C)]
pub struct Line {
    pub units: *const u16,
    pub length: usize,
}

/// The decoded input not yet stepped past: units `start..length` of `units`, of which those before
/// `scanned` hold no line ending; the bytes a chunk's end cut, and whether the input has ended.
struct Input {
    units: *mut u16,
    capacity: usize,
    start: usize,
    scanned: usize,
    length: usize,
    carry: [u8; MOST_CARRIED],
    carried: usize,
    ended: bool,
}

static mut INPUT: Input = Input {
    units: core::ptr::null_mut(),
    capacity: 0,
    start: 0,
    scanned: 0,
    length: 0,
    carry: [0; MOST_CARRIED],
    carried: 0,
    ended: false,
};
static mut BYTES: [u8; MOST_CARRIED + CHUNK_BYTES] = [0; MOST_CARRIED + CHUNK_BYTES];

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
        let Some((end, next)) =
            readline_rules::line_ending(units, self.scanned, LINE_FEED, CARRIAGE_RETURN)
        else {
            self.scanned = self.length;
            return None;
        };
        if next == units.len() && units[end] == CARRIAGE_RETURN && !self.ended {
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
    /// them, or ends the input (a cut sequence there is one U+FFFD, as StringDecoder's `end`).
    fn refill(&mut self) {
        self.compact();
        // SAFETY: the run's one thread owns the byte buffer.
        let bytes = unsafe { &mut *core::ptr::addr_of_mut!(BYTES) };
        bytes[..self.carried].copy_from_slice(&self.carry[..self.carried]);
        // SAFETY: `CHUNK_BYTES` writable bytes follow the carried ones.
        let read = unsafe {
            super::system::read(
                STANDARD_INPUT,
                bytes.as_mut_ptr().add(self.carried),
                CHUNK_BYTES,
            )
        };
        if read <= 0 {
            self.ended = true;
            if self.carried > 0 {
                self.push(&[char::REPLACEMENT_CHARACTER as u16]);
            }
            return;
        }
        let filled = self.carried + read as usize;
        self.carried = 0;
        self.decode(&bytes[..filled]);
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
        if self.length + MOST_CARRIED + CHUNK_BYTES > self.capacity {
            super::system::exit(OUT_OF_MEMORY);
        }
    }

    /// Appends the units of `bytes`: each valid run's, each invalid subpart's U+FFFD, and carries a
    /// sequence the bytes' end cuts.
    fn decode(&mut self, mut bytes: &[u8]) {
        loop {
            let (valid, rest) = match core::str::from_utf8(bytes) {
                Ok(text) => (text, None),
                Err(error) => (
                    // SAFETY: `valid_up_to` bytes are valid UTF-8.
                    unsafe { core::str::from_utf8_unchecked(&bytes[..error.valid_up_to()]) },
                    Some((error.valid_up_to(), error.error_len())),
                ),
            };
            self.push_text(valid);
            match rest {
                None => return,
                Some((at, Some(invalid))) => {
                    self.push(&[char::REPLACEMENT_CHARACTER as u16]);
                    bytes = &bytes[at + invalid..];
                }
                Some((at, None)) => {
                    self.carried = bytes.len() - at;
                    self.carry[..self.carried].copy_from_slice(&bytes[at..]);
                    return;
                }
            }
        }
    }

    /// Appends `text`'s UTF-16 units: an ASCII text's bytes widened, any other's encoded.
    fn push_text(&mut self, text: &str) {
        // SAFETY: `compact` left room for a chunk's units past `length`; a text has at most one
        // unit per byte.
        let out = unsafe {
            core::slice::from_raw_parts_mut(self.units.add(self.length), text.len())
        };
        let written = match text.is_ascii() {
            true => {
                for (unit, byte) in out.iter_mut().zip(text.as_bytes()) {
                    *unit = u16::from(*byte);
                }
                text.len()
            }
            false => out
                .iter_mut()
                .zip(text.encode_utf16())
                .map(|(unit, encoded)| *unit = encoded)
                .count(),
        };
        self.length += written;
    }

    fn push(&mut self, units: &[u16]) {
        // SAFETY: `compact` left room for a chunk's units past `length`.
        unsafe {
            core::ptr::copy_nonoverlapping(units.as_ptr(), self.units.add(self.length), units.len())
        };
        self.length += units.len();
    }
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
        units /= 2;
    }
    super::system::exit(OUT_OF_MEMORY)
}
