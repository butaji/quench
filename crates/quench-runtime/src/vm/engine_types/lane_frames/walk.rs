//! The frame walk: the innermost frames, then each sealed segment and record, read where they lie.

use super::*;

/// The frames innermost first (`LaneStack::walk_innermost`): the innermost plain headers, then
/// each record followed by the headers it sealed, taking one side record per sided frame. Each
/// frame is read once, where it is (`plain_frame`, `ActivationView::of_record`): a header's frame names
/// the next header down, so the walk advances by the frame it yields.
pub struct Walk<'a> {
    pub stack: &'a LaneStack,
    pub records: &'a [Activation],
    pub sides: &'a [Side],
    pub segments: &'a [PlainSegment],
    /// The side records of the frames not yet walked.
    pub left: usize,
    /// The headers left in the segment being walked, from `window` down, the first's caller
    /// running `program`.
    pub headers: usize,
    pub window: Registers,
    pub program: ProgramId,
    /// The records not yet walked, and the sealed segments.
    pub next_record: usize,
    pub next_segment: usize,
}

impl Iterator for Walk<'_> {
    type Item = (ActivationView, Walked);

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn next(&mut self) -> Option<(ActivationView, Walked)> {
        loop {
            if self.headers != 0 {
                return Some(self.next_header());
            }
            if !self.enter_sealed_segment() {
                return self.next_record_frame();
            }
        }
    }
}

/// The walk's frames alone (`LaneStack::frames_innermost`), always inlined: a reader asking one
/// frame's completion reads that field, not a whole view built out of line and copied back.
pub struct Frames<'a>(pub Walk<'a>);

impl Iterator for Frames<'_> {
    type Item = ActivationView;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn next(&mut self) -> Option<ActivationView> {
        self.0.next().map(|(frame, _)| frame)
    }
}

/// Where a walked frame is, for a writer that edits it there (`LaneStack::recomplete_at`).
#[derive(Clone, Copy)]
pub enum Walked {
    /// A plain header below `window`, whose caller runs `program` where it has no side record,
    /// with its side record where it has one, at `side_at` in `LaneStack::sides`; where it has
    /// none, `side_at` is the index one inserted for it takes: above every side record of the
    /// frames below it.
    Header {
        window: Registers,
        program: ProgramId,
        side: Option<Side>,
        side_at: usize,
    },
    /// The record at `index` of the records.
    Record { index: usize },
}

impl Walk<'_> {
    /// Takes the next side record down, its frame's.
    #[inline]
    pub fn take_side(&mut self) -> Side {
        self.left -= 1;
        self.sides[self.left]
    }

    /// The next plain header's frame, below the window the walk is at.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn next_header(&mut self) -> (ActivationView, Walked) {
        self.headers -= 1;
        let (window, program) = (self.window, self.program);
        let side = header_sided(window).then(|| self.take_side());
        // Each caller's window and program as the return reads them (an array step's
        // header names the trampoline's result window, its step the real one).
        let frame = self.stack.plain_frame(window, side, program);
        (self.window, self.program) = (frame.caller_registers(), frame.caller_program());
        (
            frame,
            Walked::Header {
                window,
                program,
                side,
                side_at: self.left,
            },
        )
    }

    /// Enters the next sealed segment when every record above it is walked; whether it did.
    #[inline]
    fn enter_sealed_segment(&mut self) -> bool {
        let sealed = self
            .next_segment
            .checked_sub(1)
            .map(|at| self.segments[at])
            .filter(|segment| segment.records == self.next_record);
        let Some(segment) = sealed else {
            return false;
        };
        self.next_segment -= 1;
        (self.headers, self.window, self.program) =
            (segment.depth, Registers(segment.registers), segment.program);
        true
    }

    /// The next record down, with the side payload it owns, or `None` when the walk is done.
    #[inline]
    fn next_record_frame(&mut self) -> Option<(ActivationView, Walked)> {
        self.next_record = self.next_record.checked_sub(1)?;
        let records = self.records;
        let record = &records[self.next_record];
        let payload = if LaneStack::record_sided(record) {
            self.take_side().payload
        } else {
            SidePayload::None
        };
        Some((
            ActivationView::of_record(record, payload),
            Walked::Record {
                index: self.next_record,
            },
        ))
    }
}
