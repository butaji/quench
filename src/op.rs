//! The instruction set: the one contract between the compilers (Lua and QuenchCode, written in
//! QuenchCode) and the interpreter. An instruction is one 64-bit word:
//!
//! ```text
//!   bits 0..8   op
//!   bits 8..16  a   (a register)
//!   bits 16..32 b   (a register, a constant index or a signed immediate)
//!   bits 32..48 c   (a register, a constant index, a signed immediate or a flag)
//!   bits 48..64 d   (a site index for inline caches, or a signed jump offset from the next pc)
//! ```
//!
//! `R` is a register of the current frame, `K` a constant of the current function, `U` an upvalue,
//! `S` a site (an inline-cache slot of the current function). Each op is listed once, with its
//! meaning; the interpreter's handler table, the disassembler and the op names QuenchCode emits by
//! are all derived from this table.

use crate::block::Head;

pub mod model;

/// An op's name as the sources spell it: its variant's name, unless the table gives another.
macro_rules! op_name {
    ($name:ident) => {
        stringify!($name)
    };
    ($name:ident $text:literal) => {
        $text
    };
}

macro_rules! ops {
    ($($(#[doc = $doc:literal])* $name:ident $(= $text:literal)?),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Op { $($(#[doc = $doc])* $name),* }
        /// Each op's name, by opcode: what QuenchCode emits by and the disassembler prints.
        pub const NAMES: &[&str] = &[$(op_name!($name $($text)?)),*];
        pub const COUNT: usize = NAMES.len();
        impl Op {
            /// The op of `code`; `None` when it names none.
            #[inline]
            pub const fn from_u8(code: u8) -> Option<Op> {
                const ALL: &[Op] = &[$(Op::$name),*];
                if (code as usize) < ALL.len() { Some(ALL[code as usize]) } else { None }
            }
        }
    };
}

ops! {
    /// R[a] = R[b]
    Move,
    /// R[a] = K[b]
    LoadK,
    /// R[a] = integer b (signed)
    LoadI,
    /// R[a ..= a+b] = nil
    LoadNil,
    /// R[a] = boolean b
    LoadBool,
    /// R[a] = U[b]
    GetUpval,
    /// U[b] = R[a]
    SetUpval,
    /// R[a] = globals[K[b]], cached at S[d]
    GetGlobal,
    /// globals[K[b]] = R[a], cached at S[d]
    SetGlobal,
    /// R[a] = R[b][K[c]] (K[c] a string), cached at S[d]
    GetField,
    /// R[a][K[b]] = R[c] (K[b] a string), cached at S[d]
    SetField,
    /// R[a] = R[b][R[c]]
    GetIndex,
    /// R[a][R[b]] = R[c]
    SetIndex,
    /// R[a] = R[b][c] (c a signed integer key)
    GetIndexI,
    /// R[a][b] = R[c] (b a signed integer key)
    SetIndexI,
    /// R[a+1] = R[b]; R[a] = R[b][K[c]] (method lookup through __index, cached at S[d])
    SelfMethod = "SelfOp",
    /// R[a] = {} with room for b array items and c fields
    NewTable,
    /// R[a][c+i] = R[a+i] for i in 1 ..= b (b = 0: up to the top)
    SetList,
    /// R[a] = R[b] + R[c]
    Add,
    /// R[a] = R[b] - R[c]
    Sub,
    /// R[a] = R[b] * R[c]
    Mul,
    /// R[a] = R[b] / R[c]
    Div,
    /// R[a] = R[b] // R[c]
    IDiv,
    /// R[a] = R[b] % R[c]
    Mod,
    /// R[a] = R[b] ^ R[c]
    Pow,
    /// R[a] = R[b] + R[c], both integers (else the exact runtime)
    IAdd,
    /// R[a] = R[b] - R[c], both integers (else the exact runtime)
    ISub,
    /// R[a] = R[b] * R[c], both integers (else the exact runtime)
    IMul,
    /// R[a] = R[b] / R[c] as floats, both numbers (else the exact runtime)
    FDiv,
    /// R[a] = R[b] + c (c a signed integer)
    AddI,
    /// R[a] = R[b] + K[c]
    AddK,
    /// R[a] = R[b] - K[c]
    SubK,
    /// R[a] = R[b] * K[c]
    MulK,
    /// R[a] = R[b] % K[c]
    ModK,
    /// R[a] = R[b] & R[c]
    BAnd,
    /// R[a] = R[b] | R[c]
    BOr,
    /// R[a] = R[b] ~ R[c]
    BXor,
    /// R[a] = R[b] << R[c]
    Shl,
    /// R[a] = R[b] >> R[c]
    Shr,
    /// R[a] = (i32)R[b] >> ((u32)R[c] & 31)
    AShr,
    /// R[a] = (u32)R[b] >> ((u32)R[c] & 31)
    UShr,
    /// R[a] = -R[b]
    Unm,
    /// R[a] = ~R[b]
    BNot,
    /// R[a] = not R[b]
    Not,
    /// R[a] = #R[b]
    Len,
    /// R[a] = R[b] .. ... .. R[c]
    Concat,
    /// if (R[a] == R[b]) != c then pc += d
    Jeq,
    /// if (R[a] < R[b]) != c then pc += d
    Jlt,
    /// if (R[a] <= R[b]) != c then pc += d
    Jle,
    /// if (R[a] == K[b]) != c then pc += d
    JeqK,
    /// if (R[a] == integer b) != c then pc += d
    JeqI,
    /// if (R[a] < integer b) != c then pc += d
    JltI,
    /// if (R[a] <= integer b) != c then pc += d
    JleI,
    /// if (R[a] > integer b) != c then pc += d
    JgtI,
    /// if (R[a] >= integer b) != c then pc += d
    JgeI,
    /// if truthy(R[a]) != c then pc += d
    Test,
    /// if js_truthy(R[a], K[b]) != c then pc += d
    JsTest,
    /// R[a] = if R[b] is table or function { R[b] } else { R[a] }
    JsNewRet,
    /// R[a] = ToInt32(R[b]) (JS `x | 0`)
    JsToI32,
    /// R[a] = new 4-slot JS instance with metatable K[c][R[b]] (else calls jf-fn-mt)
    JsAlloc,
    /// if truthy(R[b]) != c then pc += d else R[a] = R[b]
    TestSet,
    /// pc += d
    Jmp,
    /// R[a], ... ,R[a+c-2] = R[a](R[a+1], ... ,R[a+b-1]); b = 0: arguments up to the top;
    /// c = 0: results set the top
    Call,
    /// return R[a](R[a+1], ... ,R[a+b-1])
    TailCall,
    /// return R[a], ... ,R[a+b-2]; b = 0: up to the top
    Return,
    /// return
    Return0,
    /// return R[a]
    Return1,
    /// numeric for: prepare R[a] (start), R[a+1] (limit), R[a+2] (step); skip the loop (pc += d)
    /// when it runs zero times; R[a+3] is the control variable
    ForPrep,
    /// numeric for: step; if the loop continues, R[a+3] = the next value and pc += d (backwards)
    ForLoop,
    /// generic for: pc += d to the TForCall
    TForPrep,
    /// R[a+4], ... ,R[a+3+c] = R[a](R[a+1], R[a+2])
    TForCall,
    /// if R[a+4] ~= nil then R[a+2] = R[a+4]; pc += d (backwards)
    TForLoop,
    /// R[a] = closure of the function's nested prototype b
    Closure,
    /// R[a], ... ,R[a+c-2] = vararg; c = 0: all, setting the top
    VarArg,
    /// close the upvalues of registers >= a
    Close,
    /// Consecutive loads into a and a+1. The operands are b and c, in order.
    Move2, MoveK, MoveI, KMove, IMove, I2, KI, IK,
    /// A global lookup followed by loading the first argument.
    GlobalMove, GlobalI, GlobalUp, GlobalIndexI, GlobalIndex,
    /// A unary global call with its argument in R[c].
    GlobalCall1, GlobalTail1,
    /// A fixed-arity call whose last argument comes from R[d].
    MoveCall, MoveTail,
    /// Define a global from a freshly created closure.
    ClosureGlobal,
    /// Return a literal directly.
    ReturnNil, ReturnBool, ReturnI, ReturnK,
    /// R[a] = the kernel's function b (its row in qc/kernel.qc)
    GetKernel,
    /// GetKernel a b, then R[a+1] = R[c]
    KernelMove,
    /// KernelMove a b c, then a unary call of R[a] (its argument in R[a+1])
    KernelCall1,
    /// KernelMove a b c, then a unary tail call of R[a]
    KernelTail1,
    /// R[a] = kind of R[b] (its interned string name)
    Kind,
}

impl Op {
    /// The op's name (its `NAMES` entry).
    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }
}

/// The binary operators: their head and op.
pub const BINARY: &[(Head, Op)] = &[
    (Head::Add, Op::Add),
    (Head::Sub, Op::Sub),
    (Head::Mul, Op::Mul),
    (Head::Div, Op::Div),
    (Head::IDiv, Op::IDiv),
    (Head::Mod, Op::Mod),
    (Head::Pow, Op::Pow),
    (Head::BAnd, Op::BAnd),
    (Head::BOr, Op::BOr),
    (Head::BXor, Op::BXor),
    (Head::Shl, Op::Shl),
    (Head::Shr, Op::Shr),
];
/// The unary operators: their head and op.
pub const UNARY: &[(Head, Op)] = &[(Head::Sub, Op::Unm), (Head::BXor, Op::BNot), (Head::Not, Op::Not), (Head::Len, Op::Len)];
/// The comparisons: their head, the jump deciding them on two registers, against an immediate
/// right operand and against an immediate left operand, and whether the register form swaps its
/// operands.
const COMPARE: &[(Head, Op, Op, Op, bool)] = &[
    (Head::Lt, Op::Jlt, Op::JltI, Op::JgtI, false),
    (Head::Le, Op::Jle, Op::JleI, Op::JgeI, false),
    (Head::Gt, Op::Jlt, Op::JgtI, Op::JltI, true),
    (Head::Ge, Op::Jle, Op::JgeI, Op::JleI, true),
    (Head::Same, Op::Jeq, Op::JeqI, Op::JeqI, false),
];

/// The op of the operator `h` in `table` (`BINARY` or `UNARY`).
pub fn lookup(table: &[(Head, Op)], h: Head) -> Option<Op> {
    table.iter().find(|(n, _)| *n == h).map(|&(_, op)| op)
}

/// A comparison's ops `(reg, imm, imm_left, swap)`, by its head.
pub fn comparison(h: Head) -> Option<(Op, Op, Op, bool)> {
    COMPARE.iter().find(|c| c.0 == h).map(|&(_, reg, imm, imm_left, swap)| (reg, imm, imm_left, swap))
}

/// One instruction word.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Ins(pub u64);

const A_SHIFT: u32 = 8;
const B_SHIFT: u32 = 16;
const C_SHIFT: u32 = 32;
const D_SHIFT: u32 = 48;
const BYTE: u64 = 0xFF;
const HALF: u64 = 0xFFFF;

impl Ins {
    pub const fn new(op: Op, a: u8, b: u16, c: u16, d: u16) -> Ins {
        Ins(op as u64 | (a as u64) << A_SHIFT | (b as u64) << B_SHIFT | (c as u64) << C_SHIFT | (d as u64) << D_SHIFT)
    }
    #[inline(always)]
    pub const fn code(self) -> u8 {
        (self.0 & BYTE) as u8
    }
    #[inline(always)]
    pub const fn a(self) -> usize {
        ((self.0 >> A_SHIFT) & BYTE) as usize
    }
    #[inline(always)]
    pub const fn b(self) -> usize {
        ((self.0 >> B_SHIFT) & HALF) as usize
    }
    #[inline(always)]
    pub const fn c(self) -> usize {
        ((self.0 >> C_SHIFT) & HALF) as usize
    }
    #[inline(always)]
    pub const fn d(self) -> usize {
        (self.0 >> D_SHIFT) as usize
    }
    /// b, c and d read as signed: immediates and jump offsets.
    #[inline(always)]
    pub const fn sb(self) -> i64 {
        (self.0 >> B_SHIFT) as u16 as i16 as i64
    }
    #[inline(always)]
    pub const fn sc(self) -> i64 {
        (self.0 >> C_SHIFT) as u16 as i16 as i64
    }
    #[inline(always)]
    pub const fn sd(self) -> isize {
        (self.0 >> D_SHIFT) as u16 as i16 as isize
    }
}

impl std::fmt::Debug for Ins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = NAMES.get(self.code() as usize).unwrap_or(&"?");
        write!(f, "{name} {} {} {} {}", self.a(), self.b(), self.c(), self.sd())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_round_trip() {
        let i = Ins::new(Op::Jlt, 7, 300, 1, (-5i16) as u16);
        assert_eq!((Op::from_u8(i.code()), i.a(), i.b(), i.c(), i.sd()), (Some(Op::Jlt), 7, 300, 1, -5));
        assert_eq!(Ins::new(Op::LoadI, 0, (-2i16) as u16, 0, 0).sb(), -2);
        assert_eq!(Op::from_u8(COUNT as u8), None);
        assert_eq!(NAMES[Op::Close as usize], "Close");
    }
}
