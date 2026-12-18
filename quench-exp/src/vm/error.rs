//! Error values: messages with the position of the running Lua function, as Lua's
//! `luaG_runerror` writes them ("name:line: message").

use super::Vm;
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
    /// "name:line:" of the running Lua function, or nothing when Rust is running.
    pub(crate) fn position(&self, level: usize) -> String {
        // SAFETY: frames from the base level up to `ci` are live.
        unsafe {
            let ci = self.ci.sub(level.min(self.ci.offset_from(self.cis) as usize));
            let f = (*ci).func;
            if f.is_null() || (*f).native.is_some() {
                return String::new();
            }
            let fun = &*(*f).fun;
            format!("{}:{}: ", fun.name, fun.line_before((*ci).pc))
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
    /// "bad argument #i to 'name' (msg)".
    pub fn arg_error(&mut self, i: usize, name: &str, msg: &str) -> Value {
        self.error_at(&format!("bad argument #{i} to '{name}' ({msg})"))
    }
}
