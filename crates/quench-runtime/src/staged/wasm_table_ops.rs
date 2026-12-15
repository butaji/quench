//! Wasm table, element-segment and data-segment operations as data: which opcode is which
//! operation, the registers each one names (its table or segment bindings, its index, length
//! and delta words, the reference it stores), and whether it reads the function's memory. Every
//! tier reads this one table through `Step::Table`. The interpreter and the u-jit both run the
//! operation's semantics once, over the VM's tables (`Vm::wasm_table_op` in
//! `vm/wasm_table_op.rs`): the interpreter decodes its registers into the words
//! it names here, the u-jit passes the same words to a callout.

use crate::bytecode::{Class, Op, WideInstruction};

/// The table, element-segment, data-segment and memory-init operations a function body runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum TableOp {
    /// `a = table.size b`.
    Size,
    /// `a = table.get b[c]`: the reference bits of the element.
    Get,
    /// `table.set b[c] = a`.
    Set,
    /// `a = table.grow b by pair.0, initialized to c`: the size before, or -1 where it cannot grow.
    Grow,
    /// `table.fill a[pair.0] = b` for `c` elements.
    Fill,
    /// `table.copy a[pair.0] <- b[pair.1]` for `c` elements, `b` another table.
    Copy,
    /// `table.init a[pair.0] <- element segment b[pair.1]` for `c` elements.
    Init,
    /// `memory.init a[pair.0] <- data segment b[pair.1]` for `c` bytes, `a` the function's memory.
    MemoryInit,
    /// `data.drop` and `elem.drop`: the segment bound at environment slot `imm` is dropped.
    SegmentDrop,
}

impl TableOp {
    /// Every operation, in declaration order.
    pub(crate) const ALL: [Self; 9] = [
        Self::Size,
        Self::Get,
        Self::Set,
        Self::Grow,
        Self::Fill,
        Self::Copy,
        Self::Init,
        Self::MemoryInit,
        Self::SegmentDrop,
    ];

    /// The operation `op` is, if it is one of these.
    pub const fn of(op: Op) -> Option<Self> {
        match op.class() {
            Class::WasmTableSize => Some(Self::Size),
            Class::WasmTableGet => Some(Self::Get),
            Class::WasmTableSet => Some(Self::Set),
            Class::WasmTableGrow => Some(Self::Grow),
            Class::WasmTableFill => Some(Self::Fill),
            Class::WasmTableCopy => Some(Self::Copy),
            Class::WasmTableInit => Some(Self::Init),
            Class::WasmMemoryInit => Some(Self::MemoryInit),
            Class::WasmSegmentDrop => Some(Self::SegmentDrop),
            _ => None,
        }
    }

    /// The tag a callout receives the operation by.
    pub const fn tag(self) -> u64 {
        self as u64
    }

    /// The operation of `tag`, as `tag` names it.
    pub fn from_tag(tag: u64) -> Option<Self> {
        usize::try_from(tag)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }

    /// The registers of the bindings the operation names, first then second: a table, a
    /// segment or (for `memory.init`) a segment, and the second table or segment of a copy or
    /// an init. A binding register holds a `Slot::Binding`, the environment slot it names.
    pub fn bindings(self, instruction: WideInstruction) -> (Option<u16>, Option<u16>) {
        match self {
            Self::Size | Self::Get | Self::Set | Self::Grow | Self::MemoryInit => {
                (Some(instruction.b()), None)
            }
            Self::Fill => (Some(instruction.a()), None),
            Self::Copy | Self::Init => (Some(instruction.a()), Some(instruction.b())),
            Self::SegmentDrop => (None, None),
        }
    }

    /// The registers of the word operands, in the order `Vm::wasm_table_op` takes them: an
    /// index, a length, a delta, or a destination, a source and a length. Each is a 32-bit word.
    pub fn words(self, instruction: WideInstruction) -> [Option<u16>; 3] {
        let pair = || instruction.register_pair();
        match self {
            Self::Size | Self::SegmentDrop => [None, None, None],
            Self::Get | Self::Set => [Some(instruction.c()), None, None],
            Self::Grow => [Some(pair().0), None, None],
            Self::Fill => [Some(pair().0), Some(instruction.c()), None],
            Self::Copy | Self::Init | Self::MemoryInit => {
                let (first, second) = pair();
                [Some(first), Some(second), Some(instruction.c())]
            }
        }
    }

    /// The index type of each word operand (`words`), by what it indexes: `None` for a word the
    /// operation takes no index of.
    pub const fn index_kinds(self) -> [Option<IndexKind>; 3] {
        use IndexKind::{First, Length, Second, Word32};
        match self {
            Self::Size | Self::SegmentDrop => [None, None, None],
            Self::Get | Self::Set | Self::Grow => [Some(First), None, None],
            Self::Fill => [Some(First), Some(First), None],
            Self::Copy => [Some(First), Some(Second), Some(Length)],
            Self::Init | Self::MemoryInit => [Some(First), Some(Word32), Some(Word32)],
        }
    }

    /// The register of the reference the operation stores or initializes with, if any: an `I64`
    /// word holding the reference's bits.
    pub fn value(self, instruction: WideInstruction) -> Option<u16> {
        match self {
            Self::Set => Some(instruction.a()),
            Self::Fill => Some(instruction.b()),
            Self::Grow => Some(instruction.c()),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => None,
        }
    }
}

/// The type of one word operand of a table or memory operation, which decodes it (`TableOp::index_kinds`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IndexKind {
    /// An index into the operation's first table (or, for `memory.init`, its memory): that table's index type.
    First,
    /// An index into the operation's second table: its index type.
    Second,
    /// A copy's length: i64 only where both tables index by i64.
    Length,
    /// A 32-bit word: an element segment's offset or length.
    Word32,
}

/// The type of a copy's length: i64 only where the destination and the source both index by i64.
pub const fn copy_length_type(
    destination: crate::WasmType,
    source: crate::WasmType,
) -> crate::WasmType {
    match (destination, source) {
        (crate::WasmType::I64, crate::WasmType::I64) => crate::WasmType::I64,
        _ => crate::WasmType::I32,
    }
}
