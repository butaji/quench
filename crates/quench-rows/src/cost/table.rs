//! The calibrated cost table: one row per `CostKind`, parsed at compile time from `cost_table.txt`. Each row holds one
//! quantity (`Ir`, `Bytes` or a per-mille share), and the accessors read it as that quantity only.

use super::quantities::{Bytes, Ir};

/// What a `CostTable` value prices. Per-bytecode kinds are the work one bytecode of a lane body
/// costs in the tier that runs it; the rest are entries, compiles, plans and speculated reads. The
/// meaning of each row is in `cost_table.txt`. `BytesPerOpFull` is the last kind: `CostKind::COUNT`
/// follows from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostKind {
    /// One bytecode run by the interpreter.
    InterpPerBytecode,
    /// One bytecode run by the b-jit stencil body.
    BasePerBytecode,
    /// One bytecode run by the Cranelift body the AOT image shares with the u-jit.
    AheadPerBytecode,
    /// One bytecode run by a u-jit body compiled without the mid-end (`CompileLevel::Quick`).
    QuickPerBytecode,
    /// Entering a lane body: the one entry driver's crossing, the same for every body tier.
    BodyEntry,
    /// Entering a loop region from the lane.
    RegionEntry,
    /// The code generator's time per IR instruction.
    CompilePerIr,
    /// The per-mille share of a compile's time that waits on the running program when a second core
    /// runs the code generator's thread. A share, not Ir: the one row a `CostTable` holds per mille.
    CompileWallShare,
    /// The plan of a lane body per IR instruction, on the program's own thread.
    PlanPerIr,
    /// One speculated read's guard when its fact holds: a load and a compare.
    GuardRead,
    /// The in-place generic read through the VM cache's hit path (`field_probe`), either way.
    ProbeRead,
    /// A speculation's leave: the replayed instructions, on top of `RegionEntry`.
    ExitReplay,
    /// The compile of one op into stencil code (`Depth::Stencil`): the plan's share, no code generator.
    CompilePerOpStencil,
    /// The compile of one op into Cranelift code (`Depth::Full`): IR per op times `CompilePerIr`.
    CompilePerOpFull,
    /// The resident bytes one op's stencil code takes (`Depth::Stencil`).
    BytesPerOpStencil,
    /// The resident bytes one op's Cranelift code takes (`Depth::Full`).
    BytesPerOpFull,
    /// One arithmetic, compare or bit operation a staged row computes (`Stage::operate` and kin).
    AluOp,
    /// One word loaded from memory (`Stage::load_*`, `Stage::heap_read`).
    LoadWord,
    /// One word stored to memory (`Stage::store_*`, `Stage::heap_write`).
    StoreWord,
    /// A call of guest code: the body entry a call crosses (`Stage::call` with `CallKind::Guest`).
    CallGuest,
    /// A call of a host function (`Stage::call` with `CallKind::Host`).
    CallHost,
    /// A call of a runtime helper that runs no guest code (`Stage::call` with `CallKind::Helper`).
    CallHelper,
    /// An allocation of one object record (`Stage::allocate` with `AllocKind::Record`).
    AllocRecord,
    /// An allocation of element, text or cell storage (`Stage::allocate` with `AllocKind::Storage`).
    AllocStorage,
}

impl CostKind {
    /// The number of kinds, one row each in a `CostTable`.
    pub const COUNT: usize = Self::AllocStorage as usize + 1;

    /// The quantity this kind's row holds.
    const fn quantity(self) -> Quantity {
        match self {
            Self::CompileWallShare => Quantity::PerMille,
            Self::BytesPerOpStencil | Self::BytesPerOpFull => Quantity::Bytes,
            Self::InterpPerBytecode
            | Self::BasePerBytecode
            | Self::AheadPerBytecode
            | Self::QuickPerBytecode
            | Self::BodyEntry
            | Self::RegionEntry
            | Self::CompilePerIr
            | Self::PlanPerIr
            | Self::GuardRead
            | Self::ProbeRead
            | Self::ExitReplay
            | Self::CompilePerOpStencil
            | Self::CompilePerOpFull
            | Self::AluOp
            | Self::LoadWord
            | Self::StoreWord
            | Self::CallGuest
            | Self::CallHost
            | Self::CallHelper
            | Self::AllocRecord
            | Self::AllocStorage => Quantity::Ir,
        }
    }
}

