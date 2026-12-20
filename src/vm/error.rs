//! Error values: messages with the position of the running Lua function, as Lua's
//! `luaG_runerror` writes them ("chunk:line: message"), and the names operands and natives go by.

use super::Vm;
use super::fun::Fun;
use crate::proto::{VarKind, slot};
use crate::value::{TAG_BIGINT, TAG_CONST, TAG_FUNC, TAG_INT, TAG_STR, TAG_TABLE, Value};

/// The codes of `Vm::raise`: the length of a value that has none, and the operands of a comparison
/// that has no order.
pub(crate) const RAISE_LEN: usize = 0;
pub(crate) const RAISE_COMPARE: usize = 1;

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
    /// without code: the base, or one Rust pushed to call in, `enter_rust_frame`). A function
    /// without a source has no position to give: like a native, it is no level, and neither is
    /// the Rust frame that entered it (the standard library run as bytecode, `qc::library`).
    fn lua_frame(&self, level: usize) -> Option<(&Fun, *const u64)> {
        let (mut left, mut inside) = (level, false);
        for i in 0..self.depth() {
            let frame = self.frame(i);
            let library = frame.map_or(inside, |(f, _)| f.source.is_empty());
            inside = frame.is_some() && library;
            if library {
                continue;
            }
            if left == 0 {
                return frame;
            }
            left -= 1;
        }
        None
    }
    /// The number of frames above the base level.
    fn depth(&self) -> usize {
        // SAFETY: `ci` is at or above the base of the frames.
        unsafe { self.ci.offset_from(self.cis) as usize }
    }
    /// Frame `i` below the running one: its function and saved pc, None for a Rust frame.
    fn frame(&self, i: usize) -> Option<(&Fun, *const u64)> {
        // SAFETY: frames from the base level up to `ci` are live; `i` is below the depth.
        unsafe {
            let ci = self.ci.sub(i);
            (!(*ci).pc.is_null()).then(|| (super::frame::fun((*ci).base), (*ci).pc))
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
        let running = (self.depth() > 0).then(|| self.frame(0)).flatten();
        match running.and_then(|(fun, pc)| fun.describe(pc, slot)) {
            Some((kind, name)) => format!(" ({} '{name}')", kind.as_str()),
            None => String::new(),
        }
    }
    /// The name a native goes by in its argument errors: the one its call site gives it, else
    /// `qualified` (the name `pushglobalfuncname` finds), and whether it was called as a method.
    pub(crate) fn native_name(&self, qualified: &str) -> (String, bool) {
        let site = if self.native_from_rust() { None } else { self.lua_frame(0) };
        match site.and_then(|(fun, pc)| fun.describe(pc, slot::CALLEE)) {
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
    /// The one error a primitive body raises into `err`: the message `what` (a `RAISE_*` code) names
    /// the operands `a` and `b` of, with the running operand it came from.
    pub(crate) extern "rust-preserve-none" fn raise(&mut self, what: usize, a: Value, b: Value) {
        let msg = match what {
            RAISE_LEN => format!("attempt to get length of a {} value{}", self.type_of(a), self.varinfo(slot::OBJECT)),
            RAISE_COMPARE => {
                let (ta, tb) = (self.type_of(a), self.type_of(b));
                if ta == tb { format!("attempt to compare two {ta} values") } else { format!("attempt to compare {ta} with {tb}") }
            }
            _ => unreachable!("raise: no message {what}"),
        };
        self.err = self.error_at(&msg);
    }
    /// A message value without position.
    pub fn error_msg(&mut self, msg: &str) -> Value {
        self.heap.str_value(msg.as_bytes())
    }
}
