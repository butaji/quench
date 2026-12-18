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
    pub name: String,
}