/// The quantity a row holds: instructions, bytes, or a per-mille share.
#[derive(Clone, Copy)]
enum Quantity {
    Ir,
    Bytes,
    PerMille,
}

/// Each kind's name in `cost_table.txt`: the enum's variant name.
const KIND_NAMES: [(&str, CostKind); CostKind::COUNT] = [
    ("InterpPerBytecode", CostKind::InterpPerBytecode),
    ("BasePerBytecode", CostKind::BasePerBytecode),
    ("AheadPerBytecode", CostKind::AheadPerBytecode),
    ("QuickPerBytecode", CostKind::QuickPerBytecode),
    ("BodyEntry", CostKind::BodyEntry),
    ("RegionEntry", CostKind::RegionEntry),
    ("CompilePerIr", CostKind::CompilePerIr),
    ("CompileWallShare", CostKind::CompileWallShare),
    ("PlanPerIr", CostKind::PlanPerIr),
    ("GuardRead", CostKind::GuardRead),
    ("ProbeRead", CostKind::ProbeRead),
    ("ExitReplay", CostKind::ExitReplay),
    ("CompilePerOpStencil", CostKind::CompilePerOpStencil),
    ("CompilePerOpFull", CostKind::CompilePerOpFull),
    ("BytesPerOpStencil", CostKind::BytesPerOpStencil),
    ("BytesPerOpFull", CostKind::BytesPerOpFull),
    ("AluOp", CostKind::AluOp),
    ("LoadWord", CostKind::LoadWord),
    ("StoreWord", CostKind::StoreWord),
    ("CallGuest", CostKind::CallGuest),
    ("CallHost", CostKind::CallHost),
    ("CallHelper", CostKind::CallHelper),
    ("AllocRecord", CostKind::AllocRecord),
    ("AllocStorage", CostKind::AllocStorage),
];

/// One row per `CostKind`: the costs the tier models read. A table is data: a recalibration edits
/// `cost_table.txt`, and the models read it by kind, never by a constant of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostTable {
    values: [u64; CostKind::COUNT],
}

impl CostTable {
    /// The table of `text`: one `Kind value` line per kind, with `#` comments and blank lines
    /// skipped. Every kind must have exactly one line. A const parser, so `CALIBRATED` is built at
    /// compile time.
    pub const fn parse(text: &[u8]) -> Self {
        let mut values = [0; CostKind::COUNT];
        let mut seen = [false; CostKind::COUNT];
        let mut start = 0;
        while start < text.len() {
            let end = line_end(text, start);
            if let Some((kind, value)) = parse_line(text, start, end) {
                let slot = kind as usize;
                assert!(!seen[slot], "each cost kind is one row");
                seen[slot] = true;
                values[slot] = value;
            }
            start = end + 1;
        }
        let mut slot = 0;
        while slot < CostKind::COUNT {
            assert!(seen[slot], "one row per cost kind");
            slot += 1;
        }
        Self { values }
    }

    /// The instructions of `kind`, a row that holds Ir.
    pub const fn ir(&self, kind: CostKind) -> Ir {
        Ir(self.slot(kind, Quantity::Ir))
    }

    /// The resident bytes of `kind`, a row that holds bytes.
    pub const fn bytes(&self, kind: CostKind) -> Bytes {
        Bytes(self.slot(kind, Quantity::Bytes))
    }

    /// The per-mille share of `kind`, a row that holds one.
    pub const fn per_mille(&self, kind: CostKind) -> u64 {
        self.slot(kind, Quantity::PerMille)
    }

