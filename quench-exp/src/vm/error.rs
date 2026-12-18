//! Error values: messages with the position of the running Lua function, as Lua's
//! `luaG_runerror` writes them ("chunk:line: message"), and the names operands and natives go by.

use super::Vm;
use super::fun::Fun;
use crate::op::Ins;
use crate::proto::{VarKind, slot};
use crate::value::{TAG_BIGINT, TAG_CONST, TAG_FUNC, TAG_INT, TAG_STR, TAG_TABLE, Value};

/// The type of `v`, as `type` names it.
pub fn type_name(v: Value) -> &'static str {
    match v.tag() {
        t if t < crate::value::TAG_MIN => "number",
        TAG_INT | TAG_BIGINT => "number",
        TAG_STR => "string",
        TAG_TABLE => "table",
        TAG_FUNC => "function",
        TAG_CONST if v.is_nil() => "nil",
        TAG_CONST => "boolean",
        _ => "userdata",
    }
}

impl Vm {
    /// The type name in messages: `type_name`.
    pub(crate) fn type_of(&self, v: Value) -> &'static str {
        type_name(v)
    }
    /// The Lua function `level` levels up and the pc it saved; None where Rust is running (a frame
    /// without a function: the base, or a native called from Rust).
    fn lua_frame(&self, level: usize) -> Option<(&Fun, *const Ins)> {
        // SAFETY: frames from the base level up to `ci` are live.
        unsafe {
            let ci = self.ci.sub(level.min(self.ci.offset_from(self.cis) as usize));
            let f = (*ci).func;
            if f.is_null() || (*f).native.is_some() {
                return None;
            }
            Some((&*(*f).fun, (*ci).pc))
        }
    }
    /// "chunk:line: " of the Lua function `level` levels up, or nothing when Rust is running there.
    pub(crate) fn position(&self, level: usize) -> String {
        match self.lua_frame(level) {
            Some((fun, pc)) => format!("{}:{}: ", fun.source, fun.line_before(pc)),
            None => String::new(),
        }
    }
    /// Operand `slot` of the running instruction as messages name it: " (local 'x')", or nothing.
    pub(crate) fn varinfo(&self, slot: u8) -> String {
        match self.lua_frame(0).and_then(|(fun, pc)| fun.describe(pc, slot)) {
            Some((kind, name)) => format!(" ({} '{name}')", kind.as_str()),
            None => String::new(),
        }
    }
    /// The name a native goes by in its argument errors: the one its call site gives it, else
    /// `qualified` (the name `pushglobalfuncname` finds), and whether it was called as a method.
    pub(crate) fn native_name(&self, qualified: &str) -> (String, bool) {
        match self.lua_frame(0).and_then(|(fun, pc)| fun.describe(pc, slot::CALLEE)) {
            Some((kind, name)) => (name.to_string(), kind == VarKind::Method),
            None => (qualified.to_string(), false),
        }
    }
    /// A runtime error raised by the running Lua function, or for a native, by its caller
    /// (`where_at(1)`: natives push no frame).
    pub fn error_at(&mut self, msg: &str) -> Value {
        let m = format!("{}{msg}", self.position(0));
        self.heap.str_value(m.as_bytes())
    }
    /// A message value without position.
    pub fn error_msg(&mut self, msg: &str) -> Value {
        self.heap.str_value(msg.as_bytes())
    }
}
