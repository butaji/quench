//! A function prototype: what a compiler (Lua's or QuenchCode's, both written in QuenchCode)
//! produces and the interpreter runs. A closure is a prototype plus its captured upvalues.

use crate::op::Ins;
use crate::value::Value;

/// Where a closure's upvalue comes from when the closure is made: a register of the enclosing
/// frame (`in_stack`) or one of the enclosing closure's own upvalues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpvalDesc {
    pub in_stack: bool,
    pub index: u8,
}

#[derive(Default, Debug)]
pub struct Proto {
    pub code: Vec<Ins>,
    pub consts: Vec<Value>,
    /// Nested prototypes, by `Closure`'s b.
    pub protos: Vec<Box<Proto>>,
    pub upvals: Vec<UpvalDesc>,
    pub params: u8,
    pub vararg: bool,
    /// Registers the frame needs: parameters, locals and temporaries.
    pub regs: u8,
    /// Inline-cache sites (`d` of the cached ops): each gets its slot when the function is loaded.
    pub sites: u16,
    /// The source line of each instruction, for error messages.
    pub lines: Vec<u32>,
    /// The operand descriptions of instructions, in pc order.
    pub notes: Vec<VarNote>,
    /// The notes' names, one after another (`VarNote::name`).
    pub names: String,
    pub name: String,
    /// The chunk's display name (`chunk_id`), the prefix of messages from its code.
    pub source: String,
}

/// What an operand is, as error messages name it (Lua's `varinfo`: "local 'x'", "global 'f'", ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Local,
    Global,
    Upvalue,
    Field,
    Method,
}

impl VarKind {
    /// The word messages show before the name.
    pub fn as_str(self) -> &'static str {
        match self {
            VarKind::Local => "local",
            VarKind::Global => "global",
            VarKind::Upvalue => "upvalue",
            VarKind::Field => "field",
            VarKind::Method => "method",
        }
    }

    /// The kind named `name` (`as_str`'s word), as the compiler passes it.
    pub fn from_name(name: &[u8]) -> Option<VarKind> {
        [VarKind::Local, VarKind::Global, VarKind::Upvalue, VarKind::Field, VarKind::Method]
            .into_iter()
            .find(|k| k.as_str().as_bytes() == name)
    }
}

/// Which operand of an instruction a description names.
pub mod slot {
    /// The indexed table, the operand of a unary or the left operand of a binary operator.
    pub const OBJECT: u8 = 0;
    /// The right operand of a binary operator.
    pub const SECOND: u8 = 1;
    /// The function a call calls.
    pub const CALLEE: u8 = 2;
}

/// The description of one operand of the instruction at `pc`, recorded by the compiler from the
/// expression it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VarNote {
    pub pc: u32,
    pub slot: u8,
    pub kind: VarKind,
    /// The name's start and end in its prototype's `names`.
    pub name: (u32, u32),
}

impl VarNote {
    /// The name, in `names` (the prototype's note names, one after another).
    pub fn name<'n>(&self, names: &'n str) -> &'n str {
        &names[self.name.0 as usize..self.name.1 as usize]
    }
}