    /// `self` with the Ir row `kind` set to `value`: a test's variant of a table.
    pub const fn with_ir(self, kind: CostKind, value: Ir) -> Self {
        self.set(kind, Quantity::Ir, value.0)
    }

    /// `self` with the bytes row `kind` set to `value`.
    pub const fn with_bytes(self, kind: CostKind, value: Bytes) -> Self {
        self.set(kind, Quantity::Bytes, value.0)
    }

    /// `self` with the per-mille row `kind` set to `value`: the machine's compile share (`compile_wall_permille`).
    pub const fn with_per_mille(self, kind: CostKind, value: u64) -> Self {
        self.set(kind, Quantity::PerMille, value)
    }

    /// The raw value of `kind`, which must hold `want`.
    const fn slot(&self, kind: CostKind, want: Quantity) -> u64 {
        assert!(kind.quantity() as u8 == want as u8, "the kind's row holds another quantity");
        self.values[kind as usize]
    }

    const fn set(mut self, kind: CostKind, want: Quantity, value: u64) -> Self {
        assert!(kind.quantity() as u8 == want as u8, "the kind's row holds another quantity");
        self.values[kind as usize] = value;
        self
    }
}

/// The calibrated costs, in Ir (`CompileWallShare` a per-mille share), parsed at compile time from
/// `cost_table.txt`, which documents each row and its seed.
pub const CALIBRATED: CostTable = CostTable::parse(include_str!("../cost_table.txt").as_bytes());

const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r')
}

/// The index of the newline ending the line that starts at `at`, or the text's length.
const fn line_end(text: &[u8], mut at: usize) -> usize {
    while at < text.len() && text[at] != b'\n' {
        at += 1;
    }
    at
}

/// The first index at or after `at`, before `end`, that is not a blank.
const fn skip_blank(text: &[u8], mut at: usize, end: usize) -> usize {
    while at < end && is_blank(text[at]) {
        at += 1;
    }
    at
}

/// The first index at or after `at`, before `end`, that is a blank (or `end`).
const fn skip_word(text: &[u8], mut at: usize, end: usize) -> usize {
    while at < end && !is_blank(text[at]) {
        at += 1;
    }
    at
}

/// The kind and value of the line `text[start..end]`, or `None` for a comment or a blank line.
const fn parse_line(text: &[u8], start: usize, end: usize) -> Option<(CostKind, u64)> {
    let name_start = skip_blank(text, start, end);
    if name_start == end || text[name_start] == b'#' {
        return None;
    }
    let name_end = skip_word(text, name_start, end);
    let value_start = skip_blank(text, name_end, end);
    let value_end = skip_word(text, value_start, end);
    let kind = kind_named(text, name_start, name_end);
    Some((kind, parse_number(text, value_start, value_end)))
}

/// The kind whose name is `text[start..end]`.
const fn kind_named(text: &[u8], start: usize, end: usize) -> CostKind {
    let mut i = 0;
    while i < KIND_NAMES.len() {
        if bytes_eq(text, start, end, KIND_NAMES[i].0.as_bytes()) {
            return KIND_NAMES[i].1;
        }
        i += 1;
    }
    panic!("unknown cost kind in cost_table.txt")
}

/// Whether `text[start..end]` is the bytes of `name`.
const fn bytes_eq(text: &[u8], start: usize, end: usize, name: &[u8]) -> bool {
    if end - start != name.len() {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        if text[start + i] != name[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The radix of a table's decimal values.
const DECIMAL_RADIX: u64 = 10;

/// The decimal value of `text[start..end]`, which must be one or more digits.
const fn parse_number(text: &[u8], start: usize, end: usize) -> u64 {
    assert!(start < end, "each kind has a value");
    let mut value = 0;
    let mut at = start;
    while at < end {
        let digit = text[at];
        assert!(digit.is_ascii_digit(), "a value is decimal digits");
        value = value * DECIMAL_RADIX + (digit - b'0') as u64;
        at += 1;
    }
    value
}
