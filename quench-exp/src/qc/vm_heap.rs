//! The VM's heap as a compiler's `Heap`, and QuenchCode source as data for compilers written in
//! QuenchCode.

use crate::qc::heap::{Heap, inline_atom};
use crate::tree::Tree;
use crate::value::{TAG_BIGINT, TAG_BLOCK, TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;

/// The first index of an array table: Lua's lists are 1-based.
const FIRST: i64 = 1;

impl Heap for Vm {
    fn string(&mut self, bytes: &[u8]) -> Value {
        Vm::string(self, bytes)
    }

    fn datum(&mut self, t: &Tree) -> Value {
        inline_atom(t).unwrap_or_else(|| self.from_tree(t))
    }

    fn tree(&mut self, v: Value) -> Option<Tree> {
        match v.tag() {
            TAG_STR => self.str_bytes(v).map(|b| Tree::Str(b.to_vec())),
            TAG_TABLE => Some(Tree::List(self.items(v).into_iter().map(|x| self.value_tree(x)).collect())),
            TAG_BIGINT => String::from_utf8(self.print_value(v)).ok()?.parse().ok().map(Tree::Int),
            _ => None,
        }
    }
}

impl Vm {
    /// The items of the array table `t`: `t[1]`, `t[2]`, ... up to the first nil.
    pub fn items(&mut self, t: Value) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let v = self.get(t, Value::int(FIRST + out.len() as i64));
            if v.is_nil() {
                return out;
            }
            out.push(v);
        }
    }

    fn value_tree(&mut self, v: Value) -> Tree {
        if v.is_int() {
            return Tree::Int(v.as_int());
        }
        if v.is_float() {
            return Tree::Float(v.as_float());
        }
        match v {
            Value::TRUE => Tree::Bool(true),
            Value::FALSE => Tree::Bool(false),
            _ => self.tree(v).unwrap_or(Tree::Nil),
        }
    }
}

/// QuenchCode's kind of `v`, as compilers written in QuenchCode test it.
pub fn kind(v: Value) -> &'static str {
    match v.tag() {
        _ if v.is_float() => "float",
        _ if v.is_int() => "int",
        TAG_BIGINT => "int",
        TAG_STR => "string",
        TAG_TABLE | TAG_BLOCK => "table",
        TAG_FUNC => "function",
        _ if v.is_nil() => "nil",
        _ if v == Value::TRUE || v == Value::FALSE => "boolean",
        _ => "other",
    }
}

/// A source form as compiler input data: a string literal reads as `(quote "s")` and `nil` as the
/// symbol `nil`, so symbols are the only bare strings and no list has a hole. Quoted data stays
/// as written.
pub fn source_data(t: &Tree) -> Tree {
    match t {
        Tree::Str(_) => Tree::List(vec![Tree::Sym("quote".into()), t.clone()]),
        Tree::Nil => Tree::Sym("nil".into()),
        Tree::List(items) if matches!(items.first(), Some(Tree::Sym(q)) if q == "quote") => t.clone(),
        Tree::List(items) => Tree::List(items.iter().map(source_data).collect()),
        _ => t.clone(),
    }
}
